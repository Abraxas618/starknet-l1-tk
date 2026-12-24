use core::ops::RangeInclusive;
use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::StatusCode;
use jsonrpsee::{Extensions, RpcModule};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use starknet_pq_ledger_core::{ChainId, GasPrice, SignatureScheme, SigningKey, to_prefixed_hex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;
use tokio::time::{self, Instant};

use super::*;
use crate::Payer;
use crate::faucet_methods::faucet_methods;
use crate::payout_desk::PayoutDesk;

#[derive(Clone)]
struct Healthy;

impl HealthCheck for Healthy {
    async fn check(&self) -> (StatusCode, String) {
        (StatusCode::OK, String::from("{}"))
    }
}

/// Starts a server whose method `client` answers whom the server takes the client for, or `null`.
async fn start_server(is_behind_load_balancer: bool) -> SocketAddr {
    start_server_with(is_behind_load_balancer, MAX_OPEN_CONNECTIONS).await
}

async fn start_server_with(
    is_behind_load_balancer: bool,
    max_open_connections: usize,
) -> SocketAddr {
    let mut module = RpcModule::new(());
    module
        .register_method("client", |_, (), extensions: &Extensions| match extensions
            .get::<ClientAddress>()
            .unwrap()
        {
            ClientAddress::Known(address) => Some(address.to_string()),
            ClientAddress::Unknown => None,
        })
        .unwrap();
    serve_methods(module.into(), is_behind_load_balancer, max_open_connections).await
}

/// Serves `methods` on a free port until the test's runtime ends.
async fn serve_methods(
    methods: Methods,
    is_behind_load_balancer: bool,
    max_open_connections: usize,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(
        listener,
        FaucetPage::new(None),
        methods,
        Healthy,
        is_behind_load_balancer,
        max_open_connections,
    ));
    address
}

/// The answer to the bytes `request`, read until the server closes the connection.
async fn exchange(server: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(server).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

/// A `POST /v0` of `body`, with the lines `headers`, on a connection that closes after it.
fn post(headers: &str, body: &str) -> String {
    let num_bytes = body.len();
    format!(
        "POST /v0 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {num_bytes}\r\n{headers}\r\n{body}"
    )
}

/// The JSON body of the answer to a `POST /v0` of `body`, with the lines `headers`.
async fn answer_of(server: SocketAddr, headers: &str, body: &Value) -> Value {
    let answer = exchange(server, &post(headers, &body.to_string())).await;
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    // As a node's API: a page of any origin may read the answer.
    assert!(head.contains("access-control-allow-origin: *"), "{head}");
    serde_json::from_str(body).unwrap()
}

/// Whom the server takes the sender of a request with `headers` for.
async fn client_of(server: SocketAddr, headers: &str) -> Value {
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "client"});
    answer_of(server, headers, &call).await["result"].take()
}

/// The start of an answer: what a server that waits for a request's body writes.
const CONTINUE: &str = "HTTP/1.1 100 Continue\r\n\r\n";
/// The body that the requests of [`begin_post`] leave out.
const CALL: &str = r#"{"jsonrpc":"2.0","id":1,"method":"client"}"#;

/// Sends a `POST /v0` with the lines `headers` without its body, and reads the start of what the
/// server writes: [`CONTINUE`] if the server waits for the body, whose request is then in progress,
/// or as many bytes of its answer.
async fn begin_post(server: SocketAddr, headers: &str) -> (TcpStream, String) {
    let request = post(&format!("Expect: 100-continue\r\n{headers}"), CALL);
    let head = request.strip_suffix(CALL).unwrap();
    let mut stream = TcpStream::connect(server).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut start = [0; CONTINUE.len()];
    stream.read_exact(&mut start).await.unwrap();
    (stream, String::from_utf8(start.to_vec()).unwrap())
}

/// As many unfinished requests with the lines `headers` as a client may have in progress.
async fn begin_most_posts(server: SocketAddr, headers: &str) -> Vec<TcpStream> {
    let mut unfinished = Vec::new();
    for _ in 0..MAX_REQUESTS_PER_CLIENT {
        let (stream, start) = begin_post(server, headers).await;
        assert_eq!(start, CONTINUE);
        unfinished.push(stream);
    }
    unfinished
}

/// Sends the body of a request that waits for it, and asserts that it is answered.
async fn finish_post(mut unfinished: TcpStream) {
    unfinished.write_all(CALL.as_bytes()).await.unwrap();
    let mut answer = String::new();
    unfinished.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
}

#[tokio::test]
async fn a_client_with_sixteen_unfinished_requests_is_refused_and_others_are_served() {
    let server = start_server(true).await;
    let first_client = "X-Forwarded-For: 192.0.2.1, 198.51.100.7\r\n";
    let second_client = "X-Forwarded-For: 192.0.2.2, 198.51.100.7\r\n";
    // Requests that name no client are limited as those of one.
    for (limited, other) in [(first_client, second_client), ("", first_client)] {
        let mut unfinished = begin_most_posts(server, limited).await;
        assert_eq!(unfinished.len(), 16);

        // Refused before its body, which it has not sent.
        let (mut refused, mut answer) = begin_post(server, limited).await;
        refused.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 429 "), "{answer}");
        // As a node's API: a page of any origin may read the answer.
        assert!(
            answer.contains("access-control-allow-origin: *"),
            "{answer}"
        );

        finish_post(begin_post(server, other).await.0).await;
        for path in ["/", "/health"] {
            let request = format!(
                "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{limited}\r\n"
            );
            let answer = exchange(server, &request).await;
            assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
        }

        finish_post(unfinished.pop().unwrap()).await;
        let (served_again, start) = begin_post(server, limited).await;
        assert_eq!(start, CONTINUE);
        finish_post(served_again).await;
        for unfinished in unfinished {
            finish_post(unfinished).await;
        }
    }
}

#[tokio::test]
async fn a_client_that_aborts_its_requests_is_served_again() {
    let server = start_server(false).await;
    drop(begin_most_posts(server, "").await);
    let deadline = Instant::now() + Duration::from_secs(10);
    // The server learns of each closed connection in its own time.
    while begin_post(server, "").await.1 != CONTINUE {
        assert!(Instant::now() < deadline, "no request was taken again");
    }
}

/// Moves the clock of the test's runtime ahead by `duration`. It is paused for that moment only: a
/// paused clock jumps ahead while bytes are on their way.
async fn pass_time(duration: Duration) {
    time::pause();
    time::advance(duration).await;
    time::resume();
}

/// Asserts that the server closes `stream` now, and writes nothing before.
async fn assert_closes(stream: &mut TcpStream) {
    let read = time::timeout(Duration::from_secs(10), stream.read(&mut [0])).await;
    assert_eq!(read.unwrap().unwrap(), 0);
}

#[tokio::test]
async fn a_client_whose_bodies_do_not_arrive_in_time_is_served_again() {
    let server = start_server(false).await;
    let unfinished = begin_most_posts(server, "").await;
    let last_seconds = Duration::from_secs(10);
    pass_time(REQUEST_TIMEOUT - last_seconds).await;
    let (_refused, start) = begin_post(server, "").await;
    assert!(start.starts_with("HTTP/1.1 429 "), "{start}");

    pass_time(last_seconds).await;
    for mut timed_out in unfinished {
        assert_closes(&mut timed_out).await;
    }
    assert_eq!(begin_post(server, "").await.1, CONTINUE);
}

#[tokio::test]
async fn the_client_is_the_socket_peer_whatever_the_header_claims() {
    let server = start_server(false).await;
    let forged = "X-Forwarded-For: 192.0.2.1, 198.51.100.7\r\n";
    for headers in ["", forged] {
        assert_eq!(client_of(server, headers).await, "127.0.0.1");
    }
}

#[tokio::test]
async fn behind_a_load_balancer_the_client_is_the_one_it_names() {
    let server = start_server(true).await;
    assert_eq!(client_of(server, "").await, Value::Null);
    for headers in [
        "X-Forwarded-For: 192.0.2.1, 198.51.100.7\r\n",
        "X-Forwarded-For: 203.0.113.9\r\nx-forwarded-for: 192.0.2.1, 198.51.100.7\r\n",
    ] {
        assert_eq!(client_of(server, headers).await, "192.0.2.1");
    }
}

#[tokio::test]
async fn the_health_check_needs_no_client() {
    let server = start_server(true).await;
    let request = "GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let answer = exchange(server, request).await;
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
}

/// The head and the body of the answer to a request for the page with `method`.
async fn page_answer(server: SocketAddr, method: &str) -> (String, String) {
    let request = format!("{method} / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    let answer = exchange(server, &request).await;
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head.to_owned(), body.to_owned())
}

#[tokio::test]
async fn the_page_may_run_its_own_style_and_script_and_call_the_faucet_alone() {
    let server = start_server(true).await;
    let (head, body) = page_answer(server, "GET").await;
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    for header in [
        "content-type: text/html; charset=utf-8",
        "cache-control: no-cache",
        "x-content-type-options: nosniff",
        "referrer-policy: no-referrer",
    ] {
        assert!(head.lines().any(|line| line == header), "{header}: {head}");
    }
    assert!(body.starts_with("<!doctype html>\n"), "{body}");
    assert!(body.ends_with("</html>\n"), "{body}");

    let policy = head
        .lines()
        .find_map(|line| line.strip_prefix("content-security-policy: "))
        .unwrap();
    // The hash of what a browser finds between the tags of the page it got.
    let hash_of = |tag: &str| {
        let (_, rest) = body.split_once(&format!("<{tag}>")).unwrap();
        let (text, _) = rest.split_once(&format!("</{tag}>")).unwrap();
        STANDARD.encode(Sha256::digest(text))
    };
    let (style_hash, script_hash) = (hash_of("style"), hash_of("script"));
    assert_eq!(
        policy,
        format!(
            "default-src 'none'; style-src 'sha256-{style_hash}'; \
             script-src 'sha256-{script_hash}'; connect-src 'self'; base-uri 'none'; \
             form-action 'none'; frame-ancestors 'none'"
        )
    );
}

#[tokio::test]
async fn the_page_answers_head_without_a_body_and_refuses_other_methods() {
    let server = start_server(false).await;
    let (head, body) = page_answer(server, "HEAD").await;
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    assert_eq!(body, "");
    let (head, body) = page_answer(server, "POST").await;
    assert!(head.starts_with("HTTP/1.1 405 "), "{head}");
    assert!(head.contains("\r\nallow: GET, HEAD\r\n"), "{head}");
    assert_eq!(body, "");
}

#[tokio::test]
async fn a_body_past_the_limit_is_refused_and_one_at_it_is_not() {
    let server = start_server(false).await;
    let max_bytes = usize::try_from(MAX_REQUEST_BYTES).unwrap();
    let body_of = |num_bytes: usize| format!("{:<num_bytes$}", "{}");
    let answer = exchange(server, &post("", &body_of(max_bytes))).await;
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    let answer = exchange(server, &post("", &body_of(max_bytes + 1))).await;
    assert!(answer.starts_with("HTTP/1.1 413 "), "{answer}");
}

#[test]
fn the_longest_batch_of_payout_requests_is_within_the_limit() {
    let call =
        r#"{"jsonrpc":"2.0","id":10,"method":"faucet_requestPayout","params":{"address":""}},"#;
    let address_bytes = 2 + 2 * 32;
    let max_calls = usize::try_from(ApiLimits::default().max_batch_calls).unwrap();
    assert!(
        (call.len() + address_bytes) * max_calls <= usize::try_from(MAX_REQUEST_BYTES).unwrap()
    );
}

#[tokio::test]
async fn a_head_that_does_not_arrive_in_time_closes_its_connection() {
    let server = start_server(false).await;
    let mut stream = TcpStream::connect(server).await.unwrap();
    // Once the first request is answered, the server has the start of the second.
    let requests = "GET /health HTTP/1.1\r\nHost: localhost\r\n\r\nPOST /v0 HTTP/1.1\r\n";
    stream.write_all(requests.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    while !answer.ends_with(b"{}") {
        assert_ne!(stream.read_buf(&mut answer).await.unwrap(), 0);
    }
    let last_seconds = Duration::from_secs(5);
    pass_time(REQUEST_TIMEOUT - last_seconds).await;
    // A fixed wait, to show that the connection is not closed yet.
    let early_read = time::timeout(Duration::from_millis(100), stream.read(&mut [0])).await;
    assert!(early_read.is_err(), "{early_read:?}");

    pass_time(last_seconds).await;
    assert_closes(&mut stream).await;
}

/// The clock is paused and jumps ahead whenever every task waits, so the time passes at once.
#[tokio::test(start_paused = true)]
async fn a_load_balancers_idle_connection_outlives_the_load_balancers_own_limit() {
    let server = start_server(true).await;
    let started = Instant::now();
    assert_eq!(exchange(server, "").await, "");
    assert!(started.elapsed() > Duration::from_secs(600));
}

/// Whether the server answers its health check on a new connection.
async fn takes_a_connection(server: SocketAddr) -> bool {
    let mut stream = TcpStream::connect(server).await.unwrap();
    let request = "GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let mut answer = String::new();
    // A connection the server closes at once may fail the write or the read.
    stream.write_all(request.as_bytes()).await.is_ok()
        && stream.read_to_string(&mut answer).await.is_ok()
        && answer.starts_with("HTTP/1.1 200 ")
}

#[tokio::test]
async fn a_connection_past_the_limit_is_closed_until_another_closes() {
    // The limit on all connections, and the one on those of an address.
    for (max_open_connections, num_taken) in
        [(2, 2), (MAX_OPEN_CONNECTIONS, MAX_CONNECTIONS_PER_CLIENT)]
    {
        let server = start_server_with(false, max_open_connections).await;
        let mut open_connections = Vec::new();
        for _ in 0..num_taken {
            open_connections.push(TcpStream::connect(server).await.unwrap());
        }
        assert!(!takes_a_connection(server).await);

        open_connections.pop();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !takes_a_connection(server).await {
            assert!(Instant::now() < deadline, "no connection was taken again");
        }
    }
}

#[tokio::test]
async fn a_load_balancer_may_open_more_connections_than_a_client() {
    let server = start_server(true).await;
    let mut open_connections = Vec::new();
    for _ in 0..MAX_CONNECTIONS_PER_CLIENT {
        open_connections.push(TcpStream::connect(server).await.unwrap());
    }
    assert!(takes_a_connection(server).await);
}

#[tokio::test]
async fn each_call_of_a_batch_counts_against_the_clients_limit() {
    let scheme = SignatureScheme::SlhBlake2s128s;
    let key = SigningKey::from_seed(scheme, &vec![1; scheme.seed_bytes()]).unwrap();
    let faucet = key.address();
    let payer = Payer::new(key, ChainId::DEVNET, GasPrice(1));
    let desk = Arc::new(Mutex::new(PayoutDesk::new(faucet, payer)));
    let methods = faucet_methods(faucet, desk).unwrap().into();
    let server = serve_methods(methods, false, MAX_OPEN_CONNECTIONS).await;
    // The answers to a batch that asks for a payout for each of the addresses `numbers`.
    let request_payouts = async |numbers: RangeInclusive<u8>| {
        let batch: Vec<Value> = numbers
            .map(|number| {
                let params = json!({"address": to_prefixed_hex(&[number; 32])});
                json!({
                    "jsonrpc": "2.0", "id": number, "method": "faucet_requestPayout",
                    "params": params,
                })
            })
            .collect();
        let answers = answer_of(server, "", &Value::Array(batch)).await;
        let Value::Array(answers) = answers else {
            panic!("a batch is answered with a list, not {answers}");
        };
        answers
    };

    // Forty, then twelve: the client's limit falls after the tenth of the second batch.
    let first_answers = request_payouts(1..=40).await;
    assert_eq!(first_answers.len(), 40);
    let second_answers = request_payouts(41..=52).await;
    let (last_queued, limited) = second_answers.split_at(10);
    for answer in first_answers.iter().chain(last_queued) {
        assert_eq!(answer["result"]["state"], "queued", "{answer}");
    }
    let [fifty_first, fifty_second] = limited else {
        panic!("twelve answers, not {second_answers:?}");
    };
    for answer in [fifty_first, fifty_second] {
        assert_eq!(
            answer["error"],
            json!({"code": 3, "message": "CLIENT_LIMIT"})
        );
    }
}
