use super::*;
use starknet_pq_ledger_core::decode_exact;

#[test]
fn units_round_trip() {
    assert_eq!(decode_exact::<Height>(&Height(7).encode()), Ok(Height(7)));
    assert_eq!(
        decode_exact::<ChainId>(&ChainId::from_static("DEV_3").encode()),
        Ok(ChainId::from_static("DEV_3"))
    );
    assert_eq!(
        decode_exact::<ProtocolVersion>(&ProtocolVersion::V1.encode()),
        Ok(ProtocolVersion::V1)
    );
}
