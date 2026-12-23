//! What verifying the signatures peers sent cost the service, per signature scheme.

use core::array;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use starknet_pq_ledger_core::SignatureScheme;
use starknet_pq_p2p::message::Message;
use starknet_pq_p2p::node::Node;
use starknet_pq_p2p::rules::ConsensusRules;
use starknet_pq_p2p::storage::Storage;

/// The figures of one scheme since the service started, over the messages all of whose
/// signatures are of it, none of which the node found invalid, received while the node was in
/// sync, that completed no pending block. The time of any other cannot be told apart: from
/// another scheme's, or from validating and writing blocks; and verification stops at the first
/// invalid signature, so how many of a message's were checked is not known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchemeVerification {
    /// Signatures verified.
    pub num_signatures_verified: u64,
    /// Time the node took to handle the messages they came in, in nanoseconds: their
    /// verification, and the little else handling a transaction takes.
    pub handling_nanos: u64,
}

#[derive(Default)]
struct SchemeCounters {
    num_signatures_verified: AtomicU64,
    handling_nanos: AtomicU64,
}

/// The counters behind [`SchemeVerification`], in the order of [`SignatureScheme::ALL`]:
/// written by the service loop and read by whoever reports them.
#[derive(Default)]
pub struct VerificationStats {
    schemes: [SchemeCounters; SignatureScheme::ALL.len()],
}

impl VerificationStats {
    /// Handling a message whose signatures are all of `scheme` took `elapsed` and verified
    /// `num_signatures_verified` of them. One that verified none says nothing of the scheme's cost and
    /// is not counted.
    pub fn record(&self, scheme: SignatureScheme, num_signatures_verified: u64, elapsed: Duration) {
        if num_signatures_verified == 0 {
            return;
        }
        let counters = &self.schemes[scheme as usize];
        counters
            .num_signatures_verified
            .fetch_add(num_signatures_verified, Ordering::Relaxed);
        // A metric: a time past the counter's range counts as its largest value.
        counters.handling_nanos.fetch_add(
            u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    /// The figures now, in the order of [`SignatureScheme::ALL`].
    pub fn snapshot(&self) -> [SchemeVerification; SignatureScheme::ALL.len()] {
        array::from_fn(|index| SchemeVerification {
            num_signatures_verified: self.schemes[index]
                .num_signatures_verified
                .load(Ordering::Relaxed),
            handling_nanos: self.schemes[index].handling_nanos.load(Ordering::Relaxed),
        })
    }
}

/// The one scheme of every signature `message` carries, or `None` when it carries none or
/// signatures of several schemes.
pub(crate) fn sole_scheme(message: &Message) -> Option<SignatureScheme> {
    let Message::Txs(reply) = message else {
        return None;
    };
    let mut schemes = reply
        .txs
        .iter()
        .flat_map(|transaction| transaction.authorization.entries())
        .map(|(_, authorization)| authorization.scheme());
    let first = schemes.next()?;
    schemes.all(|scheme| scheme == first).then_some(first)
}

/// What tells whether all that a node did between two moments was to verify signatures.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HandlingSnapshot {
    is_synced: bool,
    num_pending_blocks: usize,
    signatures_verified: u64,
    invalid_signatures: u64,
}

impl HandlingSnapshot {
    /// `node` now.
    pub(crate) fn of<S: Storage, R: ConsensusRules>(node: &Node<S, R>) -> Self {
        let metrics = node.metrics();
        Self {
            is_synced: node.is_synced(),
            num_pending_blocks: node.pending().len(),
            signatures_verified: metrics.signatures_verified,
            invalid_signatures: metrics.invalid_signatures,
        }
    }
}

/// The signatures the node verified between `before` and `after`, the moments around handling
/// one message, or `None` where the time between them is not that of the signatures: the node
/// was syncing, or the message completed a pending block, so the node may have validated and
/// written blocks; or it found a signature invalid, and checked none after it.
pub(crate) fn num_signatures_verified(
    before: HandlingSnapshot,
    after: HandlingSnapshot,
) -> Option<u64> {
    let verified_alone = before.is_synced
        && before.num_pending_blocks == after.num_pending_blocks
        && before.invalid_signatures == after.invalid_signatures;
    verified_alone.then(|| {
        after
            .signatures_verified
            .checked_sub(before.signatures_verified)
            .expect("the count of verified signatures only grows")
    })
}

#[cfg(test)]
#[path = "verification_stats_test.rs"]
mod verification_stats_test;
