//! What a node asks one peer about addresses and takes from it (design §1.5), by Bitcoin
//! Core's rules.

use std::time::{Duration, Instant};

use starknet_pq_p2p::message::MAX_ADDRESSES_PER_MESSAGE;
use starknet_pq_p2p::peer::Direction;

/// How long a peer waits to have one more address taken: Bitcoin Core's rate of 0.1 a second.
pub(crate) const ADDRESS_ALLOWANCE_INTERVAL: Duration = Duration::from_secs(10);
/// The allowance of a peer at which the passing of time adds no more to it.
pub(crate) const MAX_ADDRESS_ALLOWANCE: usize = MAX_ADDRESSES_PER_MESSAGE;
/// How long a relayed address is aged by when it is recorded (Bitcoin Core's two hours), so
/// that it never looks fresher than one the node heard of directly.
pub(crate) const RELAYED_ADDRESS_PENALTY_SECS: u64 = 2 * 60 * 60;

/// The state of the exchange of addresses with one peer.
#[derive(Debug)]
pub(crate) struct AddressExchange {
    direction: Direction,
    /// Whether the node sent the peer its `GetAddr`.
    is_asked: bool,
    /// Whether the peer sent a `GetAddr` that the node answered.
    is_answered: bool,
    /// How many addresses the node still takes from the peer.
    address_allowance: usize,
    /// The time up to which the passing of time is counted in `address_allowance`.
    allowance_counted_to: Instant,
}

impl AddressExchange {
    /// The exchange with a peer connected at `now`, which may tell one address unasked.
    pub(crate) const fn new(direction: Direction, now: Instant) -> Self {
        Self {
            direction,
            is_asked: false,
            is_answered: false,
            address_allowance: 1,
            allowance_counted_to: now,
        }
    }

    /// Whether to send the peer a `GetAddr` now, which is so once, of a peer the node dialed:
    /// one that dialed the node may be there to fill its book. The peer's answer is allowed
    /// for: a message of the most addresses.
    pub(crate) fn take_question(&mut self) -> bool {
        if self.direction == Direction::Inbound || self.is_asked {
            return false;
        }
        self.is_asked = true;
        self.address_allowance = self
            .address_allowance
            .checked_add(MAX_ADDRESSES_PER_MESSAGE)
            .expect("added once, to an allowance of at most MAX_ADDRESS_ALLOWANCE");
        true
    }

    /// Whether to answer a `GetAddr` of the peer now, which is so once, of a peer that dialed
    /// the node. A peer the node dialed is not answered, as in Bitcoin Core: it could tell the
    /// node addresses of its own making and know the node again by them in an answer. One
    /// answer a connection keeps a peer from reading the book through many.
    pub(crate) fn take_answer(&mut self) -> bool {
        if self.direction == Direction::Outbound || self.is_answered {
            return false;
        }
        self.is_answered = true;
        true
    }

    /// How many of `num_addresses` the peer sent at `now` the node takes, the first of them:
    /// as many as the peer's allowance, which the call uses up. The allowance grows by one
    /// address every [`ADDRESS_ALLOWANCE_INTERVAL`] while it is under
    /// [`MAX_ADDRESS_ALLOWANCE`].
    pub(crate) fn take_addresses(&mut self, num_addresses: usize, now: Instant) -> usize {
        let intervals = now
            .saturating_duration_since(self.allowance_counted_to)
            .as_secs()
            / ADDRESS_ALLOWANCE_INTERVAL.as_secs();
        if let Some(room) = MAX_ADDRESS_ALLOWANCE.checked_sub(self.address_allowance) {
            // A local bound on what a peer may send: more intervals than fit add the room.
            let added = usize::try_from(intervals).map_or(room, |intervals| intervals.min(room));
            self.address_allowance = self
                .address_allowance
                .checked_add(added)
                .expect("added is at most the room under MAX_ADDRESS_ALLOWANCE");
        }
        // The part of an interval that has passed counts toward the next address. A local
        // timer: when the counted time cannot be represented, the mark moves to `now`.
        if let Some(counted_to) = u32::try_from(intervals)
            .ok()
            .and_then(|intervals| ADDRESS_ALLOWANCE_INTERVAL.checked_mul(intervals))
            .and_then(|counted| self.allowance_counted_to.checked_add(counted))
        {
            self.allowance_counted_to = counted_to;
        } else {
            self.allowance_counted_to = now;
        }
        let num_taken = num_addresses.min(self.address_allowance);
        self.address_allowance = self
            .address_allowance
            .checked_sub(num_taken)
            .expect("num_taken is at most the allowance");
        num_taken
    }
}

#[cfg(test)]
#[path = "address_exchange_test.rs"]
mod address_exchange_test;
