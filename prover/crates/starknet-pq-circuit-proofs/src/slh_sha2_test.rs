//! The SHA2 suite against FIPS 205 Section 11.2.1 computed natively with SHA-256: F, H and T_l on
//! an address with every field set, H_msg at both parameter sets, and the suite's sharing of a
//! tree's address words.

use circuits::context::Context;
use circuits::ivalue::IValue;
use circuits::ops::Guess;
use circuits::wrappers::U32_N_BYTES;
use sha2::{Digest, Sha256};
use starknet_pq_ledger_core::slh_blake2s::{ADRS_WORDS, adrs_words};
use starknet_pq_ledger_core::slh_dsa::{Adrs, AdrsType, FAST_128, N, Node, Params, SMALL_128};
use stwo::core::fields::qm31::QM31;

use crate::slh_circuit::SlhHashes;
use crate::slh_sha2::Sha2Hashes;
use crate::wires::{KeyWords, NodeWords, Word, constant_bytes};

const PK_SEED: Node = [0xa5; N];

/// An address with every field set: layer 6, a 63-bit tree, type `Tree`, a key pair of nine
/// bits, chain 34 and hash address 14.
fn full_address() -> Adrs {
    Adrs {
        layer: 6,
        tree: 0x7123_4567_89ab_cdef,
        kind: AdrsType::Tree as u32,
        keypair: 0x1f3,
        chain_or_height: 34,
        hash_or_index: 14,
    }
}

#[test]
fn test_f_h_and_t_match_the_native_formula() {
    let adrs = full_address();
    for num_values in [1, 2, 14, 35] {
        let values: Vec<Node> = (0..num_values)
            .map(|index| [u8::try_from(index).expect("under 256") ^ 0x3c; N])
            .collect();
        let mut context = Context::<QM31>::default();
        let hashes = suite(&mut context);
        let adrs_wires = address_wires(&mut context, &adrs);
        let value_wires: Vec<NodeWords> = values
            .iter()
            .map(|value| node_wires(&mut context, value))
            .collect();
        let node = match value_wires.as_slice() {
            [value] => hashes.f(&mut context, &adrs_wires, value),
            [left, right] => hashes.h(&mut context, &adrs_wires, left, right),
            values => hashes.t(&mut context, &adrs_wires, values),
        };
        assert_eq!(
            node_value(&context, &node),
            native_hash(&adrs, &values.concat()),
            "{num_values} values"
        );
        assert!(
            context.finalize(false).is_circuit_valid(),
            "{num_values} values"
        );
    }
}

#[test]
fn test_a_changed_address_field_changes_the_hash() {
    let value = [0x11; N];
    let base = full_address();
    let changed = [
        Adrs { layer: 5, ..base },
        Adrs {
            tree: base.tree ^ 1,
            ..base
        },
        Adrs {
            tree: base.tree ^ (1 << 62),
            ..base
        },
        Adrs {
            kind: AdrsType::WotsHash as u32,
            ..base
        },
        Adrs {
            keypair: base.keypair ^ 1,
            ..base
        },
        Adrs {
            chain_or_height: base.chain_or_height ^ 1,
            ..base
        },
        Adrs {
            hash_or_index: base.hash_or_index ^ 1,
            ..base
        },
    ];
    let expected = native_hash(&base, &value);
    for adrs in changed {
        let mut context = Context::<QM31>::default();
        let hashes = suite(&mut context);
        let adrs_wires = address_wires(&mut context, &adrs);
        let value_wires = node_wires(&mut context, &value);
        let node = hashes.f(&mut context, &adrs_wires, &value_wires);
        assert_ne!(node_value(&context, &node), expected, "{adrs:?}");
        assert_eq!(
            node_value(&context, &node),
            native_hash(&adrs, &value),
            "{adrs:?}"
        );
    }
}

#[test]
fn test_the_address_words_of_a_tree_are_computed_once() {
    let mut context = Context::<QM31>::default();
    let hashes = suite(&mut context);
    let value = node_wires(&mut context, &[7; N]);
    let base = full_address();
    let same_tree = Adrs {
        keypair: 9,
        hash_or_index: 3,
        ..base
    };
    let other_tree = Adrs {
        tree: base.tree + 1,
        ..base
    };
    let [first, tree_low, tree_high, _, _] = address_wires(&mut context, &base);
    let [_, _, _, pair, last] = address_wires(&mut context, &same_tree);
    hashes.f(
        &mut context,
        &[first, tree_low, tree_high, pair, last],
        &value,
    );
    let [_, _, _, pair, last] = address_wires(&mut context, &base);
    hashes.f(
        &mut context,
        &[first, tree_low, tree_high, pair, last],
        &value,
    );
    assert_eq!(hashes.adrsc_tree_words.borrow().len(), 1);
    // The key is the wires: an address on other wires gets an entry of its own.
    let other_wires = address_wires(&mut context, &other_tree);
    hashes.f(&mut context, &other_wires, &value);
    assert_eq!(hashes.adrsc_tree_words.borrow().len(), 2);
    assert!(context.finalize(false).is_circuit_valid());
}

#[test]
fn test_h_msg_is_mgf1_of_the_inner_hash_at_both_parameter_sets() {
    let randomizer = [0x5a; N];
    let pk_root = [0x0f; N];
    // A pure message's length, and one that ends a word early.
    for (params, message) in [(&SMALL_128, vec![0xc3; 58]), (&FAST_128, vec![0x3c; 5])] {
        let mut context = Context::<QM31>::default();
        let key = KeyWords {
            pk_seed: node_wires(&mut context, &PK_SEED),
            pk_root: node_wires(&mut context, &pk_root),
        };
        let randomizer_wires = node_wires(&mut context, &randomizer);
        let message_wires = constant_bytes(&mut context, &message);
        let digest = Sha2Hashes::h_msg(
            &mut context,
            params,
            &randomizer_wires,
            &key,
            &message_wires,
        );
        assert_eq!(digest.len(), params.digest_bytes.div_ceil(4));
        let digest_bytes: Vec<u8> = digest
            .iter()
            .flat_map(|word| context.get(*word.raw()).unpack_u32().to_be_bytes())
            .collect();
        assert_eq!(
            digest_bytes[..params.digest_bytes],
            native_h_msg(params, &randomizer, &pk_root, &message)[..]
        );
        assert!(context.finalize(false).is_circuit_valid());
    }
}

/// ADRSc of `adrs`: bytes 3, 8 to 15, 19 and 20 to 31 of its FIPS 205 encoding.
fn compressed_address(adrs: &Adrs) -> Vec<u8> {
    let bytes = adrs.fips_bytes();
    [&bytes[3..4], &bytes[8..16], &bytes[19..20], &bytes[20..32]].concat()
}

/// `Trunc_n(SHA-256(PK.seed || toByte(0, 64 − n) || ADRSc || message))` under [`PK_SEED`].
fn native_hash(adrs: &Adrs, message: &[u8]) -> Node {
    let input = [
        &PK_SEED[..],
        &[0; 64 - N],
        &compressed_address(adrs),
        message,
    ]
    .concat();
    Sha256::digest(input)[..N].try_into().expect("n bytes")
}

/// `MGF1-SHA-256(R || PK.seed || SHA-256(R || PK.seed || PK.root || M), m)` under [`PK_SEED`].
fn native_h_msg(params: &Params, randomizer: &Node, pk_root: &Node, message: &[u8]) -> Vec<u8> {
    let inner = Sha256::digest([&randomizer[..], &PK_SEED, pk_root, message].concat());
    let seed = [&randomizer[..], &PK_SEED, &inner].concat();
    let mut output = Vec::new();
    for counter in 0_u32.. {
        if output.len() >= params.digest_bytes {
            break;
        }
        output.extend(Sha256::digest([&seed[..], &counter.to_be_bytes()].concat()));
    }
    output.truncate(params.digest_bytes);
    output
}

fn suite(context: &mut Context<QM31>) -> Sha2Hashes {
    let pk_seed = node_wires(context, &PK_SEED);
    Sha2Hashes::new(context, &pk_seed)
}

/// `adrs` as the traversal packs it: the layer-and-type word a constant, the rest guessed.
fn address_wires(context: &mut Context<QM31>, adrs: &Adrs) -> [Word; ADRS_WORDS] {
    let [first, tree_low, tree_high, pair, last] = adrs_words(adrs);
    [
        Word::const_u32(context, first),
        QM31::pack_u32(tree_low).guess(context),
        QM31::pack_u32(tree_high).guess(context),
        QM31::pack_u32(pair).guess(context),
        QM31::pack_u32(last).guess(context),
    ]
}

/// The big-endian words of `node`, guessed.
fn node_wires(context: &mut Context<QM31>, node: &Node) -> NodeWords {
    let (&[word_0, word_1, word_2, word_3], []) = node.as_chunks::<U32_N_BYTES>() else {
        panic!("a node is four words");
    };
    [word_0, word_1, word_2, word_3]
        .map(|bytes| QM31::pack_u32(u32::from_be_bytes(bytes)))
        .guess(context)
}

/// The bytes of `words`, big-endian.
fn node_value(context: &Context<QM31>, words: &NodeWords) -> Node {
    let bytes: Vec<u8> = words
        .iter()
        .flat_map(|word| context.get(*word.raw()).unpack_u32().to_be_bytes())
        .collect();
    bytes.try_into().expect("n bytes")
}
