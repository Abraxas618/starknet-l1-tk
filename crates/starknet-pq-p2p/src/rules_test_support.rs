use super::*;

/// Rules for tests: the easiest target, a reward of a million.
pub(crate) fn rules() -> FixedTargetRules {
    FixedTargetRules {
        target: CompactTarget::EASIEST,
        reward: Amount(1_000_000),
    }
}
