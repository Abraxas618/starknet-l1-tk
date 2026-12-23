use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::client_address::ClientAddress;
use crate::client_limit::limited_address;

/// The number of slots each client holds. A client without one has no entry.
type HeldSlots = HashMap<ClientAddress, usize>;

/// Slots that clients hold for as long as they use something of the server's, each client a
/// limited number at once. A client is the one [`ClientLimit`](crate::ClientLimit) counts, and
/// those that are [`ClientAddress::Unknown`] are one client together. Clones share the slots.
#[derive(Clone)]
pub(crate) struct ClientSlots {
    max_per_client: usize,
    held_slots: Arc<Mutex<HeldSlots>>,
}

impl ClientSlots {
    pub(crate) fn new(max_per_client: usize) -> Self {
        Self {
            max_per_client,
            held_slots: Arc::default(),
        }
    }

    /// A slot for `client`, or `None` if it holds as many as it may.
    pub(crate) fn take(&self, client: ClientAddress) -> Option<ClientSlot> {
        let client = match client {
            ClientAddress::Known(address) => ClientAddress::Known(limited_address(address)),
            ClientAddress::Unknown => ClientAddress::Unknown,
        };
        let mut held_slots = lock(&self.held_slots);
        let num_held = held_slots.get(&client).copied().unwrap_or(0);
        if num_held >= self.max_per_client {
            return None;
        }
        let num_held = num_held.checked_add(1).expect("fewer than the maximum");
        held_slots.insert(client, num_held);
        Some(ClientSlot {
            client,
            held_slots: Arc::clone(&self.held_slots),
        })
    }
}

/// One slot of a client's, which it holds until this is dropped.
pub(crate) struct ClientSlot {
    client: ClientAddress,
    held_slots: Arc<Mutex<HeldSlots>>,
}

impl Drop for ClientSlot {
    fn drop(&mut self) {
        let mut held_slots = lock(&self.held_slots);
        let num_held = held_slots
            .remove(&self.client)
            .expect("a slot is counted until it is dropped");
        if num_held > 1 {
            held_slots.insert(self.client, num_held - 1);
        }
    }
}

fn lock(held_slots: &Mutex<HeldSlots>) -> MutexGuard<'_, HeldSlots> {
    held_slots
        .lock()
        .expect("nothing panics while it holds the lock")
}

#[cfg(test)]
#[path = "client_slots_test.rs"]
mod client_slots_test;
