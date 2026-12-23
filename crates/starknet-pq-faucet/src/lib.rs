//! A faucet for a test network: who gets a payout, at most one per address per day, and the
//! transactions that pay them, one per block.
//!
//! The crate does no I/O and reads no clock; its caller passes the time and the node's answers.

mod payer;
mod payout_queue;

pub use payer::{FaucetHead, NextStep, Payer, SubmitAnswer};
pub use payout_queue::{
    MAX_QUEUED, PAYOUT, PAYOUT_INTERVAL_SECS, PayoutQueue, PayoutRefusal, PayoutState,
};
