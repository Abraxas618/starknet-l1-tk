//! The accounts that sent a transaction within the last hour, for a metric that says how many
//! there were and names none.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use starknet_pq_p2p::hash::Address;

/// How long a sender counts after its last transaction.
pub const SENDER_WINDOW: Duration = Duration::from_secs(3_600);
/// The most senders held, a few megabytes of them. Beyond it a new sender is not counted
/// until [`SenderWindow::num_recent`] has dropped old ones: the metric then reads low.
pub const MAX_RECENT_SENDERS: usize = 100_000;

/// When each account sent its last transaction.
#[derive(Debug, Default)]
pub struct SenderWindow {
    last_sent: HashMap<Address, Instant>,
}

impl SenderWindow {
    /// `sender` sent a transaction at `now`.
    pub fn record(&mut self, sender: Address, now: Instant) {
        if self.last_sent.len() < MAX_RECENT_SENDERS || self.last_sent.contains_key(&sender) {
            self.last_sent.insert(sender, now);
        }
    }

    /// The number of accounts that sent one less than [`SENDER_WINDOW`] before `now`. Drops
    /// the others.
    pub fn num_recent(&mut self, now: Instant) -> usize {
        self.last_sent
            .retain(|_, sent_at| now.saturating_duration_since(*sent_at) < SENDER_WINDOW);
        self.last_sent.len()
    }
}

#[cfg(test)]
#[path = "sender_window_test.rs"]
mod sender_window_test;
