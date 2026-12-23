//! A faucet for a test network: who gets a payout, at most one per address per day, the
//! transactions that pay them, one per block, and `spq-faucet`, the service that takes the
//! requests over JSON-RPC, from its own web page or any other client, and pays them through a
//! node's JSON-RPC API.
//!
//! [`PayoutQueue`], [`Payer`] and [`ClientLimit`] do no I/O and read no clock; their caller passes
//! the time and the node's answers. [`Faucet`] is that caller: it serves the requests, and does
//! the payer's steps with a [`NodeClient`].

mod client_address;
mod client_limit;
mod client_slots;
mod faucet;
mod faucet_cli;
mod faucet_health;
mod faucet_methods;
mod faucet_page;
mod faucet_server;
mod log_filter;
mod node_client;
#[cfg(test)]
mod node_stub;
mod payer;
mod payout_desk;
mod payout_loop;
mod payout_queue;
mod wallet_url;

pub use client_limit::{ClientLimit, MAX_PAYOUTS_PER_CLIENT};
pub use faucet::{Faucet, FaucetConfig, FaucetError, run_until_stopped};
pub use faucet_cli::{FAUCET_USAGE, FaucetCliError, FaucetCommand, parse_faucet_args};
pub use log_filter::{LogFilterError, log_filter};
pub use node_client::{FaucetAccount, NodeCallError, NodeClient, NodeNetwork, NodeUrlError};
pub use payer::{FaucetHead, NextStep, Payer, SubmitAnswer};
pub use payout_loop::PayoutLoopError;
pub use payout_queue::{
    MAX_QUEUED, PAYOUT, PAYOUT_INTERVAL_SECS, PayoutQueue, PayoutRefusal, PayoutState,
};
pub use wallet_url::{WalletUrl, WalletUrlError};
