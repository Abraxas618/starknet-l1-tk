use core::time::Duration;

use http::StatusCode;
use starknet_pq_api::http_layer::{HealthCheck, STATUS_OK};
use tokio::sync::watch;
use tokio::time::Instant;

/// The faucet's `status` when its node has given no result for too long.
const STATUS_NODE_SILENT: &str = "node_silent";

/// The faucet's health check: it is ready for traffic while its node gives results, since a
/// payout asked for otherwise waits.
#[derive(Clone)]
pub(crate) struct FaucetHealth {
    /// When the node last gave a result, which the payout loop sends.
    last_answer: watch::Receiver<Instant>,
    max_silence: Duration,
}

impl FaucetHealth {
    /// A health check that fails once the node has given no result for longer than
    /// `max_silence`.
    pub(crate) const fn new(last_answer: watch::Receiver<Instant>, max_silence: Duration) -> Self {
        Self {
            last_answer,
            max_silence,
        }
    }
}

impl HealthCheck for FaucetHealth {
    async fn check(&self) -> (StatusCode, String) {
        let (status_code, status) = if self.last_answer.borrow().elapsed() <= self.max_silence {
            (StatusCode::OK, STATUS_OK)
        } else {
            (StatusCode::SERVICE_UNAVAILABLE, STATUS_NODE_SILENT)
        };
        (status_code, format!("{{\"status\":\"{status}\"}}"))
    }
}

#[cfg(test)]
#[path = "faucet_health_test.rs"]
mod faucet_health_test;
