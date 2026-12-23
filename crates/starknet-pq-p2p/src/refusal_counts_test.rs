use super::*;
use crate::hash::TxHash;
use crate::tx_execution::TxFailure;
use starknet_pq_ledger_core::Nonce;

#[test]
fn each_refusal_is_counted_under_its_own_reason() {
    let expected_nonce = Nonce(1);
    let pool_tx_hash = TxHash::from([7; 32]);
    let refusals = [
        (Refusal::NonceTooLow { expected_nonce }, "nonce_too_low"),
        (Refusal::NonceTooHigh { expected_nonce }, "nonce_too_high"),
        (Refusal::InsufficientFunds, "insufficient_funds"),
        (Refusal::PoolFull, "pool_full"),
        (
            Refusal::ReplacementUnderpriced { pool_tx_hash },
            "replacement_underpriced",
        ),
        (
            Refusal::ReplacementNotAllowed { pool_tx_hash },
            "replacement_not_allowed",
        ),
        (
            Refusal::RuleNotMet(TxFailure::PriceBelowMinimum),
            "rule_not_met",
        ),
    ];
    assert_eq!(refusals.len(), RefusalReason::ALL.len());
    for (index, (refusal, label)) in refusals.into_iter().enumerate() {
        let mut counts = RefusalCounts::default();
        counts.count(&refusal);
        let mut expected = [0; RefusalReason::ALL.len()];
        expected[index] = 1;
        assert_eq!(counts, RefusalCounts(expected), "{refusal:?}");
        assert_eq!(RefusalReason::ALL[index].label(), label);
    }
}

#[test]
fn the_total_is_the_sum_over_the_reasons() {
    assert_eq!(RefusalCounts::default().total(), 0);
    assert_eq!(RefusalCounts([1, 2, 3, 4, 5, 6, 7]).total(), 28);
}
