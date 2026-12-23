use core::fmt;
use std::ffi::OsString;
use std::path::PathBuf;

use crate::{FaucetConfig, NodeClient, NodeUrlError, WalletUrlError};

const KEY_FILE: &str = "--key-file";
const NODE_URL: &str = "--node-url";
const LISTEN: &str = "--listen";
const WALLET_URL: &str = "--wallet-url";

/// The help text of `spq-faucet`.
pub const FAUCET_USAGE: &str = "\
Pays 10 STRK to each address that asks, once a day, through a node's JSON-RPC API

Usage: spq-faucet --key-file PATH --node-url URL --listen ADDR [--behind-load-balancer]
                  [--wallet-url URL]

  --key-file PATH          the private key of the account that pays, as spq-keygen writes it
  --node-url URL           the node's JSON-RPC API, http://HOST:PORT/v0
  --listen ADDR            serve the faucet on ADDR (ip:port): its page at /, its methods at /v0,
                           and GET /health
  --behind-load-balancer   take a client's address from X-Forwarded-For, the second entry from
                           the end, as Google's load balancer writes it. Only for a port that the
                           load balancer alone reaches: another client could claim any address
  --wallet-url URL         link to this wallet on the page, for a visitor without an address:
                           https, or http on localhost
  --help                   print this

RUST_LOG sets what is logged, a list of LEVEL or TARGET=LEVEL. The default is
info,jsonrpsee-server=error. Behind a load balancer, the level trace
logs client addresses too.";

/// What the command line asks for.
pub enum FaucetCommand {
    Help,
    Run(FaucetConfig),
}

/// Reads the arguments after the program's name.
///
/// # Errors
///
/// See [`FaucetCliError`].
pub fn parse_faucet_args(
    args: impl IntoIterator<Item = OsString>,
) -> Result<FaucetCommand, FaucetCliError> {
    let mut key_file = None;
    let mut node = None;
    let mut listen = None;
    let mut is_behind_load_balancer = false;
    let mut wallet_url = None;
    let mut args = args.into_iter();
    let mut position = 0;
    while let Some(arg) = args.next() {
        position += 1;
        let mut value_of = |flag| {
            position += 1;
            args.next().ok_or(FaucetCliError::MissingValue { flag })
        };
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(FaucetCommand::Help),
            Some("--behind-load-balancer") => is_behind_load_balancer = true,
            Some(KEY_FILE) => key_file = Some(PathBuf::from(value_of(KEY_FILE)?)),
            Some(NODE_URL) => {
                let node_url = value_of(NODE_URL)?;
                let node_url = node_url.to_str().ok_or(FaucetCliError::NotUnicode)?;
                node = Some(NodeClient::new(node_url).map_err(FaucetCliError::NodeUrl)?);
            }
            Some(LISTEN) => {
                let address = value_of(LISTEN)?;
                let address = address.to_str().and_then(|address| address.parse().ok());
                listen = Some(address.ok_or(FaucetCliError::NotAnAddress)?);
            }
            Some(WALLET_URL) => {
                let url = value_of(WALLET_URL)?;
                let url = url.to_str().ok_or(WalletUrlError::NotAUrl);
                let url = url
                    .and_then(str::parse)
                    .map_err(FaucetCliError::WalletUrl)?;
                wallet_url = Some(url);
            }
            _ => return Err(FaucetCliError::UnknownArgument { position }),
        }
    }
    let missing = |flag| FaucetCliError::MissingFlag { flag };
    Ok(FaucetCommand::Run(FaucetConfig {
        key_file: key_file.ok_or(missing(KEY_FILE))?,
        node: node.ok_or(missing(NODE_URL))?,
        listen: listen.ok_or(missing(LISTEN))?,
        is_behind_load_balancer,
        wallet_url,
    }))
}

/// Why the command line is refused. No message repeats an argument, which could be a key put in
/// the wrong place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaucetCliError {
    /// A flag the faucet needs is not given.
    MissingFlag {
        flag: &'static str,
    },
    /// The flag is the last argument, with no value after it.
    MissingValue {
        flag: &'static str,
    },
    /// The argument at `position`, counted from 1, is no flag of the faucet.
    UnknownArgument {
        position: usize,
    },
    NodeUrl(NodeUrlError),
    /// The value of `--node-url` is not valid UTF-8.
    NotUnicode,
    /// The value of `--listen` is no `ip:port`.
    NotAnAddress,
    WalletUrl(WalletUrlError),
}

impl fmt::Display for FaucetCliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFlag { flag } => write!(formatter, "`{flag}` is required"),
            Self::MissingValue { flag } => write!(formatter, "`{flag}` needs a value"),
            Self::UnknownArgument { position } => {
                write!(formatter, "argument {position} is not a flag of spq-faucet")
            }
            Self::NodeUrl(error) => write!(formatter, "`{NODE_URL}`: {error}"),
            Self::NotUnicode => write!(formatter, "`{NODE_URL}` is not valid UTF-8"),
            Self::NotAnAddress => write!(formatter, "`{LISTEN}` needs an `ip:port` address"),
            Self::WalletUrl(error) => write!(formatter, "`{WALLET_URL}`: {error}"),
        }
    }
}

impl std::error::Error for FaucetCliError {}

#[cfg(test)]
#[path = "faucet_cli_test.rs"]
mod faucet_cli_test;
