//! One exchange with a JSON-RPC server: a request posted over HTTP on a connection of its own,
//! and its answer.

use std::io;

use http_body_util::{BodyExt as _, Full, LengthLimitError, Limited};
use hyper::body::Bytes;
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST, HeaderValue};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

use crate::json_rpc_endpoint::JsonRpcEndpoint;

/// The least `max_response_bytes` of an [`exchange`]: the least buffer the HTTP library takes.
pub const LEAST_MAX_RESPONSE_BYTES: usize = 8192;

/// How the exchange with the server failed before an answer was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportFailure {
    /// No connection: the kind of the I/O error.
    Connect(io::ErrorKind),
    /// The connection failed, closed or spoke no HTTP, while the request was sent or the
    /// answer read: the HTTP library's description.
    Exchange(String),
}

/// Posts `request_body`, as `application/json`, to `endpoint`, with `authorization`, if any, as
/// the `Authorization` header, and reads the answer: its status and its body, or `None` for a
/// body longer than `max_response_bytes`, which is not read to its end. `max_response_bytes`
/// bounds the status line and headers of the answer as well; a longer head fails the exchange.
///
/// The exchange has no deadline of its own: the caller bounds the time it waits, and dropping
/// the future abandons it.
///
/// # Errors
///
/// See [`TransportFailure`].
///
/// # Panics
///
/// If `max_response_bytes` is under [`LEAST_MAX_RESPONSE_BYTES`], before it connects.
pub async fn exchange(
    endpoint: &JsonRpcEndpoint,
    authorization: Option<HeaderValue>,
    request_body: String,
    max_response_bytes: usize,
) -> Result<(StatusCode, Option<Bytes>), TransportFailure> {
    assert!(
        max_response_bytes >= LEAST_MAX_RESPONSE_BYTES,
        "max_response_bytes is under {LEAST_MAX_RESPONSE_BYTES}"
    );
    let exchange_failure = |error: hyper::Error| TransportFailure::Exchange(error.to_string());
    let stream = TcpStream::connect(endpoint.host_and_port())
        .await
        .map_err(|error| TransportFailure::Connect(error.kind()))?;
    // The status line and the headers of an answer are read into this buffer.
    let (mut request_sender, connection) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(max_response_bytes)
        .handshake(TokioIo::new(stream))
        .await
        .map_err(exchange_failure)?;
    // The connection is driven beside the request. It ends when the sender is dropped,
    // at the end of this call, and what it fails with reaches the request below.
    let connection_task = tokio::spawn(connection);

    let mut request = Request::builder()
        .method(Method::POST)
        .uri(endpoint.path())
        .header(HOST, endpoint.host_and_port())
        .header(CONTENT_TYPE, "application/json");
    if let Some(authorization) = authorization {
        request = request.header(AUTHORIZATION, authorization);
    }
    let request = request
        .body(Full::new(Bytes::from(request_body)))
        .expect("the endpoint's path and host were parsed from a URL");
    let response = request_sender
        .send_request(request)
        .await
        .map_err(exchange_failure)?;
    let status = response.status();
    let body = Limited::new(response.into_body(), max_response_bytes)
        .collect()
        .await;
    connection_task.abort();
    match body {
        Ok(body) => Ok((status, Some(body.to_bytes()))),
        Err(error) if error.is::<LengthLimitError>() => Ok((status, None)),
        Err(error) => Err(TransportFailure::Exchange(error.to_string())),
    }
}

#[cfg(test)]
#[path = "json_rpc_client_test.rs"]
mod json_rpc_client_test;
