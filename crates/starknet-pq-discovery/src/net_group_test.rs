use starknet_pq_primitives::Encode;

use crate::net_group::NetGroup;
use crate::peer_address::PeerAddress;

#[test]
fn encodes_each_variant_under_its_own_tag() {
    let single = PeerAddress::new("1.2.3.4:9000".parse().unwrap());
    assert_eq!(NetGroup::Unroutable.encode(), [0]);
    assert_eq!(NetGroup::Ipv4 { prefix: [1, 2] }.encode(), [1, 1, 2]);
    assert_eq!(
        NetGroup::Ipv6 {
            prefix: [1, 2, 3, 4]
        }
        .encode(),
        [2, 1, 2, 3, 4]
    );
    assert_eq!(
        NetGroup::HurricaneElectric {
            prefix: [0x20, 0x01, 0x04, 0x70, 0xa0]
        }
        .encode(),
        [3, 0x20, 0x01, 0x04, 0x70, 0xa0]
    );
    assert_eq!(
        NetGroup::Single(single).encode(),
        [4, 1, 1, 2, 3, 4, 0x28, 0x23]
    );
}
