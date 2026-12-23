use core::ops::RangeInclusive;
use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::StatusCode;
use jsonrpsee::{Extensions, RpcModule};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use starknet_pq_ledger_core::{GasPrice, NetworkId, SignatureScheme, SigningKey, to_prefixed_hex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;
use tokio::time::Instant;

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
async fn a_body_past_the_apis_limit_is_refused() {
    let server = start_server(false).await;
    let max_bytes = usize::try_from(ApiLimits::default().max_request_bytes).unwrap();
    let request = post("", "").replace(
        "Content-Length: 0",
        &format!("Content-Length: {}", max_bytes + 1),
    );
    let answer = exchange(server, &request).await;
    assert!(answer.starts_with("HTTP/1.1 413 "), "{answer}");
}

/// The clock is paused and jumps ahead whenever every task waits, so the time passes at once.
#[tokio::test(start_paused = true)]
async fn a_request_that_does_not_arrive_in_time_closes_its_connection() {
    let server = start_server(false).await;
    let body_missing = post("", "{}").replace("Content-Length: 2", "Content-Length: 3");
    for request in ["POST /v0 HTTP/1.1\r\n", &body_missing] {
        let started = Instant::now();
        assert_eq!(exchange(server, request).await, "");
        assert_eq!(started.elapsed().as_secs(), REQUEST_TIMEOUT.as_secs());
    }
}

#[tokio::test(start_paused = true)]
async fn a_load_balancers_idle_connection_outlives_the_load_balancers_own_limit() {
    let server = start_server(true).await;
    let started = Instant::now();
    assert_eq!(exchange(server, "").await, "");
    assert!(started.elapsed() > Duration::from_secs(600));
}

#[tokio::test]
async fn a_connection_past_the_limit_is_closed_until_another_closes() {
    let server = start_server_with(false, 2).await;
    let mut open_connections = Vec::new();
    for _ in 0..2 {
        open_connections.push(TcpStream::connect(server).await.unwrap());
    }
    let mut refused = TcpStream::connect(server).await.unwrap();
    assert_eq!(refused.read(&mut [0]).await.unwrap(), 0);

    open_connections.pop();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut stream = TcpStream::connect(server).await.unwrap();
        let request = "GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let mut answer = String::new();
        // A connection the server closes at once may fail the write or the read.
        if stream.write_all(request.as_bytes()).await.is_ok()
            && stream.read_to_string(&mut answer).await.is_ok()
            && answer.starts_with("HTTP/1.1 200 ")
        {
            break;
        }
        assert!(Instant::now() < deadline, "no connection was taken again");
    }
}

#[tokio::test]
async fn each_call_of_a_batch_counts_against_the_clients_limit() {
    let scheme = SignatureScheme::SlhBlake2s128s;
    let key = SigningKey::from_seed(scheme, &vec![1; scheme.seed_bytes()]).unwrap();
    let faucet = key.address();
    let payer = Payer::new(key, NetworkId(1), GasPrice(1));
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
