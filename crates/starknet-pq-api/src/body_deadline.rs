//! The time a request's body has to arrive. jsonrpsee, which serves the API, reads a body for
//! as long as it takes, and the request counts against
//! [`crate::api_server::ApiLimits::max_connections`] all that while. This layer stands in front
//! of it and answers 408 to a request whose body has not arrived whole in time, which frees the
//! request's place.

use core::convert::Infallible;
use core::future::{Future, pending};
use core::pin::Pin;
use core::task::{Context, Poll};
use core::time::Duration;

use http::StatusCode;
use hyper::body::{Body, Bytes, Frame, SizeHint};
use jsonrpsee::core::BoxError;
use jsonrpsee::server::{HttpBody, HttpRequest, HttpResponse};
use tokio::sync::oneshot;
use tower::{Layer, Service};

/// The layer that puts [`BodyDeadline`] in front of the service that reads the bodies.
#[derive(Clone, Copy)]
pub struct BodyDeadlineLayer {
    body_timeout: Duration,
}

impl BodyDeadlineLayer {
    /// A layer that gives each request's body `body_timeout` to arrive whole, counted from the
    /// end of the request's head.
    pub const fn new(body_timeout: Duration) -> Self {
        Self { body_timeout }
    }
}

impl<S> Layer<S> for BodyDeadlineLayer {
    type Service = BodyDeadline<S>;

    fn layer(&self, inner: S) -> Self::Service {
        BodyDeadline {
            inner,
            body_timeout: self.body_timeout,
        }
    }
}

/// The service that limits the time of a request's body: see the module's documentation.
#[derive(Clone)]
pub struct BodyDeadline<S> {
    inner: S,
    body_timeout: Duration,
}

impl<S> Service<HttpRequest> for BodyDeadline<S>
where
    S: Service<HttpRequest, Response = HttpResponse, Error = BoxError>,
    S::Future: Send + 'static,
{
    type Response = HttpResponse;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, BoxError>> + Send + 'static>>;

    fn poll_ready(&mut self, context: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(context)
    }

    fn call(&mut self, request: HttpRequest) -> Self::Future {
        let (body_held, body_dropped) = oneshot::channel();
        let answered = self.inner.call(request.map(|body| {
            HttpBody::new(WatchedBody {
                body,
                _held: body_held,
            })
        }));
        let body_timeout = self.body_timeout;
        Box::pin(async move {
            tokio::select! {
                // A body that is whole at the deadline is served.
                biased;
                answer = answered => answer,
                // The service behind is dropped while it reads the body, before it calls a
                // method.
                () = body_overdue(body_dropped, body_timeout) => {
                    let mut late = HttpResponse::new(HttpBody::empty());
                    *late.status_mut() = StatusCode::REQUEST_TIMEOUT;
                    Ok(late)
                }
            }
        })
    }
}

/// Completes when `body_timeout` has passed and the body is still being read; never if its
/// reader is done with it before.
async fn body_overdue(body_dropped: oneshot::Receiver<Infallible>, body_timeout: Duration) {
    if tokio::time::timeout(body_timeout, body_dropped)
        .await
        .is_ok()
    {
        pending::<()>().await;
    }
}

/// A request's body that tells when its reader is done with it: jsonrpsee drops a body once it
/// has read it, before it calls a method.
struct WatchedBody {
    body: HttpBody,
    /// Nothing is sent: the receiver learns that the body was dropped.
    _held: oneshot::Sender<Infallible>,
}

impl Body for WatchedBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        Pin::new(&mut self.body).poll_frame(context)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
#[path = "body_deadline_test.rs"]
mod body_deadline_test;
