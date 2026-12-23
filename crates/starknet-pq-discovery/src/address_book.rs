//! A node's address book, after Bitcoin Core's address manager (`addrman.cpp` at version
//! 28.0), whose constants and rules these are.
//!
//! The book has two tables. The *new* table holds addresses the node has heard of; the
//! *tried* table holds addresses it has connected to. A table is an array of buckets of
//! [`BUCKET_SLOTS`] slots, and where an address goes is a hash keyed with the node's
//! [`BookKey`]:
//!
//! - New bucket: from the group of the address and the group of the peer that reported it.
//!   The addresses one source group reports reach at most [`NEW_BUCKETS_PER_SOURCE_GROUP`]
//!   buckets.
//! - Tried bucket: from the address and its group. The addresses of one group reach at most
//!   [`TRIED_BUCKETS_PER_GROUP`] buckets.
//! - Slot: from the bucket and the address, so an address has one slot in a bucket and
//!   reporting it again changes nothing.
//!
//! An address reported by several sources is held in up to [`MAX_NEW_BUCKETS_PER_ADDRESS`]
//! new buckets. Times are seconds since the Unix epoch, and the book takes the `now` of each
//! call to be no earlier than that of the call before.

use std::collections::HashMap;
use std::mem;

use starknet_pq_primitives::{DomainTag, Encode, LedgerHash, LedgerHasher};
use zeroize::Zeroizing;

use crate::address_policy::AddressPolicy;
use crate::book_key::BookKey;
use crate::net_group::NetGroup;
use crate::peer_address::PeerAddress;

/// Buckets of the new table.
pub const NUM_NEW_BUCKETS: usize = 1 << 10;
/// Buckets of the tried table.
pub const NUM_TRIED_BUCKETS: usize = 1 << 8;
/// Slots of a bucket, in either table.
pub const BUCKET_SLOTS: usize = 1 << 6;
/// The new buckets the addresses reported by one source group are spread over.
pub const NEW_BUCKETS_PER_SOURCE_GROUP: u64 = 64;
/// The tried buckets the addresses of one group are spread over.
pub const TRIED_BUCKETS_PER_GROUP: u64 = 8;
/// The most new buckets that hold one address.
pub const MAX_NEW_BUCKETS_PER_ADDRESS: usize = 8;

const HOUR_SECS: u64 = 60 * 60;
const DAY_SECS: u64 = 24 * HOUR_SECS;
/// An address last seen more than this long ago is terrible: another address may take its
/// slot.
const HORIZON_SECS: u64 = 30 * DAY_SECS;
/// An address tried within this time is never judged terrible.
const RECENT_TRY_SECS: u64 = 60;
/// A last-seen time further ahead of the clock than this is not believed.
const MAX_SEEN_AHEAD_SECS: u64 = 10 * 60;
/// Failed attempts after which an address that never answered is terrible: another address
/// may take its slot.
const MAX_ATTEMPTS_WITHOUT_SUCCESS: u32 = 3;
/// Failed attempts in a row after which an address is terrible, if its last success is more
/// than [`MIN_FAIL_SECS`] ago.
const MAX_FAILURES: u32 = 10;
const MIN_FAIL_SECS: u64 = 7 * DAY_SECS;
/// The age given to a report whose last-seen time is not believed.
const UNBELIEVED_REPORT_AGE_SECS: u64 = 5 * DAY_SECS;
/// Room for the longest preimage of a placement hash: the key, then two groups of at most 20
/// bytes each, or a bucket and an address of at most 19 bytes.
const MAX_PREIMAGE_BYTES: usize = BookKey::BYTES + 2 * 20;

const NEW_BUCKET_OF_GROUPS_TAG: DomainTag =
    DomainTag::new("SNPQ/ADDRESS-BOOK/NEW-BUCKET-OF-GROUPS");
const NEW_BUCKET_TAG: DomainTag = DomainTag::new("SNPQ/ADDRESS-BOOK/NEW-BUCKET");
const TRIED_BUCKET_OF_ADDRESS_TAG: DomainTag =
    DomainTag::new("SNPQ/ADDRESS-BOOK/TRIED-BUCKET-OF-ADDRESS");
const TRIED_BUCKET_TAG: DomainTag = DomainTag::new("SNPQ/ADDRESS-BOOK/TRIED-BUCKET");
const NEW_SLOT_TAG: DomainTag = DomainTag::new("SNPQ/ADDRESS-BOOK/NEW-SLOT");
const TRIED_SLOT_TAG: DomainTag = DomainTag::new("SNPQ/ADDRESS-BOOK/TRIED-SLOT");

/// What a peer says of an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressReport {
    pub address: PeerAddress,
    /// When the address was last seen, in seconds since the Unix epoch.
    pub last_seen: u64,
    /// The peer that reported the address.
    pub source: PeerAddress,
    /// Taken off `last_seen`, so that an address a peer relays never looks fresher than one a
    /// node heard directly. An address reporting itself (`address == source`) is not aged.
    pub time_penalty_secs: u64,
}

/// What [`AddressBook::mark_good`] did with an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoodOutcome {
    /// The book does not hold the address: no address and no table changed. The call still
    /// counts as a connection that worked, after which a failed attempt counts again.
    Unknown,
    /// The address left the new table for the tried table.
    MovedToTried,
    /// The address was in the tried table already.
    AlreadyTried,
    /// The address's slot in the tried table holds `occupant`, so the address stays in the
    /// new table.
    TriedSlotTaken { occupant: PeerAddress },
}

/// How an attempt to connect to an address ended, for [`AddressBook::mark_attempt`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// The address did not answer, which counts against it.
    Failed,
    /// The attempt says nothing of the address, such as one the node gave up for a reason
    /// of its own.
    Inconclusive,
}

/// The addresses a node knows, in the new and the tried table.
pub struct AddressBook {
    key: BookKey,
    policy: AddressPolicy,
    entries: HashMap<PeerAddress, Entry>,
    /// The new table: [`NUM_NEW_BUCKETS`] buckets of [`BUCKET_SLOTS`] slots, bucket after
    /// bucket.
    new_slots: Vec<Option<PeerAddress>>,
    /// The tried table: [`NUM_TRIED_BUCKETS`] buckets of [`BUCKET_SLOTS`] slots, bucket after
    /// bucket.
    tried_slots: Vec<Option<PeerAddress>>,
    num_tried: usize,
    /// When [`Self::mark_good`] was last called, for any address. `None` before the first
    /// call.
    last_good: Option<u64>,
}

impl AddressBook {
    /// An empty book that places addresses under `key` and takes those `policy` accepts.
    pub fn new(key: BookKey, policy: AddressPolicy) -> Self {
        Self {
            key,
            policy,
            entries: HashMap::new(),
            new_slots: vec![None; NUM_NEW_BUCKETS * BUCKET_SLOTS],
            tried_slots: vec![None; NUM_TRIED_BUCKETS * BUCKET_SLOTS],
            num_tried: 0,
            last_good: None,
        }
    }

    /// Addresses in the new table, each counted once however many buckets hold it.
    pub fn num_new(&self) -> usize {
        self.entries
            .len()
            .checked_sub(self.num_tried)
            .expect("every tried address has an entry")
    }

    /// Addresses in the tried table.
    pub const fn num_tried(&self) -> usize {
        self.num_tried
    }

    pub fn contains(&self, address: PeerAddress) -> bool {
        self.entries.contains_key(&address)
    }

    /// Records `report`, received at `now`. Returns whether the address took a slot of the new
    /// table: its first, or one more.
    ///
    /// `random` is a uniformly random number, which decides whether an address already in the
    /// table gets one more bucket: each bucket it holds halves the chance.
    ///
    /// A `last_seen` more than ten minutes ahead of `now` is not believed: the report counts
    /// as five days old, as in Bitcoin Core.
    ///
    /// The address takes no slot when the policy refuses it, when it is in the tried table,
    /// when it holds [`MAX_NEW_BUCKETS_PER_ADDRESS`] buckets, and when `last_seen`, before the
    /// penalty, is no later than the time the book holds. Nor does it when its slot holds
    /// another address, unless that one is terrible, or is in several buckets while this
    /// address is in none.
    pub fn add(&mut self, report: AddressReport, now: u64, random: u64) -> bool {
        let AddressReport {
            address,
            last_seen,
            source,
            time_penalty_secs,
        } = report;
        if !self.policy.accepts(address) {
            return false;
        }
        let time_penalty_secs = if address == source {
            0
        } else {
            time_penalty_secs
        };
        // Checked where it enters, so that no entry holds a time more than
        // `MAX_SEEN_AHEAD_SECS` ahead of the clock: until the clock reaches a stored time, no
        // honest report is later than it.
        let last_seen = if last_seen > now.saturating_add(MAX_SEEN_AHEAD_SECS) {
            now.saturating_sub(UNBELIEVED_REPORT_AGE_SECS)
        } else {
            last_seen
        };
        // A report older than the penalty is as old as a time can be.
        let aged_last_seen = last_seen.saturating_sub(time_penalty_secs);
        let num_buckets_held = match self.entries.get_mut(&address) {
            Some(entry) => {
                // The stored time follows the reports in steps, an hour for an address
                // reported as seen today and a day for an older one. A time ahead of the
                // clock is seen today.
                let update_interval_secs = if now.saturating_sub(last_seen) < DAY_SECS {
                    HOUR_SECS
                } else {
                    DAY_SECS
                };
                // A step that reaches before the epoch moves no stored time.
                if entry.last_seen < aged_last_seen.saturating_sub(update_interval_secs) {
                    entry.last_seen = aged_last_seen;
                }
                // On the time as reported, before the penalty, as in Bitcoin Core: a relayed
                // report still as late as the stored time is one more source of the address.
                if last_seen <= entry.last_seen {
                    return false;
                }
                let Placement::New { slot_indexes } = &entry.placement else {
                    return false;
                };
                let num_buckets_held = slot_indexes.len();
                if num_buckets_held == MAX_NEW_BUCKETS_PER_ADDRESS
                    || !random.is_multiple_of(1 << num_buckets_held)
                {
                    return false;
                }
                num_buckets_held
            }
            None => 0,
        };
        let slot_index = self.new_slot_index(address, self.policy.group(source));
        match self.new_slots[slot_index] {
            Some(occupant) if occupant == address => return false,
            Some(occupant) => {
                let occupant_entry = self.entry(occupant);
                // An address with other buckets gives one up to an address with none.
                let gives_way = occupant_entry.is_terrible(now)
                    || (occupant_entry.num_new_buckets() > 1 && num_buckets_held == 0);
                if !gives_way {
                    return false;
                }
                self.clear_new_slot(slot_index);
            }
            None => {}
        }
        self.new_slots[slot_index] = Some(address);
        self.entries
            .entry(address)
            .or_insert(Entry {
                last_seen: aged_last_seen,
                last_try: None,
                last_counted_attempt: None,
                last_success: None,
                num_attempts: 0,
                placement: Placement::New {
                    slot_indexes: Vec::new(),
                },
            })
            .push_new_slot(slot_index);
        true
    }

    /// Records that a connection to `address` worked at `now`: its failed attempts are
    /// forgotten, and it moves to the tried table if its slot there is free.
    pub fn mark_good(&mut self, address: PeerAddress, now: u64) -> GoodOutcome {
        self.last_good = Some(now);
        let Some(entry) = self.entries.get_mut(&address) else {
            return GoodOutcome::Unknown;
        };
        entry.last_success = Some(now);
        entry.last_try = Some(now);
        entry.num_attempts = 0;
        // The last-seen time stays: an address a node is connected to would otherwise show
        // in what the node tells its peers.
        if entry.placement == Placement::Tried {
            return GoodOutcome::AlreadyTried;
        }
        let tried_slot_index = self.tried_slot_index(address);
        if let Some(occupant) = self.tried_slots[tried_slot_index] {
            return GoodOutcome::TriedSlotTaken { occupant };
        }
        let entry = self
            .entries
            .get_mut(&address)
            .expect("the address was found above");
        let Placement::New { slot_indexes } = mem::replace(&mut entry.placement, Placement::Tried)
        else {
            unreachable!("the placement is not tried, checked above");
        };
        for slot_index in slot_indexes {
            self.new_slots[slot_index] = None;
        }
        self.tried_slots[tried_slot_index] = Some(address);
        self.num_tried += 1;
        GoodOutcome::MovedToTried
    }

    /// Records that the node tried to connect to `address` at `now`. An attempt that
    /// [`AttemptOutcome::Failed`] counts against the address, unless one already counted
    /// since a connection to any address last worked: a node that is offline fails every
    /// dial, which says nothing of the addresses. "Since" compares seconds, and the second of
    /// that connection is part of it: an attempt counted in that second stands for the later
    /// ones. An address the book does not hold is
    /// ignored.
    pub fn mark_attempt(&mut self, address: PeerAddress, outcome: AttemptOutcome, now: u64) {
        let last_good = self.last_good;
        let Some(entry) = self.entries.get_mut(&address) else {
            return;
        };
        entry.last_try = Some(now);
        let counted_since_last_good = match (entry.last_counted_attempt, last_good) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(last_counted_attempt), Some(last_good)) => last_counted_attempt >= last_good,
        };
        if outcome == AttemptOutcome::Failed && !counted_since_last_good {
            entry.last_counted_attempt = Some(now);
            entry.num_attempts = entry
                .num_attempts
                .checked_add(1)
                .expect("an attempt counts at most once between two calls, far fewer than 2^32");
        }
    }

    fn entry(&self, address: PeerAddress) -> &Entry {
        self.entries
            .get(&address)
            .expect("an address in a slot has an entry")
    }

    /// Empties a slot of the new table, and forgets its address if that was its last slot.
    fn clear_new_slot(&mut self, slot_index: usize) {
        let Some(occupant) = self.new_slots[slot_index].take() else {
            return;
        };
        let entry = self
            .entries
            .get_mut(&occupant)
            .expect("an address in a slot has an entry");
        let Placement::New { slot_indexes } = &mut entry.placement else {
            unreachable!("an address in the new table is placed in it");
        };
        slot_indexes.retain(|held| *held != slot_index);
        if slot_indexes.is_empty() {
            self.entries.remove(&occupant);
        }
    }

    /// The index in [`Self::new_slots`] of the slot `address` takes when a peer of
    /// `source_group` reports it.
    fn new_slot_index(&self, address: PeerAddress, source_group: NetGroup) -> usize {
        let of_groups = self.keyed_hash(NEW_BUCKET_OF_GROUPS_TAG, |preimage| {
            self.policy.group(address).encode_to(preimage);
            source_group.encode_to(preimage);
        });
        let bucket = self.keyed_hash(NEW_BUCKET_TAG, |preimage| {
            source_group.encode_to(preimage);
            (of_groups % NEW_BUCKETS_PER_SOURCE_GROUP).encode_to(preimage);
        }) % to_u64(NUM_NEW_BUCKETS);
        self.slot_index(NEW_SLOT_TAG, bucket, address)
    }

    /// The index in [`Self::tried_slots`] of the slot of `address`.
    fn tried_slot_index(&self, address: PeerAddress) -> usize {
        let of_address = self.keyed_hash(TRIED_BUCKET_OF_ADDRESS_TAG, |preimage| {
            address.encode_to(preimage);
        });
        let bucket = self.keyed_hash(TRIED_BUCKET_TAG, |preimage| {
            self.policy.group(address).encode_to(preimage);
            (of_address % TRIED_BUCKETS_PER_GROUP).encode_to(preimage);
        }) % to_u64(NUM_TRIED_BUCKETS);
        self.slot_index(TRIED_SLOT_TAG, bucket, address)
    }

    /// The index of the slot of `address` in bucket `bucket` of the table of `slot_tag`.
    fn slot_index(&self, slot_tag: DomainTag, bucket: u64, address: PeerAddress) -> usize {
        let slot = self.keyed_hash(slot_tag, |preimage| {
            bucket.encode_to(preimage);
            address.encode_to(preimage);
        }) % to_u64(BUCKET_SLOTS);
        let slot_index = bucket
            .checked_mul(to_u64(BUCKET_SLOTS))
            .and_then(|first_of_bucket| first_of_bucket.checked_add(slot))
            .expect("a bucket and a slot are below their counts, whose product is at most 2^16");
        usize::try_from(slot_index).expect("a slot index is below 2^16")
    }

    /// The first eight bytes, little-endian, of the hash under `domain` of the book's key
    /// followed by what `write_fields` writes. The key has a fixed length and every field an
    /// unambiguous encoding, so different fields give different preimages.
    fn keyed_hash(&self, domain: DomainTag, write_fields: impl FnOnce(&mut Vec<u8>)) -> u64 {
        // The preimage holds the key, so it is wiped, and it has room for every field, so the
        // key is never moved to a larger buffer that would leave it behind unwiped.
        let mut preimage = Zeroizing::new(Vec::with_capacity(MAX_PREIMAGE_BYTES));
        preimage.extend_from_slice(self.key.as_bytes());
        write_fields(&mut preimage);
        debug_assert!(preimage.len() <= MAX_PREIMAGE_BYTES);
        let digest = LedgerHasher::hash(domain, &preimage);
        let [b0, b1, b2, b3, b4, b5, b6, b7, ..] = digest.0;
        u64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7])
    }
}

/// A table dimension as the integer the placement hashes are reduced by.
fn to_u64(count: usize) -> u64 {
    u64::try_from(count).expect("a table dimension is at most 2^10")
}

/// Where the book holds an address.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Placement {
    /// In the new table, in these slots: at least one and at most
    /// [`MAX_NEW_BUCKETS_PER_ADDRESS`], each in another bucket.
    New { slot_indexes: Vec<usize> },
    /// In its one slot of the tried table.
    Tried,
}

/// What the book knows of one address.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    /// The stored last-seen time: that of a report, or five days before it arrived if its
    /// time was not believed, less the time penalty. Later reports move it in steps of an
    /// hour or a day.
    last_seen: u64,
    /// When the node last tried to connect to it. `None`: never.
    last_try: Option<u64>,
    /// The last attempt that counted in `num_attempts`. `None`: none did.
    last_counted_attempt: Option<u64>,
    /// When a connection to it last worked. `None`: never.
    last_success: Option<u64>,
    /// Counted attempts since the last success.
    num_attempts: u32,
    placement: Placement,
}

impl Entry {
    /// Whether the address is not worth its slot: reported as seen more than
    /// [`MAX_SEEN_AHEAD_SECS`] ahead of `now` or not seen for more than [`HORIZON_SECS`], or
    /// tried too often without success. Never within [`RECENT_TRY_SECS`] of a try, so an
    /// address being dialed is not dropped.
    fn is_terrible(&self, now: u64) -> bool {
        if self
            .last_try
            .is_some_and(|last_try| now <= last_try.saturating_add(RECENT_TRY_SECS))
        {
            return false;
        }
        // An address seen ahead of the clock has age zero here; the first test refuses one
        // too far ahead.
        if self.last_seen > now.saturating_add(MAX_SEEN_AHEAD_SECS)
            || now.saturating_sub(self.last_seen) > HORIZON_SECS
        {
            return true;
        }
        match self.last_success {
            None => self.num_attempts >= MAX_ATTEMPTS_WITHOUT_SUCCESS,
            Some(last_success) => {
                now.saturating_sub(last_success) > MIN_FAIL_SECS
                    && self.num_attempts >= MAX_FAILURES
            }
        }
    }

    /// The new buckets that hold the address: none for one in the tried table.
    fn num_new_buckets(&self) -> usize {
        match &self.placement {
            Placement::New { slot_indexes } => slot_indexes.len(),
            Placement::Tried => 0,
        }
    }

    fn push_new_slot(&mut self, slot_index: usize) {
        let Placement::New { slot_indexes } = &mut self.placement else {
            unreachable!("only an address in the new table takes a slot of it");
        };
        slot_indexes.push(slot_index);
    }
}

#[cfg(test)]
#[path = "address_book_test.rs"]
mod address_book_test;
