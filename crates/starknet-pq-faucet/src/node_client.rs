use core::fmt;
use core::str::FromStr;
use core::time::Duration;

use serde_json::{Value, json};
use starknet_pq_api::hex_param::digest_from_hex;
use starknet_pq_api::path_rules::RpcPath;
use starknet_pq_api::rpc_methods::{
    GET_ACCOUNT, GET_NETWORK, GET_TRANSACTION_STATUS, SUBMIT_TRANSACTION,
};
use starknet_pq_json_rpc_client::json_rpc_client::{TransportFailure, exchange};
use starknet_pq_json_rpc_client::json_rpc_endpoint::{EndpointError, JsonRpcEndpoint};
use starknet_pq_ledger_core::{
    Address, Amount, BlockHash, Digest, Encode, FeeParams, GasPrice, NetworkId, Nonce, Transaction,
    TxHash, to_prefixed_hex,
};

use crate::{FaucetHead, SubmitAnswer};

/// How long one call may take, from opening its connection to the end of the answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// The most bytes of an answer that are read. The longest answer expected, an account with a
/// policy in force and another pending, is a few thousand bytes.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
/// The `id` of every request, since a connection carries one.
const REQUEST_ID: u64 = 1;

/// The code of `HEAD_MOVED`: the head is another block than the one a read asked for.
const HEAD_MOVED: i64 = 28;

/// The network a node is on, as `spq_getNetwork` gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeNetwork {
    pub network_id: NetworkId,
    /// With `network_id`, what tells one chain from another.
    pub genesis_hash: BlockHash,
    /// The target interval between blocks, at least 1.
    pub block_interval_secs: u64,
    pub fee_params: FeeParams,
}

/// The faucet's account at the node's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaucetAccount {
    pub head: FaucetHead,
    pub balance: Amount,
}

/// The calls the faucet makes to a node's JSON-RPC API, each on a connection of its own and
/// abandoned after 5 seconds.
pub struct NodeClient {
    methods_endpoint: JsonRpcEndpoint,
    submit_endpoint: JsonRpcEndpoint,
}

impl NodeClient {
    /// A client of the node whose API is at `node_url`, an `http` URL that ends in `/v0`.
    /// Transactions go to the submission path beside it.
    ///
    /// # Errors
    ///
    /// See [`NodeUrlError`].
    pub fn new(node_url: &str) -> Result<Self, NodeUrlError> {
        let methods_endpoint = JsonRpcEndpoint::from_url(node_url).map_err(NodeUrlError::Url)?;
        let base_url = node_url
            .strip_suffix(RpcPath::Methods.path())
            .ok_or(NodeUrlError::NotTheMethodsPath)?;
        let submit_url = format!("{base_url}{}", RpcPath::Submit.path());
        let submit_endpoint = JsonRpcEndpoint::from_url(&submit_url).map_err(NodeUrlError::Url)?;
        Ok(Self {
            methods_endpoint,
            submit_endpoint,
        })
    }

    /// The network the node is on.
    ///
    /// # Errors
    ///
    /// See [`NodeCallError`].
    pub async fn network(&self) -> Result<NodeNetwork, NodeCallError> {
        let result = self
            .call(&self.methods_endpoint, GET_NETWORK, json!({}))
            .await?;
        network_of(&result).ok_or(NodeCallError::MalformedAnswer)
    }

    /// The account `address` at the node's head.
    ///
    /// # Errors
    ///
    /// See [`NodeCallError`].
    pub async fn account(&self, address: &Address) -> Result<FaucetAccount, NodeCallError> {
        let params = json!({"address": address});
        let result = self
            .call(&self.methods_endpoint, GET_ACCOUNT, params)
            .await?;
        account_of(&result).ok_or(NodeCallError::MalformedAnswer)
    }

    /// How deep the chain of the head `at` has the transaction `tx_hash`: 1 in the head, `None`
    /// if that chain does not have it.
    ///
    /// # Errors
    ///
    /// See [`NodeCallError`]; [`NodeCallError::is_head_moved`] if the node's head is no longer
    /// `at`. An error says nothing about the transaction.
    pub async fn inclusion_depth(
        &self,
        tx_hash: TxHash,
        at: BlockHash,
    ) -> Result<Option<u64>, NodeCallError> {
        let params = json!({"hash": tx_hash, "at": at});
        let result = self
            .call(&self.methods_endpoint, GET_TRANSACTION_STATUS, params)
            .await?;
        inclusion_depth_of(&result, at).ok_or(NodeCallError::MalformedAnswer)
    }

    /// Submits `transaction`, whose hash is `tx_hash`. `Ok` means the node has it, in its pool or
    /// in a block.
    ///
    /// # Errors
    ///
    /// See [`NodeCallError`]; [`NodeCallError::submit_answer`] says whether the node may have the
    /// transaction all the same.
    pub async fn submit(
        &self,
        transaction: &Transaction,
        tx_hash: TxHash,
    ) -> Result<(), NodeCallError> {
        let params = json!({"transaction": to_prefixed_hex(&transaction.encode())});
        let result = self
            .call(&self.submit_endpoint, SUBMIT_TRANSACTION, params)
            .await?;
        let is_held = matches!(result["status"].as_str(), Some("pool" | "included"));
        if is_held && digest_of(&result["hash"]).map(TxHash) == Some(tx_hash) {
            Ok(())
        } else {
            Err(NodeCallError::MalformedAnswer)
        }
    }

    /// The result of `method` with `params`, called at `endpoint`.
    async fn call(
        &self,
        endpoint: &JsonRpcEndpoint,
        method: &str,
        params: Value,
    ) -> Result<Value, NodeCallError> {
        let request = json!({
            "jsonrpc": "2.0", "id": REQUEST_ID, "method": method, "params": params,
        });
        let answer = exchange(endpoint, None, request.to_string(), MAX_RESPONSE_BYTES);
        let (status, body) = tokio::time::timeout(CALL_TIMEOUT, answer)
            .await
            .map_err(|_| NodeCallError::Timeout)?
            .map_err(NodeCallError::Transport)?;
        // The API answers a JSON-RPC error with status 200 too. Another status comes from
        // something in front of the methods, whatever its body looks like.
        if status.as_u16() != 200 {
            return Err(NodeCallError::HttpStatus(status.as_u16()));
        }
        result_of(&body.ok_or(NodeCallError::MalformedAnswer)?)
    }
}

/// Why a string is not the URL of a node's API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeUrlError {
    /// It is no URL the client can call.
    Url(EndpointError),
    /// It does not end in the path of the API's methods, `/v0`.
    NotTheMethodsPath,
}

impl fmt::Display for NodeUrlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(error) => write!(formatter, "not a URL the faucet can call: {error}"),
            Self::NotTheMethodsPath => {
                write!(
                    formatter,
                    "the URL does not end in {}",
                    RpcPath::Methods.path()
                )
            }
        }
    }
}

impl std::error::Error for NodeUrlError {}

/// Why a call to the node has no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeCallError {
    /// No whole answer came within 5 seconds.
    Timeout,
    /// The connection failed.
    Transport(TransportFailure),
    /// The answer has this HTTP status, not 200.
    HttpStatus(u16),
    /// The answer is too long, or is not one to this call.
    MalformedAnswer,
    /// The node answered with this JSON-RPC error code.
    Rpc { code: i64 },
}

impl NodeCallError {
    /// Whether a read failed because the head is another block than the one it asked for.
    pub const fn is_head_moved(&self) -> bool {
        matches!(self, Self::Rpc { code: HEAD_MOVED })
    }

    /// What this error of a submission says of the transaction: [`SubmitAnswer::Refused`] only for
    /// a code with which the API refuses a transaction: the node did not take that copy. After any
    /// other error it may have taken it.
    ///
    /// A node with the transaction in its pool or its chain answers with a result, not a code.
    /// `REPLACEMENT_UNDERPRICED` (26) and `REPLACEMENT_NOT_ALLOWED` (27) name another transaction
    /// of the account, in whose place this one was not taken. Left out are `HEAD_MOVED` (28), an
    /// answer to reads, `WRONG_PATH` (34) and `SUBMISSION_BATCH` (35), which judge the request and
    /// not the transaction, and JSON-RPC's own codes, `-32603` among them, after which the node may
    /// have the transaction.
    pub const fn submit_answer(&self) -> SubmitAnswer {
        match self {
            Self::Rpc {
                code: 1..=14 | 16..=24 | 26 | 27 | 29..=31 | 33,
            } => SubmitAnswer::Refused,
            Self::Rpc { .. }
            | Self::Timeout
            | Self::Transport(_)
            | Self::HttpStatus(_)
            | Self::MalformedAnswer => SubmitAnswer::Unconfirmed,
        }
    }
}

impl fmt::Display for NodeCallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => write!(formatter, "no answer within {CALL_TIMEOUT:?}"),
            Self::Transport(failure) => write!(formatter, "no answer: {failure:?}"),
            Self::HttpStatus(status) => write!(formatter, "HTTP status {status}"),
            Self::MalformedAnswer => formatter.write_str("the answer is not one to this call"),
            Self::Rpc { code } => write!(formatter, "JSON-RPC error {code}"),
        }
    }
}

impl std::error::Error for NodeCallError {}

/// The result in `body`, or the error it carries. A JSON-RPC answer has one of the two.
fn result_of(body: &[u8]) -> Result<Value, NodeCallError> {
    let Ok(Value::Object(mut answer)) = serde_json::from_slice(body) else {
        return Err(NodeCallError::MalformedAnswer);
    };
    if answer.get("id").and_then(Value::as_u64) != Some(REQUEST_ID) {
        return Err(NodeCallError::MalformedAnswer);
    }
    match (answer.remove("result"), answer.remove("error")) {
        (Some(result), None) => Ok(result),
        (None, Some(error)) => Err(error["code"]
            .as_i64()
            .map_or(NodeCallError::MalformedAnswer, |code| NodeCallError::Rpc {
                code,
            })),
        _ => Err(NodeCallError::MalformedAnswer),
    }
}

fn network_of(result: &Value) -> Option<NodeNetwork> {
    let fee_params = &result["fee_params"];
    Some(NodeNetwork {
        network_id: NetworkId(decimal_of(&result["network_id"])?),
        genesis_hash: BlockHash(digest_of(&result["genesis_hash"])?),
        block_interval_secs: decimal_of(&result["block_interval_seconds"])
            .filter(|&interval_secs| interval_secs > 0)?,
        fee_params: FeeParams::new(
            GasPrice(decimal_of(&fee_params["min_price"])?),
            GasPrice(decimal_of(&fee_params["max_price"])?),
        )
        .ok()?,
    })
}

fn account_of(result: &Value) -> Option<FaucetAccount> {
    Some(FaucetAccount {
        head: FaucetHead {
            hash: BlockHash(digest_of(&result["head"]["hash"])?),
            nonce: Nonce(decimal_of(&result["nonce"])?),
        },
        balance: Amount(decimal_of(&result["balance"])?),
    })
}

/// `None` if `result` is not a status at the head `at`, and `Some(None)` only if it says that the
/// chain does not have the transaction. A result without `inclusion` says nothing.
fn inclusion_depth_of(result: &Value, at: BlockHash) -> Option<Option<u64>> {
    if BlockHash(digest_of(&result["head"]["hash"])?) != at {
        return None;
    }
    match result.get("inclusion")? {
        Value::Null => Some(None),
        inclusion => decimal_of(&inclusion["depth"])
            .filter(|&depth| depth > 0)
            .map(Some),
    }
}

/// The hash `value` writes as the API does.
fn digest_of(value: &Value) -> Option<Digest> {
    digest_from_hex(value.as_str()?).ok()
}

/// The number `value` writes as the API does: a string of its canonical decimal digits.
fn decimal_of<T: FromStr + fmt::Display>(value: &Value) -> Option<T> {
    let text = value.as_str()?;
    let number: T = text.parse().ok()?;
    (number.to_string() == text).then_some(number)
}

#[cfg(test)]
#[path = "node_client_test.rs"]
mod node_client_test;
