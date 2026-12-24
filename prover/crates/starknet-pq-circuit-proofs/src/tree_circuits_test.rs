//! Building a config's three circuits: the standard config's leaf is on a 2^25-row trace under
//! 2^23-row folds, the insecure test format's leaf has a larger layout than its folds, and a
//! config whose circuits do not fit is refused with the circuit and the component at fault.
//!
//! Building the standard circuits takes about 10 GB and committing to them about 19 GB, over a
//! CI runner's 7 GB, so only ignored tests build them, which whoever changes a circuit or a
//! config runs (`--run-ignored all`).

use circuit_common::finalize::{ComponentSizes, raw_component_sizes};
use circuit_verifier::multiverifier::shared_config;
use circuits_stark_verifier::order_hash_map::OrderedHashMap;
use stwo::core::fri::FriParams;
use stwo_constraint_framework::preprocessed_columns::PreProcessedColumnId;

use starknet_pq_ledger_core::SignatureScheme;
use starknet_pq_proof_verifier::{
    AuthorizationProofConfig, InvalidLeavesError, LeafConfig, ProofFormat,
};

use crate::stwo_backend::{CircuitProver, circuit_config_of, fold_shape};
use crate::tree_circuits::{SetupError, TreeCircuit, TreeProvers, check_fits, circuit_keys};

#[test]
fn test_the_standard_leaf_is_on_a_2_25_row_trace_and_the_folds_on_2_23() {
    // As the commitment configs say, which are computed from the targets, so no circuit is built.
    let config = AuthorizationProofConfig::standard();
    let lifting_log_size = |target_sizes| {
        circuit_config_of(target_sizes, config.fri_params)
            .pcs_config()
            .trace_lifting_log_size
    };
    // Lifted to the trace size times the blowup of 2.
    assert_eq!(
        [
            lifting_log_size(&only_leaf(&config).target_sizes),
            lifting_log_size(&config.fold_target_sizes)
        ],
        [26, 24]
    );
}

#[test]
#[ignore = "builds the standard circuits, about 10 GB, over a CI runner's 7 GB: run it with --run-ignored all"]
fn test_the_standard_circuits_have_their_targets_layouts() {
    let provers =
        TreeProvers::build(&AuthorizationProofConfig::standard()).expect("the config fits");
    let leaf_layout = provers
        .leaf_shared_config
        .circuit_config()
        .preprocessed_column_log_sizes();
    let fold_layout = provers
        .fold_shared_config
        .circuit_config()
        .preprocessed_column_log_sizes();
    assert_eq!(layout(&provers.leaf), leaf_layout);
    assert_eq!(layout(&provers.leaf_fold), fold_layout);
    assert_eq!(layout(&provers.fold), fold_layout);
    assert_eq!(
        [&provers.leaf, &provers.leaf_fold, &provers.fold]
            .map(|prover| prover.preprocessed_circuit().trace_log_size()),
        [25, 23, 23]
    );
    // The two folds verify children of different layouts, so they are two circuits.
    assert!(provers.leaf_fold.preprocessed_circuit() != provers.fold.preprocessed_circuit());
}

#[test]
fn test_the_insecure_test_leaf_has_a_larger_layout_than_its_folds() {
    let provers = TreeProvers::build(&ProofFormat::InsecureTest.config()).expect("the config fits");
    let leaf_layout = provers
        .leaf_shared_config
        .circuit_config()
        .preprocessed_column_log_sizes();
    let fold_layout = provers
        .fold_shared_config
        .circuit_config()
        .preprocessed_column_log_sizes();
    assert!(leaf_layout != fold_layout);
    assert_eq!(layout(&provers.leaf), leaf_layout);
    assert_eq!(layout(&provers.leaf_fold), fold_layout);
    assert_eq!(layout(&provers.fold), fold_layout);
    // A fixed column of 2^20 rows sets the trace size of all three.
    assert_eq!(
        [&provers.leaf, &provers.leaf_fold, &provers.fold]
            .map(|prover| prover.preprocessed_circuit().trace_log_size()),
        [20, 20, 20]
    );
    // The two folds verify children of different layouts, so they are two circuits.
    assert!(provers.leaf_fold.preprocessed_circuit() != provers.fold.preprocessed_circuit());
}

#[test]
fn test_a_leaf_on_a_larger_trace_than_its_folds_is_lifted_to_its_own_size() {
    // Four signatures need 1,353,680 G-gate rows, so a 2^21-row leaf under the folds' 2^20: its
    // commitment config lifts its trees to its own trace size, not the folds'.
    let config = AuthorizationProofConfig {
        leaves: vec![LeafConfig {
            scheme: SignatureScheme::SlhBlake2s128s,
            signatures: 4,
            target_sizes: ComponentSizes {
                eq: 1 << 16,
                qm31_ops: 1 << 20,
                m31_to_u32: 1 << 17,
                triple_xor: 1 << 19,
                blake_g_gate: 1 << 21,
                u32_add: 0,
                sha256_schedule: 0,
                sha256_rounds: 0,
            },
        }],
        ..ProofFormat::InsecureTest.config()
    };
    let provers = TreeProvers::build(&config).expect("the config fits");
    assert_eq!(
        [&provers.leaf, &provers.leaf_fold, &provers.fold]
            .map(|prover| prover.preprocessed_circuit().trace_log_size()),
        [21, 20, 20]
    );
    // Lifted to the trace size times the blowup of 2.
    assert_eq!(
        [&provers.leaf_shared_config, &provers.fold_shared_config]
            .map(|shared| shared.circuit_config().pcs_config().trace_lifting_log_size),
        [22, 21]
    );
}

#[test]
fn test_the_commitments_a_prover_keeps_give_the_pinned_keys() {
    // The commitments a prover makes once and opens in every proof are those the keys are of:
    // under the test format, whose three fit a CI runner's memory together, they give the keys a
    // node pins, the same as `circuit_keys`, which makes one commitment at a time.
    let format = ProofFormat::InsecureTest;
    let provers = TreeProvers::build(&format.config()).expect("the config fits");
    provers.commit();
    let roots =
        [&provers.leaf, &provers.leaf_fold, &provers.fold].map(|prover| prover.preprocessed_root());
    assert!(roots[0] != roots[1] && roots[1] != roots[2] && roots[0] != roots[2]);
    let keys = provers.keys();
    let [leaf] = keys.hashes.leaves.as_slice() else {
        panic!("one leaf");
    };
    assert_eq!(
        (leaf.scheme, leaf.signatures),
        (SignatureScheme::SlhBlake2s128s, 1)
    );
    assert_eq!(keys.fold_root, provers.fold.preprocessed_root());
    assert_eq!(keys.circuit_keys(), format.circuit_keys());
}

#[test]
fn test_the_standard_folds_take_these_rows_to_verify_two_proofs() {
    // What the standard config's fold targets are sized from, as
    // `test_each_signature_adds_the_same_rows` is the leaf's: verifying two leaf proofs at its
    // FRI config takes 6,000,800 G-gate rows, so the trace is 2^23, 4,061,835 `qm31_ops` rows,
    // of the 2^22, and 1,087,622 `m31_to_u32` rows, so 2^21 of them. Two fold proofs take
    // fewer of each.
    let config = AuthorizationProofConfig::standard();
    let rows_to_verify = |child_target_sizes| {
        let circuit_config = circuit_config_of(child_target_sizes, config.fri_params);
        raw_component_sizes(&fold_shape(&shared_config(circuit_config)))
    };
    assert_eq!(
        [
            rows_to_verify(&only_leaf(&config).target_sizes),
            rows_to_verify(&config.fold_target_sizes),
        ],
        [
            ComponentSizes {
                eq: 125_922,
                qm31_ops: 4_061_835,
                m31_to_u32: 1_087_622,
                triple_xor: 600_080,
                blake_g_gate: 6_000_800,
                u32_add: 0,
                sha256_schedule: 0,
                sha256_rounds: 0,
            },
            ComponentSizes {
                eq: 122_454,
                qm31_ops: 3_705_250,
                m31_to_u32: 977_430,
                triple_xor: 533_952,
                blake_g_gate: 5_339_520,
                u32_add: 0,
                sha256_schedule: 0,
                sha256_rounds: 0,
            },
        ]
    );
}

#[test]
fn test_the_insecure_test_folds_take_these_rows_to_verify_two_proofs() {
    // What the insecure test format's fold targets are sized from: at 4 queries, verifying two
    // proofs of the leaf's 2^19-row layout, or of the folds' 2^18-row one, fits 2^18 G-gate rows,
    // 2^17 `qm31_ops` rows, 2^15 `m31_to_u32` rows, 2^14 `triple_xor` rows and 2^13 `eq` rows.
    let config = ProofFormat::InsecureTest.config();
    let rows_to_verify = |child_target_sizes| {
        let circuit_config = circuit_config_of(child_target_sizes, config.fri_params);
        raw_component_sizes(&fold_shape(&shared_config(circuit_config)))
    };
    assert_eq!(
        [
            rows_to_verify(&only_leaf(&config).target_sizes),
            rows_to_verify(&config.fold_target_sizes),
        ],
        [
            ComponentSizes {
                eq: 4_648,
                qm31_ops: 113_579,
                m31_to_u32: 24_976,
                triple_xor: 14_016,
                blake_g_gate: 140_160,
                u32_add: 0,
                sha256_schedule: 0,
                sha256_rounds: 0,
            },
            ComponentSizes {
                eq: 4_648,
                qm31_ops: 113_580,
                m31_to_u32: 24_976,
                triple_xor: 14_016,
                blake_g_gate: 140_160,
                u32_add: 0,
                sha256_schedule: 0,
                sha256_rounds: 0,
            },
        ]
    );
}

/// The targets of the standard SHA2 leaf: 65 signatures, the most a 2^22-row `sha256_rounds`
/// trace holds (`test_each_sha2_signature_adds_the_same_rows`).
const STANDARD_SHA2_LEAF_TARGET_SIZES: ComponentSizes = ComponentSizes {
    eq: 1 << 17,
    qm31_ops: 1 << 24,
    m31_to_u32: 1 << 19,
    triple_xor: 1 << 11,
    blake_g_gate: 1 << 14,
    u32_add: 1 << 21,
    sha256_schedule: 1 << 21,
    sha256_rounds: 1 << 22,
};

/// The targets of the insecure test format's SHA2 leaf: one signature.
const INSECURE_SHA2_LEAF_TARGET_SIZES: ComponentSizes = ComponentSizes {
    eq: 1 << 11,
    qm31_ops: 1 << 18,
    m31_to_u32: 1 << 13,
    triple_xor: 1 << 5,
    blake_g_gate: 1 << 8,
    u32_add: 1 << 15,
    sha256_schedule: 1 << 15,
    sha256_rounds: 1 << 16,
};

#[test]
fn test_the_standard_fold_takes_these_rows_to_verify_two_sha2_leaf_proofs() {
    // What a leaf fold of two SHA2 leaf proofs takes at the standard FRI config: a SHA2 leaf
    // proof has about 1,700 columns to the BLAKE leaf's 300, so it costs the fold more.
    let config = AuthorizationProofConfig::standard();
    let circuit_config = circuit_config_of(&STANDARD_SHA2_LEAF_TARGET_SIZES, config.fri_params);
    assert_eq!(
        raw_component_sizes(&fold_shape(&shared_config(circuit_config))),
        // Under 2^23 G-gate rows, so the folds' trace stays 2^23; the shared fold layout
        // grows to hold it, `qm31_ops` on 2^23 and `eq` on 2^20 (section 4 of
        // `docs/agents/SHA2_PROVING_DESIGN.md`).
        ComponentSizes {
            eq: 547_302,
            qm31_ops: 7_437_587,
            m31_to_u32: 1_475_402,
            triple_xor: 789_344,
            blake_g_gate: 7_893_440,
            u32_add: 0,
            sha256_schedule: 0,
            sha256_rounds: 0,
        }
    );
}

#[test]
fn test_the_insecure_test_fold_takes_these_rows_to_verify_two_sha2_leaf_proofs() {
    let config = ProofFormat::InsecureTest.config();
    let circuit_config = circuit_config_of(&INSECURE_SHA2_LEAF_TARGET_SIZES, config.fri_params);
    assert_eq!(
        raw_component_sizes(&fold_shape(&shared_config(circuit_config))),
        ComponentSizes {
            eq: 23_876,
            qm31_ops: 356_409,
            m31_to_u32: 47_720,
            triple_xor: 25_408,
            blake_g_gate: 254_080,
            u32_add: 0,
            sha256_schedule: 0,
            sha256_rounds: 0,
        }
    );
}

#[test]
fn test_leaves_that_break_their_invariant_or_the_prover_does_not_build_are_refused() {
    // Each is refused before any circuit is built.
    let blake_leaf = only_leaf(&AuthorizationProofConfig::standard()).clone();
    let sha2_leaf = LeafConfig {
        scheme: SignatureScheme::SlhDsaSha2_128s,
        ..blake_leaf.clone()
    };
    let with_leaves = |leaves| AuthorizationProofConfig {
        leaves,
        ..AuthorizationProofConfig::standard()
    };
    let cases = [
        (
            with_leaves(vec![LeafConfig {
                signatures: 0,
                ..blake_leaf.clone()
            }]),
            SetupError::InvalidLeaves(InvalidLeavesError::NoSignatures {
                scheme: SignatureScheme::SlhBlake2s128s,
            }),
        ),
        (
            with_leaves(vec![]),
            SetupError::InvalidLeaves(InvalidLeavesError::NoLeaf),
        ),
        (
            with_leaves(vec![blake_leaf.clone(), sha2_leaf.clone()]),
            SetupError::InvalidLeaves(InvalidLeavesError::NotInTagOrder),
        ),
        // Valid configs, of leaves the prover does not build yet.
        (
            with_leaves(vec![sha2_leaf.clone(), blake_leaf]),
            SetupError::LeavesNotSupported,
        ),
        (with_leaves(vec![sha2_leaf]), SetupError::LeavesNotSupported),
    ];
    for (config, expected) in cases {
        assert_eq!(
            TreeProvers::build(&config).err(),
            Some(expected),
            "{:?}",
            config.leaves
        );
    }
}

#[test]
fn test_a_leaf_over_the_target_is_refused() {
    // The standard leaf holds 99, the most that fit: 100 signatures need 33,840,080 G-gate rows,
    // over 2^25, though every other component fits. Components are checked in the order padding
    // visits them, before any is padded.
    let standard = AuthorizationProofConfig::standard();
    let config = AuthorizationProofConfig {
        leaves: vec![LeafConfig {
            signatures: 100,
            ..only_leaf(&standard).clone()
        }],
        ..standard.clone()
    };
    assert_eq!(
        TreeProvers::build(&config).err(),
        Some(SetupError::CircuitExceedsTarget {
            circuit: TreeCircuit::Leaf,
            component: "blake_g_gate",
            rows: 33_840_080,
            target: 1 << 25,
        })
    );
}

#[test]
fn test_a_fold_over_the_target_is_refused() {
    // At 200 queries, verifying two proofs does not fit the insecure test format's targets: the
    // leaf fold, checked before the fold, is refused.
    let config = AuthorizationProofConfig {
        fri_params: FriParams {
            pow_bits: 27,
            log_blowup_factor: 1,
            log_last_layer_degree_bound: 0,
            n_queries: 200,
            fold_step: 4,
            fold_pow_bits: 0,
        },
        ..ProofFormat::InsecureTest.config()
    };
    assert_eq!(
        TreeProvers::build(&config).err(),
        Some(SetupError::CircuitExceedsTarget {
            circuit: TreeCircuit::LeafFold,
            component: "eq",
            rows: 154_690,
            target: 1 << 13,
        })
    );
}

#[test]
fn test_a_row_over_the_target_of_any_component_is_refused_with_its_name() {
    // Every component, the three SHA-256 ones included, which no circuit of a format uses yet
    // (a target of 0): a circuit that needs one row over a component's target is refused with
    // that component's name, and one at every target fits. The targets are taken apart without
    // `..`, so a component added later fails here until the table has it.
    let targets = ProofFormat::InsecureTest.config().fold_target_sizes;
    let ComponentSizes {
        eq,
        qm31_ops,
        m31_to_u32,
        triple_xor,
        blake_g_gate,
        u32_add,
        sha256_schedule,
        sha256_rounds,
    } = targets.clone();
    let components = [
        (
            "eq",
            eq,
            ComponentSizes {
                eq: eq + 1,
                ..targets.clone()
            },
        ),
        (
            "qm31_ops",
            qm31_ops,
            ComponentSizes {
                qm31_ops: qm31_ops + 1,
                ..targets.clone()
            },
        ),
        (
            "triple_xor",
            triple_xor,
            ComponentSizes {
                triple_xor: triple_xor + 1,
                ..targets.clone()
            },
        ),
        (
            "m31_to_u32",
            m31_to_u32,
            ComponentSizes {
                m31_to_u32: m31_to_u32 + 1,
                ..targets.clone()
            },
        ),
        (
            "blake_g_gate",
            blake_g_gate,
            ComponentSizes {
                blake_g_gate: blake_g_gate + 1,
                ..targets.clone()
            },
        ),
        (
            "u32_add",
            u32_add,
            ComponentSizes {
                u32_add: u32_add + 1,
                ..targets.clone()
            },
        ),
        (
            "sha256_schedule",
            sha256_schedule,
            ComponentSizes {
                sha256_schedule: sha256_schedule + 1,
                ..targets.clone()
            },
        ),
        (
            "sha256_rounds",
            sha256_rounds,
            ComponentSizes {
                sha256_rounds: sha256_rounds + 1,
                ..targets.clone()
            },
        ),
    ];
    assert_eq!(check_fits(TreeCircuit::Fold, &targets, &targets), Ok(()));
    for (component, target, rows) in components {
        assert_eq!(
            check_fits(TreeCircuit::Fold, &rows, &targets),
            Err(SetupError::CircuitExceedsTarget {
                circuit: TreeCircuit::Fold,
                component,
                rows: target + 1,
                target,
            }),
            "{component}"
        );
    }
}

/// The keys a node pins for the insecure test format (design §8.8) are the keys of the circuits
/// this workspace builds from its config. A failure here means a circuit, a config or the proving
/// revision changed what the proofs are: pin the new keys only as a new format, or where no
/// network runs the old one.
#[test]
fn test_the_pinned_insecure_test_keys_are_those_of_its_circuits() {
    assert_pinned_keys_are_built(ProofFormat::InsecureTest);
}

/// [`test_the_pinned_insecure_test_keys_are_those_of_its_circuits`] for the standard format, whose
/// leaf takes more memory to commit to than a CI runner has.
#[test]
#[ignore = "commits to the standard circuits, about 19 GB, over a CI runner's 7 GB: run it with --run-ignored all"]
fn test_the_pinned_standard_keys_are_those_of_its_circuits() {
    assert_pinned_keys_are_built(ProofFormat::Standard);
}

/// The layout of the preprocessed trace of `prover`'s circuit.
fn layout(prover: &CircuitProver) -> OrderedHashMap<PreProcessedColumnId, u32> {
    prover.preprocessed_circuit().preprocessed_trace.log_sizes()
}

/// Builds `format`'s circuits and fails, with the keys they give, unless those are the pinned
/// ones.
fn assert_pinned_keys_are_built(format: ProofFormat) {
    let built = circuit_keys(&format.config()).expect("the format's config fits");
    assert!(
        format.circuit_keys() == built,
        "the circuits give other keys than the pinned ones: {format:?}: leaves {}, \
         fold_circuit_hash {}, fold_root {}",
        built
            .leaves
            .iter()
            .map(|leaf| format!(
                "{:?}: leaf_circuit_hash {}, leaf_fold_circuit_hash {}",
                leaf.scheme,
                hex(&leaf.leaf_circuit_hash),
                hex(&leaf.leaf_fold_circuit_hash)
            ))
            .collect::<Vec<_>>()
            .join("; "),
        hex(&built.fold_circuit_hash),
        hex(&built.fold_root),
    );
}

/// The one leaf of `config`.
fn only_leaf(config: &AuthorizationProofConfig) -> &LeafConfig {
    let [leaf] = config.leaves.as_slice() else {
        panic!("the config has one leaf");
    };
    leaf
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
