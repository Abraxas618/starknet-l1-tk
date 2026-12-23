use http::Request;
use http::header::CONTENT_TYPE;
use http_body_util::BodyExt;
use jsonrpsee::RpcModule;
use jsonrpsee::server::{Server, ServerConfig, ServerHandle, stop_channel};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep};

use super::*;

const BODY_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the method `slow` takes.
const SLOW_METHOD: Duration = Duration::from_secs(300);
const CALL: &str = r#"{"jsonrpc":"2.0","id":1,"method":"quick"}"#;
const ANSWER: &str = r#"{"jsonrpc":"2.0","id":1,"result":true}"#;

/// A body whose bytes the test sends, and which ends when the sender is dropped.
struct SentBody(mpsc::UnboundedReceiver<Bytes>);

impl Body for SentBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(context)
            .map(|bytes| bytes.map(|bytes| Ok(Frame::data(bytes))))
    }
}

/// jsonrpsee's service behind the layer, with place for one request at a time. It stops when
/// the handle is dropped.
fn service() -> (
    impl Service<HttpRequest, Response = HttpResponse, Error = BoxError, Future: Send + 'static> + Clone,
    ServerHandle,
) {
    let mut methods = RpcModule::new(());
    methods.register_method("quick", |_, (), _| true).unwrap();
    methods
        .register_async_method("slow", |_, _, _| async {
            sleep(SLOW_METHOD).await;
            true
        })
        .unwrap();
    let (stop_handle, server_handle) = stop_channel();
    let service = Server::builder()
        .set_config(ServerConfig::builder().max_connections(1).build())
        .set_http_middleware(
            tower::ServiceBuilder::new().layer(BodyDeadlineLayer::new(BODY_TIMEOUT)),
        )
        .to_service_builder()
        .build(methods, stop_handle);
    (service, server_handle)
}

fn request(body: HttpBody) -> HttpRequest {
    Request::post("/")
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap()
}

async fn text(answer: HttpResponse) -> String {
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(body.to_vec()).unwrap()
}

/// The answer to a request whose body is [`CALL`], its bytes sent one by one over
/// `sending_time`, and the time until that answer.
async fn answer_to_a_steady_upload(sending_time: Duration) -> (HttpResponse, Duration) {
    let (mut service, _server_handle) = service();
    let (sender, receiver) = mpsc::unbounded_channel();
    let started = Instant::now();
    let num_bytes = u32::try_from(CALL.len()).unwrap();
    tokio::spawn(async move {
        for byte in CALL.bytes() {
            sleep(sending_time / num_bytes).await;
            // The service stops reading once it has answered.
            let _ = sender.send(Bytes::from(vec![byte]));
        }
    });
    let answer = service
        .call(request(HttpBody::new(SentBody(receiver))))
        .await
        .unwrap();
    (answer, started.elapsed())
}

#[tokio::test(start_paused = true)]
async fn a_steady_upload_that_ends_within_the_limit_is_served() {
    let (answer, _) = answer_to_a_steady_upload(BODY_TIMEOUT - Duration::from_secs(1)).await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(text(answer).await, ANSWER);
}

#[tokio::test(start_paused = true)]
async fn a_steady_upload_that_does_not_end_within_the_limit_is_answered_408_at_the_limit() {
    let (answer, elapsed) = answer_to_a_steady_upload(BODY_TIMEOUT * 2).await;
    assert_eq!(answer.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(text(answer).await, "");
    assert_eq!(elapsed, BODY_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn an_unfinished_body_holds_its_place_until_the_limit_and_no_longer() {
    let (mut service, _server_handle) = service();
    // The sender stays, so the body neither continues nor ends.
    let (_sender, receiver) = mpsc::unbounded_channel();
    let started = Instant::now();
    let unfinished = tokio::spawn(service.call(request(HttpBody::new(SentBody(receiver)))));

    let refused = service.call(request(HttpBody::from(CALL))).await.unwrap();
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);

    // The limit on the wait keeps a body without a deadline from hanging the test.
    let unfinished = tokio::time::timeout(BODY_TIMEOUT * 2, unfinished)
        .await
        .expect("an unfinished body is answered")
        .unwrap()
        .unwrap();
    assert_eq!(unfinished.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(started.elapsed(), BODY_TIMEOUT);

    let served = service.call(request(HttpBody::from(CALL))).await.unwrap();
    assert_eq!(served.status(), StatusCode::OK);
    assert_eq!(text(served).await, ANSWER);
}

#[tokio::test(start_paused = true)]
async fn a_method_that_runs_longer_than_the_limit_is_answered() {
    let (mut service, _server_handle) = service();
    let started = Instant::now();
    let slow_call = CALL.replace("quick", "slow");
    let answer = service
        .call(request(HttpBody::from(slow_call)))
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(text(answer).await, ANSWER);
    assert_eq!(started.elapsed(), SLOW_METHOD);
}
