use std::collections::{HashMap, VecDeque};
use std::fmt;

use starknet_pq_ledger_core::transaction::MAX_RECIPIENTS;
use starknet_pq_ledger_core::{Address, Amount, Nonce, TxHash, UNIT_DECIMALS};

/// What one payout pays: 10 STRK.
pub const PAYOUT: Amount = Amount(PAYOUT_STRK * 10_u128.pow(UNIT_DECIMALS));
/// [`PAYOUT`] in STRK, as the page names it.
pub(crate) const PAYOUT_STRK: u128 = 10;
/// Seconds from an address's request to the earliest moment it can ask for another payout. It
/// waits longer if this one is not yet included.
pub const PAYOUT_INTERVAL_SECS: u64 = 86_400;
/// Most addresses waiting for a transaction before a new request is refused. Payouts put back
/// by [`PayoutQueue::requeue`] may take the queue past it.
pub const MAX_QUEUED: usize = 1_000;

/// Who gets paid: at most one payout per address per day, the oldest request first, after the
/// payouts put back by [`requeue`](Self::requeue).
///
/// An address is asked for with [`request`](Self::request), waits until a transaction carries it
/// ([`mark_sent`](Self::mark_sent)) and is done once the chain has that transaction
/// ([`mark_included`](Self::mark_included)). The day counts from the request. A payout that is
/// not included is never dropped, so its address is not queued a second time however long it
/// takes.
pub struct PayoutQueue {
    faucet: Address,
    payouts: HashMap<Address, Payout>,
    /// The addresses whose payout is [`PayoutState::Queued`], each once, the next to be paid
    /// first.
    queued_addresses: VecDeque<Address>,
}

impl PayoutQueue {
    /// An empty queue of the faucet whose account is `faucet`, which it never pays.
    pub fn new(faucet: Address) -> Self {
        Self {
            faucet,
            payouts: HashMap::new(),
            queued_addresses: VecDeque::new(),
        }
    }

    /// The faucet's own account.
    pub const fn faucet(&self) -> Address {
        self.faucet
    }

    /// Queues a payout, or answers the state of the one `address` already has: one not yet
    /// included, or one asked for less than [`PAYOUT_INTERVAL_SECS`] before `now_secs`. A
    /// `now_secs` before that request counts as less.
    ///
    /// A request that queues a payout also drops every included one that is a day old. Only such
    /// a request adds a payout, and none does while [`MAX_QUEUED`] or more wait, which bounds the
    /// memory by about a day of payouts and those not yet included.
    ///
    /// # Errors
    ///
    /// [`PayoutRefusal`], and the queue is left as it was.
    pub fn request(
        &mut self,
        address: Address,
        now_secs: u64,
    ) -> Result<PayoutState, PayoutRefusal> {
        if address == self.faucet {
            return Err(PayoutRefusal::FaucetAddress);
        }
        if let Some(state) = self.current_state(&address, now_secs) {
            return Ok(state);
        }
        if self.queued_addresses.len() >= MAX_QUEUED {
            return Err(PayoutRefusal::QueueFull);
        }
        self.payouts.retain(|_, payout| !payout.is_over(now_secs));
        let payout = Payout {
            requested_at_secs: now_secs,
            state: PayoutState::Queued,
        };
        self.payouts.insert(address, payout);
        self.queued_addresses.push_back(address);
        Ok(payout.state)
    }

    /// The state of the payout that `address` has at `now_secs`, which [`request`](Self::request)
    /// would answer, or `None` if a request would queue a new one.
    pub fn current_state(&self, address: &Address, now_secs: u64) -> Option<PayoutState> {
        self.payouts
            .get(address)
            .filter(|payout| !payout.is_over(now_secs))
            .map(|payout| payout.state)
    }

    /// What the queue holds for `address`, also a payout that is over and not dropped yet. For
    /// this crate's own checks; [`current_state`](Self::current_state) is what an address is told.
    pub(crate) fn state(&self, address: &Address) -> Option<PayoutState> {
        self.payouts.get(address).map(|payout| payout.state)
    }

    /// The addresses of the next transaction: the [`MAX_RECIPIENTS`] or fewer next to be paid,
    /// in ascending address order, as a transaction lists its recipients. They stay queued until
    /// [`mark_sent`](Self::mark_sent).
    pub fn next_batch(&self) -> Vec<Address> {
        let mut batch: Vec<Address> = self
            .queued_addresses
            .iter()
            .copied()
            .take(MAX_RECIPIENTS)
            .collect();
        batch.sort_unstable();
        batch
    }

    /// Records that the new transaction `tx_hash`, with `nonce`, carries the payouts of `batch`.
    ///
    /// # Panics
    ///
    /// If a payout of `batch` is not [`PayoutState::Queued`], which breaks the caller's
    /// guarantee that a new transaction pays waiting addresses alone. Nothing changes then.
    pub fn mark_sent(&mut self, batch: &[Address], tx_hash: TxHash, nonce: Nonce) {
        assert!(
            batch
                .iter()
                .all(|address| self.state(address) == Some(PayoutState::Queued)),
            "a new transaction carries queued payouts alone"
        );
        for address in batch {
            let payout = self
                .payouts
                .get_mut(address)
                .expect("every address of the batch has a queued payout, checked above");
            payout.state = PayoutState::Sent { tx_hash, nonce };
        }
        self.queued_addresses
            .retain(|address| !batch.contains(address));
    }

    /// Records that the chain has the transaction `tx_hash`: the sent payouts it carries are
    /// included.
    ///
    /// Like [`mark_reverted`](Self::mark_reverted) and [`requeue`](Self::requeue), it changes
    /// only the payouts that `tx_hash` still carries, so it is safe to call at any time and more
    /// than once. One that was dropped, requeued or asked for anew is no longer that
    /// transaction's, and is left alone.
    pub fn mark_included(&mut self, tx_hash: TxHash) {
        for payout in self.payouts.values_mut() {
            if let PayoutState::Sent {
                tx_hash: carrier,
                nonce,
            } = payout.state
                && carrier == tx_hash
            {
                payout.state = PayoutState::Included { tx_hash, nonce };
            }
        }
    }

    /// Records that a reorg took the transaction `tx_hash` off the chain: the included payouts
    /// it carries are sent again, with the same hash and nonce.
    pub fn mark_reverted(&mut self, tx_hash: TxHash) {
        for payout in self.payouts.values_mut() {
            if let PayoutState::Included {
                tx_hash: carrier,
                nonce,
            } = payout.state
                && carrier == tx_hash
            {
                payout.state = PayoutState::Sent { tx_hash, nonce };
            }
        }
    }

    /// Puts back, at the front and in ascending address order, the payouts that the transaction
    /// `tx_hash` still carries, for a new transaction to pay. The caller gives up `tx_hash`: if it
    /// is included after all, they are paid twice. They are owed, so a full queue takes them too.
    /// The memory stays bounded: they already have their place among the payouts, and no request
    /// adds another while the queue is full.
    ///
    /// A payout dropped a day after its request, whose transaction a reorg then removes and another
    /// transaction of the account replaces, is not put back. Its address can ask again, as the
    /// queue holds nothing for it.
    pub fn requeue(&mut self, tx_hash: TxHash) {
        let mut requeued_addresses = Vec::new();
        for (&address, payout) in &mut self.payouts {
            if let PayoutState::Sent {
                tx_hash: carrier, ..
            }
            | PayoutState::Included {
                tx_hash: carrier, ..
            } = payout.state
                && carrier == tx_hash
            {
                payout.state = PayoutState::Queued;
                requeued_addresses.push(address);
            }
        }
        // The map's iteration order is random.
        requeued_addresses.sort_unstable();
        for address in requeued_addresses.into_iter().rev() {
            self.queued_addresses.push_front(address);
        }
    }
}

/// The payout of one address.
#[derive(Clone, Copy)]
struct Payout {
    requested_at_secs: u64,
    state: PayoutState,
}

impl Payout {
    /// Whether it is included and a day old at `now_secs`, so that its address may ask again.
    fn is_over(&self, now_secs: u64) -> bool {
        matches!(self.state, PayoutState::Included { .. })
            && now_secs
                .checked_sub(self.requested_at_secs)
                .is_some_and(|age_secs| age_secs >= PAYOUT_INTERVAL_SECS)
    }
}

/// How far a payout is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayoutState {
    /// It waits for a transaction.
    Queued,
    /// The transaction `tx_hash`, with `nonce`, carries it.
    Sent { tx_hash: TxHash, nonce: Nonce },
    /// The chain has that transaction.
    Included { tx_hash: TxHash, nonce: Nonce },
}

/// Why a request is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayoutRefusal {
    /// The address is the faucet's own.
    FaucetAddress,
    /// [`MAX_QUEUED`] addresses or more are waiting.
    QueueFull,
}

impl fmt::Display for PayoutRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FaucetAddress => formatter.write_str("the faucet does not pay itself"),
            Self::QueueFull => formatter.write_str("the payout queue is full"),
        }
    }
}

impl std::error::Error for PayoutRefusal {}

#[cfg(test)]
#[path = "payout_queue_test.rs"]
mod payout_queue_test;
