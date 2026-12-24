//! An address as one node tells another of it.

use starknet_pq_primitives::{Decode, DecodeError, Encode, Reader};

use crate::peer_address::PeerAddress;

/// A peer's address with the time it was last seen, as the node that tells of it believes.
/// Encoded as the address and then the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeenAddress {
    pub address: PeerAddress,
    /// In seconds since the Unix epoch.
    pub last_seen: u64,
}

/// A last-seen time further ahead of the clock than this is not believed.
const MAX_SEEN_AHEAD_SECS: u64 = 10 * 60;

/// Whether a node at `now` believes that an address was last seen at `last_seen`, both in
/// seconds since the Unix epoch: a time no more than ten minutes ahead of the node's clock.
/// The address book takes a time it does not believe for an old one, and a node forwards no
/// address with one.
pub const fn is_last_seen_believed(last_seen: u64, now: u64) -> bool {
    // A clock within ten minutes of the end of time believes every time.
    last_seen <= now.saturating_add(MAX_SEEN_AHEAD_SECS)
}

impl Encode for SeenAddress {
    fn encode_to(&self, out: &mut Vec<u8>) {
        let Self { address, last_seen } = self;
        address.encode_to(out);
        last_seen.encode_to(out);
    }
}

impl Decode for SeenAddress {
    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            address: PeerAddress::decode_from(reader)?,
            last_seen: reader.read_u64()?,
        })
    }
}

#[cfg(test)]
#[path = "seen_address_test.rs"]
mod seen_address_test;
