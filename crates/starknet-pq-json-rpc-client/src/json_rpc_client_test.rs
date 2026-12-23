use core::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::*;

const REQUEST_BODY: &str = r#"{"id":1}"#;
/// How long a test waits on a socket. An exchange with the stub takes milliseconds; a test
/// that waits this long fails, where it would hang.
const SOCKET_TIMEOUT: Duration = Duration::from_secs(30);

async fn within_socket_timeout<T>(waited_for: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(SOCKET_TIMEOUT, future)
        .await
        .unwrap_or_else(|_| panic!("{waited_for} did not finish within {SOCKET_TIMEOUT:?}"))
}

/// A listener on a free port of localhost, and the endpoint of its path `/rpc`.
async fn listener_and_endpoint() -> (TcpListener, JsonRpcEndpoint) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/rpc", listener.local_addr().unwrap());
    (listener, JsonRpcEndpoint::from_url(&url).unwrap())
}

/// Accepts one connection and reads the request on it, up to the end of [`REQUEST_BODY`].
async fn accept_request(listener: &TcpListener) -> (TcpStream, String) {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut received = Vec::new();
    while !received.ends_with(REQUEST_BODY.as_bytes()) {
        assert_ne!(stream.read_buf(&mut received).await.unwrap(), 0);
    }
    (stream, String::from_utf8(received).unwrap())
}

/// A server that answers one request with `response` as it is and closes. Returns its endpoint
/// and the request it read.
async fn stub_server(response: Vec<u8>) -> (JsonRpcEndpoint, JoinHandle<String>) {
    let (listener, endpoint) = listener_and_endpoint().await;
    let server = tokio::spawn(async move {
        let (mut stream, request) = accept_request(&listener).await;
        // A client that stops reading an answer it refuses may close first.
        let _ = stream.write_all(&response).await;
        let _ = stream.shutdown().await;
        request
    });
    (endpoint, server)
}

/// What `exchange` returns when the server answers with `response`.
async fn exchange_against(
    response: Vec<u8>,
) -> Result<(StatusCode, Option<Bytes>), TransportFailure> {
    let (endpoint, server) = stub_server(response).await;
    let outcome = within_socket_timeout(
        "the exchange",
        exchange(
            &endpoint,
            None,
            REQUEST_BODY.to_owned(),
            LEAST_MAX_RESPONSE_BYTES,
        ),
    )
    .await;
    within_socket_timeout("the stub server", server)
        .await
        .unwrap();
    outcome
}

#[tokio::test]
async fn posts_the_body_with_the_authorization_header_only_when_given_one() {
    for (authorization, authorization_line) in [
        (None, ""),
        (
            Some(HeaderValue::from_static("Bearer token")),
            "authorization: Bearer token\r\n",
        ),
    ] {
        let (endpoint, server) =
            stub_server(b"HTTP/1.1 404 Not Found\r\ncontent-length: 2\r\n\r\nno".to_vec()).await;
        let outcome = within_socket_timeout(
            "the exchange",
            exchange(
                &endpoint,
                authorization,
                REQUEST_BODY.to_owned(),
                LEAST_MAX_RESPONSE_BYTES,
            ),
        )
        .await;
        assert_eq!(
            outcome,
            Ok((StatusCode::NOT_FOUND, Some(Bytes::from_static(b"no"))))
        );
        let request = within_socket_timeout("the stub server", server)
            .await
            .unwrap();
        assert_eq!(
            request,
            format!(
                "POST /rpc HTTP/1.1\r\nhost: {}\r\ncontent-type: application/json\r\n\
                 {authorization_line}content-length: 8\r\n\r\n{REQUEST_BODY}",
                endpoint.host_and_port()
            )
        );
    }
}

#[tokio::test]
async fn reads_a_body_at_the_limit_and_gives_none_for_one_byte_more() {
    let response_with_body_of = |num_body_bytes: usize| {
        format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {num_body_bytes}\r\n\r\n{}",
            "b".repeat(num_body_bytes)
        )
        .into_bytes()
    };
    assert_eq!(
        exchange_against(response_with_body_of(LEAST_MAX_RESPONSE_BYTES)).await,
        Ok((
            StatusCode::OK,
            Some(Bytes::from("b".repeat(LEAST_MAX_RESPONSE_BYTES)))
        ))
    );
    assert_eq!(
        exchange_against(response_with_body_of(LEAST_MAX_RESPONSE_BYTES + 1)).await,
        Ok((StatusCode::OK, None))
    );
}

#[tokio::test]
async fn fails_on_an_answer_cut_off_before_its_end() {
    for response in [
        &b""[..],
        b"HTTP/1.1 200 OK\r\ncontent-le",
        b"HTTP/1.1 200 OK\r\ncontent-length: 3\r\n\r\nno",
    ] {
        // The description is the HTTP library's, so only the kind is pinned.
        let outcome = exchange_against(response.to_vec()).await;
        assert!(
            matches!(outcome, Err(TransportFailure::Exchange(_))),
            "{outcome:?}"
        );
    }
}

#[tokio::test]
async fn reads_a_head_at_the_limit_and_fails_on_one_byte_more() {
    let response_with_head_of = |num_head_bytes: usize| {
        let head_around_padding = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\nx-padding: \r\n\r\n";
        let padding = "p".repeat(num_head_bytes - head_around_padding.len());
        let head = format!("HTTP/1.1 200 OK\r\ncontent-length: 0\r\nx-padding: {padding}\r\n\r\n");
        assert_eq!(head.len(), num_head_bytes);
        head.into_bytes()
    };
    assert_eq!(
        exchange_against(response_with_head_of(LEAST_MAX_RESPONSE_BYTES)).await,
        Ok((StatusCode::OK, Some(Bytes::new())))
    );
    // The description is the HTTP library's, so only the kind is pinned.
    assert!(matches!(
        exchange_against(response_with_head_of(LEAST_MAX_RESPONSE_BYTES + 1)).await,
        Err(TransportFailure::Exchange(_))
    ));
}

#[tokio::test]
#[should_panic(expected = "max_response_bytes is under 8192")]
async fn panics_on_a_limit_under_the_least_one_before_it_connects() {
    let (listener, endpoint) = listener_and_endpoint().await;
    // With nobody listening a connection would be refused, which is an error and no panic.
    drop(listener);
    let _ = within_socket_timeout(
        "the exchange",
        exchange(
            &endpoint,
            None,
            REQUEST_BODY.to_owned(),
            LEAST_MAX_RESPONSE_BYTES - 1,
        ),
    )
    .await;
}

#[tokio::test]
async fn dropping_the_exchange_closes_its_connection() {
    let (listener, endpoint) = listener_and_endpoint().await;
    let exchange_task = tokio::spawn(async move {
        exchange(
            &endpoint,
            None,
            REQUEST_BODY.to_owned(),
            LEAST_MAX_RESPONSE_BYTES,
        )
        .await
    });
    let (mut stream, _) = within_socket_timeout("the request", accept_request(&listener)).await;
    exchange_task.abort();
    let mut after_request = Vec::new();
    within_socket_timeout("the close", stream.read_to_end(&mut after_request))
        .await
        .unwrap();
    assert_eq!(after_request, b"");
}
