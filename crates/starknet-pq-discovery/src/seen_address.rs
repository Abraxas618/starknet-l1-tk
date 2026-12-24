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
