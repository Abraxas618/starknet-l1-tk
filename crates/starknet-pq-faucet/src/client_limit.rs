use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};

/// Most payouts one client can queue in any [`WINDOW_SECS`].
pub const MAX_PAYOUTS_PER_CLIENT: usize = 50;
/// How long a payout counts against its client, in seconds: a day.
const WINDOW_SECS: u64 = 86_400;

/// How many payouts each client queued in the last day. A client is an IPv4 address, or the /64
/// of an IPv6 address, since one subscriber holds a whole /64. An IPv4 address written as an
/// IPv6 one (`::ffff:a.b.c.d`) is the IPv4 address.
///
/// The caller asks [`has_room`](Self::has_room) before it queues a payout, and
/// [`count`](Self::count)s the payout once it is queued. Both take the time in seconds of any one
/// clock. A payout counted at a time later than `now_secs`, which a clock that stepped back gives,
/// still counts.
///
/// Memory: 8 bytes per payout queued in the last day and an entry per client that queued one.
/// [`PayoutQueue`](crate::PayoutQueue) bounds those: it takes no request while it is full, and one
/// transaction per block empties it.
#[derive(Default)]
pub struct ClientLimit {
    /// When each client's payouts were counted, in seconds.
    counted_at_secs: HashMap<IpAddr, Vec<u64>>,
}

impl ClientLimit {
    /// Whether `client` queued fewer than [`MAX_PAYOUTS_PER_CLIENT`] payouts in the last day.
    pub fn has_room(&self, client: IpAddr, now_secs: u64) -> bool {
        let num_counted = self
            .counted_at_secs
            .get(&limited_address(client))
            .map_or(0, |times| {
                times
                    .iter()
                    .filter(|&&counted_at_secs| is_recent(counted_at_secs, now_secs))
                    .count()
            });
        num_counted < MAX_PAYOUTS_PER_CLIENT
    }

    /// Counts a payout that `client` queued at `now_secs`, and drops every count a day old.
    pub fn count(&mut self, client: IpAddr, now_secs: u64) {
        self.counted_at_secs.retain(|_, times| {
            times.retain(|&counted_at_secs| is_recent(counted_at_secs, now_secs));
            !times.is_empty()
        });
        self.counted_at_secs
            .entry(limited_address(client))
            .or_default()
            .push(now_secs);
    }
}

/// Whether a payout counted at `counted_at_secs` still counts at `now_secs`.
fn is_recent(counted_at_secs: u64, now_secs: u64) -> bool {
    now_secs
        .checked_sub(counted_at_secs)
        .is_none_or(|age_secs| age_secs < WINDOW_SECS)
}

/// The address `client` is counted under.
pub(crate) fn limited_address(client: IpAddr) -> IpAddr {
    match client.to_canonical() {
        IpAddr::V4(address) => IpAddr::V4(address),
        IpAddr::V6(address) => {
            let [a, b, c, d, ..] = address.segments();
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
    }
}

#[cfg(test)]
#[path = "client_limit_test.rs"]
mod client_limit_test;
