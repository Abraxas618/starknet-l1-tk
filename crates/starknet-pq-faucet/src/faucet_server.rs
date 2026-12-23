//! The faucet's HTTP server: its page at `GET /`, and its methods behind the paths, the health
//! check, the CORS headers and the limits of a node's API (`starknet-pq-api`).
//!
//! It accepts the connections itself, as the API's mining port does. jsonrpsee's own accept loop
//! tells no method whom a connection comes from, which the limits per client need, and bounds
//! neither the idle connections nor the time a request's body takes.

use core::convert::Infallible;
use core::time::Duration;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use http::header::ACCESS_CONTROL_ALLOW_ORIGIN;
use http::{HeaderValue, Method, Request};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use jsonrpsee::Methods;
use jsonrpsee::core::BoxError;
use jsonrpsee::core::middleware::RpcServiceBuilder;
use jsonrpsee::server::http::response;
use jsonrpsee::server::{HttpBody, HttpRequest, HttpResponse, Server, stop_channel};
use starknet_pq_api::api_server::ApiLimits;
use starknet_pq_api::http_layer::{ApiHttpLayer, HealthCheck};
use starknet_pq_api::path_rules::PathRulesLayer;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tower::Service;
use tracing::warn;

use crate::client_address::ClientAddress;
use crate::client_slots::ClientSlots;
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
/// Requests to the methods that one client may have in progress at once, each from its head to its
/// answer, its body included. One more is answered 429 before its body is read. Well under
/// [`ApiLimits::max_connections`], which all clients share.
const MAX_REQUESTS_PER_CLIENT: usize = 16;
/// The longest body of a request, in bytes: twice what the longest batch of payout requests needs.
/// The faucet holds the bodies of [`ApiLimits::max_connections`] requests at once, and with the
/// API's own limit they would fill the memory of a small pod.
const MAX_REQUEST_BYTES: u32 = 16 * 1024;
/// Connections one client may have open at once, idle ones included, of the
/// [`MAX_OPEN_CONNECTIONS`]; one more is closed. Over [`MAX_REQUESTS_PER_CLIENT`], so that a client
/// with that many requests is still told so. Not applied behind a load balancer, from which the
/// connections of all clients come.
const MAX_CONNECTIONS_PER_CLIENT: usize = 64;
/// How long the server waits before it accepts again after an accept failed, as when the process
/// is out of file descriptors.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Serves `methods` on `listener` for as long as it is polled, each request with its
/// [`ClientAddress`] in its extensions, `GET /health` from `health_check`, and `page`.
/// `is_behind_load_balancer` says that every connection comes from one. A connection beyond
/// `max_open_connections`, or beyond its client's [`MAX_CONNECTIONS_PER_CLIENT`], is closed.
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
    let limits = ApiLimits {
        max_request_bytes: MAX_REQUEST_BYTES,
        ..ApiLimits::default()
    };
    let service_builder = Server::builder()
        .set_config(limits.server_config())
        .set_http_middleware(tower::ServiceBuilder::new().layer(ApiHttpLayer::new(health_check)))
        .set_rpc_middleware(RpcServiceBuilder::new().layer(PathRulesLayer))
        .to_service_builder();
    let page = Arc::new(page);
    let connection_slots = Arc::new(Semaphore::new(max_open_connections));
    let max_connections_per_peer = if is_behind_load_balancer {
        max_open_connections
    } else {
        MAX_CONNECTIONS_PER_CLIENT
    };
    let peer_slots = ClientSlots::new(max_connections_per_peer);
    let request_slots = ClientSlots::new(MAX_REQUESTS_PER_CLIENT);
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                warn!(target: "faucet", %error, "a connection could not be accepted");
                tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
                continue;
            }
        };
        let peer = peer.ip();
        let Some(peer_slot) = peer_slots.take(ClientAddress::Known(peer)) else {
            continue;
        };
        let Ok(connection_slot) = Arc::clone(&connection_slots).try_acquire_owned() else {
            continue;
        };
        let page = Arc::clone(&page);
        let request_slots = request_slots.clone();
        let service = service_builder
            .clone()
            .build(methods.clone(), stop_handle.clone());
        tokio::spawn(async move {
            serve_connection(
                stream,
                peer,
                &page,
                service,
                is_behind_load_balancer,
                &request_slots,
            )
            .await;
            drop((peer_slot, connection_slot));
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
    request_slots: &ClientSlots,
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
            // Only a POST has its body read. Every other request is answered from its head, so it
            // needs no slot: neither do the health checks of a load balancer, which name no client.
            let _request_slot = if request.method() == Method::POST {
                let Some(slot) = request_slots.take(client) else {
                    return Ok(too_many_requests());
                };
                Some(slot)
            } else {
                None
            };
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

/// The answer of a node's API to a request past its limit, with the header that lets a page of any
/// origin read it.
fn too_many_requests() -> HttpResponse {
    let mut response = response::too_many_requests();
    response
        .headers_mut()
        .insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    response
}

#[cfg(test)]
#[path = "faucet_server_test.rs"]
mod faucet_server_test;
