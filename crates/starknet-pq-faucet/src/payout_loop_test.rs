use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Mutex as StdMutex, mpsc};

use serde_json::{Value, json};
use starknet_pq_api::hex_param::from_hex;
use starknet_pq_ledger_core::{
    ChainId, Digest, FeeParams, GasPrice, Nonce, SignatureScheme, SigningKey, decode_exact,
};

use super::*;
use crate::client_address::ClientAddress;
use crate::node_stub::{NodeStub, StubRequest, error_answer, http_answer, result_answer};
use crate::{Payer, PayoutState};

const CHAIN_ID: ChainId = ChainId::from_static("DEV_7");
const PAID: Address = Address(Digest([0xab; 32]));

fn hex(byte: u8) -> String {
    to_prefixed_hex(&[byte; 32])
}

/// What the stub's node answers. A `head` byte stands for the head's hash.
struct NodeState {
    head: u8,
    nonce: u64,
    balance: u128,
    chain_id: ChainId,
    genesis: u8,
    /// The answer to a submission. `None` accepts it.
    submit_answer: Option<String>,
    /// The answer to `spq_getTransactionStatus`. `None` gives inclusion at depth 1 in the head.
    status_answer: Option<String>,
}

impl NodeState {
    fn answer(&self, request: &StubRequest) -> String {
        let head = json!({"hash": hex(self.head), "height": "1"});
        match request.method.as_str() {
            "spq_getNetwork" => result_answer(&json!({
                "chain_id": self.chain_id.as_str(),
                "genesis_hash": hex(self.genesis),
                "block_interval_seconds": "20",
                "fee_params": {"min_price": "1", "max_price": "9"},
            })),
            "spq_getAccount" => result_answer(&json!({
                "head": head,
                "balance": self.balance.to_string(),
                "nonce": self.nonce.to_string(),
            })),
            "spq_submitTransaction" => self.submit_answer.clone().unwrap_or_else(|| {
                let bytes = request.params["transaction"].as_str().unwrap();
                result_answer(&json!({"hash": submitted_hash(bytes), "status": "pool"}))
            }),
            "spq_getTransactionStatus" => self.status_answer.clone().unwrap_or_else(|| {
                result_answer(&json!({"head": head, "inclusion": {"depth": "1"}}))
            }),
            method => panic!("the loop does not call {method}"),
        }
    }
}

/// The hash of the transaction whose encoding is `hex`.
fn submitted_hash(hex: &str) -> TxHash {
    let bytes = from_hex(hex, 1 << 20).unwrap();
    decode_exact::<Transaction>(&bytes)
        .unwrap()
        .tx_hash(CHAIN_ID)
}

/// A loop on a stub's node, with a payout queued for [`PAID`].
struct Fixture {
    stub: NodeStub,
    node: Arc<StdMutex<NodeState>>,
    payout_loop: PayoutLoop,
}

impl Fixture {
    async fn new() -> Self {
        let node = Arc::new(StdMutex::new(NodeState {
            head: 1,
            nonce: 0,
            balance: u128::MAX,
            chain_id: CHAIN_ID,
            genesis: 9,
            submit_answer: None,
            status_answer: None,
        }));
        let answering_node = Arc::clone(&node);
        let stub =
            NodeStub::serve(move |request| Some(answering_node.lock().unwrap().answer(request)))
                .await;
        let scheme = SignatureScheme::SlhBlake2s128s;
        let key = SigningKey::from_seed(scheme, &vec![1; scheme.seed_bytes()]).unwrap();
        let faucet = key.address();
        let mut desk = PayoutDesk::new(faucet, Payer::new(key, CHAIN_ID, GasPrice(2)));
        let client = ClientAddress::Known(IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(desk.request(PAID, client, 0), Ok(PayoutState::Queued));
        let network = NodeNetwork {
            chain_id: CHAIN_ID,
            genesis_hash: BlockHash(Digest([9; 32])),
            block_interval_secs: 20,
            fee_params: FeeParams::new(GasPrice(1), GasPrice(9)).unwrap(),
        };
        let payout_loop = PayoutLoop::new(
            NodeClient::new(&stub.url).unwrap(),
            network,
            faucet,
            Arc::new(Mutex::new(desk)),
            watch::channel(Instant::now()).0,
        );
        Self {
            stub,
            node,
            payout_loop,
        }
    }

    fn set(&self, change: impl FnOnce(&mut NodeState)) {
        change(&mut self.node.lock().unwrap());
    }

    /// Runs a round and gives the methods it called, without their prefix.
    async fn round(&mut self) -> Vec<String> {
        let num_before = self.stub.requests().len();
        self.payout_loop.round().await.unwrap();
        self.stub.requests()[num_before..]
            .iter()
            .map(|request| request.method.strip_prefix("spq_").unwrap().to_owned())
            .collect()
    }

    async fn payout(&self) -> PayoutState {
        self.payout_loop.desk.lock().await.state(&PAID, 0).unwrap()
    }

    /// The encodings submitted so far.
    fn submissions(&self) -> Vec<Value> {
        self.stub
            .requests()
            .into_iter()
            .filter(|request| request.method == "spq_submitTransaction")
            .map(|request| request.params["transaction"].clone())
            .collect()
    }
}

#[tokio::test]
async fn pays_a_payout_and_sees_it_included() {
    let mut fixture = Fixture::new().await;
    assert_eq!(
        fixture.round().await,
        ["getAccount", "getNetwork", "submitTransaction"]
    );
    let PayoutState::Sent { tx_hash, nonce } = fixture.payout().await else {
        panic!("the payout is sent");
    };
    assert_eq!(nonce, Nonce(0));
    // Nothing is left at this head.
    assert_eq!(fixture.round().await, ["getAccount"]);

    fixture.set(|node| (node.head, node.nonce) = (2, 1));
    assert_eq!(
        fixture.round().await,
        ["getAccount", "getNetwork", "getTransactionStatus"]
    );
    assert_eq!(
        fixture.payout().await,
        PayoutState::Included { tx_hash, nonce }
    );
    assert_eq!(fixture.payout_loop.num_payouts_in_flight, HashMap::new());
}

#[tokio::test]
async fn a_read_without_an_answer_ends_the_round_and_marks_nothing() {
    let mut fixture = Fixture::new().await;
    fixture.round().await;
    let sent = fixture.payout().await;
    fixture.set(|node| (node.head, node.nonce) = (2, 1));
    // HEAD_MOVED, an internal error, no JSON, and an answer at another head that says the chain
    // does not have the transaction.
    let elsewhere = json!({"head": {"hash": hex(3), "height": "1"}, "inclusion": null});
    for answer in [
        error_answer(28),
        error_answer(-32603),
        http_answer(200, "{"),
        result_answer(&elsewhere),
    ] {
        fixture.set(|node| node.status_answer = Some(answer));
        let methods = fixture.round().await;
        assert_eq!(methods.last().unwrap(), "getTransactionStatus");
        assert_eq!(fixture.payout().await, sent);
    }
    // The next answer counts.
    fixture.set(|node| node.status_answer = None);
    fixture.round().await;
    assert!(matches!(
        fixture.payout().await,
        PayoutState::Included { .. }
    ));
}

#[tokio::test]
async fn a_refused_payout_is_queued_again_for_the_next_head() {
    let mut fixture = Fixture::new().await;
    // `INSUFFICIENT_FUNDS`: what a faucet that is not funded gets.
    fixture.set(|node| (node.balance, node.submit_answer) = (0, Some(error_answer(12))));
    assert_eq!(fixture.round().await.last().unwrap(), "submitTransaction");
    assert_eq!(fixture.payout().await, PayoutState::Queued);
    // Once per head, and so its warning.
    assert_eq!(fixture.round().await, ["getAccount"]);

    fixture.set(|node| (node.head, node.balance, node.submit_answer) = (2, u128::MAX, None));
    assert_eq!(fixture.round().await.last().unwrap(), "submitTransaction");
    assert!(matches!(fixture.payout().await, PayoutState::Sent { .. }));
}

#[tokio::test]
async fn an_unconfirmed_payout_is_sent_again_unchanged_at_the_next_head() {
    let mut fixture = Fixture::new().await;
    fixture.set(|node| node.submit_answer = Some(error_answer(-32603)));
    fixture.round().await;
    let sent = fixture.payout().await;
    assert!(matches!(sent, PayoutState::Sent { .. }));

    fixture.set(|node| (node.head, node.submit_answer) = (2, None));
    fixture.round().await;
    assert_eq!(fixture.payout().await, sent);
    let submissions = fixture.submissions();
    assert_eq!(submissions.len(), 2);
    assert_eq!(submissions[0], submissions[1]);
}

/// The payer keeps a transaction that a node took once, so its inclusion is still to be logged.
#[tokio::test]
async fn a_sent_payout_that_is_refused_later_stays_in_flight_until_included() {
    let mut fixture = Fixture::new().await;
    fixture.round().await;
    let PayoutState::Sent { tx_hash, nonce } = fixture.payout().await else {
        panic!("the payout is sent");
    };
    let in_flight = HashMap::from([(tx_hash, 1)]);

    fixture.set(|node| (node.head, node.submit_answer) = (2, Some(error_answer(12))));
    assert_eq!(fixture.round().await.last().unwrap(), "submitTransaction");
    assert_eq!(fixture.payout().await, PayoutState::Sent { tx_hash, nonce });
    assert_eq!(fixture.payout_loop.num_payouts_in_flight, in_flight);

    fixture.set(|node| (node.head, node.nonce) = (3, 1));
    fixture.round().await;
    assert_eq!(
        fixture.payout().await,
        PayoutState::Included { tx_hash, nonce }
    );
    assert_eq!(fixture.payout_loop.num_payouts_in_flight, HashMap::new());
}

#[tokio::test]
async fn a_payout_whose_nonce_another_transaction_took_is_paid_anew() {
    let mut fixture = Fixture::new().await;
    fixture.round().await;
    let absent = json!({"head": {"hash": hex(2), "height": "1"}, "inclusion": null});
    fixture.set(|node| {
        (node.head, node.nonce) = (2, 1);
        node.status_answer = Some(result_answer(&absent));
    });
    assert_eq!(
        fixture.round().await,
        [
            "getAccount",
            "getNetwork",
            "getTransactionStatus",
            "submitTransaction"
        ]
    );
    let [_, new_submission] = &fixture.submissions()[..] else {
        panic!("the payout is submitted twice");
    };
    assert_eq!(
        fixture.payout().await,
        PayoutState::Sent {
            tx_hash: submitted_hash(new_submission.as_str().unwrap()),
            nonce: Nonce(1)
        }
    );
}

#[tokio::test]
async fn refuses_a_different_chain_id_before_submitting_a_payout() {
    let mut fixture = Fixture::new().await;
    fixture.set(|node| node.chain_id = ChainId::TESTNET);
    assert_eq!(
        fixture.payout_loop.round().await,
        Err(PayoutLoopError::OtherChain)
    );
    assert!(fixture.submissions().is_empty());
}

#[tokio::test]
async fn ends_when_the_genesis_hash_changes() {
    let mut fixture = Fixture::new().await;
    fixture.round().await;
    fixture.set(|node| (node.head, node.genesis) = (2, 8));
    assert_eq!(
        fixture.payout_loop.round().await,
        Err(PayoutLoopError::OtherChain)
    );
    assert_eq!(fixture.submissions().len(), 1);
}

/// A round makes a call per kept batch, so the answer to its first call alone could be old by its
/// end.
#[tokio::test]
async fn tells_the_health_check_of_every_result() {
    let mut fixture = Fixture::new().await;
    let mut last_answer = fixture.payout_loop.last_answer.subscribe();
    let node = Arc::clone(&fixture.node);
    // At each request, whether the health check was told anything since the one before.
    let (told_sender, told) = mpsc::channel();
    let stub = NodeStub::serve(move |request| {
        told_sender
            .send(last_answer.has_changed().unwrap())
            .unwrap();
        last_answer.mark_unchanged();
        Some(node.lock().unwrap().answer(request))
    })
    .await;
    fixture.payout_loop.node = NodeClient::new(&stub.url).unwrap();

    fixture.payout_loop.round().await.unwrap();
    fixture.set(|node| (node.head, node.nonce) = (2, 1));
    fixture.payout_loop.round().await.unwrap();
    fixture.payout_loop.round().await.unwrap();
    let requests = stub.requests();
    let methods: Vec<&str> = requests
        .iter()
        .map(|request| request.method.strip_prefix("spq_").unwrap())
        .collect();
    let told: Vec<bool> = told.try_iter().collect();
    assert_eq!(
        methods.into_iter().zip(told).collect::<Vec<_>>(),
        [
            ("getAccount", false),
            ("getNetwork", true),
            ("submitTransaction", true),
            ("getAccount", true),
            ("getNetwork", true),
            ("getTransactionStatus", true),
            ("getAccount", true),
        ]
    );
}

#[tokio::test]
async fn tells_the_health_check_nothing_when_the_node_does_not_answer() {
    let mut fixture = Fixture::new().await;
    let last_answer = fixture.payout_loop.last_answer.subscribe();
    fixture.payout_loop.node = NodeClient::new("http://127.0.0.1:1/v0").unwrap();
    fixture.payout_loop.round().await.unwrap();
    assert!(!last_answer.has_changed().unwrap());
    assert!(fixture.payout_loop.is_node_failing);
}
