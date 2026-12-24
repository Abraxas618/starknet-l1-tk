//! Address gossip over localhost (design §1.5): a node asks the peers it dials for addresses,
//! records what its peers tell it, and tells a peer that dials it and asks.

#![expect(
    clippy::unwrap_used,
    reason = "a helper of a flow test fails the test by panicking"
)]

#[path = "common/test_config.rs"]
mod test_config;
#[path = "common/test_peer.rs"]
mod test_peer;

use std::net::SocketAddr;

use starknet_pq_discovery::{AddressPolicy, PeerAddress, SeenAddress};
use starknet_pq_net::framing::write_message;
use starknet_pq_net::service::NodeHandle;
use starknet_pq_net::transport::accept_peer;
use starknet_pq_net::unix_clock::now_secs;
use starknet_pq_p2p::message::Message;
use starknet_pq_p2p::units::PingNonce;
use tokio::net::TcpListener;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use crate::test_config::NETWORK;
use crate::test_peer::{
    NOT_WITHIN_A_TEST, WAIT, dialing_peer, exchange_handshakes, next_message, spawn_node,
};

/// How long the node ages an address a peer relays to it (design §1.5).
const TWO_HOURS_SECS: u64 = 2 * 60 * 60;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_asks_a_peer_it_dials_and_does_not_answer_it() {
    let node = spawn_node_with_policy(AddressPolicy::PrivateNetwork).await;
    let (mut from_node, mut to_node) = dialed_peer(&node).await;
    assert_eq!(next_message(&mut from_node).await, Message::GetAddr);

    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    assert_nothing_before_the_pong(&mut from_node, &mut to_node).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_tells_a_peer_that_asks_the_address_another_told_it_once() {
    let node = spawn_node_with_policy(AddressPolicy::PrivateNetwork).await;
    let (mut from_node, mut to_node) = dialed_peer(&node).await;
    assert_eq!(next_message(&mut from_node).await, Message::GetAddr);
    let told = seen_address(1, now_secs());
    write_message(&mut to_node, &Message::Addr(vec![told]))
        .await
        .unwrap();
    assert_nothing_before_the_pong(&mut from_node, &mut to_node).await;

    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    // A relayed address is aged by the penalty.
    assert_eq!(
        next_message(&mut from_node).await,
        Message::Addr(vec![SeenAddress {
            address: told.address,
            last_seen: told.last_seen - TWO_HOURS_SECS,
        }])
    );
    // The peer's second question gets no answer.
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    assert_nothing_before_the_pong(&mut from_node, &mut to_node).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_takes_one_address_from_a_peer_it_did_not_ask() {
    let node = spawn_node_with_policy(AddressPolicy::PrivateNetwork).await;
    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    let now = now_secs();
    let told = vec![seen_address(1, now), seen_address(2, now)];
    write_message(&mut to_node, &Message::Addr(told.clone()))
        .await
        .unwrap();
    assert_nothing_before_the_pong(&mut from_node, &mut to_node).await;

    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    assert_eq!(
        next_message(&mut from_node).await,
        Message::Addr(vec![SeenAddress {
            address: told[0].address,
            last_seen: now - TWO_HOURS_SECS,
        }])
    );
}

/// On the internet a node tells at most 23% of its book, rounded down, and an address the
/// internet does not route never enters that book: of the 8 routed addresses it was told the
/// node tells 1, where a book that also held the unrouted one would tell 2 of 9, and an empty
/// one none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_on_the_internet_tells_a_share_of_the_routed_addresses_it_was_told() {
    let node = spawn_node_with_policy(AddressPolicy::Internet).await;
    let (mut from_node_to_source, mut source_to_node) = dialed_peer(&node).await;
    assert_eq!(
        next_message(&mut from_node_to_source).await,
        Message::GetAddr
    );
    let last_seen = now_secs();
    // Each in a group of its own, so that the book spreads them over its buckets and no two
    // meet in one slot.
    let routed_addresses: Vec<PeerAddress> = (1..=8)
        .map(|group| PeerAddress::new(SocketAddr::from(([8, group, 0, 1], 9000))))
        .collect();
    let unrouted_address = PeerAddress::new(SocketAddr::from(([10, 0, 0, 1], 9000)));
    let told_addresses = routed_addresses
        .iter()
        .copied()
        .chain([unrouted_address])
        .map(|address| SeenAddress { address, last_seen })
        .collect();
    write_message(&mut source_to_node, &Message::Addr(told_addresses))
        .await
        .unwrap();
    assert_nothing_before_the_pong(&mut from_node_to_source, &mut source_to_node).await;

    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    let Message::Addr(shared_addresses) = next_message(&mut from_node).await else {
        panic!("the node's answer to a question for addresses is not addresses");
    };
    let [shared] = shared_addresses.as_slice() else {
        panic!("the node told {shared_addresses:?}, not one address");
    };
    assert!(
        routed_addresses.contains(&shared.address),
        "the node told {shared:?}, which is none of the routed addresses"
    );
    assert_eq!(shared.last_seen, last_seen - TWO_HOURS_SECS);
}

/// Sends the node a `Ping` and asserts that its `Pong` is the next message from the node: the
/// node handled what the peer sent before the `Ping`, and answered none of it.
async fn assert_nothing_before_the_pong(
    from_node: &mut OwnedReadHalf,
    to_node: &mut OwnedWriteHalf,
) {
    let nonce = PingNonce(0x5eed);
    write_message(to_node, &Message::Ping(nonce)).await.unwrap();
    assert_eq!(next_message(from_node).await, Message::Pong(nonce));
}

/// The address `10.0.0.<host>:9000`, last seen at `last_seen`.
fn seen_address(host: u8, last_seen: u64) -> SeenAddress {
    SeenAddress {
        address: PeerAddress::new(SocketAddr::from(([10, 0, 0, host], 9000))),
        last_seen,
    }
}

/// A node of this address policy that sends no ping within a test.
async fn spawn_node_with_policy(address_policy: AddressPolicy) -> NodeHandle {
    spawn_node(|config| {
        config.ping_interval = NOT_WITHIN_A_TEST;
        config.address_policy = address_policy;
    })
    .await
}

/// A peer that `node` dials, with the handshakes exchanged.
async fn dialed_peer(node: &NodeHandle) -> (OwnedReadHalf, OwnedWriteHalf) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    node.add_static_peer(listener.local_addr().unwrap())
        .await
        .unwrap();
    let (stream, addr) = tokio::time::timeout(WAIT, listener.accept())
        .await
        .expect("the node did not dial in time")
        .unwrap();
    let link = accept_peer(stream, addr, NETWORK, WAIT).await.unwrap();
    let (from_node, to_node) = link.stream.into_split();
    exchange_handshakes(from_node, to_node).await
}
