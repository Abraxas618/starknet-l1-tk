use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use proptest::prelude::*;
use starknet_pq_ledger_core::transaction::{MAX_RECIPIENTS, check_recipients};
use starknet_pq_ledger_core::{Address, Digest, Nonce, Transfer, Transfers, TxHash};

use crate::{MAX_QUEUED, PAYOUT, PAYOUT_INTERVAL_SECS, PayoutQueue, PayoutRefusal, PayoutState};

const DAY_SECS: u64 = PAYOUT_INTERVAL_SECS;
const NONCE: Nonce = Nonce(7);

/// Addresses order as their numbers do.
fn address(number: u16) -> Address {
    let mut bytes = [0; 32];
    bytes[..2].copy_from_slice(&number.to_be_bytes());
    Address::from(bytes)
}

fn addresses(numbers: impl IntoIterator<Item = u16>) -> Vec<Address> {
    numbers.into_iter().map(address).collect()
}

fn faucet() -> Address {
    address(0)
}

fn tx_hash(byte: u8) -> TxHash {
    TxHash(Digest([byte; 32]))
}

fn sent(byte: u8) -> PayoutState {
    PayoutState::Sent {
        tx_hash: tx_hash(byte),
        nonce: NONCE,
    }
}

fn included(byte: u8) -> PayoutState {
    PayoutState::Included {
        tx_hash: tx_hash(byte),
        nonce: NONCE,
    }
}

/// A queue holding a payout for each of `numbers`, all asked for at time zero.
fn queue_of(numbers: impl IntoIterator<Item = u16>) -> PayoutQueue {
    let mut queue = PayoutQueue::new(faucet());
    for address in addresses(numbers) {
        assert_eq!(queue.request(address, 0), Ok(PayoutState::Queued));
    }
    queue
}

#[test]
fn the_faucets_own_address_is_refused() {
    let mut queue = PayoutQueue::new(faucet());

    assert_eq!(
        queue.request(faucet(), 0),
        Err(PayoutRefusal::FaucetAddress)
    );
    assert_eq!(queue.state(&faucet()), None);
    assert_eq!(queue.next_batch(), Vec::new());
}

#[test]
fn a_second_request_within_a_day_answers_the_first() {
    let mut queue = queue_of([1]);
    let batch = addresses([1]);
    queue.mark_sent(&batch, tx_hash(1), NONCE);
    queue.mark_included(tx_hash(1));

    assert_eq!(queue.request(address(1), DAY_SECS - 1), Ok(included(1)));
    assert_eq!(
        queue.current_state(&address(1), DAY_SECS - 1),
        Some(included(1))
    );
    assert_eq!(queue.next_batch(), Vec::new());

    assert_eq!(queue.current_state(&address(1), DAY_SECS), None);
    assert_eq!(queue.request(address(1), DAY_SECS), Ok(PayoutState::Queued));
    assert_eq!(queue.next_batch(), batch);
}

#[test]
fn an_unfinished_payout_is_not_queued_again_however_old() {
    let mut queue = queue_of([1]);

    assert_eq!(
        queue.request(address(1), 3 * DAY_SECS),
        Ok(PayoutState::Queued)
    );
    assert_eq!(queue.next_batch(), addresses([1]));

    queue.mark_sent(&addresses([1]), tx_hash(1), NONCE);

    assert_eq!(queue.request(address(1), 3 * DAY_SECS), Ok(sent(1)));
    assert_eq!(queue.next_batch(), Vec::new());
}

#[test]
fn a_time_before_the_request_counts_as_recent() {
    let mut queue = PayoutQueue::new(faucet());
    assert_eq!(
        queue.request(address(1), 2 * DAY_SECS),
        Ok(PayoutState::Queued)
    );
    queue.mark_sent(&addresses([1]), tx_hash(1), NONCE);
    queue.mark_included(tx_hash(1));

    assert_eq!(queue.request(address(1), 0), Ok(included(1)));
    assert_eq!(queue.next_batch(), Vec::new());
}

#[test]
fn an_accepted_request_drops_the_included_payouts_a_day_old() {
    let mut queue = queue_of([1, 2, 3]);
    queue.mark_sent(&addresses([1]), tx_hash(1), NONCE);
    queue.mark_sent(&addresses([2]), tx_hash(2), NONCE);
    queue.mark_included(tx_hash(1));

    assert_eq!(queue.request(address(4), DAY_SECS), Ok(PayoutState::Queued));

    assert_eq!(queue.state(&address(1)), None);
    assert_eq!(queue.state(&address(2)), Some(sent(2)));
    assert_eq!(queue.state(&address(3)), Some(PayoutState::Queued));
}

#[test]
fn a_batch_is_the_oldest_sixteen_in_ascending_order() {
    let queue = queue_of((1..=17).rev());

    assert_eq!(queue.next_batch(), addresses(2..=17));
    // The batch stays queued until it is marked sent.
    assert_eq!(queue.next_batch(), addresses(2..=17));
    assert_eq!(queue.state(&address(17)), Some(PayoutState::Queued));
}

#[test]
fn the_thousandth_address_is_queued_and_the_next_refused() {
    let last_number = u16::try_from(MAX_QUEUED).unwrap() + 1;
    let mut queue = queue_of([1]);
    queue.mark_sent(&addresses([1]), tx_hash(1), NONCE);
    queue.mark_included(tx_hash(1));
    // A payout no longer waiting does not count against the bound.
    for number in 2..=last_number {
        assert_eq!(queue.request(address(number), 0), Ok(PayoutState::Queued));
    }
    let batch = queue.next_batch();

    // Neither a new address nor one whose payout is a day old: a refusal drops nothing.
    for number in [last_number + 1, 1] {
        assert_eq!(
            queue.request(address(number), DAY_SECS),
            Err(PayoutRefusal::QueueFull)
        );
    }
    assert_eq!(queue.state(&address(last_number + 1)), None);
    assert_eq!(queue.state(&address(1)), Some(included(1)));
    assert_eq!(queue.next_batch(), batch);

    // An address with a payout is answered all the same.
    assert_eq!(
        queue.request(address(last_number), DAY_SECS),
        Ok(PayoutState::Queued)
    );
}

#[test]
fn requeued_payouts_go_first() {
    let mut queue = queue_of(101..=120);
    let batch = queue.next_batch();
    queue.mark_sent(&batch, tx_hash(1), NONCE);
    assert_eq!(queue.next_batch(), addresses(117..=120));

    queue.requeue(tx_hash(1));

    assert_eq!(queue.next_batch(), batch);
    assert_eq!(queue.queued_addresses, addresses(101..=120));
    assert_eq!(queue.state(&address(101)), Some(PayoutState::Queued));
}

#[test]
fn a_full_queue_takes_back_requeued_payouts() {
    let last_number = u16::try_from(MAX_QUEUED).unwrap();
    let mut queue = queue_of(1..=last_number);
    let batch = queue.next_batch();
    queue.mark_sent(&batch, tx_hash(1), NONCE);
    for number in (last_number + 1..).take(batch.len()) {
        assert_eq!(queue.request(address(number), 0), Ok(PayoutState::Queued));
    }

    queue.requeue(tx_hash(1));

    assert_eq!(queue.next_batch(), batch);
    assert_eq!(queue.queued_addresses.len(), MAX_QUEUED + batch.len());
}

#[test]
fn a_reorg_sends_an_included_payout_again() {
    let mut queue = queue_of([1]);
    queue.mark_sent(&addresses([1]), tx_hash(1), NONCE);

    for _ in 0..2 {
        queue.mark_included(tx_hash(1));
        assert_eq!(queue.state(&address(1)), Some(included(1)));
    }
    for _ in 0..2 {
        queue.mark_reverted(tx_hash(1));
        assert_eq!(queue.state(&address(1)), Some(sent(1)));
    }

    queue.mark_included(tx_hash(1));
    for _ in 0..2 {
        queue.requeue(tx_hash(1));
        assert_eq!(queue.state(&address(1)), Some(PayoutState::Queued));
        assert_eq!(queue.queued_addresses, addresses([1]));
    }
}

#[test]
fn an_old_transaction_leaves_a_newer_payout_as_it_is() {
    let mut queue = queue_of([1]);
    queue.mark_sent(&addresses([1]), tx_hash(1), NONCE);
    queue.mark_included(tx_hash(1));
    // Included a day late: the next request drops it and queues anew.
    assert_eq!(queue.request(address(1), DAY_SECS), Ok(PayoutState::Queued));
    queue.mark_sent(&addresses([1]), tx_hash(2), NONCE);

    queue.requeue(tx_hash(1));
    assert_eq!(queue.state(&address(1)), Some(sent(2)));
    queue.mark_reverted(tx_hash(1));
    queue.mark_included(tx_hash(1));
    assert_eq!(queue.state(&address(1)), Some(sent(2)));
    assert_eq!(queue.next_batch(), Vec::new());

    queue.mark_included(tx_hash(2));
    queue.mark_reverted(tx_hash(1));
    assert_eq!(queue.state(&address(1)), Some(included(2)));
}

#[test]
#[should_panic(expected = "a new transaction carries queued payouts alone")]
fn sending_an_address_without_a_payout_panics() {
    queue_of([1]).mark_sent(&addresses([2]), tx_hash(1), NONCE);
}

#[test]
fn a_batch_with_a_sent_payout_is_refused_whole() {
    let mut queue = queue_of([1, 2]);
    queue.mark_sent(&addresses([2]), tx_hash(1), NONCE);

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        queue.mark_sent(&addresses([1, 2]), tx_hash(2), NONCE);
    }));

    assert!(outcome.is_err());
    assert_eq!(queue.state(&address(1)), Some(PayoutState::Queued));
    assert_eq!(queue.state(&address(2)), Some(sent(1)));
    assert_eq!(queue.next_batch(), addresses([1]));
}

/// One thing the server or the payer does.
#[derive(Clone, Debug)]
enum Step {
    Request(u16),
    /// The clock moves, at times backwards.
    Wait(i64),
    Send,
    /// The chain has the chosen transaction, however old.
    Include(prop::sample::Index),
    /// A reorg takes the chosen transaction off the chain.
    Revert(prop::sample::Index),
    /// The chosen transaction is given up.
    Requeue(prop::sample::Index),
}

fn step() -> impl Strategy<Value = Step> {
    let day = i64::try_from(DAY_SECS).unwrap();
    prop_oneof![
        // Few addresses, the faucet's among them: they repeat, and more than a batch wait.
        8 => (0..40_u16).prop_map(Step::Request),
        1 => (-day / 2..2 * day).prop_map(Step::Wait),
        2 => Just(Step::Send),
        1 => any::<prop::sample::Index>().prop_map(Step::Include),
        1 => any::<prop::sample::Index>().prop_map(Step::Revert),
        1 => any::<prop::sample::Index>().prop_map(Step::Requeue),
    ]
}

fn states(queue: &PayoutQueue) -> HashMap<Address, PayoutState> {
    queue
        .payouts
        .iter()
        .map(|(&address, payout)| (address, payout.state))
        .collect()
}

proptest! {
    #[test]
    fn no_sequence_batches_an_address_in_flight_or_changes_another_transactions_payout(
        steps in prop::collection::vec(step(), 0..400)
    ) {
        let mut queue = PayoutQueue::new(faucet());
        let mut now_secs = 2 * DAY_SECS;
        let mut requested_at = HashMap::new();
        let mut transactions = Vec::new();
        // The addresses of sent payouts, by what each step should do.
        let mut in_flight = HashSet::new();
        let mut num_sent = 0_u8;
        for step in steps {
            match step {
                Step::Request(number) => {
                    let address = address(number);
                    let state_before = queue.state(&address);
                    let answer = queue.request(address, now_secs);
                    if address == faucet() {
                        prop_assert_eq!(answer, Err(PayoutRefusal::FaucetAddress));
                    } else if let Some(state) = state_before
                        && !(matches!(state, PayoutState::Included { .. })
                            && now_secs >= requested_at[&address] + DAY_SECS)
                    {
                        prop_assert_eq!(answer, Ok(state));
                    } else {
                        prop_assert_eq!(answer, Ok(PayoutState::Queued));
                        requested_at.insert(address, now_secs);
                    }
                }
                Step::Wait(secs) => now_secs = now_secs.saturating_add_signed(secs),
                Step::Send => {
                    let batch = queue.next_batch();
                    if !batch.is_empty() {
                        num_sent = num_sent.wrapping_add(1);
                        queue.mark_sent(&batch, tx_hash(num_sent), NONCE);
                        in_flight.extend(batch.iter().copied());
                        transactions.push(tx_hash(num_sent));
                    }
                }
                Step::Include(index) | Step::Revert(index) | Step::Requeue(index)
                    if !transactions.is_empty() =>
                {
                    let chosen_hash = transactions[index.index(transactions.len())];
                    let mut expected_states = states(&queue);
                    // Only the payouts the transaction still carries may change.
                    for (&address, state) in &mut expected_states {
                        *state = match (&step, *state) {
                            (Step::Include(_), PayoutState::Sent { tx_hash, nonce })
                                if tx_hash == chosen_hash =>
                            {
                                in_flight.remove(&address);
                                PayoutState::Included { tx_hash, nonce }
                            }
                            (Step::Revert(_), PayoutState::Included { tx_hash, nonce })
                                if tx_hash == chosen_hash =>
                            {
                                in_flight.insert(address);
                                PayoutState::Sent { tx_hash, nonce }
                            }
                            (
                                Step::Requeue(_),
                                PayoutState::Sent { tx_hash, .. }
                                | PayoutState::Included { tx_hash, .. },
                            ) if tx_hash == chosen_hash => {
                                in_flight.remove(&address);
                                PayoutState::Queued
                            }
                            (_, unchanged) => unchanged,
                        };
                    }
                    match step {
                        Step::Include(_) => queue.mark_included(chosen_hash),
                        Step::Revert(_) => queue.mark_reverted(chosen_hash),
                        _ => queue.requeue(chosen_hash),
                    }
                    prop_assert_eq!(states(&queue), expected_states);
                }
                Step::Include(_) | Step::Revert(_) | Step::Requeue(_) => {}
            }

            // The queue holds each waiting address once, and no other.
            let distinct_queued: HashSet<Address> = queue.queued_addresses.iter().copied().collect();
            prop_assert_eq!(distinct_queued.len(), queue.queued_addresses.len());
            let queued_payouts: HashSet<Address> = queue
                .payouts
                .iter()
                .filter(|(_, payout)| payout.state == PayoutState::Queued)
                .map(|(address, _)| *address)
                .collect();
            prop_assert_eq!(distinct_queued, queued_payouts);

            let batch = queue.next_batch();
            prop_assert_eq!(batch.len(), queue.queued_addresses.len().min(MAX_RECIPIENTS));
            // No address is batched again while its payout is in flight.
            prop_assert!(batch.iter().all(|address| !in_flight.contains(address)));
            let transfers = batch
                .iter()
                .map(|&recipient| Transfer { recipient, amount: PAYOUT })
                .collect();
            prop_assert_eq!(
                check_recipients(faucet(), &Transfers::new(transfers).unwrap()),
                Ok(())
            );
        }
    }
}
