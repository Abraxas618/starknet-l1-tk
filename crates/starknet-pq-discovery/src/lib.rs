//! Starknet L1 peer discovery, without I/O. It follows Bitcoin's: a node has no identity, a
//! peer is an address, and what limits one party is the number of network groups its
//! addresses span, not the number of addresses.
//!
//! - [`peer_address`]: the address of a peer and its encoding. The one module that knows what
//!   an address is made of, so that another format replaces it there alone.
//! - [`net_group`]: the group of addresses one party is likely to control.
//! - [`address_policy`]: which addresses a network takes and how it groups them, for the
//!   internet and for a private network such as a development network on one machine.
//!
//! Not here yet: the address book, address gossip and connection slots. Nothing uses this
//! crate until they are.

pub mod address_policy;
pub mod net_group;
pub mod peer_address;

pub use address_policy::AddressPolicy;
pub use net_group::NetGroup;
pub use peer_address::PeerAddress;
