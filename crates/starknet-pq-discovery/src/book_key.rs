//! The secret that decides where an address lands in a node's address book.

use zeroize::Zeroize;

/// A node's address book key: 256 random bits the node draws once and tells nobody. Every
/// placement hash of the book includes it, so a peer cannot compute where the addresses it
/// reports will land, or which entry they would displace. It has no `Debug` and no `Clone`,
/// and is wiped when dropped.
pub struct BookKey([u8; Self::BYTES]);

impl BookKey {
    pub const BYTES: usize = 32;

    /// A key of `bytes`, which must come from the operating system's random source.
    pub const fn new(bytes: [u8; Self::BYTES]) -> Self {
        Self(bytes)
    }

    pub(crate) const fn as_bytes(&self) -> &[u8; Self::BYTES] {
        &self.0
    }
}

impl Drop for BookKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}
