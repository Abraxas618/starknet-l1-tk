//! Counts of the transactions the pool refused, by reason, for the node's metrics.

use crate::node::Refusal;

/// The kind of a [`Refusal`], without what it says of the one transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalReason {
    NonceTooLow,
    NonceTooHigh,
    InsufficientFunds,
    PoolFull,
    ReplacementUnderpriced,
    ReplacementNotAllowed,
    /// Every rule of execution but the nonce and the balance.
    RuleNotMet,
}

impl RefusalReason {
    /// Every reason, in the order of the counts.
    pub const ALL: [Self; 7] = [
        Self::NonceTooLow,
        Self::NonceTooHigh,
        Self::InsufficientFunds,
        Self::PoolFull,
        Self::ReplacementUnderpriced,
        Self::ReplacementNotAllowed,
        Self::RuleNotMet,
    ];

    /// The value of the metric's `reason` label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::NonceTooLow => "nonce_too_low",
            Self::NonceTooHigh => "nonce_too_high",
            Self::InsufficientFunds => "insufficient_funds",
            Self::PoolFull => "pool_full",
            Self::ReplacementUnderpriced => "replacement_underpriced",
            Self::ReplacementNotAllowed => "replacement_not_allowed",
            Self::RuleNotMet => "rule_not_met",
        }
    }
}

impl From<&Refusal> for RefusalReason {
    fn from(refusal: &Refusal) -> Self {
        match refusal {
            Refusal::NonceTooLow { .. } => Self::NonceTooLow,
            Refusal::NonceTooHigh { .. } => Self::NonceTooHigh,
            Refusal::InsufficientFunds => Self::InsufficientFunds,
            Refusal::PoolFull => Self::PoolFull,
            Refusal::ReplacementUnderpriced { .. } => Self::ReplacementUnderpriced,
            Refusal::ReplacementNotAllowed { .. } => Self::ReplacementNotAllowed,
            Refusal::RuleNotMet(_) => Self::RuleNotMet,
        }
    }
}

/// How many transactions the pool refused for each reason, in the order of
/// [`RefusalReason::ALL`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefusalCounts(pub [u64; RefusalReason::ALL.len()]);

impl RefusalCounts {
    /// One more transaction refused for `refusal`.
    pub(crate) fn count(&mut self, refusal: &Refusal) {
        let reason = RefusalReason::from(refusal);
        let index = RefusalReason::ALL
            .iter()
            .position(|listed_reason| *listed_reason == reason)
            .expect("ALL lists every reason");
        self.0[index] += 1;
    }

    /// The transactions refused for any reason.
    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
}

#[cfg(test)]
#[path = "refusal_counts_test.rs"]
mod refusal_counts_test;
