//! The faucet's HTTP server: its page at `GET /`, and its methods behind the paths, the health
//! check, the CORS headers and the limits of a node's API (`starknet-pq-api`).
//!
//! It accepts the connections itself, as the API's mining port does. jsonrpsee's own accept loop
//! tells no method whom a connection comes from, which the limit per client needs, and bounds
//! neither the idle connections nor the time a request's body takes.

use core::convert::Infallible;
use core::time::Duration;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use http::Request;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use jsonrpsee::Methods;
use jsonrpsee::core::BoxError;
use jsonrpsee::core::middleware::RpcServiceBuilder;
use jsonrpsee::server::{HttpBody, HttpRequest, HttpResponse, Server, stop_channel};
use starknet_pq_api::api_server::ApiLimits;
use starknet_pq_api::http_layer::{ApiHttpLayer, HealthCheck};
use starknet_pq_api::path_rules::PathRulesLayer;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tower::Service;
use tracing::warn;

use crate::client_address::ClientAddress;
use crate::faucet_page::{FaucetPage, PAGE_PATH};

/// How long a client has to send a request's head, and then as long again for its body and the
/// answer: what a node's API gives a connection for its first request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// As [`REQUEST_TIMEOUT`] for a head, behind a load balancer. Google's keeps an idle connection for
/// 600 seconds and then closes it. If the faucet closed it first, a request sent at that moment
/// would fail.
const LOAD_BALANCER_IDLE_TIMEOUT: Duration = Duration::from_secs(620);
/// Connections open at once, idle ones included, of which a load balancer keeps many. Under half
/// the 1,024 files a process may commonly open, so that calls to the node always find one.
/// [`ApiLimits::max_connections`] bounds the requests answered at once.
pub(crate) const MAX_OPEN_CONNECTIONS: usize = 500;
/// How long the server waits before it accepts again after an accept failed, as when the process
/// is out of file descriptors.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Serves `methods` on `listener` for as long as it is polled, each request with its
/// [`ClientAddress`] in its extensions, `GET /health` from `health_check`, and `page`.
/// `is_behind_load_balancer` says that every connection comes from one. A connection beyond
/// `max_open_connections` is closed.
pub(crate) async fn serve(
    listener: TcpListener,
    page: FaucetPage,
    methods: Methods,
    health_check: impl HealthCheck + Clone + Send + Sync + 'static,
    is_behind_load_balancer: bool,
    max_open_connections: usize,
) -> Infallible {
    // The service wants a stop handle, which only WebSocket connections use.
    let (stop_handle, _server_handle) = stop_channel();
    let service_builder = Server::builder()
        .set_config(ApiLimits::default().server_config())
        .set_http_middleware(tower::ServiceBuilder::new().layer(ApiHttpLayer::new(health_check)))
        .set_rpc_middleware(RpcServiceBuilder::new().layer(PathRulesLayer))
        .to_service_builder();
    let page = Arc::new(page);
    let slots = Arc::new(Semaphore::new(max_open_connections));
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                warn!(target: "faucet", %error, "a connection could not be accepted");
                tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
                continue;
            }
        };
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            continue;
        };
        let page = Arc::clone(&page);
        let service = service_builder
            .clone()
            .build(methods.clone(), stop_handle.clone());
        tokio::spawn(async move {
            serve_connection(stream, peer.ip(), &page, service, is_behind_load_balancer).await;
            drop(slot);
        });
    }
}

/// Serves the requests on one connection until either side closes it.
async fn serve_connection<S>(
    stream: TcpStream,
    peer: IpAddr,
    page: &FaucetPage,
    service: S,
    is_behind_load_balancer: bool,
) where
    S: Service<HttpRequest, Response = HttpResponse, Error = BoxError> + Clone,
{
    // A small answer is sent when it is written, as jsonrpsee sends the API's. A socket that
    // refuses the option still serves.
    let _ = stream.set_nodelay(true);
    let service = service_fn(|request: Request<Incoming>| {
        let mut service = service.clone();
        async move {
            if request.uri().path() == PAGE_PATH {
                return Ok(page.answer(request.method()));
            }
            let mut request = request.map(HttpBody::new);
            let client =
                ClientAddress::of_request(peer, request.headers(), is_behind_load_balancer);
            request.extensions_mut().insert(client);
            match tokio::time::timeout(REQUEST_TIMEOUT, service.call(request)).await {
                Ok(answer) => answer.map_err(io::Error::other),
                // An error closes the connection without an answer.
                Err(_) => Err(io::Error::from(io::ErrorKind::TimedOut)),
            }
        }
    });
    let head_timeout = if is_behind_load_balancer {
        LOAD_BALANCER_IDLE_TIMEOUT
    } else {
        REQUEST_TIMEOUT
    };
    // An error is the client's: it closed the connection, sent what is not HTTP, or ran out of
    // time. Either way the connection is closed.
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(head_timeout)
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

#[cfg(test)]
#[path = "faucet_server_test.rs"]
mod faucet_server_test;
