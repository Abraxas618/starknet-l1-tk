use std::sync::Arc;

use jsonrpsee::core::RegisterMethodError;
use jsonrpsee::types::{ErrorObjectOwned, Params};
use jsonrpsee::{Extensions, RpcModule};
use serde::{Deserialize, Serialize};
use starknet_pq_api::decimal_u64::DecimalU64;
use starknet_pq_api::hex_param::DigestParam;
use starknet_pq_api::method_params::NoParams;
use starknet_pq_ledger_core::{Address, Amount, Nonce, TxHash};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::client_address::ClientAddress;
use crate::payout_desk::{PayoutDesk, RequestRefusal};
use crate::{PAYOUT, PAYOUT_INTERVAL_SECS, PayoutRefusal, PayoutState};

/// What the faucet pays, and from which account.
const GET_INFO: &str = "faucet_getInfo";
/// Asks for a payout.
const REQUEST_PAYOUT: &str = "faucet_requestPayout";
/// How far an address's payout is.
const GET_PAYOUT: &str = "faucet_getPayout";

/// What the methods work on.
struct MethodContext {
    faucet: Address,
    desk: Arc<Mutex<PayoutDesk>>,
    /// The zero of the seconds the desk is given. The desk forgets everything when the process
    /// ends, so a clock that starts with it, and never steps, is enough.
    started_at: Instant,
}

impl MethodContext {
    fn now_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}

/// The faucet's methods. Each request must carry its [`ClientAddress`] in its extensions.
///
/// # Errors
///
/// A method name is registered twice.
pub(crate) fn faucet_methods(
    faucet: Address,
    desk: Arc<Mutex<PayoutDesk>>,
) -> Result<RpcModule<impl Send + Sync + 'static>, RegisterMethodError> {
    let mut module = RpcModule::new(MethodContext {
        faucet,
        desk,
        started_at: Instant::now(),
    });
    module.register_method(GET_INFO, |params, context, _| {
        params.parse::<Option<NoParams>>()?;
        Ok::<_, ErrorObjectOwned>(InfoResult {
            address: context.faucet,
            payout: PAYOUT,
            payout_interval_seconds: DecimalU64(PAYOUT_INTERVAL_SECS),
        })
    })?;
    module.register_async_method(
        REQUEST_PAYOUT,
        |params: Params<'static>, context, extensions: Extensions| async move {
            let address = params.parse::<AddressParams>()?.address.address();
            let client = *extensions
                .get::<ClientAddress>()
                .expect("the server gives every request its client's address");
            let mut desk = context.desk.lock().await;
            desk.request(address, client, context.now_secs())
                .map(PayoutResult::from)
                .map_err(ErrorObjectOwned::from)
        },
    )?;
    module.register_async_method(
        GET_PAYOUT,
        |params: Params<'static>, context, _| async move {
            let address = params.parse::<AddressParams>()?.address.address();
            let desk = context.desk.lock().await;
            let state = desk.state(&address, context.now_secs());
            Ok::<_, ErrorObjectOwned>(state.map(PayoutResult::from))
        },
    )?;
    Ok(module)
}

/// The parameters of `faucet_requestPayout` and `faucet_getPayout`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddressParams {
    address: DigestParam,
}

/// The result of `faucet_getInfo`.
#[derive(Clone, Serialize)]
struct InfoResult {
    address: Address,
    /// What one payout pays, in base units.
    payout: Amount,
    payout_interval_seconds: DecimalU64,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PayoutStateName {
    Queued,
    Sent,
    Included,
}

/// A payout's state, the result of `faucet_requestPayout` and `faucet_getPayout`.
#[derive(Clone, Serialize)]
struct PayoutResult {
    state: PayoutStateName,
    /// The transaction that carries the payout; `None` (JSON `null`) while it is queued.
    hash: Option<TxHash>,
    /// That transaction's nonce.
    nonce: Option<Nonce>,
}

impl From<PayoutState> for PayoutResult {
    fn from(state: PayoutState) -> Self {
        let (state, carrier) = match state {
            PayoutState::Queued => (PayoutStateName::Queued, None),
            PayoutState::Sent { tx_hash, nonce } => (PayoutStateName::Sent, Some((tx_hash, nonce))),
            PayoutState::Included { tx_hash, nonce } => {
                (PayoutStateName::Included, Some((tx_hash, nonce)))
            }
        };
        let (hash, nonce) = carrier.unzip();
        Self { state, hash, nonce }
    }
}

/// A code of the faucet's own and its name, as the node's API gives its errors.
impl From<RequestRefusal> for ErrorObjectOwned {
    fn from(refusal: RequestRefusal) -> Self {
        let (code, name) = match refusal {
            RequestRefusal::Queue(PayoutRefusal::FaucetAddress) => (1, "FAUCET_ADDRESS"),
            RequestRefusal::Queue(PayoutRefusal::QueueFull) => (2, "QUEUE_FULL"),
            RequestRefusal::ClientLimit => (3, "CLIENT_LIMIT"),
            RequestRefusal::ClientUnknown => (4, "CLIENT_UNKNOWN"),
        };
        Self::borrowed(code, name, None)
    }
}

#[cfg(test)]
#[path = "faucet_methods_test.rs"]
mod faucet_methods_test;
