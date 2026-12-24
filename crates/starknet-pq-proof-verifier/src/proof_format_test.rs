use starknet_pq_authorization_proof::STANDARD_PROOF_FORMAT;
use starknet_pq_ledger_core::SignatureScheme;

use crate::proof_config::AuthorizationProofConfig;

use crate::proof_format::{INSECURE_TEST_PROOF_FORMAT, ProofFormat, digest_of_hex};

#[test]
fn test_each_format_has_its_tag() {
    assert_eq!(ProofFormat::Standard.tag(), STANDARD_PROOF_FORMAT);
    assert_eq!(ProofFormat::InsecureTest.tag(), INSECURE_TEST_PROOF_FORMAT);
}

#[test]
fn test_the_standard_format_is_the_standard_config() {
    assert_eq!(
        ProofFormat::Standard.config(),
        AuthorizationProofConfig::standard()
    );
}

#[test]
fn test_every_format_proves_slh_blake2s_128s_alone_and_keeps_the_leaves_invariant() {
    for format in ProofFormat::ALL {
        let config = format.config();
        assert_eq!(config.check_leaves(), Ok(()), "{format:?}");
        let schemes: Vec<SignatureScheme> = config.leaves.iter().map(|leaf| leaf.scheme).collect();
        assert_eq!(schemes, [SignatureScheme::SlhBlake2s128s], "{format:?}");
        let key_schemes: Vec<SignatureScheme> = format
            .circuit_keys()
            .leaves
            .iter()
            .map(|leaf| leaf.scheme)
            .collect();
        assert_eq!(key_schemes, schemes, "{format:?}");
    }
    let [standard_leaf] = AuthorizationProofConfig::standard()
        .leaves
        .try_into()
        .expect("one leaf");
    assert_eq!(standard_leaf.signatures, 99);
    assert_eq!(standard_leaf.target_sizes.blake_g_gate, 1 << 25);
}

#[test]
fn test_the_insecure_test_format_is_one_signature_per_leaf_and_four_queries() {
    let config = ProofFormat::InsecureTest.config();
    let [leaf] = config.leaves.as_slice() else {
        panic!("one leaf");
    };
    assert_eq!(leaf.signatures, 1);
    assert_eq!(config.fri_params.n_queries, 4);
    assert_eq!(config.fri_params.pow_bits, 10);
    assert_eq!(config.fri_params.log_blowup_factor, 1);
    // The leaf on a 2^19-row trace, the folds on 2^18.
    assert_eq!(leaf.target_sizes.blake_g_gate, 1 << 19);
    assert_eq!(config.fold_target_sizes.blake_g_gate, 1 << 18);
}

#[test]
fn test_a_pinned_digest_is_its_hex_digits_read_two_by_two() {
    let mut expected = [0u8; 32];
    expected[0] = 0x0a;
    expected[1] = 0xf5;
    expected[31] = 0x9c;
    assert_eq!(
        digest_of_hex(b"0af500000000000000000000000000000000000000000000000000000000009c"),
        expected
    );
}

#[test]
fn test_each_format_pins_keys_of_its_own() {
    // The first bytes of each, so that a pasted value is seen to have landed where it belongs;
    // that they are the circuits' is the prover workspace's test.
    let standard = ProofFormat::Standard.circuit_keys();
    let [standard_leaf] = standard.leaves.as_slice() else {
        panic!("one leaf");
    };
    assert_eq!(standard_leaf.leaf_circuit_hash[..2], [0xe1, 0x12]);
    assert_eq!(standard_leaf.leaf_fold_circuit_hash[..2], [0x01, 0x63]);
    assert_eq!(standard.fold_circuit_hash[..2], [0x29, 0xb7]);
    assert_eq!(standard.fold_root[..2], [0x44, 0x8d]);
    let insecure_test = ProofFormat::InsecureTest.circuit_keys();
    let [insecure_test_leaf] = insecure_test.leaves.as_slice() else {
        panic!("one leaf");
    };
    assert_eq!(insecure_test_leaf.leaf_circuit_hash[..2], [0x0e, 0x4d]);
    assert_eq!(insecure_test_leaf.leaf_fold_circuit_hash[..2], [0x4c, 0x90]);
    assert_eq!(insecure_test.fold_circuit_hash[..2], [0xfe, 0xb1]);
    assert_eq!(insecure_test.fold_root[..2], [0x39, 0x59]);
    assert_eq!(
        ProofFormat::ALL,
        [ProofFormat::Standard, ProofFormat::InsecureTest]
    );
}
