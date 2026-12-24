use super::*;
use crate::decode_exact;

#[test]
fn chain_ids_round_trip_without_padding_the_text() {
    for name in ["A", "SNL1_TESTNET", "0123456789ABCDEF0123456789ABCDEF"] {
        let id: ChainId = name.parse().unwrap();
        let mut bytes = name.as_bytes().to_vec();
        bytes.resize(32, 0);
        assert_eq!(id.to_string(), name);
        assert_eq!(id.encode(), bytes);
        assert_eq!(decode_exact::<ChainId>(&bytes), Ok(id));
    }
}

#[test]
fn invalid_names_and_noncanonical_encodings_are_rejected() {
    for name in ["", "A\0", "A\0B", "a", "A ", "Å", &"X".repeat(33)] {
        assert_eq!(name.parse::<ChainId>(), Err(InvalidChainIdError));
    }
    for prefix in [b"".as_slice(), b"A\0B", b"A ", &[0xff]] {
        let mut bytes = prefix.to_vec();
        bytes.resize(32, 0);
        assert_eq!(
            decode_exact::<ChainId>(&bytes),
            Err(DecodeError::Invalid {
                type_name: "ChainId",
                reason: "invalid chain name or padding",
            })
        );
    }
    assert_eq!(
        decode_exact::<ChainId>(&[b'A'; 31]),
        Err(DecodeError::UnexpectedEnd {
            needed: 32,
            remaining: 31
        })
    );
    assert_eq!(
        decode_exact::<ChainId>(&[b'A'; 33]),
        Err(DecodeError::TrailingBytes { num_bytes: 1 })
    );
}
