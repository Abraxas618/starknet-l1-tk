//! Which addresses a network's nodes store and tell each other, and how they group them.

use crate::net_group::NetGroup;
use crate::peer_address::PeerAddress;

/// A network's rule for addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressPolicy {
    /// A network on the internet: only addresses the internet routes, grouped by range.
    Internet,
    /// A network whose nodes reach each other on loopback or private addresses, such as a
    /// development network on one machine or in one cluster. Every address that can be dialed
    /// is taken, and each is a group of its own: by range they would all be one group, and a
    /// node keeps one outbound peer per group.
    PrivateNetwork,
}

impl AddressPolicy {
    /// Whether a node stores `address` and tells its peers of it. No network takes an address
    /// that cannot be dialed.
    pub fn accepts(self, address: PeerAddress) -> bool {
        address.is_dialable()
            && match self {
                Self::Internet => address.is_routable(),
                Self::PrivateNetwork => true,
            }
    }

    /// The group of `address`.
    pub fn group(self, address: PeerAddress) -> NetGroup {
        match self {
            Self::Internet => address.range_group(),
            Self::PrivateNetwork => NetGroup::Single(address),
        }
    }
}

#[cfg(test)]
#[path = "address_policy_test.rs"]
mod address_policy_test;
