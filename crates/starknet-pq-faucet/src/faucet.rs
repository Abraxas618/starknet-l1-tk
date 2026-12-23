use core::convert::Infallible;
use core::fmt;
use core::time::Duration;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use jsonrpsee::Methods;
use jsonrpsee::core::RegisterMethodError;
use starknet_pq_key_file::{AccountKeyFile, KeyFileError};
use starknet_pq_ledger_core::{FeeParams, GasPrice, to_prefixed_hex};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{Mutex, watch};
use tokio::time::Instant;
use tracing::info;

use crate::faucet_health::FaucetHealth;
use crate::faucet_methods::faucet_methods;
use crate::faucet_page::FaucetPage;
use crate::faucet_server::{MAX_OPEN_CONNECTIONS, serve};
use crate::payout_desk::PayoutDesk;
use crate::payout_loop::{PayoutLoop, PayoutLoopError};
use crate::{NodeCallError, NodeClient, Payer, WalletUrl};

/// How many block intervals the node may go without giving a result before the health check fails.
const MAX_SILENT_BLOCK_INTERVALS: u32 = 3;

/// What a faucet runs with.
pub struct FaucetConfig {
    /// The file of the private key of the account that pays ([`AccountKeyFile`]).
    pub key_file: PathBuf,
    pub node: NodeClient,
    /// Where the faucet serves its page and its methods.
    pub listen: SocketAddr,
    /// Whether every request comes through a load balancer that names its client in
    /// `X-Forwarded-For`.
    pub is_behind_load_balancer: bool,
    /// The wallet the page links to. `None`: the page has no such link.
    pub wallet_url: Option<WalletUrl>,
}

/// A faucet ready to [`run`](Self::run): its port is bound, and connections wait there.
pub struct Faucet {
    listener: TcpListener,
    page: FaucetPage,
    methods: Methods,
    health: FaucetHealth,
    is_behind_load_balancer: bool,
    payout_loop: PayoutLoop,
}

impl Faucet {
    /// Reads the key, asks the node which network it is on, and binds the port.
    ///
    /// # Errors
    ///
    /// See [`FaucetError`].
    pub async fn start(config: FaucetConfig) -> Result<Self, FaucetError> {
        let FaucetConfig {
            key_file,
            node,
            listen,
            is_behind_load_balancer,
            wallet_url,
        } = config;
        let key = AccountKeyFile::read(&key_file)
            .map_err(FaucetError::KeyFile)?
            .signing_key();
        let faucet = key.address();
        let network = node.network().await.map_err(FaucetError::Node)?;
        let price = bid(network.fee_params);
        let listener = TcpListener::bind(listen).await.map_err(FaucetError::Port)?;
        info!(
            target: "faucet",
            address = to_prefixed_hex(faucet.as_bytes()),
            network = network.network_id.0,
            price = price.0,
            "faucet started"
        );
        let payer = Payer::new(key, network.network_id, price);
        let desk = Arc::new(Mutex::new(PayoutDesk::new(faucet, payer)));
        let methods = faucet_methods(faucet, Arc::clone(&desk))
            .map_err(FaucetError::Methods)?
            .into();
        let (last_answer_sender, last_answer) = watch::channel(Instant::now());
        // A local deadline: an interval too long to multiply never fails the check.
        let max_silence = Duration::from_secs(network.block_interval_secs)
            .saturating_mul(MAX_SILENT_BLOCK_INTERVALS);
        Ok(Self {
            listener,
            page: FaucetPage::new(wallet_url.as_ref()),
            methods,
            health: FaucetHealth::new(last_answer, max_silence),
            is_behind_load_balancer,
            payout_loop: PayoutLoop::new(node, network, faucet, desk, last_answer_sender),
        })
    }

    /// The address the port is bound to.
    ///
    /// # Errors
    ///
    /// The operating system does not say.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Serves requests and pays them for as long as it is polled. A panic of the loop that pays
    /// is one of this future, so no server is left that takes requests and never pays.
    ///
    /// # Errors
    ///
    /// See [`PayoutLoopError`].
    pub async fn run(self) -> Result<Infallible, PayoutLoopError> {
        let Self {
            listener,
            page,
            methods,
            health,
            is_behind_load_balancer,
            payout_loop,
        } = self;
        let server = serve(
            listener,
            page,
            methods,
            health,
            is_behind_load_balancer,
            MAX_OPEN_CONNECTIONS,
        );
        tokio::select! {
            never = server => match never {},
            stopped = payout_loop.run() => stopped,
        }
    }
}

/// Runs a faucet until the process is told to stop, by Ctrl-C or the signal a service manager or
/// Kubernetes sends.
///
/// # Errors
///
/// See [`FaucetError`].
pub async fn run_until_stopped(config: FaucetConfig) -> Result<(), FaucetError> {
    // Before anything that waits: a container's first process has no default action for them.
    let mut interrupt = signal(SignalKind::interrupt()).map_err(FaucetError::Signals)?;
    let mut terminate = signal(SignalKind::terminate()).map_err(FaucetError::Signals)?;
    let run = async {
        match Faucet::start(config).await?.run().await {
            Ok(never) => match never {},
            Err(error) => Err(FaucetError::PayoutLoop(error)),
        }
    };
    tokio::select! {
        stopped = run => stopped,
        _ = interrupt.recv() => Ok(()),
        _ = terminate.recv() => Ok(()),
    }
}

/// The price the faucet's transactions bid: twice the network's minimum, or its maximum if that
/// is less.
fn bid(fee_params: FeeParams) -> GasPrice {
    let max_price = fee_params.max_price();
    // A double past the largest price is past the maximum too.
    let doubled = fee_params.min_price().0.checked_mul(2).map(GasPrice);
    doubled.map_or(max_price, |doubled| doubled.min(max_price))
}

/// Why a faucet did not start, or stopped. No message shows any of the key file's text.
#[derive(Debug)]
pub enum FaucetError {
    KeyFile(KeyFileError),
    /// The node did not say which network it is on.
    Node(NodeCallError),
    /// The port could not be bound.
    Port(io::Error),
    /// The signals that stop the process could not be listened for.
    Signals(io::Error),
    Methods(RegisterMethodError),
    PayoutLoop(PayoutLoopError),
}

impl fmt::Display for FaucetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // Not its path: a key passed in the place of the path would show.
            Self::KeyFile(error) => write!(formatter, "the file of --key-file: {error}"),
            Self::Node(error) => write!(formatter, "the node of --node-url: {error}"),
            Self::Port(error) => write!(formatter, "the port of --listen: {error}"),
            Self::Signals(error) => write!(formatter, "the signals that stop it: {error}"),
            Self::Methods(error) => write!(formatter, "the methods: {error}"),
            Self::PayoutLoop(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for FaucetError {}

#[cfg(test)]
#[path = "faucet_test.rs"]
mod faucet_test;
