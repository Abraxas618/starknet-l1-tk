use http::StatusCode;
use hyper::client::conn::http2;
use hyper_util::rt::{TokioExecutor, TokioIo};
use jsonrpsee::server::stop_channel;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};
use tokio::spawn;
use tokio::time::{Instant, advance, sleep};

use super::*;

#[test]
fn default_connection_budget_allows_an_idle_socket_per_active_request() {
    let limits = ApiLimits::default();
    assert_eq!(limits.max_connections, 256);
    assert_eq!(limits.max_open_connections, 512);
}

#[test]
fn concurrency_limits_require_a_positive_supported_permit_count() {
    for limit in [1, Semaphore::MAX_PERMITS] {
        assert_eq!(
            concurrency_limit("limit", limit)
                .unwrap()
                .available_permits(),
            limit
        );
    }
    for limit in [0, Semaphore::MAX_PERMITS + 1] {
        assert_eq!(
            concurrency_limit("limit", limit).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_long_keep_alive_does_not_extend_the_first_request_deadline() {
    let (mut client, server) = duplex(1024);
    let (stop_handle, _handle) = stop_channel();
    let service = service_fn(|_: HttpRequest| async {
        Ok::<_, BoxError>(HttpResponse::new(HttpBody::empty()))
    });
    let started = Instant::now();
    let server_task = spawn(serve_connection(
        server,
        service,
        stop_handle,
        Duration::from_secs(620),
    ));
    client.write_all(b"GET /health HTTP/1.1\r\n").await.unwrap();
    let mut answer = Vec::new();
    timeout(Duration::from_secs(31), client.read_to_end(&mut answer))
        .await
        .expect("the first request deadline closes the connection")
        .unwrap();
    assert!(answer.is_empty());
    assert_eq!(started.elapsed(), Duration::from_secs(30));
    server_task.await.unwrap();
}

/// On a single HTTP/2 connection the short call ends while the long one is still running.
#[tokio::test(start_paused = true)]
async fn the_last_http2_call_starts_the_idle_wait() {
    let idle_timeout = ApiLimits::default().idle_timeout;
    let (client, server) = duplex(4096);
    let (stop_handle, _handle) = stop_channel();
    let service = service_fn(move |request: HttpRequest| async move {
        if request.uri().path() == "/slow" {
            sleep(idle_timeout * 2).await;
        }
        Ok::<_, BoxError>(HttpResponse::new(HttpBody::empty()))
    });
    let server_task = spawn(serve_connection(server, service, stop_handle, idle_timeout));
    let (mut requests, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(client))
        .await
        .unwrap();
    let client_task = spawn(connection);
    let request = |path| Request::get(path).body(HttpBody::empty()).unwrap();
    let slow_call = requests.send_request(request("http://localhost/slow"));
    let quick_call = requests.send_request(request("http://localhost/quick"));
    assert_eq!(
        timeout(idle_timeout, quick_call)
            .await
            .unwrap()
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        timeout(idle_timeout * 3, slow_call)
            .await
            .unwrap()
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let answered_at = Instant::now();
    timeout(idle_timeout * 2, server_task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(answered_at.elapsed(), idle_timeout);
    client_task.abort();
}

#[tokio::test(start_paused = true)]
async fn a_response_that_keeps_making_progress_outlives_the_idle_interval() {
    let idle_timeout = ApiLimits::default().idle_timeout;
    let (mut client, server) = duplex(1024);
    let (stop_handle, _handle) = stop_channel();
    let body = "a".repeat(4096);
    let service = service_fn(move |_: HttpRequest| {
        let answer = HttpResponse::new(HttpBody::from(body.clone()));
        async { Ok::<_, BoxError>(answer) }
    });
    let server_task = spawn(serve_connection(server, service, stop_handle, idle_timeout));
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut answer = Vec::new();
    let mut buffer = [0; 1024];
    // Give the writer less than one idle interval between reads, more than one in all.
    for _ in 0..4 {
        timeout(idle_timeout, client.read_exact(&mut buffer))
            .await
            .unwrap()
            .unwrap();
        answer.extend_from_slice(&buffer);
        advance(idle_timeout / 2).await;
    }
    timeout(idle_timeout * 2, client.read_to_end(&mut answer))
        .await
        .unwrap()
        .unwrap();
    let response = String::from_utf8(answer).unwrap();
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    assert_eq!(body, "a".repeat(4096));
    server_task.await.unwrap();
}
