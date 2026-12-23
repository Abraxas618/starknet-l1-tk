//! The group of an address: a range of addresses that one party is likely to control. The
//! address book and the connection slots limit what one group can take, since addresses within
//! one range are cheap and addresses across many ranges are not.

use crate::peer_address::PeerAddress;

/// A group of addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NetGroup {
    /// Every address the internet does not route.
    Unroutable,
    /// The IPv4 addresses of one /16, and the IPv6 addresses that stand for one of them.
    Ipv4 { prefix: [u8; 2] },
    /// The IPv6 addresses of one /32.
    Ipv6 { prefix: [u8; 4] },
    /// The addresses of one /36 of `2001:470::/32`, which Hurricane Electric hands out to
    /// anyone as tunnels. The last byte holds the four bits past the /32 in its high half.
    HurricaneElectric { prefix: [u8; 5] },
    /// One address alone, where addresses are not grouped by range.
    Single(PeerAddress),
}
