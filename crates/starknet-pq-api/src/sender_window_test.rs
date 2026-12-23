use super::*;

fn sender(index: usize) -> Address {
    let mut bytes = [0; 32];
    bytes[..8].copy_from_slice(&u64::try_from(index).unwrap().to_be_bytes());
    Address::from(bytes)
}

#[test]
fn a_sender_counts_once_until_an_hour_after_its_last_transaction() {
    let start = Instant::now();
    let mut window = SenderWindow::default();
    assert_eq!(window.num_recent(start), 0);
    window.record(sender(1), start);
    window.record(sender(2), start);
    window.record(sender(1), start + Duration::from_secs(10));
    assert_eq!(window.num_recent(start + Duration::from_secs(10)), 2);

    let before_the_end = start + SENDER_WINDOW - Duration::from_nanos(1);
    assert_eq!(window.num_recent(before_the_end), 2);
    // The second sender's hour is over; the first's runs from its later transaction.
    assert_eq!(window.num_recent(start + SENDER_WINDOW), 1);
    assert_eq!(
        window.num_recent(start + SENDER_WINDOW + Duration::from_secs(10)),
        0
    );
}

#[test]
fn a_full_window_takes_no_new_sender_until_an_old_one_leaves() {
    let start = Instant::now();
    let mut window = SenderWindow::default();
    for index in 0..MAX_RECENT_SENDERS {
        window.record(sender(index), start);
    }
    assert_eq!(window.num_recent(start), MAX_RECENT_SENDERS);
    window.record(sender(MAX_RECENT_SENDERS), start);
    assert_eq!(window.num_recent(start), MAX_RECENT_SENDERS);

    // One it holds is still brought up to date, and alone stays when the others leave.
    window.record(sender(0), start + Duration::from_secs(1));
    assert_eq!(window.num_recent(start + SENDER_WINDOW), 1);
    window.record(sender(MAX_RECENT_SENDERS), start + SENDER_WINDOW);
    assert_eq!(window.num_recent(start + SENDER_WINDOW), 2);
}
