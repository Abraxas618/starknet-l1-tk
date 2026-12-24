//! One signature for a proof to cover: the transaction it signs, and the key with its signature.

use starknet_pq_authorization_proof::{AuthorizationEntry, TaggedAuthorizationEntry};
use starknet_pq_ledger_core::{
    Authorization, ChainId, Decode, DecodeError, Encode, Reader, Transaction, TxHash,
};

/// A signature on a transaction, as a prover takes it: the transaction's hash, which the
/// signature signs, and the key with its signature. Whose key it is, and whether it may sign
/// for the transaction's account, is not the prover's to say: the proof states that this key
/// signed this transaction ([`Self::entry`]), and a node compares the key's hash with the
/// account's definition in its state (design §8.3).
///
/// Encoded as the transaction hash, then the authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxSignature {
    pub tx_hash: TxHash,
    pub authorization: Authorization,
}

impl TxSignature {
    /// The signature on this network if the transaction carries exactly one.
    pub fn of_transaction(chain_id: ChainId, transaction: &Transaction) -> Option<Self> {
        Some(Self {
            tx_hash: transaction.tx_hash(chain_id),
            authorization: transaction.sole_signature()?.clone(),
        })
    }

    /// What a proof states of this signature: the transaction hash with the hash of the key,
    /// under the key's scheme, which picks the leaf that proves it.
    pub fn entry(&self) -> TaggedAuthorizationEntry {
        let public_key = self.authorization.public_key();
        TaggedAuthorizationEntry {
            entry: AuthorizationEntry {
                tx_hash: self.tx_hash,
                key_hash: public_key.key_hash(),
            },
            scheme: public_key.scheme(),
        }
    }
}

impl Encode for TxSignature {
    fn encode_to(&self, out: &mut Vec<u8>) {
        self.tx_hash.encode_to(out);
        self.authorization.encode_to(out);
    }
}

impl Decode for TxSignature {
    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            tx_hash: TxHash::decode_from(reader)?,
            authorization: Authorization::decode_from(reader)?,
        })
    }
}

#[cfg(test)]
#[path = "tx_signature_test.rs"]
mod tx_signature_test;
