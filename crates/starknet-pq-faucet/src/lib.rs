//! A faucet for a test network: who gets a payout, at most one per address per day, and the
//! transactions that pay them, one per block.
//!
//! [`PayoutQueue`], [`Payer`] and [`ClientLimit`] do no I/O and read no clock; their caller passes
//! the time and the node's answers. [`NodeClient`] asks a node for those answers.

mod client_limit;
mod node_client;
#[cfg(test)]
mod node_stub;
mod payer;
mod payout_queue;

pub use client_limit::{ClientLimit, MAX_PAYOUTS_PER_CLIENT};
pub use node_client::{FaucetAccount, NodeCallError, NodeClient, NodeNetwork, NodeUrlError};
pub use payer::{FaucetHead, NextStep, Payer, SubmitAnswer};
pub use payout_queue::{
    MAX_QUEUED, PAYOUT, PAYOUT_INTERVAL_SECS, PayoutQueue, PayoutRefusal, PayoutState,
};
