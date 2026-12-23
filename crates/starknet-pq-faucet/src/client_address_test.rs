use std::net::Ipv4Addr;

use http::HeaderValue;

use super::*;

const PEER: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));

fn headers(values: &[&[u8]]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for value in values {
        headers.append(FORWARDED_FOR, HeaderValue::from_bytes(value).unwrap());
    }
    headers
}

/// Whether the client is `expected`; `None` for unknown. The type has no `Debug` to assert with.
fn is_client(values: &[&[u8]], is_behind_load_balancer: bool, expected: Option<&str>) -> bool {
    let expected = expected.map_or(ClientAddress::Unknown, |address| {
        ClientAddress::Known(address.parse().unwrap())
    });
    ClientAddress::of_request(PEER, &headers(values), is_behind_load_balancer) == expected
}

#[test]
fn behind_a_load_balancer_the_client_is_the_second_entry_from_the_end() {
    let cases: [(&[&[u8]], &str); 6] = [
        (&[b"192.0.2.1, 198.51.100.7"], "192.0.2.1"),
        (&[b"192.0.2.1,198.51.100.7"], "192.0.2.1"),
        (&[b"2001:db8::1, 198.51.100.7"], "2001:db8::1"),
        // What the client claims comes first and changes nothing, even if it is no text.
        (&[b"203.0.113.9, 192.0.2.1, 198.51.100.7"], "192.0.2.1"),
        (&[b"\xff\xfe, 192.0.2.1, 198.51.100.7"], "192.0.2.1"),
        // Several headers are one list.
        (&[b"203.0.113.9, 192.0.2.1", b"198.51.100.7"], "192.0.2.1"),
    ];
    for (values, client) in cases {
        assert!(is_client(values, true, Some(client)), "{values:?}");
    }
}

#[test]
fn a_load_balancer_that_names_no_client_leaves_it_unknown() {
    let cases: [&[&[u8]]; 7] = [
        &[],
        &[b""],
        &[b"192.0.2.1"],
        &[b"unknown, 198.51.100.7"],
        &[b"192.0.2.1:4000, 198.51.100.7"],
        &[b"192.0.2.1, , 198.51.100.7"],
        &[b"192.0.2.1, \xff, 198.51.100.7"],
    ];
    for values in cases {
        assert!(is_client(values, true, None), "{values:?}");
    }
}

#[test]
fn without_a_load_balancer_the_client_is_the_peer() {
    for values in [&[][..], &[b"192.0.2.1, 198.51.100.7".as_slice()]] {
        assert!(is_client(values, false, Some("10.0.0.1")), "{values:?}");
    }
}
