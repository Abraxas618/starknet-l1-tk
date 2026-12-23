//! A faucet for a test network: who gets a payout, at most one per address per day.
//!
//! The crate does no I/O and reads no clock; its caller passes the time.

mod payout_queue;

pub use payout_queue::{
    MAX_QUEUED, PAYOUT, PAYOUT_INTERVAL_SECS, PayoutQueue, PayoutRefusal, PayoutState,
};
