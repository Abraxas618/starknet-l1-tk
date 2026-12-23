use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use proptest::prelude::*;

use crate::address_book::{
    AddressBook, AddressReport, AttemptOutcome, BUCKET_SLOTS, DAY_SECS, Entry, GoodOutcome,
    HORIZON_SECS, HOUR_SECS, MAX_NEW_BUCKETS_PER_ADDRESS, MIN_FAIL_SECS,
    NEW_BUCKETS_PER_SOURCE_GROUP, NUM_NEW_BUCKETS, NUM_TRIED_BUCKETS, Placement,
    TRIED_BUCKETS_PER_GROUP,
};
use crate::address_policy::AddressPolicy;
use crate::book_key::BookKey;
use crate::peer_address::PeerAddress;

/// The clock of the tests, far enough from the epoch that no time before it underflows.
const NOW: u64 = 1_800_000_000;
/// A `random` that grants every extra bucket.
const GRANTS: u64 = 0;
/// A `random` that grants no extra bucket.
const DENIES: u64 = 1;

#[test]
fn tables_have_bitcoin_core_dimensions() {
    let book = book();
    assert_eq!(book.new_slots.len(), 1_024 * 64);
    assert_eq!(book.tried_slots.len(), 256 * 64);
    assert_eq!(
        (NUM_NEW_BUCKETS, NUM_TRIED_BUCKETS, BUCKET_SLOTS),
        (1_024, 256, 64)
    );
}

#[test]
fn adds_reported_address_to_new_table() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    assert!(book.contains(peer));
    assert_eq!((book.num_new(), book.num_tried()), (1, 0));
    assert_eq!(new_slot_indexes(&book, peer).len(), 1);
    assert_consistent(&book);
}

#[test]
fn refuses_address_the_policy_refuses() {
    let mut book = book();
    let private_address = address("10.0.0.1:9000");
    assert!(!add_from(&mut book, private_address, source(1)));
    assert!(!book.contains(private_address));
    assert_eq!(book.num_new(), 0);
}

#[test]
fn private_network_book_takes_loopback_addresses() {
    let mut book = AddressBook::new(BookKey::new([7; 32]), AddressPolicy::PrivateNetwork);
    let first = address("127.0.0.1:9000");
    let second = address("127.0.0.1:9001");
    assert!(add_from(&mut book, first, second));
    assert!(add_from(&mut book, second, first));
    assert_eq!(book.num_new(), 2);
    assert_consistent(&book);
}

#[test]
fn ages_relayed_address_by_the_time_penalty() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW,
            source: source(1),
            time_penalty_secs: 2 * HOUR_SECS
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, peer).last_seen, NOW - 2 * HOUR_SECS);
}

#[test]
fn does_not_age_address_that_reports_itself() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW,
            source: peer,
            time_penalty_secs: 2 * HOUR_SECS
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, peer).last_seen, NOW);
}

#[test]
fn penalty_larger_than_the_time_ages_to_the_epoch() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: 100,
            source: source(1),
            time_penalty_secs: 101
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, peer).last_seen, 0);
}

#[test]
fn same_source_reporting_again_takes_no_slot() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    let slots_before = new_slot_indexes(&book, peer);
    // More than an hour fresher, so the stored time moves to the report's, which is then no
    // later than the stored time.
    assert!(!book.add(
        AddressReport {
            address: peer,
            last_seen: NOW,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert_eq!(new_slot_indexes(&book, peer), slots_before);
    assert_eq!(entry(&book, peer).last_seen, NOW);
    assert_consistent(&book);
}

/// A terrible address reported onto the slot it holds is no occupant to replace: it keeps
/// its slot and what the book knows of it.
#[test]
fn terrible_address_reported_onto_its_own_slot_keeps_its_history() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    let stale_last_seen = NOW - HORIZON_SECS - DAY_SECS;
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: stale_last_seen,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW - HOUR_SECS,
        GRANTS
    ));
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW - HOUR_SECS);
    let before = entry(&book, peer).clone();
    assert!(before.is_terrible(NOW));
    assert_eq!(before.num_attempts, 1);
    // A second later than the stored time: past the freshness check, too little to move the
    // stored time, and onto the same slot, since the source is the same.
    assert!(!book.add(
        AddressReport {
            address: peer,
            last_seen: stale_last_seen + 1,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert_eq!(*entry(&book, peer), before);
    assert_consistent(&book);
}

#[test]
fn report_seen_more_than_ten_minutes_ahead_counts_as_five_days_old() {
    let mut book = book();
    let believed_peer = in_group(1, 0, 1);
    let unbelieved_peer = in_group(1, 0, 2);
    assert!(book.add(
        AddressReport {
            address: believed_peer,
            last_seen: NOW + 600,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, believed_peer).last_seen, NOW + 600);
    assert!(book.add(
        AddressReport {
            address: unbelieved_peer,
            last_seen: NOW + 601,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, unbelieved_peer).last_seen, NOW - 5 * DAY_SECS);
    // The time penalty comes off the age the report is given.
    let relayed_peer = in_group(1, 0, 3);
    assert!(book.add(
        AddressReport {
            address: relayed_peer,
            last_seen: u64::MAX,
            source: source(1),
            time_penalty_secs: HOUR_SECS
        },
        NOW,
        GRANTS
    ));
    assert_eq!(
        entry(&book, relayed_peer).last_seen,
        NOW - 5 * DAY_SECS - HOUR_SECS
    );
}

/// Freshness is judged on the time as reported: a relayed report as late as the first, which
/// the penalty aged in the book, is one more source of the address.
#[test]
fn relayed_report_as_late_as_the_first_adds_a_bucket_from_another_source() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW,
            source: source(1),
            time_penalty_secs: HOUR_SECS
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, peer).last_seen, NOW - HOUR_SECS);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW,
            source: source(2),
            time_penalty_secs: HOUR_SECS
        },
        NOW,
        GRANTS
    ));
    assert_eq!(new_slot_indexes(&book, peer).len(), 2);
    assert_eq!(entry(&book, peer).last_seen, NOW - HOUR_SECS);
    assert_consistent(&book);
}

#[test]
fn report_no_fresher_than_the_stored_time_takes_no_slot() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    assert!(!add_from(&mut book, peer, source(2)));
    assert_eq!(new_slot_indexes(&book, peer).len(), 1);
}

/// The stored time moves only when a report is more than an hour fresher, for an address
/// reported as seen within a day.
#[test]
fn stored_time_follows_recent_reports_in_steps_of_an_hour() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    let stored_last_seen = NOW - 2 * HOUR_SECS;
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        DENIES
    ));
    book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen + HOUR_SECS,
            source: source(1),
            time_penalty_secs: 0,
        },
        NOW,
        DENIES,
    );
    assert_eq!(entry(&book, peer).last_seen, stored_last_seen);
    book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen + HOUR_SECS + 1,
            source: source(1),
            time_penalty_secs: 0,
        },
        NOW,
        DENIES,
    );
    assert_eq!(
        entry(&book, peer).last_seen,
        stored_last_seen + HOUR_SECS + 1
    );
}

/// For an address reported as seen a day ago or more, the step is a day.
#[test]
fn stored_time_follows_old_reports_in_steps_of_a_day() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    let stored_last_seen = NOW - 3 * DAY_SECS;
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        DENIES
    ));
    book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen + DAY_SECS,
            source: source(1),
            time_penalty_secs: 0,
        },
        NOW,
        DENIES,
    );
    assert_eq!(entry(&book, peer).last_seen, stored_last_seen);
    book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen + DAY_SECS + 1,
            source: source(1),
            time_penalty_secs: 0,
        },
        NOW,
        DENIES,
    );
    assert_eq!(
        entry(&book, peer).last_seen,
        stored_last_seen + DAY_SECS + 1
    );
}

/// A report seen exactly a day ago is an old one: its step is a day, not an hour.
#[test]
fn report_seen_exactly_a_day_ago_moves_the_stored_time_by_the_step_of_a_day() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    let stored_last_seen = NOW - DAY_SECS - 2 * HOUR_SECS;
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: stored_last_seen,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        DENIES
    ));
    // Two hours fresher: more than the step of an hour, less than the step of a day.
    book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS,
            source: source(1),
            time_penalty_secs: 0,
        },
        NOW,
        DENIES,
    );
    assert_eq!(entry(&book, peer).last_seen, stored_last_seen);
    // A second less than a day ago, the step is an hour.
    book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS + 1,
            source: source(1),
            time_penalty_secs: 0,
        },
        NOW,
        DENIES,
    );
    assert_eq!(entry(&book, peer).last_seen, NOW - DAY_SECS + 1);
}

#[test]
fn another_source_adds_a_bucket_when_the_draw_grants_it() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    // One bucket held: the draw must be even.
    assert!(!book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS + 1,
            source: source(2),
            time_penalty_secs: 0
        },
        NOW,
        1
    ));
    assert_eq!(new_slot_indexes(&book, peer).len(), 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS + 2,
            source: source(2),
            time_penalty_secs: 0
        },
        NOW,
        2
    ));
    assert_eq!(new_slot_indexes(&book, peer).len(), 2);
    // Two buckets held: the draw must be a multiple of four.
    assert!(!book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS + 3,
            source: source(3),
            time_penalty_secs: 0
        },
        NOW,
        2
    ));
    assert_eq!(new_slot_indexes(&book, peer).len(), 2);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS + 4,
            source: source(3),
            time_penalty_secs: 0
        },
        NOW,
        4
    ));
    assert_eq!(new_slot_indexes(&book, peer).len(), 3);
    assert_consistent(&book);
}

#[test]
fn address_holds_at_most_eight_new_buckets() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    let mut num_granted = 0;
    for group in 0..=255 {
        if book.add(
            AddressReport {
                address: peer,
                // Each report a second fresher than the one before.
                last_seen: NOW - DAY_SECS + 1 + u64::from(group),
                source: source(group),
                time_penalty_secs: 0,
            },
            NOW,
            GRANTS,
        ) {
            num_granted += 1;
        }
    }
    assert_eq!(num_granted, MAX_NEW_BUCKETS_PER_ADDRESS);
    assert_eq!(new_slot_indexes(&book, peer).len(), 8);
    assert_consistent(&book);
}

#[test]
fn occupant_that_is_not_terrible_keeps_its_slot() {
    let mut book = book();
    let (occupant, newcomer) = new_slot_collision(&book, source(1));
    assert!(add_from(&mut book, occupant, source(1)));
    assert!(!add_from(&mut book, newcomer, source(1)));
    assert!(book.contains(occupant));
    assert!(!book.contains(newcomer));
    assert_eq!(book.num_new(), 1);
    assert_consistent(&book);
}

#[test]
fn terrible_occupant_gives_its_slot_and_is_forgotten() {
    let mut book = book();
    let (occupant, newcomer) = new_slot_collision(&book, source(1));
    // Not seen for longer than the horizon.
    assert!(book.add(
        AddressReport {
            address: occupant,
            last_seen: NOW - HORIZON_SECS - 1,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert!(add_from(&mut book, newcomer, source(1)));
    assert!(!book.contains(occupant));
    assert!(book.contains(newcomer));
    assert_eq!(book.num_new(), 1);
    assert_consistent(&book);
}

#[test]
fn occupant_with_another_bucket_gives_one_to_an_address_with_none() {
    let mut book = book();
    let (occupant, newcomer) = new_slot_collision(&book, source(1));
    assert!(book.add(
        AddressReport {
            address: occupant,
            last_seen: NOW - DAY_SECS,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    // A second bucket for the occupant, from the first source that gives it another one.
    let second_source = (2..=255)
        .map(source)
        .find(|candidate| {
            book.new_slot_index(occupant, book.policy.group(*candidate)) / BUCKET_SLOTS
                != new_slot_indexes(&book, occupant)[0] / BUCKET_SLOTS
        })
        .unwrap();
    assert!(book.add(
        AddressReport {
            address: occupant,
            last_seen: NOW - DAY_SECS + 1,
            source: second_source,
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert_eq!(new_slot_indexes(&book, occupant).len(), 2);

    assert!(add_from(&mut book, newcomer, source(1)));
    assert_eq!(new_slot_indexes(&book, occupant).len(), 1);
    assert!(book.contains(newcomer));
    assert_eq!(book.num_new(), 2);
    assert_consistent(&book);
}

#[test]
fn mark_good_moves_address_to_tried_table() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    let new_slots = new_slot_indexes(&book, peer);
    assert_eq!(book.mark_good(peer, NOW + 5), GoodOutcome::MovedToTried);
    assert_eq!((book.num_new(), book.num_tried()), (0, 1));
    assert_eq!(book.new_slots[new_slots[0]], None);
    let moved_entry = entry(&book, peer);
    assert_eq!(moved_entry.placement, Placement::Tried);
    assert_eq!(moved_entry.last_success, Some(NOW + 5));
    assert_eq!(moved_entry.last_try, Some(NOW + 5));
    // A connection does not refresh the time a node tells its peers.
    assert_eq!(moved_entry.last_seen, NOW);
    assert_consistent(&book);
}

#[test]
fn mark_good_of_unknown_address_changes_nothing() {
    let mut book = book();
    assert_eq!(book.mark_good(in_group(1, 0, 1), NOW), GoodOutcome::Unknown);
    assert_eq!((book.num_new(), book.num_tried()), (0, 0));
}

#[test]
fn mark_good_of_tried_address_keeps_it_and_records_the_success() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    assert_eq!(book.mark_good(peer, NOW), GoodOutcome::MovedToTried);
    assert_eq!(book.mark_good(peer, NOW + 9), GoodOutcome::AlreadyTried);
    assert_eq!(entry(&book, peer).last_success, Some(NOW + 9));
    assert_eq!(book.num_tried(), 1);
    assert_consistent(&book);
}

#[test]
fn mark_good_leaves_address_in_new_table_when_its_tried_slot_is_taken() {
    let mut book = book();
    let (occupant, newcomer) = tried_slot_collision(&book);
    assert!(add_from(&mut book, occupant, source(1)));
    assert!(add_from(&mut book, newcomer, source(2)));
    assert_eq!(book.mark_good(occupant, NOW), GoodOutcome::MovedToTried);
    assert_eq!(
        book.mark_good(newcomer, NOW + 1),
        GoodOutcome::TriedSlotTaken { occupant }
    );
    assert_eq!(new_slot_indexes(&book, newcomer).len(), 1);
    assert_eq!(entry(&book, newcomer).last_success, Some(NOW + 1));
    assert_eq!((book.num_new(), book.num_tried()), (1, 1));
    assert_consistent(&book);
}

#[test]
fn tried_address_takes_no_slot_of_the_new_table() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(book.add(
        AddressReport {
            address: peer,
            last_seen: NOW - DAY_SECS,
            source: source(1),
            time_penalty_secs: 0
        },
        NOW,
        GRANTS
    ));
    assert_eq!(book.mark_good(peer, NOW), GoodOutcome::MovedToTried);
    // Later than the stored time, which the penalty keeps behind it: the report is fresh,
    // and is refused for the table the address is in.
    assert!(!book.add(
        AddressReport {
            address: peer,
            last_seen: NOW,
            source: source(2),
            time_penalty_secs: 2 * HOUR_SECS
        },
        NOW,
        GRANTS
    ));
    assert_eq!(entry(&book, peer).last_seen, NOW - 2 * HOUR_SECS);
    assert_eq!((book.num_new(), book.num_tried()), (0, 1));
    assert_consistent(&book);
}

#[test]
fn mark_attempt_counts_one_failure_until_a_connection_works() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    let other = in_group(2, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    assert!(add_from(&mut book, other, source(1)));

    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 1);
    assert_eq!(entry(&book, peer).num_attempts, 1);
    // No connection worked since: the node may be offline, so this one does not count.
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 2);
    assert_eq!(entry(&book, peer).num_attempts, 1);
    assert_eq!(entry(&book, peer).last_try, Some(NOW + 2));

    assert_eq!(book.mark_good(other, NOW + 3), GoodOutcome::MovedToTried);
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 4);
    assert_eq!(entry(&book, peer).num_attempts, 2);
}

/// A connection that worked to an address the book does not hold still shows the node is
/// online, so the next failed attempt counts.
#[test]
fn mark_good_of_unknown_address_lets_a_failed_attempt_count_again() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 1);
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 2);
    assert_eq!(entry(&book, peer).num_attempts, 1);
    assert_eq!(
        book.mark_good(in_group(2, 0, 1), NOW + 3),
        GoodOutcome::Unknown
    );
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 4);
    assert_eq!(entry(&book, peer).num_attempts, 2);
}

/// A failed attempt counted in the second of a connection that worked stands for those after
/// it, and the next second's connection lets one count again.
#[test]
fn failed_attempt_counted_in_the_second_of_a_success_stands_for_later_ones() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW);
    assert_eq!(book.mark_good(in_group(2, 0, 1), NOW), GoodOutcome::Unknown);
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW);
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 1);
    assert_eq!(entry(&book, peer).num_attempts, 1);
    assert_eq!(
        book.mark_good(in_group(2, 0, 1), NOW + 1),
        GoodOutcome::Unknown
    );
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 2);
    assert_eq!(entry(&book, peer).num_attempts, 2);
}

#[test]
fn mark_attempt_of_unknown_address_changes_nothing() {
    let mut book = book();
    book.mark_attempt(in_group(1, 0, 1), AttemptOutcome::Failed, NOW);
    assert_eq!((book.num_new(), book.num_tried()), (0, 0));
    assert!(!book.contains(in_group(1, 0, 1)));
}

#[test]
fn mark_attempt_that_does_not_count_records_the_try_alone() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    book.mark_attempt(peer, AttemptOutcome::Inconclusive, NOW + 1);
    assert_eq!(entry(&book, peer).num_attempts, 0);
    assert_eq!(entry(&book, peer).last_try, Some(NOW + 1));
    assert_eq!(entry(&book, peer).last_counted_attempt, None);
}

#[test]
fn mark_good_forgets_failed_attempts() {
    let mut book = book();
    let peer = in_group(1, 0, 1);
    assert!(add_from(&mut book, peer, source(1)));
    book.mark_attempt(peer, AttemptOutcome::Failed, NOW + 1);
    assert_eq!(book.mark_good(peer, NOW + 2), GoodOutcome::MovedToTried);
    assert_eq!(entry(&book, peer).num_attempts, 0);
}

#[test]
fn fresh_address_is_not_terrible() {
    assert!(!fresh_entry().is_terrible(NOW));
}

#[test]
fn address_seen_more_than_ten_minutes_ahead_is_terrible() {
    let mut entry = fresh_entry();
    entry.last_seen = NOW + 600;
    assert!(!entry.is_terrible(NOW));
    entry.last_seen = NOW + 601;
    assert!(entry.is_terrible(NOW));
}

#[test]
fn address_not_seen_for_more_than_thirty_days_is_terrible() {
    let mut entry = fresh_entry();
    entry.last_seen = NOW - 30 * DAY_SECS;
    assert!(!entry.is_terrible(NOW));
    entry.last_seen = NOW - 30 * DAY_SECS - 1;
    assert!(entry.is_terrible(NOW));
}

#[test]
fn address_tried_three_times_without_ever_answering_is_terrible() {
    let mut entry = fresh_entry();
    entry.num_attempts = 2;
    assert!(!entry.is_terrible(NOW));
    entry.num_attempts = 3;
    assert!(entry.is_terrible(NOW));
}

#[test]
fn address_that_failed_ten_times_since_a_success_over_a_week_ago_is_terrible() {
    let mut entry = fresh_entry();
    entry.last_success = Some(NOW - MIN_FAIL_SECS - 1);
    entry.num_attempts = 9;
    assert!(!entry.is_terrible(NOW));
    entry.num_attempts = 10;
    assert!(entry.is_terrible(NOW));
    // A success a week ago to the second is recent enough.
    entry.last_success = Some(NOW - MIN_FAIL_SECS);
    assert!(!entry.is_terrible(NOW));
}

#[test]
fn address_tried_in_the_last_minute_is_never_terrible() {
    let mut entry = fresh_entry();
    entry.num_attempts = 3;
    entry.last_try = Some(NOW - 60);
    assert!(!entry.is_terrible(NOW));
    entry.last_try = Some(NOW - 61);
    assert!(entry.is_terrible(NOW));
}

/// With one source group, addresses of 16,384 groups reach the buckets the source group has
/// and no other: 64 draws among the 1,024 buckets, of which some coincide under this key.
#[test]
fn one_source_group_fills_exactly_its_new_buckets() {
    let book = book();
    let source_group = book.policy.group(source(1));
    let buckets: BTreeSet<usize> = (11..=74)
        .flat_map(|first| (0..=255).map(move |second| Ipv4Addr::new(first, second, 0, 1)))
        .map(|ip| PeerAddress::new(SocketAddr::new(IpAddr::V4(ip), 9000)))
        .map(|peer| book.new_slot_index(peer, source_group) / BUCKET_SLOTS)
        .collect();
    assert_eq!(buckets.len(), 63);
}

/// The 65,024 addresses of one /16 reach every one of the 8 tried buckets the group has,
/// and no other.
#[test]
fn one_group_fills_exactly_its_8_tried_buckets() {
    let book = book();
    let buckets: BTreeSet<usize> = (0..=255)
        .flat_map(|third| (1..=254).map(move |fourth| in_group(1, third, fourth)))
        .map(|peer| book.tried_slot_index(peer) / BUCKET_SLOTS)
        .collect();
    assert_eq!(buckets.len(), 8);
}

#[test]
fn another_key_places_an_address_elsewhere() {
    let peer = in_group(1, 0, 1);
    let source_group = book().policy.group(source(1));
    assert_eq!(
        [
            book_with_key(7).new_slot_index(peer, source_group),
            book_with_key(8).new_slot_index(peer, source_group),
            book_with_key(7).tried_slot_index(peer),
            book_with_key(8).tried_slot_index(peer),
        ],
        [55_982, 43_447, 3_075, 7_097]
    );
}

proptest! {
    /// Whatever the key, the addresses one source group reports stay within 64 new buckets.
    #[test]
    fn one_source_group_reaches_at_most_64_new_buckets(key in any::<[u8; 32]>(), source_group in any::<u8>()) {
        let book = AddressBook::new(BookKey::new(key), AddressPolicy::Internet);
        let source_group = book.policy.group(source(source_group));
        let buckets: BTreeSet<usize> = (0..=255)
            .flat_map(|group| (1..=4).map(move |fourth| in_group(group, 0, fourth)))
            .map(|peer| book.new_slot_index(peer, source_group) / BUCKET_SLOTS)
            .collect();
        prop_assert!(buckets.len() <= usize::try_from(NEW_BUCKETS_PER_SOURCE_GROUP).unwrap());
        prop_assert!(buckets.iter().all(|bucket| *bucket < NUM_NEW_BUCKETS));
    }

    /// Whatever the key, the addresses of one group stay within 8 tried buckets.
    #[test]
    fn one_group_reaches_at_most_8_tried_buckets(key in any::<[u8; 32]>(), group in any::<u8>()) {
        let book = AddressBook::new(BookKey::new(key), AddressPolicy::Internet);
        let buckets: BTreeSet<usize> = (0..=255)
            .flat_map(|third| (1..=4).map(move |fourth| in_group(group, third, fourth)))
            .map(|peer| book.tried_slot_index(peer) / BUCKET_SLOTS)
            .collect();
        prop_assert!(buckets.len() <= usize::try_from(TRIED_BUCKETS_PER_GROUP).unwrap());
        prop_assert!(buckets.iter().all(|bucket| *bucket < NUM_TRIED_BUCKETS));
    }

    /// After any history the tables, the entries and the counts agree.
    #[test]
    fn book_stays_consistent(key in any::<[u8; 32]>(), steps in proptest::collection::vec(step(), 1..200)) {
        let mut book = AddressBook::new(BookKey::new(key), AddressPolicy::Internet);
        for (index, step) in steps.into_iter().enumerate() {
            let now = NOW + u64::try_from(index).unwrap();
            match step {
                Step::Add { peer: (group, fourth), source_group, age_secs, random } => {
                    book.add(AddressReport { address: in_group(group, 0, fourth), last_seen: now - age_secs, source: source(source_group), time_penalty_secs: 0 }, now, random);
                }
                Step::MarkGood { peer: (group, fourth) } => {
                    book.mark_good(in_group(group, 0, fourth), now);
                }
                Step::MarkAttempt { peer: (group, fourth), outcome } => {
                    book.mark_attempt(in_group(group, 0, fourth), outcome, now);
                }
            }
        }
        assert_consistent(&book);
    }
}

fn book_with_key(key_byte: u8) -> AddressBook {
    AddressBook::new(BookKey::new([key_byte; 32]), AddressPolicy::Internet)
}

fn book() -> AddressBook {
    book_with_key(7)
}

fn address(text: &str) -> PeerAddress {
    PeerAddress::new(text.parse().unwrap())
}

/// The routable IPv4 address `8.<group>.<third>.<fourth>`, in the group `8.<group>/16`.
fn in_group(group: u8, third: u8, fourth: u8) -> PeerAddress {
    PeerAddress::new(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(8, group, third, fourth)),
        9000,
    ))
}

/// A source in a group of its own, `9.<group>/16`.
fn source(group: u8) -> PeerAddress {
    PeerAddress::new(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(9, group, 0, 1)),
        9000,
    ))
}

fn entry(book: &AddressBook, address: PeerAddress) -> &Entry {
    book.entries.get(&address).unwrap()
}

fn new_slot_indexes(book: &AddressBook, address: PeerAddress) -> Vec<usize> {
    match &entry(book, address).placement {
        Placement::New { slot_indexes } => slot_indexes.clone(),
        Placement::Tried => panic!("{address:?} is in the tried table"),
    }
}

/// Adds `address` as seen now, reported by `source`, with no time penalty.
fn add_from(book: &mut AddressBook, address: PeerAddress, source: PeerAddress) -> bool {
    book.add(
        AddressReport {
            address,
            last_seen: NOW,
            source,
            time_penalty_secs: 0,
        },
        NOW,
        GRANTS,
    )
}

/// Two addresses of one group that one source reports into the same slot of the new table.
fn new_slot_collision(book: &AddressBook, source: PeerAddress) -> (PeerAddress, PeerAddress) {
    let source_group = book.policy.group(source);
    let mut by_slot = HashMap::new();
    for fourth in 1..=255 {
        let candidate = in_group(1, 0, fourth);
        let slot_index = book.new_slot_index(candidate, source_group);
        if let Some(first) = by_slot.insert(slot_index, candidate) {
            return (first, candidate);
        }
    }
    panic!(
        "255 addresses of one group from one source, which share a bucket of 64 slots, did not collide"
    );
}

/// Two addresses of one group with the same slot of the tried table.
fn tried_slot_collision(book: &AddressBook) -> (PeerAddress, PeerAddress) {
    let mut by_slot = HashMap::new();
    for third in 0..=255 {
        for fourth in 1..=255 {
            let candidate = in_group(1, third, fourth);
            if let Some(first) = by_slot.insert(book.tried_slot_index(candidate), candidate) {
                return (first, candidate);
            }
        }
    }
    panic!("65,280 addresses of one group, which has 512 tried slots, did not collide");
}

/// Every slot's address has an entry placed in that slot, every entry's slots hold its
/// address, and the counts are those of the entries.
fn assert_consistent(book: &AddressBook) {
    for (slot_index, slot) in book.new_slots.iter().enumerate() {
        if let Some(address) = slot {
            assert!(new_slot_indexes(book, *address).contains(&slot_index));
        }
    }
    for (slot_index, slot) in book.tried_slots.iter().enumerate() {
        if let Some(address) = slot {
            assert_eq!(entry(book, *address).placement, Placement::Tried);
            assert_eq!(book.tried_slot_index(*address), slot_index);
        }
    }
    let mut num_new = 0;
    let mut num_tried = 0;
    for (address, entry) in &book.entries {
        match &entry.placement {
            Placement::New { slot_indexes } => {
                num_new += 1;
                assert!((1..=MAX_NEW_BUCKETS_PER_ADDRESS).contains(&slot_indexes.len()));
                let buckets: BTreeSet<usize> = slot_indexes
                    .iter()
                    .map(|index| index / BUCKET_SLOTS)
                    .collect();
                assert_eq!(buckets.len(), slot_indexes.len(), "one slot a bucket");
                for slot_index in slot_indexes {
                    assert_eq!(book.new_slots[*slot_index], Some(*address));
                }
            }
            Placement::Tried => {
                num_tried += 1;
                assert_eq!(
                    book.tried_slots[book.tried_slot_index(*address)],
                    Some(*address)
                );
            }
        }
    }
    assert_eq!(book.num_tried(), num_tried);
    assert_eq!(book.num_new(), num_new);
}

fn fresh_entry() -> Entry {
    Entry {
        last_seen: NOW,
        last_try: None,
        last_counted_attempt: None,
        last_success: None,
        num_attempts: 0,
        placement: Placement::Tried,
    }
}

/// One step of a random history of a book.
#[derive(Clone, Debug)]
enum Step {
    Add {
        peer: (u8, u8),
        source_group: u8,
        age_secs: u64,
        random: u64,
    },
    MarkGood {
        peer: (u8, u8),
    },
    MarkAttempt {
        peer: (u8, u8),
        outcome: AttemptOutcome,
    },
}

fn step() -> impl Strategy<Value = Step> {
    // Few groups and few hosts, so that addresses meet in buckets and slots.
    let peer = (0..4u8, 1..40u8);
    prop_oneof![
        4 => (peer.clone(), 0..6u8, 0..40 * DAY_SECS, 0..4u64).prop_map(
            |(peer, source_group, age_secs, random)| Step::Add {
                peer,
                source_group,
                age_secs,
                random
            }
        ),
        1 => peer.clone().prop_map(|peer| Step::MarkGood { peer }),
        1 => (peer, any::<bool>()).prop_map(|(peer, failed)| Step::MarkAttempt {
            peer,
            outcome: if failed {
                AttemptOutcome::Failed
            } else {
                AttemptOutcome::Inconclusive
            },
        }),
    ]
}
