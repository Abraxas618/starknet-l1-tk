use std::net::SocketAddr;

use proptest::prelude::*;
use starknet_pq_primitives::{DecodeError, Encode, decode_exact};

use crate::peer_address::PeerAddress;
use crate::seen_address::{SeenAddress, is_last_seen_believed};

proptest! {
    #[test]
    fn encoding_round_trips(socket_addr in any::<SocketAddr>(), last_seen in any::<u64>()) {
        let seen_address = SeenAddress { address: PeerAddress::new(socket_addr), last_seen };
        prop_assert_eq!(decode_exact::<SeenAddress>(&seen_address.encode()), Ok(seen_address));
    }
}

#[test]
fn encodes_as_the_address_and_the_time_little_endian() {
    let seen_address = SeenAddress {
        address: PeerAddress::new("1.2.3.4:9000".parse().unwrap()),
        last_seen: 0x0102_0304_0506_0708,
    };
    assert_eq!(
        seen_address.encode(),
        [1, 1, 2, 3, 4, 0x28, 0x23, 8, 7, 6, 5, 4, 3, 2, 1]
    );
}

#[test]
fn rejects_truncated_time() {
    let encoded = SeenAddress {
        address: PeerAddress::new("1.2.3.4:9000".parse().unwrap()),
        last_seen: 1,
    }
    .encode();
    assert_eq!(
        decode_exact::<SeenAddress>(&encoded[..encoded.len() - 1]),
        Err(DecodeError::UnexpectedEnd {
            needed: 8,
            remaining: 7
        })
    );
}

#[test]
fn rejects_trailing_byte() {
    assert_eq!(
        decode_exact::<SeenAddress>(&[1, 1, 2, 3, 4, 0x28, 0x23, 8, 7, 6, 5, 4, 3, 2, 1, 0]),
        Err(DecodeError::TrailingBytes { num_bytes: 1 })
    );
}

#[test]
fn rejects_address_that_does_not_decode() {
    assert_eq!(
        decode_exact::<SeenAddress>(&[3, 1, 2, 3, 4, 0x28, 0x23, 0, 0, 0, 0, 0, 0, 0, 0]),
        Err(DecodeError::UnknownTag {
            type_name: "PeerAddress",
            tag: 3
        })
    );
}

#[test]
fn last_seen_time_is_believed_up_to_ten_minutes_ahead_of_the_clock() {
    const NOW: u64 = 1_800_000_000;
    assert!(is_last_seen_believed(0, NOW));
    assert!(is_last_seen_believed(NOW, NOW));
    assert!(is_last_seen_believed(NOW + 600, NOW));
    assert!(!is_last_seen_believed(NOW + 601, NOW));
    assert!(!is_last_seen_believed(u64::MAX, NOW));
}

/// A clock within ten minutes of the last second a `u64` holds believes every time.
#[test]
fn clock_at_the_end_of_time_believes_every_time() {
    assert!(is_last_seen_believed(u64::MAX, u64::MAX - 600));
    assert!(!is_last_seen_believed(u64::MAX, u64::MAX - 601));
}
