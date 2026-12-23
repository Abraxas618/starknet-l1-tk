use starknet_pq_ledger_core::{PublicKey, RoleLists};

use super::*;

fn key(scheme: SignatureScheme, fill: u8) -> PublicKey {
    PublicKey::new(scheme, &vec![fill; scheme.public_key_bytes()]).unwrap()
}

#[test]
fn the_type_is_the_one_scheme_of_both_roles_or_mixed() {
    for scheme in SignatureScheme::ALL {
        let alone = RoleLists::from_single_signers(Some(key(scheme, 1)), None);
        assert_eq!(SignatureType::of(&alone), SignatureType::Single(scheme));
        let guarded = RoleLists::from_single_signers(Some(key(scheme, 1)), Some(key(scheme, 2)));
        assert_eq!(SignatureType::of(&guarded), SignatureType::Single(scheme));
    }
    let two_schemes = RoleLists::from_single_signers(
        Some(key(SignatureScheme::SlhBlake2s128s, 1)),
        Some(key(SignatureScheme::SlhBlake2s128f, 2)),
    );
    assert_eq!(SignatureType::of(&two_schemes), SignatureType::Mixed);
}

#[test]
fn the_types_have_their_labels_in_the_order_of_the_totals() {
    assert_eq!(
        SignatureType::ALL.map(SignatureType::label),
        [
            "SLH-DSA-SHA2-128s",
            "SLH-BLAKE2s-128s",
            "SLH-BLAKE2s-128f",
            "SLH-DSA-SHA2-128f",
            "mixed",
        ]
    );
}

#[test]
fn totals_add_up_per_type() {
    let blake2s =
        RoleLists::from_single_signers(Some(key(SignatureScheme::SlhBlake2s128s, 1)), None);
    let sha2 = RoleLists::from_single_signers(Some(key(SignatureScheme::SlhDsaSha2_128s, 1)), None);
    let mut block = SignatureTypeTotals::default();
    block.add_tx(&blake2s, GasAmount(10), Amount(20));
    block.add_tx(&blake2s, GasAmount(1), Amount(2));
    block.add_tx(&sha2, GasAmount(5), Amount(7));
    let mut connected = SignatureTypeTotals::default();
    connected.add(&block);
    connected.add(&block);
    let totals = |num_txs, gas, fees| TypeTotals {
        num_txs,
        gas: GasAmount(gas),
        fees: Amount(fees),
    };
    let none = TypeTotals::default();
    assert_eq!(
        connected,
        SignatureTypeTotals([totals(2, 10, 14), totals(4, 22, 44), none, none, none])
    );
}
