//! The chain name used in transaction hashes, genesis and peer messages.

use core::fmt;
use core::str::FromStr;

use crate::{Decode, DecodeError, Encode, Reader};

/// One to 32 uppercase ASCII letters, digits or underscores, zero-padded on the right in binary.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChainId([u8; Self::ENCODED_BYTES]);

impl ChainId {
    pub const ENCODED_BYTES: usize = 32;
    pub const MAINNET: Self = Self::from_static("SNL1_MAINNET");
    pub const TESTNET: Self = Self::from_static("SNL1_TESTNET");
    pub const DEVNET: Self = Self::from_static("SNL1_DEVNET");

    /// A chain ID literal. Parse external names with `FromStr`.
    ///
    /// # Panics
    ///
    /// Panics on an invalid literal.
    pub const fn from_static(name: &'static str) -> Self {
        match Self::parse_bytes(name.as_bytes()) {
            Ok(id) => id,
            Err(_) => panic!("invalid chain ID literal"),
        }
    }

    const fn parse_bytes(name: &[u8]) -> Result<Self, InvalidChainIdError> {
        if name.is_empty() || name.len() > Self::ENCODED_BYTES {
            return Err(InvalidChainIdError);
        }
        let mut bytes = [0; Self::ENCODED_BYTES];
        let mut index = 0;
        while index < name.len() {
            let byte = name[index];
            if !matches!(byte, b'A'..=b'Z' | b'0'..=b'9' | b'_') {
                return Err(InvalidChainIdError);
            }
            bytes[index] = byte;
            index += 1;
        }
        Ok(Self(bytes))
    }

    pub const fn as_bytes(&self) -> &[u8; Self::ENCODED_BYTES] {
        &self.0
    }

    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.0)
            .expect("chain IDs are ASCII")
            .trim_end_matches('\0')
    }
}

impl FromStr for ChainId {
    type Err = InvalidChainIdError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::parse_bytes(name.as_bytes())
    }
}

impl fmt::Debug for ChainId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("ChainId")
            .field(&self.as_str())
            .finish()
    }
}

impl fmt::Display for ChainId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Encode for ChainId {
    fn encode_to(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.0);
    }
}

impl Decode for ChainId {
    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let bytes = reader.take_array::<{ Self::ENCODED_BYTES }>()?;
        let len = bytes
            .iter()
            .rposition(|&byte| byte != 0)
            .map_or(0, |last| last + 1);
        Self::parse_bytes(&bytes[..len]).map_err(|_| DecodeError::Invalid {
            type_name: "ChainId",
            reason: "invalid chain name or padding",
        })
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for ChainId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// A chain ID outside the allowed alphabet or length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidChainIdError;

impl fmt::Display for InvalidChainIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected 1 to 32 uppercase ASCII letters, digits or underscores")
    }
}

impl core::error::Error for InvalidChainIdError {}

#[cfg(test)]
#[path = "chain_id_test.rs"]
mod chain_id_test;
