//! The API's server: the methods behind the HTTP layer, on a listener the process bound.

use core::time::Duration;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use jsonrpsee::core::middleware::RpcServiceBuilder;
use jsonrpsee::server::{BatchRequestConfig, Server, ServerConfig, ServerHandle};
use starknet_pq_net::service::NodeHandle;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tracing::info;

use crate::api_counters::{ApiCounters, ApiCounts};
use crate::body_deadline::BodyDeadlineLayer;
use crate::http_layer::ApiHttpLayer;
use crate::network_info::NetworkInfo;
use crate::path_rules::PathRulesLayer;
use crate::rpc_methods::rpc_module;

/// What the server allows its clients. The defaults suit a node behind a load balancer; a
/// node open to the internet without one needs limits per client, which are not here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiLimits {
    /// JSON-RPC requests in progress at once, each from its head to its answer; one beyond
    /// them is answered 429. A connection without such a request counts for nothing.
    pub max_connections: u32,
    /// How long a request's body has to arrive whole, counted from the end of its head. A
    /// request whose body takes longer is answered 408 and is no longer in progress.
    pub request_body_timeout: Duration,
    /// Maximum request bytes, counting the complete JSON-RPC envelope or batch.
    /// Each submitted transaction has its own limit after hex decoding.
    pub max_request_bytes: u32,
    /// The longest response body, in bytes.
    pub max_response_bytes: u32,
    /// The most calls in one batch.
    pub max_batch_calls: u32,
    /// Submitted signatures verified at once; a submission beyond them waits.
    pub max_signature_checks: usize,
}

impl Default for ApiLimits {
    fn default() -> Self {
        Self {
            max_connections: 256,
            request_body_timeout: Duration::from_secs(15),
            max_request_bytes: 1024 * 1024,
            max_response_bytes: 32 * 1024 * 1024,
            max_batch_calls: 50,
            max_signature_checks: 2,
        }
    }
}

impl ApiLimits {
    /// The configuration of a server that holds its clients to these limits, over HTTP alone.
    /// Two limits are not the server's: the methods hold the one on signature checks, and
    /// [`BodyDeadlineLayer`] the time a request's body has to arrive.
    pub fn server_config(&self) -> ServerConfig {
        ServerConfig::builder()
            .http_only()
            .max_connections(self.max_connections)
            .max_request_body_size(self.max_request_bytes)
            .max_response_body_size(self.max_response_bytes)
            .set_batch_request_config(BatchRequestConfig::Limit(self.max_batch_calls))
            .build()
    }
}

/// A running API server. Dropping it stops the server.
pub struct ApiServer {
    local_addr: SocketAddr,
    server: ServerHandle,
    counters: Arc<ApiCounters>,
}

impl ApiServer {
    /// The address the server listens on.
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// What the server's methods were asked and answered so far.
    pub fn counts(&self) -> ApiCounts {
        self.counters.counts(Instant::now())
    }

    /// Stops the server and waits until its connections have closed.
    pub async fn stop(self) {
        // An error means it was stopped already.
        let _ = self.server.stop();
        self.server.stopped().await;
    }
}

/// Serves the API on `listener`: the methods on `node`, `spq_getNetwork` answering `network`,
/// within `limits`. Must be called on a tokio runtime, which the server runs on.
///
/// # Errors
///
/// The signature check limit is invalid or the server could not start.
pub fn serve(
    listener: TcpListener,
    node: NodeHandle,
    network: NetworkInfo,
    limits: ApiLimits,
) -> io::Result<ApiServer> {
    let local_addr = listener.local_addr()?;
    let counters = Arc::new(ApiCounters::default());
    let methods = rpc_module(
        node.clone(),
        network,
        limits.max_signature_checks,
        Arc::clone(&counters),
    )?;
    // The HTTP layer is the outer one: it adds the CORS header to a late body's answer.
    let http_middleware = tower::ServiceBuilder::new()
        .layer(ApiHttpLayer::new(node))
        .layer(BodyDeadlineLayer::new(limits.request_body_timeout));
    let server = Server::builder()
        .set_config(limits.server_config())
        .set_http_middleware(http_middleware)
        .set_rpc_middleware(RpcServiceBuilder::new().layer(PathRulesLayer))
        .build_from_tcp(listener.into_std()?)?;
    let server = server.start(methods);
    info!(target: "api", %local_addr, "API listening");
    Ok(ApiServer {
        local_addr,
        server,
        counters,
    })
}

pub(crate) fn concurrency_limit(name: &str, limit: usize) -> io::Result<Semaphore> {
    if !(1..=Semaphore::MAX_PERMITS).contains(&limit) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must be between 1 and {}", Semaphore::MAX_PERMITS),
        ));
    }
    Ok(Semaphore::new(limit))
}

#[cfg(test)]
#[path = "api_server_test.rs"]
mod api_server_test;
