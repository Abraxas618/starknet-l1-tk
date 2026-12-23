use super::*;

fn client(address: &str) -> ClientAddress {
    ClientAddress::Known(address.parse().unwrap())
}

#[test]
fn a_client_holds_its_slots_until_they_are_dropped_and_another_has_its_own() {
    let slots = ClientSlots::new(2);
    let first = slots.take(client("192.0.2.1")).unwrap();
    let _second = slots.take(client("192.0.2.1")).unwrap();
    assert!(slots.take(client("192.0.2.1")).is_none());
    assert!(slots.take(client("192.0.2.2")).is_some());

    drop(first);
    let _third = slots.take(client("192.0.2.1")).unwrap();
    assert!(slots.take(client("192.0.2.1")).is_none());
}

#[test]
fn a_client_is_the_one_that_the_limit_on_payouts_counts() {
    let slots = ClientSlots::new(1);
    let _of_slash_64 = slots.take(client("2001:db8:1:2::1")).unwrap();
    assert!(slots.take(client("2001:db8:1:2::2")).is_none());
    assert!(slots.take(client("2001:db8:1:3::1")).is_some());
    let _of_ipv4 = slots.take(client("192.0.2.1")).unwrap();
    assert!(slots.take(client("::ffff:192.0.2.1")).is_none());
}

#[test]
fn requests_that_name_no_client_share_the_slots_of_one() {
    let slots = ClientSlots::new(1);
    let _unknown = slots.take(ClientAddress::Unknown).unwrap();
    assert!(slots.take(ClientAddress::Unknown).is_none());
    assert!(slots.take(client("192.0.2.1")).is_some());
}

#[test]
fn a_client_without_a_slot_takes_no_memory() {
    let slots = ClientSlots::new(2);
    let first = slots.take(client("192.0.2.1")).unwrap();
    let second = slots.take(client("192.0.2.1")).unwrap();
    drop(first);
    assert_eq!(lock(&slots.held_slots).len(), 1);
    drop(second);
    assert_eq!(lock(&slots.held_slots).len(), 0);
}
