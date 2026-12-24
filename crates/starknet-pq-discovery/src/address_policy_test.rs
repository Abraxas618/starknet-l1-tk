use crate::address_policy::AddressPolicy;
use crate::net_group::NetGroup;
use crate::peer_address::PeerAddress;

#[test]
fn internet_accepts_routable_addresses_only() {
    assert!(AddressPolicy::Internet.accepts(address("1.2.3.4:9000")));
    assert!(AddressPolicy::Internet.accepts(address("[2a00:1450::1]:9000")));
    assert!(!AddressPolicy::Internet.accepts(address("127.0.0.1:9000")));
    assert!(!AddressPolicy::Internet.accepts(address("10.0.0.1:9000")));
    assert!(!AddressPolicy::Internet.accepts(address("[fe80::1]:9000")));
}

#[test]
fn private_network_accepts_loopback_and_private_addresses() {
    assert!(AddressPolicy::PrivateNetwork.accepts(address("127.0.0.1:9000")));
    assert!(AddressPolicy::PrivateNetwork.accepts(address("10.0.0.1:9000")));
    assert!(AddressPolicy::PrivateNetwork.accepts(address("[::1]:9000")));
    assert!(AddressPolicy::PrivateNetwork.accepts(address("1.2.3.4:9000")));
}

#[test]
fn no_policy_accepts_port_zero() {
    assert!(!AddressPolicy::Internet.accepts(address("1.2.3.4:0")));
    assert!(AddressPolicy::Internet.accepts(address("1.2.3.4:1")));
    assert!(!AddressPolicy::PrivateNetwork.accepts(address("127.0.0.1:0")));
    assert!(AddressPolicy::PrivateNetwork.accepts(address("127.0.0.1:1")));
}

#[test]
fn private_network_refuses_unspecified_address() {
    assert!(!AddressPolicy::PrivateNetwork.accepts(address("0.0.0.0:9000")));
    assert!(!AddressPolicy::PrivateNetwork.accepts(address("[::]:9000")));
}

#[test]
fn private_network_refuses_addresses_that_name_no_single_host() {
    for refused in [
        "255.255.255.255:9000",
        "224.0.0.1:9000",
        "239.255.255.255:9000",
        "[ff02::1]:9000",
        "[fe80::1]:9000",
        "[febf::1]:9000",
    ] {
        assert!(
            !AddressPolicy::PrivateNetwork.accepts(address(refused)),
            "{refused}"
        );
    }
    // The neighbors of the refused ranges, and IPv4 link-local, which needs no interface.
    for accepted in [
        "255.255.255.254:9000",
        "223.255.255.255:9000",
        "240.0.0.1:9000",
        "[fec0::1]:9000",
        "[fe7f::1]:9000",
        "169.254.0.1:9000",
    ] {
        assert!(
            AddressPolicy::PrivateNetwork.accepts(address(accepted)),
            "{accepted}"
        );
    }
}

#[test]
fn internet_groups_by_range() {
    assert_eq!(
        AddressPolicy::Internet.group(address("1.2.3.4:9000")),
        NetGroup::Ipv4 { prefix: [1, 2] }
    );
    assert_eq!(
        AddressPolicy::Internet.group(address("127.0.0.1:9000")),
        NetGroup::Unroutable
    );
}

#[test]
fn private_network_groups_each_address_alone() {
    let first = address("127.0.0.1:9000");
    let second = address("127.0.0.1:9001");
    assert_eq!(
        AddressPolicy::PrivateNetwork.group(first),
        NetGroup::Single(first)
    );
    assert_eq!(
        AddressPolicy::PrivateNetwork.group(second),
        NetGroup::Single(second)
    );
}

#[test]
fn internet_shares_23_percent_of_a_book_and_a_private_network_all_of_it() {
    assert_eq!(AddressPolicy::Internet.max_shared_percent(), 23);
    assert_eq!(AddressPolicy::PrivateNetwork.max_shared_percent(), 100);
}

fn address(text: &str) -> PeerAddress {
    PeerAddress::new(text.parse().unwrap())
}
