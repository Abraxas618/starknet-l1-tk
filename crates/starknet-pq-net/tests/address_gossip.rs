//! Address gossip over localhost (design §1.5): a node asks the peers it dials for addresses,
//! records what its peers tell it, tells a peer that dials it and asks, and forwards news of
//! an address to other peers.

#![expect(
    clippy::unwrap_used,
    reason = "a helper of a flow test fails the test by panicking"
)]

#[path = "common/test_config.rs"]
mod test_config;
#[path = "common/test_peer.rs"]
mod test_peer;

use std::net::SocketAddr;
use std::time::Duration;

use starknet_pq_discovery::{AddressPolicy, PeerAddress, SeenAddress};
use starknet_pq_net::framing::{read_message, write_message};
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
/// An address last seen this long ago is no news to forward (design §1.5).
const TEN_MINUTES_SECS: u64 = 10 * 60;
/// The mean wait of a test's node between two `Addr`s of forwarded addresses to one peer.
const FORWARD_INTERVAL: Duration = Duration::from_millis(20);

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

/// The node forwards an address to two peers. Of four here, the one that told it and the
/// one that sent no message about addresses get nothing, so the other two get it, with the
/// time it was told with.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_forwards_news_to_its_other_peers_that_asked_and_not_back() {
    let node = spawn_forwarding_node().await;
    let (mut from_node_to_source, mut source_to_node) = dialing_peer(&node).await;
    let (mut from_node_to_silent, _silent_to_node) = dialing_peer(&node).await;
    let mut asking_peers = Vec::new();
    for _ in 0..2 {
        let (mut from_node, mut to_node) = dialing_peer(&node).await;
        write_message(&mut to_node, &Message::GetAddr)
            .await
            .unwrap();
        assert_eq!(next_message(&mut from_node).await, Message::Addr(vec![]));
        asking_peers.push((from_node, to_node));
    }

    let news = seen_address(1, now_secs());
    write_message(&mut source_to_node, &Message::Addr(vec![news]))
        .await
        .unwrap();
    for (from_node, _to_node) in &mut asking_peers {
        assert_eq!(next_message(from_node).await, Message::Addr(vec![news]));
    }
    tokio::join!(
        assert_nothing_forwarded(&mut from_node_to_source),
        assert_nothing_forwarded(&mut from_node_to_silent),
    );
}

/// The peer that is told gets exactly the fresh address: the one last seen ten minutes ago,
/// which the node heard first, is in no `Addr` before it or with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_forwards_no_address_last_seen_ten_minutes_ago() {
    let node = spawn_forwarding_node().await;
    let (mut from_node_to_source, mut source_to_node) = answering_dialed_peer(&node, vec![]).await;
    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    assert_eq!(next_message(&mut from_node).await, Message::Addr(vec![]));

    let now = now_secs();
    let old_news = seen_address(1, now - TEN_MINUTES_SECS);
    let news = seen_address(2, now);
    for told in [old_news, news] {
        write_message(&mut source_to_node, &Message::Addr(vec![told]))
            .await
            .unwrap();
    }
    assert_eq!(
        next_message(&mut from_node).await,
        Message::Addr(vec![news])
    );
    assert_nothing_forwarded(&mut from_node_to_source).await;
}

/// The peer that is told gets exactly the address of the second `Addr`: the first is the
/// answer to the node's question, which is in no `Addr` before it or with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_forwards_no_address_of_the_answer_to_its_question() {
    let node = spawn_forwarding_node().await;
    // The peer asks while the book is empty, so it knows no address the source tells.
    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    assert_eq!(next_message(&mut from_node).await, Message::Addr(vec![]));

    let now = now_secs();
    let (_from_node_to_source, mut source_to_node) =
        answering_dialed_peer(&node, vec![seen_address(1, now)]).await;
    let news = seen_address(2, now);
    write_message(&mut source_to_node, &Message::Addr(vec![news]))
        .await
        .unwrap();
    assert_eq!(
        next_message(&mut from_node).await,
        Message::Addr(vec![news])
    );
}

/// A peer knows every address of an `Addr` it sent, also one past its allowance that the node
/// did not take: when another peer tells the node that address, it is forwarded to the third
/// peer and not to the one that named it first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_forwards_no_address_to_a_peer_that_told_it_past_its_allowance() {
    let node = spawn_forwarding_node().await;
    let now = now_secs();
    let (taken, not_taken) = (seen_address(1, now), seen_address(2, now));
    // A peer that dialed the node may tell one address unasked.
    let (mut from_node_to_teller, mut teller_to_node) = dialing_peer(&node).await;
    write_message(&mut teller_to_node, &Message::Addr(vec![taken, not_taken]))
        .await
        .unwrap();
    assert_nothing_before_the_pong(&mut from_node_to_teller, &mut teller_to_node).await;
    let (mut from_node, mut to_node) = dialing_peer(&node).await;
    write_message(&mut to_node, &Message::GetAddr)
        .await
        .unwrap();
    // The node took the first address alone, and tells it aged.
    assert_eq!(
        next_message(&mut from_node).await,
        Message::Addr(vec![SeenAddress {
            address: taken.address,
            last_seen: taken.last_seen - TWO_HOURS_SECS,
        }])
    );

    let (_from_node_to_source, mut source_to_node) = answering_dialed_peer(&node, vec![]).await;
    write_message(&mut source_to_node, &Message::Addr(vec![not_taken]))
        .await
        .unwrap();
    assert_eq!(
        next_message(&mut from_node).await,
        Message::Addr(vec![not_taken])
    );
    assert_nothing_forwarded(&mut from_node_to_teller).await;
}

/// Asserts that the node sends nothing for longer than any wait before an `Addr` of forwarded
/// addresses. A fixed wait, to show that nothing was forwarded: the longest wait the node
/// draws is 65 times the natural logarithm of 2, about 45 times its mean of
/// [`FORWARD_INTERVAL`], and the node sends within one tick of it, which a test's node has
/// every 20 ms.
async fn assert_nothing_forwarded(from_node: &mut OwnedReadHalf) {
    let read_in_silence =
        tokio::time::timeout(FORWARD_INTERVAL * 50, read_message(from_node)).await;
    assert!(
        read_in_silence.is_err(),
        "the node sent {read_in_silence:?} to a peer it forwards nothing to"
    );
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

/// A node of a private network that forwards addresses every [`FORWARD_INTERVAL`] in the
/// mean and sends no ping within a test.
async fn spawn_forwarding_node() -> NodeHandle {
    spawn_node(|config| {
        config.ping_interval = NOT_WITHIN_A_TEST;
        config.address_policy = AddressPolicy::PrivateNetwork;
        config.address_forward_interval = FORWARD_INTERVAL;
    })
    .await
}

/// A peer that `node` dials, which has answered the node's `GetAddr` with `answer`.
async fn answering_dialed_peer(
    node: &NodeHandle,
    answer: Vec<SeenAddress>,
) -> (OwnedReadHalf, OwnedWriteHalf) {
    let (mut from_node, mut to_node) = dialed_peer(node).await;
    assert_eq!(next_message(&mut from_node).await, Message::GetAddr);
    write_message(&mut to_node, &Message::Addr(answer))
        .await
        .unwrap();
    (from_node, to_node)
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
