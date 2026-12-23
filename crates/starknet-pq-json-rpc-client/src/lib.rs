//! The client side of a JSON-RPC exchange over HTTP: [`json_rpc_endpoint`] says where a server
//! listens, and [`json_rpc_client`] posts one request there and reads an answer of bounded
//! length. The methods, their parameters, what an answer's body means and the credentials are
//! the caller's.

pub mod json_rpc_client;
pub mod json_rpc_endpoint;
