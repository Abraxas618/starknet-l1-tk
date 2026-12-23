//! Account records: what the state holds for an address.

use crate::transaction::{Amount, Nonce};

/// The balance, nonce and waiting fees of one account. The policy and watcher history have their
/// own rows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct AccountRecord {
    /// The STRK the account holds and can spend, in base units.
    pub balance: Amount,
    /// The nonce the account's next transaction must carry.
    pub nonce: Nonce,
    /// The fees paid for this account's delayed transfers that still wait, in base units. A policy
    /// change cancels them all and sets this to zero.
    pub waiting_fees: Amount,
}

#[cfg(test)]
#[path = "account_test.rs"]
mod account_test;
