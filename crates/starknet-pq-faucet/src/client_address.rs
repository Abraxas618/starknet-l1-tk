use std::net::IpAddr;

use http::HeaderMap;

/// The header in which a proxy says whom it speaks for.
const FORWARDED_FOR: &str = "x-forwarded-for";

/// Who sent a request, as far as the faucet can tell. It is not to be logged, so it has no
/// `Debug`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ClientAddress {
    Known(IpAddr),
    /// The request should have come through a load balancer that names the client, and names none.
    Unknown,
}

impl ClientAddress {
    /// The client of a request with `headers` on a connection from `peer`: `peer` itself, whatever
    /// the headers claim, or behind a load balancer the client that names.
    ///
    /// Google's load balancer appends two entries to `X-Forwarded-For`, the address the request
    /// came from and its own, so the client is the second entry from the end. Every entry before
    /// it is the client's own claim. Several headers of the name are one list, in their order
    /// (RFC 9110, section 5.3).
    pub(crate) fn of_request(
        peer: IpAddr,
        headers: &HeaderMap,
        is_behind_load_balancer: bool,
    ) -> Self {
        if !is_behind_load_balancer {
            return Self::Known(peer);
        }
        // Split as bytes: an entry that is no text, which a client can send, spoils no other.
        let entries = headers
            .get_all(FORWARDED_FOR)
            .into_iter()
            .flat_map(|value| value.as_bytes().split(|&byte| byte == b','));
        let mut last_two = [None, None];
        for entry in entries {
            last_two = [last_two[1], Some(entry)];
        }
        let [client, _load_balancer] = last_two;
        client
            .and_then(|entry| str::from_utf8(entry.trim_ascii()).ok())
            .and_then(|entry| entry.parse().ok())
            .map_or(Self::Unknown, Self::Known)
    }
}

#[cfg(test)]
#[path = "client_address_test.rs"]
mod client_address_test;
