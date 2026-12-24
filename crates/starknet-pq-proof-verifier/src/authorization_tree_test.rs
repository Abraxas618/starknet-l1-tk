//! The tree's shape, the root output's exact preimages, and how the root of a list of several
//! schemes is made of the roots of its parts.

#![expect(
    clippy::disallowed_types,
    reason = "checks a fold's output against BLAKE2s itself"
)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use blake2::{Blake2s256, Digest as _};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use starknet_pq_authorization_proof::{
    AuthorizationEntry, TaggedAuthorizationEntry, authorization_list_hash,
};
use starknet_pq_ledger_core::{Digest, KeyHash, SignatureScheme, TxHash};

use crate::authorization_tree::{
    LeafHashes, NodeOutput, TreeBuilder, TreeHashes, combined_output, fold_output, leaves, reduce,
    root_output,
};

#[test]
fn test_leaves_cut_in_order_and_fill_the_last_with_the_last_item() {
    let items = [1, 2, 3, 4, 5];
    assert_eq!(
        owned_leaves(&items, 1),
        vec![vec![1], vec![2], vec![3], vec![4], vec![5]]
    );
    assert_eq!(
        owned_leaves(&items, 2),
        vec![vec![1, 2], vec![3, 4], vec![5, 5]]
    );
    assert_eq!(owned_leaves(&items, 3), vec![vec![1, 2, 3], vec![4, 5, 5]]);
    assert_eq!(owned_leaves(&items, 5), vec![vec![1, 2, 3, 4, 5]]);
    assert_eq!(owned_leaves(&items, 7), vec![vec![1, 2, 3, 4, 5, 5, 5]]);
    assert_eq!(owned_leaves(&[], 3), Vec::<Vec<u8>>::new());
}

#[test]
fn test_leaves_fold_in_pairs_then_layers_fold_adjacent_pairs_and_carry_a_last_node_up() {
    // A leaf fold is written `[left,right]`, a fold `(left,right)`.
    let shapes: Vec<String> = (1..=9).map(tree_shape).collect();
    assert_eq!(
        shapes,
        [
            "([0,0],[0,0])",
            "([0,1],[0,1])",
            "([0,1],[2,2])",
            "([0,1],[2,3])",
            "(([0,1],[2,3]),[4,4])",
            "(([0,1],[2,3]),[4,5])",
            "(([0,1],[2,3]),([4,5],[6,6]))",
            "(([0,1],[2,3]),([4,5],[6,7]))",
            "((([0,1],[2,3]),([4,5],[6,7])),[8,8])",
        ]
    );
}

#[test]
fn test_streaming_builds_the_layered_tree() {
    // The tree built layer by layer, against `reduce`, which folds as leaves arrive.
    for num_leaves in 1..=300 {
        assert_eq!(
            tree_shape(num_leaves),
            layered_tree_shape(num_leaves),
            "{num_leaves} leaves"
        );
    }
}

#[test]
fn test_each_fold_runs_as_soon_as_both_children_exist() {
    let events = RefCell::new(Vec::new());
    let leaves = (0..5).map(|leaf| {
        events.borrow_mut().push(format!("leaf {leaf}"));
        Ok::<_, ()>(leaf.to_string())
    });
    let root = reduce(
        leaves,
        |left, right| {
            let node = format!("[{left},{right}]");
            events.borrow_mut().push(format!("leaf fold {node}"));
            Ok(node)
        },
        |left, right| {
            let node = format!("({left},{right})");
            events.borrow_mut().push(format!("fold {node}"));
            Ok(node)
        },
    );
    assert_eq!(root, Ok("(([0,1],[2,3]),[4,4])".to_string()));
    assert_eq!(
        events.into_inner(),
        [
            "leaf 0",
            "leaf 1",
            "leaf fold [0,1]",
            "leaf 2",
            "leaf 3",
            "leaf fold [2,3]",
            "fold ([0,1],[2,3])",
            "leaf 4",
            "leaf fold [4,4]",
            "fold (([0,1],[2,3]),[4,4])",
        ]
    );
}

#[test]
fn test_a_builder_runs_on_each_push_the_folds_that_leaf_completes() {
    let folds = RefCell::new(Vec::new());
    let mut fold_leaves = |left: &String, right: &String| {
        let node = format!("[{left},{right}]");
        folds.borrow_mut().push(node.clone());
        Ok::<_, ()>(node)
    };
    let mut fold = |left: &String, right: &String| {
        let node = format!("({left},{right})");
        folds.borrow_mut().push(node.clone());
        Ok::<_, ()>(node)
    };
    let mut tree = TreeBuilder::new();
    let mut num_folds_after_each_push = Vec::new();
    for leaf in 0..5 {
        tree.push_leaf(leaf.to_string(), &mut fold_leaves, &mut fold)
            .expect("no fold fails");
        num_folds_after_each_push.push(folds.borrow().len());
    }
    assert_eq!(num_folds_after_each_push, [0, 1, 1, 3, 3]);
    let root = tree.finish(&mut fold_leaves, &mut fold);
    assert_eq!(root, Ok("(([0,1],[2,3]),[4,4])".to_string()));
    assert_eq!(
        folds.into_inner(),
        [
            "[0,1]",
            "[2,3]",
            "([0,1],[2,3])",
            "[4,4]",
            "(([0,1],[2,3]),[4,4])"
        ]
    );
}

#[test]
fn test_a_builder_builds_the_layered_tree() {
    for num_leaves in 1..=40 {
        let mut fold_leaves =
            |left: &String, right: &String| Ok::<_, ()>(format!("[{left},{right}]"));
        let mut fold = |left: &String, right: &String| Ok::<_, ()>(format!("({left},{right})"));
        let mut tree = TreeBuilder::new();
        for leaf in 0..num_leaves {
            tree.push_leaf(leaf.to_string(), &mut fold_leaves, &mut fold)
                .expect("no fold fails");
        }
        assert_eq!(
            tree.finish(&mut fold_leaves, &mut fold),
            Ok(layered_tree_shape(num_leaves)),
            "{num_leaves} leaves"
        );
    }
}

#[test]
fn test_a_tree_has_half_as_many_leaf_folds_as_leaves_and_one_fold_fewer() {
    for num_leaves in 1..=300_usize {
        let num_leaf_folds = Cell::new(0);
        let num_folds = Cell::new(0);
        let root = reduce(
            (0..num_leaves).map(Ok::<_, ()>),
            |_, _| {
                num_leaf_folds.set(num_leaf_folds.get() + 1);
                Ok(0)
            },
            |_, _| {
                num_folds.set(num_folds.get() + 1);
                Ok(0)
            },
        );
        assert_eq!(root, Ok(0));
        let expected_leaf_folds = num_leaves.div_ceil(2);
        assert_eq!(
            num_leaf_folds.get(),
            expected_leaf_folds,
            "{num_leaves} leaves"
        );
        assert_eq!(
            num_folds.get(),
            (expected_leaf_folds - 1).max(1),
            "{num_leaves} leaves"
        );
    }
}

#[test]
fn test_reduce_stops_at_the_first_failed_fold() {
    let num_folds = Cell::new(0);
    let fold = |left: &u32, right: &u32| {
        num_folds.set(num_folds.get() + 1);
        if *left == 2 {
            Err("fold failed")
        } else {
            Ok(left + right)
        }
    };
    // Leaves 0 to 7: the leaf folds give 1, 5, 9 and 13, the first fold 6, then 9 + 13, then
    // 6 + 22; a failure from either fold stops it.
    assert_eq!(
        reduce((0..8).map(Ok), |left, right| Ok(left + right), fold),
        Ok(28)
    );
    num_folds.set(0);
    assert_eq!(
        reduce((0..8).map(Ok), fold, |left, right| Ok(left + right)),
        Err("fold failed")
    );
    assert_eq!(num_folds.get(), 2);
    num_folds.set(0);
    let fails_at_six = |left: &u32, right: &u32| {
        num_folds.set(num_folds.get() + 1);
        if left + right == 6 {
            Err("fold failed")
        } else {
            Ok(left + right)
        }
    };
    assert_eq!(
        reduce((0..8).map(Ok), |left, right| Ok(left + right), fails_at_six),
        Err("fold failed")
    );
    assert_eq!(num_folds.get(), 1);
}

#[test]
fn test_reduce_stops_at_the_first_failed_leaf_without_pulling_another() {
    let num_pulled = Cell::new(0);
    let leaves = (0..4).map(|leaf| {
        num_pulled.set(num_pulled.get() + 1);
        if leaf == 2 {
            Err("leaf failed")
        } else {
            Ok(leaf)
        }
    });
    let result = reduce(
        leaves,
        |left, right| Ok(left + right),
        |left, right| Ok(left + right),
    );
    assert_eq!(result, Err("leaf failed"));
    assert_eq!(num_pulled.get(), 3);
}

#[test]
fn test_fold_output_is_blake2s_of_each_childs_circuit_hash_then_output() {
    let left = node(1, 2);
    let right = node(3, 4);
    let preimage = [[1u8; 32], [2; 32], [3; 32], [4; 32]].concat();
    let expected: [u8; 32] = Blake2s256::digest(&preimage).into();
    assert_eq!(fold_output(&left, &right), expected);
}

#[test]
fn test_root_output_folds_leaf_list_hashes_under_the_circuit_hashes() {
    let hashes = blake_alone(2);
    let [entry_1, entry_2, entry_3] = [1, 2, 3].map(entry);
    let leaf = |entries: &[TaggedAuthorizationEntry]| {
        let entries: Vec<AuthorizationEntry> =
            entries.iter().map(|covered| covered.entry).collect();
        NodeOutput {
            circuit_hash: [0x1e; 32],
            output: authorization_list_hash(&entries).0,
        }
    };
    let leaf_fold = |left: &NodeOutput, right: &NodeOutput| NodeOutput {
        circuit_hash: [0x1f; 32],
        output: fold_output(left, right),
    };
    let fold = |left: &NodeOutput, right: &NodeOutput| NodeOutput {
        circuit_hash: [0xf0; 32],
        output: fold_output(left, right),
    };
    // Two leaves, [entry_1, entry_2] and [entry_3, entry_3], under one leaf fold, which the root
    // folds with itself.
    let pair = leaf_fold(&leaf(&[entry_1, entry_2]), &leaf(&[entry_3, entry_3]));
    assert_eq!(
        root_output(&[entry_1, entry_2, entry_3], &hashes),
        Some(Digest(fold(&pair, &pair).output))
    );
    // A list that fills the last leaf with the same repeat has the same root.
    assert_eq!(
        root_output(&[entry_1, entry_2, entry_3, entry_3], &hashes),
        root_output(&[entry_1, entry_2, entry_3], &hashes)
    );
    // A single leaf is folded with itself by the leaf fold, and that by the fold.
    let only_pair = leaf_fold(&leaf(&[entry_1, entry_1]), &leaf(&[entry_1, entry_1]));
    assert_eq!(
        root_output(&[entry_1], &hashes),
        Some(Digest(fold(&only_pair, &only_pair).output))
    );
    // Three leaves of one entry: the third is folded with itself by the leaf fold, and the root
    // folds the two leaf folds.
    assert_eq!(
        root_output(&[entry_1, entry_2, entry_3], &blake_alone(1)),
        Some(Digest(
            fold(
                &leaf_fold(&leaf(&[entry_1]), &leaf(&[entry_2])),
                &leaf_fold(&leaf(&[entry_3]), &leaf(&[entry_3]))
            )
            .output
        ))
    );
    // Each circuit's hash is its own: the same tree under another leaf fold hash is another
    // root.
    let mut other_leaf_fold = hashes.clone();
    other_leaf_fold.leaves[0].leaf_fold_circuit_hash = [0xf0; 32];
    assert!(
        root_output(&[entry_1, entry_2, entry_3], &other_leaf_fold)
            != root_output(&[entry_1, entry_2, entry_3], &hashes)
    );
    // No entry, no root.
    assert_eq!(root_output(&[], &hashes), None);
}

#[test]
fn test_a_mixed_list_folds_the_sha2_subtree_left_of_the_blake2s_one() {
    let hashes = sha2_and_blake();
    let [sha2_leaf, blake_leaf] = hashes.leaves.as_slice() else {
        panic!("two leaves");
    };
    let [blake_1, blake_2, blake_3] = [1, 2, 3].map(entry);
    let [sha2_1, sha2_2] = [4, 5].map(sha2_entry);
    let mixed_entries = [blake_1, sha2_1, blake_2, blake_3, sha2_2];
    let blake_root = single_scheme_root(
        &[blake_1.entry, blake_2.entry, blake_3.entry],
        blake_leaf,
        [0xf0; 32],
    );
    let sha2_root = single_scheme_root(&[sha2_1.entry, sha2_2.entry], sha2_leaf, [0xf0; 32]);
    let as_fold = |output: &Digest| NodeOutput {
        circuit_hash: [0xf0; 32],
        output: output.0,
    };
    assert_eq!(
        root_output(&mixed_entries, &hashes),
        Some(Digest(fold_output(
            &as_fold(&sha2_root),
            &as_fold(&blake_root)
        )))
    );
    // A list of one part has that part's root.
    assert_eq!(
        root_output(&[blake_1, blake_2, blake_3], &hashes),
        Some(blake_root)
    );
    assert_eq!(root_output(&[sha2_1, sha2_2], &hashes), Some(sha2_root));
}

#[test]
fn test_the_parts_of_three_schemes_fold_from_the_left() {
    // The subtree roots fold from the left in the leaves' order, whatever the entries' order:
    // the first two parts' roots fold first, and that with the third's.
    let hashes = TreeHashes {
        leaves: vec![
            LeafHashes {
                scheme: SignatureScheme::SlhDsaSha2_128s,
                signatures: 1,
                leaf_circuit_hash: [0x2e; 32],
                leaf_fold_circuit_hash: [0x2f; 32],
            },
            LeafHashes {
                scheme: SignatureScheme::SlhBlake2s128s,
                signatures: 1,
                leaf_circuit_hash: [0x1e; 32],
                leaf_fold_circuit_hash: [0x1f; 32],
            },
            LeafHashes {
                scheme: SignatureScheme::SlhDsaSha2_128f,
                signatures: 1,
                leaf_circuit_hash: [0x3e; 32],
                leaf_fold_circuit_hash: [0x3f; 32],
            },
        ],
        fold_circuit_hash: [0xf0; 32],
    };
    let [first_leaf, second_leaf, third_leaf] = hashes.leaves.as_slice() else {
        panic!("three leaves");
    };
    let sha2_entry_1 = sha2_entry(4);
    let blake_entry_1 = entry(1);
    let sha2_fast_entry = TaggedAuthorizationEntry {
        scheme: SignatureScheme::SlhDsaSha2_128f,
        ..entry(6)
    };
    let part_root = |part_entry: &TaggedAuthorizationEntry, leaf: &LeafHashes| {
        single_scheme_root(&[part_entry.entry], leaf, hashes.fold_circuit_hash)
    };
    let first_root = part_root(&sha2_entry_1, first_leaf);
    let second_root = part_root(&blake_entry_1, second_leaf);
    let third_root = part_root(&sha2_fast_entry, third_leaf);
    let left_associated_root = combined_output(
        &combined_output(&first_root, &second_root, &hashes),
        &third_root,
        &hashes,
    );
    assert_eq!(
        root_output(&[sha2_fast_entry, blake_entry_1, sha2_entry_1], &hashes),
        Some(left_associated_root)
    );
}

proptest! {
    #[test]
    fn test_a_list_of_the_one_proven_scheme_has_today_s_root(
        num_entries in 1..40_usize,
        signatures in 1..6_usize,
    ) {
        let entries: Vec<TaggedAuthorizationEntry> = (0..num_entries).map(index_entry).collect();
        let hashes = blake_alone(signatures);
        let [leaf] = hashes.leaves.as_slice() else {
            panic!("one leaf");
        };
        let plain_entries: Vec<AuthorizationEntry> =
            entries.iter().map(|covered| covered.entry).collect();
        prop_assert_eq!(
            root_output(&entries, &hashes),
            Some(single_scheme_root(&plain_entries, leaf, hashes.fold_circuit_hash))
        );
    }

    #[test]
    fn test_a_mixed_list_s_root_combines_the_roots_of_its_parts(
        is_sha2 in vec(any::<bool>(), 1..40),
    ) {
        // Lists of one entry included, which the order test below leaves out.
        let hashes = sha2_and_blake();
        let entries = entries_of(&is_sha2);
        prop_assert_eq!(root_output(&entries, &hashes), Some(parts_root(&entries, &hashes)));
    }

    #[test]
    fn test_an_entry_of_a_scheme_with_no_leaf_leaves_the_list_without_a_root(
        is_sha2 in vec(any::<bool>(), 0..20),
        position in any::<Index>(),
        unproven_scheme in select(vec![
            SignatureScheme::SlhBlake2s128f,
            SignatureScheme::SlhDsaSha2_128f,
        ]),
    ) {
        let mut entries = entries_of(&is_sha2);
        let unproven_entry = TaggedAuthorizationEntry {
            scheme: unproven_scheme,
            ..index_entry(100)
        };
        entries.insert(position.index(entries.len() + 1), unproven_entry);
        prop_assert_eq!(root_output(&entries, &sha2_and_blake()), None);
        // An SLH-DSA-SHA2-128s entry has none where SLH-BLAKE2s-128s alone is proven.
        let sha2_among_blake: Vec<TaggedAuthorizationEntry> = (0..is_sha2.len())
            .map(index_entry)
            .chain([sha2_entry(101)])
            .collect();
        prop_assert_eq!(root_output(&sha2_among_blake, &blake_alone(2)), None);
    }

    #[test]
    fn test_the_order_across_schemes_does_not_matter_and_within_one_does(
        is_sha2 in vec(any::<bool>(), 2..40),
        interleaving in any::<u64>(),
        first in any::<Index>(),
        second in any::<Index>(),
    ) {
        let hashes = sha2_and_blake();
        let entries = entries_of(&is_sha2);
        let root = root_output(&entries, &hashes);
        prop_assert_eq!(root, Some(parts_root(&entries, &hashes)));
        // The two parts interleaved anew, each in its order: the same root.
        let (mut sha2, mut blake): (
            VecDeque<TaggedAuthorizationEntry>,
            VecDeque<TaggedAuthorizationEntry>,
        ) = entries
            .iter()
            .partition(|covered| covered.scheme == SignatureScheme::SlhDsaSha2_128s);
        let mut interleaved_entries = Vec::with_capacity(entries.len());
        for position in 0..entries.len() {
            let take_sha2_first = (interleaving >> (position % 64)) & 1 == 1;
            let next = if take_sha2_first {
                sha2.pop_front().or_else(|| blake.pop_front())
            } else {
                blake.pop_front().or_else(|| sha2.pop_front())
            };
            interleaved_entries.push(next.expect("as many entries as the list"));
        }
        prop_assert_eq!(root_output(&interleaved_entries, &hashes), root);
        // Two distinct entries of one scheme swapped: the root of the list with that part in
        // its new order, and another root than before. `second` is drawn among the entries of
        // `first`'s scheme, so every case swaps.
        let first = first.index(entries.len());
        let same_scheme_positions: Vec<usize> = (0..entries.len())
            .filter(|&position| {
                position != first && entries[position].scheme == entries[first].scheme
            })
            .collect();
        prop_assume!(!same_scheme_positions.is_empty());
        let second = same_scheme_positions[second.index(same_scheme_positions.len())];
        let mut swapped_entries = entries.clone();
        swapped_entries.swap(first, second);
        let swapped_root = root_output(&swapped_entries, &hashes);
        prop_assert_eq!(swapped_root, Some(parts_root(&swapped_entries, &hashes)));
        prop_assert_ne!(swapped_root, root);
    }
}

/// The root over `entries`, at least one of a scheme `hashes` has a leaf of, computed part by
/// part: each scheme's part under [`single_scheme_root`], in the leaves' order, folded from the
/// left. The oracle the tree over a mixed list is held to.
fn parts_root(entries: &[TaggedAuthorizationEntry], hashes: &TreeHashes) -> Digest {
    hashes
        .leaves
        .iter()
        .filter_map(|leaf| {
            let part_entries: Vec<AuthorizationEntry> = entries
                .iter()
                .filter(|covered| covered.scheme == leaf.scheme)
                .map(|covered| covered.entry)
                .collect();
            (!part_entries.is_empty())
                .then(|| single_scheme_root(&part_entries, leaf, hashes.fold_circuit_hash))
        })
        .reduce(|left, right| combined_output(&left, &right, hashes))
        .expect("an entry of a proven scheme")
}

/// The root over a list of one scheme as it was computed before a format had a leaf per
/// scheme: the oracle the tree of one scheme is held to.
fn single_scheme_root(
    entries: &[AuthorizationEntry],
    leaf: &LeafHashes,
    fold_circuit_hash: [u8; 32],
) -> Digest {
    let leaf_outputs = leaves(entries, leaf.signatures).map(|leaf_entries| {
        let leaf_entries: Vec<AuthorizationEntry> = leaf_entries.into_iter().copied().collect();
        Ok(NodeOutput {
            circuit_hash: leaf.leaf_circuit_hash,
            output: authorization_list_hash(&leaf_entries).0,
        })
    });
    let root = reduce(
        leaf_outputs,
        |left, right| {
            Ok::<_, ()>(NodeOutput {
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
    )
    .expect("no fold fails");
    Digest(root.output)
}

/// Hashes of a tree that proves SLH-BLAKE2s-128s alone, `signatures` a leaf.
fn blake_alone(signatures: usize) -> TreeHashes {
    TreeHashes {
        leaves: vec![LeafHashes {
            scheme: SignatureScheme::SlhBlake2s128s,
            signatures,
            leaf_circuit_hash: [0x1e; 32],
            leaf_fold_circuit_hash: [0x1f; 32],
        }],
        fold_circuit_hash: [0xf0; 32],
    }
}

/// Hashes of a tree that proves SLH-DSA-SHA2-128s, 2 a leaf, and SLH-BLAKE2s-128s, 3 a leaf,
/// in tag order, each with a leaf and a leaf fold of its own.
fn sha2_and_blake() -> TreeHashes {
    TreeHashes {
        leaves: vec![
            LeafHashes {
                scheme: SignatureScheme::SlhDsaSha2_128s,
                signatures: 2,
                leaf_circuit_hash: [0x2e; 32],
                leaf_fold_circuit_hash: [0x2f; 32],
            },
            LeafHashes {
                scheme: SignatureScheme::SlhBlake2s128s,
                signatures: 3,
                leaf_circuit_hash: [0x1e; 32],
                leaf_fold_circuit_hash: [0x1f; 32],
            },
        ],
        fold_circuit_hash: [0xf0; 32],
    }
}

/// Entries of distinct hashes, the one at each index of SLH-DSA-SHA2-128s where `is_sha2` says
/// so and of SLH-BLAKE2s-128s otherwise.
fn entries_of(is_sha2: &[bool]) -> Vec<TaggedAuthorizationEntry> {
    is_sha2
        .iter()
        .enumerate()
        .map(|(index, is_sha2)| TaggedAuthorizationEntry {
            scheme: if *is_sha2 {
                SignatureScheme::SlhDsaSha2_128s
            } else {
                SignatureScheme::SlhBlake2s128s
            },
            ..index_entry(index)
        })
        .collect()
}

/// An SLH-BLAKE2s-128s entry whose hashes are of `index`, distinct for each index under 128.
fn index_entry(index: usize) -> TaggedAuthorizationEntry {
    entry(u8::try_from(index).expect("an index under 128"))
}

/// The tree `reduce` builds over leaves `0..num_leaves`, written with each leaf fold as
/// `[left,right]` and each fold as `(left,right)`.
fn tree_shape(num_leaves: usize) -> String {
    let leaf_names = (0..num_leaves).map(|leaf| Ok::<_, ()>(leaf.to_string()));
    match reduce(
        leaf_names,
        |left, right| Ok(format!("[{left},{right}]")),
        |left, right| Ok(format!("({left},{right})")),
    ) {
        Ok(shape) => shape,
        Err(()) => unreachable!("neither a leaf nor a fold fails"),
    }
}

/// The tree the module describes over leaves `0..num_leaves`, built layer by layer: leaves fold
/// in pairs, a last leaf with itself; then adjacent nodes fold two by two, a last node without a
/// partner moves up, and a single leaf fold folds with itself.
fn layered_tree_shape(num_leaves: usize) -> String {
    let leaves: Vec<String> = (0..num_leaves).map(|leaf| leaf.to_string()).collect();
    let mut layer: Vec<String> = leaves
        .chunks(2)
        .map(|pair| match pair {
            [left, right] => format!("[{left},{right}]"),
            [last] => format!("[{last},{last}]"),
            _ => unreachable!("chunks of two"),
        })
        .collect();
    if layer.len() == 1 {
        return format!("({0},{0})", layer[0]);
    }
    while layer.len() > 1 {
        layer = layer
            .chunks(2)
            .map(|pair| match pair {
                [left, right] => format!("({left},{right})"),
                [last] => last.clone(),
                _ => unreachable!("chunks of two"),
            })
            .collect();
    }
    layer.remove(0)
}

/// `leaves(items, leaf_size)` as owned values.
fn owned_leaves(items: &[u8], leaf_size: usize) -> Vec<Vec<u8>> {
    leaves(items, leaf_size)
        .map(|leaf| leaf.into_iter().copied().collect())
        .collect()
}

fn node(circuit_hash_byte: u8, output_byte: u8) -> NodeOutput {
    NodeOutput {
        circuit_hash: [circuit_hash_byte; 32],
        output: [output_byte; 32],
    }
}

/// An SLH-BLAKE2s-128s entry of `byte`, under 128.
fn entry(byte: u8) -> TaggedAuthorizationEntry {
    TaggedAuthorizationEntry {
        entry: AuthorizationEntry {
            tx_hash: TxHash(Digest([byte; 32])),
            key_hash: KeyHash(Digest([byte + 0x80; 32])),
        },
        scheme: SignatureScheme::SlhBlake2s128s,
    }
}

/// An SLH-DSA-SHA2-128s entry of `byte`, under 128.
fn sha2_entry(byte: u8) -> TaggedAuthorizationEntry {
    TaggedAuthorizationEntry {
        scheme: SignatureScheme::SlhDsaSha2_128s,
        ..entry(byte)
    }
}
