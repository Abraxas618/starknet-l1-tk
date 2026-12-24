//! What an authorization proof tree is built from. The prover and the verifier must use the same
//! config: it fixes the tree's circuits, a leaf and a leaf fold per scheme and one fold, and with
//! them the layout of each scheme's leaf proofs and that of the folds', which every proof a
//! verifier is given has.

use core::fmt;

use circuit_common::finalize::ComponentSizes;
use starknet_pq_ledger_core::SignatureScheme;
use stwo::core::fri::FriParams;

/// The parameters of an authorization proof tree.
///
/// The tree has a leaf and a leaf fold per scheme it proves, and one fold (see
/// `authorization_tree`): a scheme's leaf, padded to its `target_sizes`; its leaf fold, which
/// verifies two of its leaf proofs; and the fold, which verifies two proofs of any fold. Every
/// leaf fold and the fold are padded to `fold_target_sizes`, so they share one layout and the
/// fold verifies a proof of any of them alike. A leaf may be larger than a fold: a fold's rows
/// grow little with the size of the proofs it verifies. Every circuit must fit its sizes, which
/// whoever builds them checks: the prover.
///
/// `leaves` holds at least one leaf, in strictly increasing order of the schemes' tags, each
/// of at least one signature. Whoever takes a config checks it: `AuthorizationVerifier::new`,
/// and the prover.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorizationProofConfig {
    /// The leaf of each scheme the tree proves, in the order of the schemes' tags.
    pub leaves: Vec<LeafConfig>,
    /// FRI parameters of every proof of the tree.
    pub fri_params: FriParams,
    /// Rows of each component every leaf fold and the fold are padded to, each a power of
    /// two, or 0 for a component the circuits do not use: the layout of every proof a
    /// verifier is given.
    pub fold_target_sizes: ComponentSizes,
}

impl AuthorizationProofConfig {
    /// The config proofs are made and checked with.
    ///
    /// - FRI: the config guarantees at least 100 bits of proven security in the Johnson radius
    ///   regime. At rate 1/2 a query gives log2(1 / sqrt(1/2)) = 0.5 bit, so the query phase
    ///   gives 153 × 0.5 + 27 bits of grinding = 103.5 bits. The commit phase grinds
    ///   `fold_pow_bits` = 24 bits before its first folding challenge and `fold_step` = 4 fewer
    ///   before each later one, down to none (design §8.1).
    /// - Folds: a 2^23-row trace. Verifying two leaf proofs at this FRI config takes 6,000,800
    ///   BLAKE2s G-gate rows, 4,061,835 of `qm31_ops`, 1,087,622 of `m31_to_u32`, 600,080 of
    ///   `triple_xor` and 125,922 of `eq`, which the fold targets are sized for; verifying two
    ///   fold proofs takes fewer (5,339,520 G-gate rows).
    /// - Leaf: SLH-BLAKE2s-128s alone, 99 signatures on a 2^25-row trace, the most it holds. A
    ///   signature takes 338,400 G-gate rows (and 80 for the list), so 99 take 33,501,680 of the
    ///   2^25; 100 would not fit. A leaf is padded to its targets whatever it holds, and its
    ///   proof is folded at once by the leaf fold, so no proof a verifier sees has its size.
    pub fn standard() -> Self {
        Self {
            leaves: vec![LeafConfig {
                scheme: SignatureScheme::SlhBlake2s128s,
                signatures: 99,
                target_sizes: ComponentSizes {
                    eq: 1 << 20,
                    qm31_ops: 1 << 23,
                    m31_to_u32: 1 << 19,
                    triple_xor: 1 << 22,
                    blake_g_gate: 1 << 25,
                    u32_add: 0,
                    sha256_schedule: 0,
                    sha256_rounds: 0,
                },
            }],
            fri_params: FriParams {
                pow_bits: 27,
                log_blowup_factor: 1,
                log_last_layer_degree_bound: 0,
                n_queries: 153,
                fold_step: 4,
                fold_pow_bits: 24,
            },
            fold_target_sizes: ComponentSizes {
                eq: 1 << 17,
                qm31_ops: 1 << 22,
                m31_to_u32: 1 << 21,
                triple_xor: 1 << 20,
                blake_g_gate: 1 << 23,
                u32_add: 0,
                sha256_schedule: 0,
                sha256_rounds: 0,
            },
        }
    }

    /// Checks the invariant of `leaves`: at least one leaf, in strictly increasing order of the
    /// schemes' tags, so no scheme has two, each of at least one signature.
    ///
    /// # Errors
    ///
    /// [`InvalidLeavesError`], naming the first part of the invariant `leaves` breaks.
    pub fn check_leaves(&self) -> Result<(), InvalidLeavesError> {
        if self.leaves.is_empty() {
            return Err(InvalidLeavesError::NoLeaf);
        }
        if let Some(leaf) = self.leaves.iter().find(|leaf| leaf.signatures == 0) {
            return Err(InvalidLeavesError::NoSignatures {
                scheme: leaf.scheme,
            });
        }
        let in_tag_order = self
            .leaves
            .windows(2)
            .all(|pair| matches!(pair, [left, right] if left.scheme.tag() < right.scheme.tag()));
        if !in_tag_order {
            return Err(InvalidLeavesError::NotInTagOrder);
        }
        Ok(())
    }
}

/// A config whose leaves break their invariant ([`AuthorizationProofConfig::check_leaves`]),
/// or circuit keys that are not of its leaves: no tree is built of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidLeavesError {
    /// The config has no leaf: it proves no scheme.
    NoLeaf,
    /// The leaf of `scheme` verifies no signature.
    NoSignatures { scheme: SignatureScheme },
    /// The leaves are not in strictly increasing order of their schemes' tags: out of order,
    /// or two of one scheme.
    NotInTagOrder,
    /// The circuit keys a verifier is given are not of the config's leaves: not of the same
    /// schemes in the same order.
    KeysNotOfTheLeaves,
}

impl fmt::Display for InvalidLeavesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLeaf => write!(formatter, "a config has at least one leaf"),
            Self::NoSignatures { scheme } => write!(
                formatter,
                "the leaf of {} verifies no signature; a leaf verifies at least one",
                scheme.name()
            ),
            Self::NotInTagOrder => write!(
                formatter,
                "the leaves are not in strictly increasing order of their schemes' tags"
            ),
            Self::KeysNotOfTheLeaves => write!(
                formatter,
                "the circuit keys are not of the config's leaves, scheme for scheme"
            ),
        }
    }
}

impl std::error::Error for InvalidLeavesError {}

/// The leaf of one scheme: how many of its signatures one leaf proof verifies, and the layout
/// that leaf is padded to.
#[derive(Clone, Debug, PartialEq)]
pub struct LeafConfig {
    /// The scheme of every key whose signature the leaf verifies.
    pub scheme: SignatureScheme,
    /// Signatures one leaf proof verifies, at least 1.
    pub signatures: usize,
    /// Rows of each component the leaf is padded to, each a power of two, or 0 for a component
    /// the circuit does not use.
    pub target_sizes: ComponentSizes,
}
