//! The bytes of a word, big-endian words of bytes, and guessed bytes and nodes for the crate's
//! tests.

use circuits::context::Context;
use circuits::ivalue::IValue;
use circuits::ops::Guess;
use circuits::utils::le_u32s_from_bytes;
use circuits::wrappers::U8Wrapper;
use starknet_pq_ledger_core::slh_dsa::Node;
use stwo::core::fields::qm31::QM31;

use crate::wires::{Byte, NODE_WORDS, NodeWords, Word, WordOrder, big_endian_words, word_bytes};

/// The wires of `bytes`, guessed and range-checked.
pub(crate) fn guessed_bytes(context: &mut Context<QM31>, bytes: &[u8]) -> Vec<Byte> {
    let values: Vec<U8Wrapper<QM31>> = bytes.iter().copied().map(U8Wrapper::from).collect();
    values.guess(context)
}

/// The words of `node`, each read little-endian and guessed.
pub(crate) fn node_wires(context: &mut Context<QM31>, node: &Node) -> NodeWords {
    let words: [u32; NODE_WORDS] = le_u32s_from_bytes(*node);
    words.map(QM31::pack_u32).guess(context)
}

#[test]
fn test_big_endian_words_hold_the_first_byte_most_significant_and_pad_the_last() {
    let mut context = Context::<QM31>::default();
    let bytes = guessed_bytes(&mut context, &[1, 2, 3, 4, 5, 6]);
    let words = big_endian_words(&mut context, &bytes);
    let values: Vec<u32> = words
        .iter()
        .map(|word| context.get(*word.raw()).unpack_u32())
        .collect();
    assert_eq!(values, [0x0102_0304, 0x0506_0000]);
    assert_eq!(WordOrder::BigEndian.bit_index(0, 0), 31);
    assert_eq!(WordOrder::BigEndian.bit_index(3, 7), 0);
    assert_eq!(WordOrder::LittleEndian.bit_index(0, 0), 7);
    assert_eq!(WordOrder::LittleEndian.bit_index(3, 7), 24);
    assert!(context.finalize(false).is_circuit_valid());
}

#[test]
fn test_the_bytes_of_constant_words_are_constants() {
    // Constants registered between guessed wires, as a circuit registers them: `word_bytes`
    // finds a constant by its wire, which relies on the registry's wires ascending.
    let mut context = Context::<QM31>::default();
    let values = [7_u32, 0x0102_0304, 0xdead_beef];
    let mut constant_words = Vec::new();
    for value in values {
        QM31::pack_u32(value.wrapping_add(1)).guess(&mut context);
        constant_words.push(Word::const_u32(&mut context, value));
    }
    for (word, value) in constant_words.into_iter().zip(values) {
        let bytes = word_bytes(&mut context, word);
        for (byte, expected) in bytes.into_iter().zip(value.to_le_bytes()) {
            assert!(
                context
                    .constants()
                    .values()
                    .any(|wire| wire.idx == byte.raw().idx),
                "a byte of {value:#x} is not a constant"
            );
            assert_eq!(context.get(*byte.raw()).unpack_u32(), u32::from(expected));
        }
    }
    let guessed: Word = QM31::pack_u32(0x0a0b_0c0d).guess(&mut context);
    let bytes = word_bytes(&mut context, guessed);
    assert_eq!(
        bytes.map(|byte| context.get(*byte.raw()).unpack_u32()),
        [0x0d, 0x0c, 0x0b, 0x0a]
    );
    assert!(context.finalize(false).is_circuit_valid());
}
