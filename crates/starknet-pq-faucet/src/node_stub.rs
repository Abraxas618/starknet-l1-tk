use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A request to a node's API: its path, its method and its parameters.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StubRequest {
    pub(crate) path: String,
    pub(crate) method: String,
    pub(crate) params: Value,
}

/// A server on a free port of localhost in the place of a node's API, one request per connection.
pub(crate) struct NodeStub {
    /// The URL of its methods, as `--node-url` takes it.
    pub(crate) url: String,
    requests: Arc<Mutex<Vec<StubRequest>>>,
}

impl NodeStub {
    /// A stub that answers each request with the bytes `answer` makes of it, or never if it makes
    /// none. Must be called on a tokio runtime, which the stub runs on.
    pub(crate) async fn serve(
        mut answer: impl FnMut(&StubRequest) -> Option<String> + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v0", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen_requests = Arc::clone(&requests);
        tokio::spawn(async move {
            // Connections left without an answer stay open.
            let mut unanswered = Vec::new();
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = read_request(&mut stream).await;
                let response = answer(&request);
                seen_requests.lock().unwrap().push(request);
                match response {
                    // A client that stops reading an answer it refuses may close first.
                    Some(response) => {
                        let _ = stream.write_all(response.as_bytes()).await;
                    }
                    None => unanswered.push(stream),
                }
            }
        });
        Self { url, requests }
    }

    /// The requests so far, the oldest first.
    pub(crate) fn requests(&self) -> Vec<StubRequest> {
        self.requests.lock().unwrap().clone()
    }
}

/// An HTTP answer with `status` and `body`.
pub(crate) fn http_answer(status: u16, body: &str) -> String {
    let num_bytes = body.len();
    format!("HTTP/1.1 {status} Status\r\nContent-Length: {num_bytes}\r\n\r\n{body}")
}

/// The API's answer with `result`.
pub(crate) fn result_answer(result: &Value) -> String {
    http_answer(
        200,
        &json!({"jsonrpc": "2.0", "id": 1, "result": result}).to_string(),
    )
}

/// The API's answer with the error `code`.
pub(crate) fn error_answer(code: i64) -> String {
    let error = json!({"code": code, "message": "NAME"});
    http_answer(
        200,
        &json!({"jsonrpc": "2.0", "id": 1, "error": error}).to_string(),
    )
}

async fn read_request(stream: &mut TcpStream) -> StubRequest {
    let mut received = Vec::new();
    loop {
        assert_ne!(stream.read_buf(&mut received).await.unwrap(), 0);
        let text = str::from_utf8(&received).unwrap();
        // The body is whole once it is JSON: the requests are objects.
        if let Some((head, body)) = text.split_once("\r\n\r\n")
            && let Ok(body) = serde_json::from_str::<Value>(body)
        {
            return StubRequest {
                path: head.split(' ').nth(1).unwrap().to_owned(),
                method: body["method"].as_str().unwrap().to_owned(),
                params: body["params"].clone(),
            };
        }
    }
}
