use super::*;

const NOW_SECS: u64 = 1_000_000;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// A limit that counted `num_payouts` payouts of `client` at `now_secs`.
fn limit_with(client: &str, num_payouts: usize, now_secs: u64) -> ClientLimit {
    let mut limit = ClientLimit::default();
    for _ in 0..num_payouts {
        limit.count(ip(client), now_secs);
    }
    limit
}

#[test]
fn a_client_has_room_for_fifty_payouts_and_another_for_its_own() {
    let mut limit = limit_with("192.0.2.1", 49, NOW_SECS);
    assert!(limit.has_room(ip("192.0.2.1"), NOW_SECS));
    limit.count(ip("192.0.2.1"), NOW_SECS);
    assert!(!limit.has_room(ip("192.0.2.1"), NOW_SECS));
    assert!(limit.has_room(ip("192.0.2.2"), NOW_SECS));
}

#[test]
fn asking_for_room_counts_nothing() {
    let limit = limit_with("192.0.2.1", 49, NOW_SECS);
    for _ in 0..2 {
        assert!(limit.has_room(ip("192.0.2.1"), NOW_SECS));
    }
}

#[test]
fn addresses_of_one_ipv6_slash_64_are_one_client() {
    let limit = limit_with("2001:db8:1:2::1", 50, NOW_SECS);
    assert!(!limit.has_room(ip("2001:db8:1:2:ffff:ffff:ffff:ffff"), NOW_SECS));
    assert!(limit.has_room(ip("2001:db8:1:3::1"), NOW_SECS));
}

#[test]
fn an_ipv4_mapped_address_is_its_ipv4_address() {
    let limit = limit_with("::ffff:192.0.2.1", 50, NOW_SECS);
    assert!(!limit.has_room(ip("192.0.2.1"), NOW_SECS));
    // Not the /64 that all mapped addresses share.
    assert!(limit.has_room(ip("::ffff:192.0.2.2"), NOW_SECS));
}

#[test]
fn each_payout_counts_for_a_day() {
    let mut limit = limit_with("192.0.2.1", 1, NOW_SECS);
    for _ in 0..49 {
        limit.count(ip("192.0.2.1"), NOW_SECS + 10);
    }
    assert!(!limit.has_room(ip("192.0.2.1"), NOW_SECS + WINDOW_SECS - 1));
    // The first is a day old, the other 49 are not.
    assert!(limit.has_room(ip("192.0.2.1"), NOW_SECS + WINDOW_SECS));
    limit.count(ip("192.0.2.1"), NOW_SECS + WINDOW_SECS);
    assert!(!limit.has_room(ip("192.0.2.1"), NOW_SECS + WINDOW_SECS));
}

#[test]
fn a_clock_that_steps_back_gives_no_more_payouts() {
    let mut limit = limit_with("192.0.2.1", 50, NOW_SECS);
    assert!(!limit.has_room(ip("192.0.2.1"), 0));
    limit.count(ip("192.0.2.2"), 0);
    assert!(!limit.has_room(ip("192.0.2.1"), 0));
}

#[test]
fn a_count_forgets_every_client_whose_payouts_are_a_day_old() {
    let mut limit = limit_with("192.0.2.1", 50, NOW_SECS);
    limit.count(ip("192.0.2.2"), NOW_SECS + WINDOW_SECS);
    assert_eq!(
        limit.counted_at_secs,
        HashMap::from([(ip("192.0.2.2"), vec![NOW_SECS + WINDOW_SECS])])
    );
}
