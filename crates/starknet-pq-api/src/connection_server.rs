//! The wallet and mining ports each bound their open sockets, including idle ones.
//! A request limit alone counts nothing between requests on a kept connection.

use core::time::Duration;
use std::sync::Arc;

use jsonrpsee::server::{ServerHandle, StopHandle, stop_channel};
use tokio::net::{TcpListener, TcpStream};
use tokio::spawn;
use tokio::sync::Semaphore;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};
use tracing::warn;

/// Pause after a failed accept, for instance when the process is out of file descriptors.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Dropping the handle stops the listener and tells each connection to finish.
pub(crate) struct ConnectionServer {
    stop: ServerHandle,
    accept_loop: JoinHandle<()>,
}

impl ConnectionServer {
    /// Serves one connection per permit in `slots`, closing the next one and calling
    /// `over_capacity`. All connections share one `grace_period` at shutdown.
    pub(crate) fn start<F>(
        listener: TcpListener,
        port: &'static str,
        slots: Semaphore,
        grace_period: Duration,
        over_capacity: impl Fn() + Send + 'static,
        serve: impl Fn(TcpStream, StopHandle) -> F + Send + 'static,
    ) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let slots = Arc::new(slots);
        let (stop_handle, stop) = stop_channel();
        let accept_loop = spawn(async move {
            let shutdown = stop_handle.clone().shutdown();
            tokio::pin!(shutdown);
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    biased;
                    () = &mut shutdown => break,
                    Some(_) = connections.join_next() => {}
                    accepted = listener.accept() => match accepted {
                        Ok((stream, _)) => {
                            let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
                                over_capacity();
                                continue;
                            };
                            // Send small answers promptly. A socket that refuses the option still serves.
                            let _ = stream.set_nodelay(true);
                            let connection = serve(stream, stop_handle.clone());
                            connections.spawn(async move {
                                let _slot = slot;
                                connection.await;
                            });
                        }
                        Err(error) => {
                            warn!(target: "api", port, %error, "could not accept a connection");
                            sleep(ACCEPT_RETRY_DELAY).await;
                        }
                    },
                }
            }
            drop(listener);
            let drain = async { while connections.join_next().await.is_some() {} };
            if timeout(grace_period, drain).await.is_err() {
                connections.shutdown().await;
            }
        });
        Self { stop, accept_loop }
    }

    pub(crate) async fn stop(self) {
        drop(self.stop);
        // A failed task has already stopped.
        let _ = self.accept_loop.await;
    }
}
