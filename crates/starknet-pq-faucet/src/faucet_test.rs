use std::fs;
use std::net::{IpAddr, Ipv4Addr};

use serde_json::{Value, json};

use super::*;
use crate::node_stub::{NodeStub, result_answer};

/// The name a key file gives its scheme.
const SCHEME: &str = "SLH-BLAKE2s-128s";
const LOCALHOST: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

#[test]
fn bids_twice_the_minimum_within_the_maximum() {
    for (min_price, max_price, expected) in [
        (3, 100, 6),
        (3, 6, 6),
        (3, 5, 5),
        (3, 3, 3),
        (u128::MAX - 1, u128::MAX, u128::MAX),
    ] {
        let fee_params = FeeParams::new(GasPrice(min_price), GasPrice(max_price)).unwrap();
        assert_eq!(bid(fee_params), GasPrice(expected));
    }
}

/// A faucet's error when its key file holds `key_line`, and the node is one that answers
/// `spq_getNetwork` with `network`.
async fn start_error(key_line: &str, network: Value) -> FaucetError {
    let stub = NodeStub::serve(move |_| Some(result_answer(&network))).await;
    let directory = tempfile::tempdir().unwrap();
    let key_file = directory.path().join("key");
    fs::write(&key_file, key_line).unwrap();
    Faucet::start(FaucetConfig {
        key_file,
        node: NodeClient::new(&stub.url).unwrap(),
        listen: LOCALHOST,
        is_behind_load_balancer: false,
        wallet_url: None,
    })
    .await
    .err()
    .unwrap()
}

#[tokio::test]
async fn an_error_shows_no_text_of_the_key_file() {
    let seed = "0123456789abcdef";
    for key_line in [
        format!("{SCHEME} {seed}"),
        format!("{SCHEME} {seed}x"),
        format!("{seed} {SCHEME}"),
        format!("{SCHEME} {seed}\n{seed}\n"),
        seed.repeat(200),
    ] {
        let error = start_error(&key_line, json!({})).await;
        assert!(matches!(error, FaucetError::KeyFile(_)), "{error:?}");
        assert!(!format!("{error} {error:?}").contains("0123"), "{error:?}");
    }
}

#[tokio::test]
async fn does_not_start_without_the_nodes_network() {
    let error = start_error(&format!("{SCHEME} {}", "00".repeat(48)), json!({})).await;
    assert!(
        matches!(error, FaucetError::Node(NodeCallError::MalformedAnswer)),
        "{error:?}"
    );
}
