use super::*;

#[test]
fn dialed_peer_is_asked_once_and_never_answered() {
    let mut exchange = AddressExchange::new(Direction::Outbound, Instant::now());
    assert!(exchange.take_question());
    assert!(!exchange.take_question());
    assert!(!exchange.take_answer());
}

#[test]
fn peer_that_dialed_is_answered_once_and_never_asked() {
    let mut exchange = AddressExchange::new(Direction::Inbound, Instant::now());
    assert!(exchange.take_answer());
    assert!(!exchange.take_answer());
    assert!(!exchange.take_question());
}

#[test]
fn peer_that_was_not_asked_may_tell_one_address() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Inbound, connected_at);
    assert_eq!(exchange.take_addresses(3, connected_at), 1);
    assert_eq!(exchange.take_addresses(3, connected_at), 0);
}

#[test]
fn asked_peer_may_answer_with_the_most_addresses_and_one() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Outbound, connected_at);
    assert!(exchange.take_question());
    assert_eq!(
        exchange.take_addresses(MAX_ADDRESSES_PER_MESSAGE, connected_at),
        MAX_ADDRESSES_PER_MESSAGE
    );
    assert_eq!(exchange.take_addresses(2, connected_at), 1);
    assert_eq!(exchange.take_addresses(2, connected_at), 0);
}

#[test]
fn allowance_grows_by_an_address_each_interval() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Inbound, connected_at);
    assert_eq!(exchange.take_addresses(1, connected_at), 1);
    let just_short = connected_at + ADDRESS_ALLOWANCE_INTERVAL - Duration::from_millis(1);
    assert_eq!(exchange.take_addresses(1, just_short), 0);
    assert_eq!(
        exchange.take_addresses(1, connected_at + ADDRESS_ALLOWANCE_INTERVAL),
        1
    );
    assert_eq!(
        exchange.take_addresses(5, connected_at + 4 * ADDRESS_ALLOWANCE_INTERVAL),
        3
    );
}

/// A call within an interval does not start the interval over.
#[test]
fn part_of_an_interval_counts_toward_the_next_address() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Inbound, connected_at);
    assert_eq!(exchange.take_addresses(1, connected_at), 1);
    for millis in [3_000, 6_000, 9_999] {
        assert_eq!(
            exchange.take_addresses(1, connected_at + Duration::from_millis(millis)),
            0
        );
    }
    assert_eq!(
        exchange.take_addresses(1, connected_at + Duration::from_millis(10_000)),
        1
    );
}

/// An address taken half way through an interval leaves that half counted: the next address
/// is allowed at the end of the interval, not a whole interval after the one taken.
#[test]
fn part_of_an_interval_is_kept_when_an_address_is_taken_within_it() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Inbound, connected_at);
    let after = |millis| connected_at + Duration::from_millis(millis);
    assert_eq!(exchange.take_addresses(1, connected_at), 1);
    assert_eq!(exchange.take_addresses(1, after(15_000)), 1);
    assert_eq!(exchange.take_addresses(1, after(19_999)), 0);
    assert_eq!(exchange.take_addresses(1, after(20_000)), 1);
}

#[test]
fn allowance_stops_growing_at_the_most_addresses_of_a_message() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Inbound, connected_at);
    let much_later = connected_at + 5_000 * ADDRESS_ALLOWANCE_INTERVAL;
    assert_eq!(
        exchange.take_addresses(MAX_ADDRESS_ALLOWANCE + 1, much_later),
        MAX_ADDRESS_ALLOWANCE
    );
    assert_eq!(exchange.take_addresses(1, much_later), 0);
}

/// The allowance of an asked peer is over the cap until it answers: time adds nothing to it
/// and takes nothing from it.
#[test]
fn time_leaves_an_allowance_over_the_cap_as_it_is() {
    let connected_at = Instant::now();
    let mut exchange = AddressExchange::new(Direction::Outbound, connected_at);
    assert!(exchange.take_question());
    let later = connected_at + 7 * ADDRESS_ALLOWANCE_INTERVAL;
    assert_eq!(
        exchange.take_addresses(MAX_ADDRESSES_PER_MESSAGE + 5, later),
        MAX_ADDRESSES_PER_MESSAGE + 1
    );
}

#[test]
fn clock_that_reads_earlier_adds_nothing() {
    let connected_at = Instant::now() + Duration::from_secs(60);
    let mut exchange = AddressExchange::new(Direction::Inbound, connected_at);
    assert_eq!(
        exchange.take_addresses(2, connected_at - Duration::from_secs(60)),
        1
    );
    assert_eq!(
        exchange.take_addresses(2, connected_at + ADDRESS_ALLOWANCE_INTERVAL),
        1
    );
}
