//! The shape of an authorization proof tree, which the prover and the verifier must agree on, and
//! the output at its root, which the verifier recomputes from the list alone.
//!
//! A format proves the signatures of a set of schemes, each with a leaf circuit and a leaf fold
//! of its own; one fold serves them all. Each entry of a list carries the scheme of its key, and
//! the list is stably partitioned by scheme, in the order of the schemes' tags, each part in its
//! original order. Each non-empty part is proven in a subtree of its own, as below, with its
//! scheme's leaf size, leaf and leaf fold. The roots of the subtrees, in that order, are then
//! folded from the left by the fold: with two parts the root is the fold of the two subtree
//! roots, exactly a combined proof ([`combined_output`]); with one part it is that subtree's
//! root. A list with an entry of a scheme the format has no leaf of has no root.
//!
//! In a subtree, the part is cut, in order, into leaves of its scheme's `signatures` entries;
//! the last leaf is filled by repeating the part's last entry, so every leaf is the same
//! circuit. A leaf may have a larger layout than the leaf folds and the fold, which share one
//! (`AuthorizationProofConfig`).
//!
//! Adjacent leaves are first folded two by two by the leaf fold, left to right; a last leaf
//! without a partner is folded with itself. Over those leaf folds the fold builds the proving
//! repo's recursive tree (`stwo_run_and_prove_recursive_tree`): each layer folds adjacent nodes
//! two by two, left to right, and a last node without a partner moves up to the next layer
//! unchanged. A single leaf fold is folded with itself. So a subtree's root, and with it the
//! tree's, is always a proof of the fold, whatever the list's length, and a subtree of `l` leaves
//! has ⌈l / 2⌉ leaf folds and max(1, ⌈l / 2⌉ - 1) folds.
//!
//! [`reduce`] builds that tree as the leaves arrive, not layer by layer: a leaf waits for its
//! partner, and a leaf fold is folded with the complete subtrees of its size to its left as soon
//! as it exists; the subtrees left at the end are folded from the right. It holds at most one leaf
//! and one node per level, so a prover keeps ⌊log2(⌈l / 2⌉)⌋ + 2 proofs, not one per leaf.
//!
//! A leaf's output is the authorization list hash of its entries. A fold's output, of either
//! fold, is the proving repo's multiverifier output: BLAKE2s of `circuit_hash_left ||
//! output_left || circuit_hash_right || output_right`, where a child's circuit hash identifies
//! the circuit that proved it and is computed inside the fold from the child's preprocessed root.
//! A verifier that recomputes the root's output with the known circuit hashes therefore accepts
//! only a tree whose every node was proven by the expected circuit over the expected children.
//!
//! A leaf fixes the tag of its scheme in the key hash it computes, so it covers keys of its
//! scheme alone: an entry given under another scheme falls in another subtree, whose root no
//! proof of the entry has.
//!
//! The root fixes the entries it covers up to repeats that fill a leaf or a fold, and up to the
//! order of entries of different schemes: a proof of `[a, b, c]` with two entries per leaf,
//! whose last leaf is `[c, c]`, is also a proof of `[a, b, c, c]`, and with `a` alone of
//! another scheme a proof of `[b, a, c]`. Every entry of either list is true, which is all the
//! proof claims.

#![expect(
    clippy::disallowed_types,
    reason = "a fold's output is the proof system's BLAKE2s, fixed by the proof format, not the ledger hash"
)]

use std::convert::Infallible;

use blake2::{Blake2s256, Digest as _};
use starknet_pq_authorization_proof::{
    AuthorizationEntry, TaggedAuthorizationEntry, authorization_list_hash,
};
use starknet_pq_ledger_core::{DIGEST_BYTES, Digest, SignatureScheme};

/// `items` cut, in order, into leaves of `leaf_size`, the last one filled by repeating the last
/// item. Lazy, so a caller builds one leaf at a time; none if `items` is empty.
pub fn leaves<Item>(items: &[Item], leaf_size: usize) -> impl Iterator<Item = Vec<&Item>> {
    assert!(leaf_size > 0, "the config check refuses empty leaves");
    items.chunks(leaf_size).map(move |chunk| {
        let last = chunk.last().expect("chunks are never empty");
        let mut leaf: Vec<&Item> = chunk.iter().collect();
        leaf.resize(leaf_size, last);
        leaf
    })
}

/// Folds `leaves` into the root of the tree the module describes: two leaves with `fold_leaves`,
/// two leaf folds or folds with `fold`. Each leaf is pulled, then the folds it completes run at
/// once, before the next leaf is pulled. Stops at the first error, from a leaf or from a fold,
/// without pulling another leaf.
///
/// # Panics
///
/// If `leaves` yields nothing: callers refuse an empty list first.
pub fn reduce<Node, Error>(
    leaves: impl IntoIterator<Item = Result<Node, Error>>,
    mut fold_leaves: impl FnMut(&Node, &Node) -> Result<Node, Error>,
    mut fold: impl FnMut(&Node, &Node) -> Result<Node, Error>,
) -> Result<Node, Error> {
    let mut tree = TreeBuilder::new();
    for leaf in leaves {
        tree.push_leaf(leaf?, &mut fold_leaves, &mut fold)?;
    }
    tree.finish(&mut fold_leaves, &mut fold)
}

/// The tree the module describes, built as its leaves are pushed one at a time: [`reduce`] for a
/// caller that does not have every leaf yet.
pub struct TreeBuilder<Node> {
    /// The last leaf pushed, while it waits for its partner.
    unpaired_leaf: Option<Node>,
    /// Complete subtrees of 2^height leaf folds, left to right, each lower than the one before.
    subtrees: Vec<(u32, Node)>,
    num_leaf_folds: usize,
}

impl<Node> Default for TreeBuilder<Node> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Node> TreeBuilder<Node> {
    pub const fn new() -> Self {
        Self {
            unpaired_leaf: None,
            subtrees: Vec::new(),
            num_leaf_folds: 0,
        }
    }

    /// Adds the next leaf. A leaf that completes a pair is folded with its partner by
    /// `fold_leaves`, and the folds that leaf fold completes with the subtrees to its left run at
    /// once, by `fold`. After an error from either the builder has lost a node: drop it.
    pub fn push_leaf<Error>(
        &mut self,
        leaf: Node,
        fold_leaves: &mut impl FnMut(&Node, &Node) -> Result<Node, Error>,
        fold: &mut impl FnMut(&Node, &Node) -> Result<Node, Error>,
    ) -> Result<(), Error> {
        match self.unpaired_leaf.take() {
            None => {
                self.unpaired_leaf = Some(leaf);
                Ok(())
            }
            Some(left) => {
                let leaf_fold = fold_leaves(&left, &leaf)?;
                self.push_leaf_fold(leaf_fold, fold)
            }
        }
    }

    /// The root over the leaves pushed: a last leaf without a partner folded with itself, then a
    /// single leaf fold folded with itself, or the trailing subtrees folded from the right.
    ///
    /// # Panics
    ///
    /// If no leaf was pushed: callers refuse an empty list first.
    pub fn finish<Error>(
        mut self,
        fold_leaves: &mut impl FnMut(&Node, &Node) -> Result<Node, Error>,
        fold: &mut impl FnMut(&Node, &Node) -> Result<Node, Error>,
    ) -> Result<Node, Error> {
        if let Some(last) = self.unpaired_leaf.take() {
            let leaf_fold = fold_leaves(&last, &last)?;
            self.push_leaf_fold(leaf_fold, fold)?;
        }
        let (_, mut root) = self
            .subtrees
            .pop()
            .expect("callers refuse an empty list first");
        if self.num_leaf_folds == 1 {
            return fold(&root, &root);
        }
        // A last node without a partner moves up a layer: the trailing subtrees fold from the
        // right.
        while let Some((_, left)) = self.subtrees.pop() {
            root = fold(&left, &root)?;
        }
        Ok(root)
    }

    /// Adds the next leaf fold, and runs at once the folds it completes with the subtrees to
    /// its left.
    fn push_leaf_fold<Error>(
        &mut self,
        leaf_fold: Node,
        fold: &mut impl FnMut(&Node, &Node) -> Result<Node, Error>,
    ) -> Result<(), Error> {
        self.num_leaf_folds += 1;
        let mut node = leaf_fold;
        let mut height = 0;
        while self
            .subtrees
            .last()
            .is_some_and(|(top_height, _)| *top_height == height)
        {
            let (_, left) = self.subtrees.pop().expect("checked just above");
            node = fold(&left, &node)?;
            height += 1;
        }
        self.subtrees.push((height, node));
        Ok(())
    }
}

/// What the root's output depends on besides the list: each proven scheme's leaf size and the
/// hashes of its leaf and leaf fold, and the hash of the fold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeHashes {
    /// The leaf of each scheme the tree proves, in the order of the schemes' tags.
    pub leaves: Vec<LeafHashes>,
    pub fold_circuit_hash: [u8; DIGEST_BYTES],
}

impl TreeHashes {
    /// The leaf of `scheme`; `None` if the tree proves no signature of it.
    pub fn leaf_of(&self, scheme: SignatureScheme) -> Option<&LeafHashes> {
        self.leaves.iter().find(|leaf| leaf.scheme == scheme)
    }
}

/// The leaf of one scheme: how many signatures it verifies, at least 1, and the hashes of its
/// leaf and leaf fold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeafHashes {
    pub scheme: SignatureScheme,
    pub signatures: usize,
    pub leaf_circuit_hash: [u8; DIGEST_BYTES],
    pub leaf_fold_circuit_hash: [u8; DIGEST_BYTES],
}

/// A node as the verifier sees it: the hash of the circuit that proves it, and its output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeOutput {
    pub circuit_hash: [u8; DIGEST_BYTES],
    pub output: [u8; DIGEST_BYTES],
}

/// The output of the fold of `left` and `right`: BLAKE2s of `left.circuit_hash || left.output ||
/// right.circuit_hash || right.output`.
pub fn fold_output(left: &NodeOutput, right: &NodeOutput) -> [u8; DIGEST_BYTES] {
    let mut hasher = Blake2s256::new();
    for node in [left, right] {
        hasher.update(node.circuit_hash);
        hasher.update(node.output);
    }
    hasher.finalize().into()
}

/// The output of the root of the tree over `entries`: the fold, from the left, of the roots
/// of the subtrees of its parts by scheme, in the order of `hashes.leaves` (see the module).
/// `None` if `entries` is empty, or an entry is of a scheme `hashes` has no leaf of: no proof
/// covers either.
///
/// # Panics
///
/// If a leaf of `hashes` verifies no signature: a caller refuses such a config first, as
/// [`crate::AuthorizationVerifier`] does.
pub fn root_output(entries: &[TaggedAuthorizationEntry], hashes: &TreeHashes) -> Option<Digest> {
    if entries
        .iter()
        .any(|covered| hashes.leaf_of(covered.scheme).is_none())
    {
        return None;
    }
    hashes
        .leaves
        .iter()
        .filter_map(|leaf| {
            let part: Vec<AuthorizationEntry> = entries
                .iter()
                .filter(|covered| covered.scheme == leaf.scheme)
                .map(|covered| covered.entry)
                .collect();
            (!part.is_empty()).then(|| subtree_output(&part, leaf, hashes.fold_circuit_hash))
        })
        .reduce(|left, right| combined_output(&left, &right, hashes))
}

/// The output of the root of the subtree over `part`, entries of `leaf`'s scheme alone.
///
/// # Panics
///
/// If `part` is empty, or `leaf.signatures` is zero.
fn subtree_output(
    part: &[AuthorizationEntry],
    leaf: &LeafHashes,
    fold_circuit_hash: [u8; DIGEST_BYTES],
) -> Digest {
    let leaf_outputs = leaves(part, leaf.signatures).map(|leaf_entries| {
        let leaf_entries: Vec<AuthorizationEntry> = leaf_entries.into_iter().copied().collect();
        Ok(NodeOutput {
            circuit_hash: leaf.leaf_circuit_hash,
            output: authorization_list_hash(&leaf_entries).0,
        })
    });
    let root = reduce(
        leaf_outputs,
        |left, right| {
            Ok::<_, Infallible>(NodeOutput {
                circuit_hash: leaf.leaf_fold_circuit_hash,
                output: fold_output(left, right),
            })
        },
        |left, right| {
            Ok(NodeOutput {
                circuit_hash: fold_circuit_hash,
                output: fold_output(left, right),
            })
        },
    );
    match root {
        Ok(root) => Digest(root.output),
        Err(never) => match never {},
    }
}

/// The output of the proof that combines two proofs of the tree's fold circuit, each a root
/// proof or itself a combined proof, with outputs `left` and `right`: the fold of the two, which
/// verifies them as it verifies any two of its own proofs.
pub fn combined_output(left: &Digest, right: &Digest, hashes: &TreeHashes) -> Digest {
    let node = |output: &Digest| NodeOutput {
        circuit_hash: hashes.fold_circuit_hash,
        output: output.0,
    };
    Digest(fold_output(&node(left), &node(right)))
}

#[cfg(test)]
#[path = "authorization_tree_test.rs"]
mod authorization_tree_test;
