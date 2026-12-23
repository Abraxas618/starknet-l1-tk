//! The transactions, gas and fees of blocks by the signature scheme that signed them, for the
//! node's metrics.

use starknet_pq_ledger_core::{Amount, GasAmount, SignatureScheme};

use crate::tx_execution::Signers;

/// What signed a transaction, sender and guardian together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureType {
    /// Every signature is of this scheme.
    Single(SignatureScheme),
    /// Signatures of more than one scheme.
    Mixed,
}

impl SignatureType {
    /// Every type, in the order of the totals: [`SignatureScheme::ALL`], then the mixed one.
    pub const ALL: [Self; SignatureScheme::ALL.len() + 1] = {
        let mut types = [Self::Mixed; SignatureScheme::ALL.len() + 1];
        let mut index = 0;
        while index < SignatureScheme::ALL.len() {
            types[index] = Self::Single(SignatureScheme::ALL[index]);
            index += 1;
        }
        types
    };

    /// The type of a transaction `signers` signed. No keys at all, which execution refuses,
    /// is `Mixed`: only a metric reads this.
    fn of(signers: &Signers) -> Self {
        let mut schemes = signers.entries().map(|(_, key)| key.scheme());
        match schemes.next() {
            Some(first) if schemes.all(|scheme| scheme == first) => Self::Single(first),
            _ => Self::Mixed,
        }
    }

    /// The value of the metrics' `signature_type` label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Single(scheme) => scheme.name(),
            Self::Mixed => "mixed",
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|listed_type| *listed_type == self)
            .expect("ALL lists every type")
    }
}

/// What the transactions of one signature type came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypeTotals {
    pub num_txs: u64,
    pub gas: GasAmount,
    pub fees: Amount,
}

/// The totals of each signature type, in the order of [`SignatureType::ALL`]. They are metrics:
/// they saturate, and decide nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SignatureTypeTotals(pub [TypeTotals; SignatureType::ALL.len()]);

impl SignatureTypeTotals {
    /// One more transaction, which `signers` signed, used `gas` and paid `fee`.
    pub(crate) fn add_tx(&mut self, signers: &Signers, gas: GasAmount, fee: Amount) {
        self.add_type(
            SignatureType::of(signers),
            TypeTotals {
                num_txs: 1,
                gas,
                fees: fee,
            },
        );
    }

    /// Adds the totals of one block or of several.
    pub(crate) fn add(&mut self, added: &Self) {
        for (signature_type, totals) in SignatureType::ALL.into_iter().zip(added.0) {
            self.add_type(signature_type, totals);
        }
    }

    fn add_type(&mut self, signature_type: SignatureType, added: TypeTotals) {
        let TypeTotals { num_txs, gas, fees } = &mut self.0[signature_type.index()];
        *num_txs = num_txs.saturating_add(added.num_txs);
        *gas = GasAmount(gas.0.saturating_add(added.gas.0));
        *fees = Amount(fees.0.saturating_add(added.fees.0));
    }
}

#[cfg(test)]
#[path = "signature_type_test.rs"]
mod signature_type_test;
