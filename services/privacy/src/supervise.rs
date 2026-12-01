//! Runs the ops listener and the engine worker as one unit.

use std::future::Future;

use tankovault_service::CancellationToken;

/// Runs `listener` and `work` until both end. Whichever ends first cancels `stop`, so the other
/// drains before this returns.
///
/// # Errors
/// `work`'s error, or else `listener`'s.
pub async fn run<L, W>(
    listener: impl Future<Output = Result<(), L>>,
    work: impl Future<Output = Result<(), W>>,
    stop: &CancellationToken,
) -> anyhow::Result<()>
where
    L: Into<anyhow::Error> + std::fmt::Display,
    W: Into<anyhow::Error>,
{
    let listener = async {
        let result = listener.await;
        stop.cancel();
        result
    };
    let work = async {
        let result = work.await;
        stop.cancel();
        result
    };
    let (listener_result, work_result) = tokio::join!(listener, work);
    if let Err(e) = &listener_result {
        tracing::error!(error = %e, "ops listener stopped");
    }
    work_result.map_err(Into::into)?;
    listener_result.map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;
    use std::time::Duration;

    use super::*;

    /// The worker used to keep processing jobs, without probes or metrics, when the ops address
    /// was taken: the listener's error was only logged. The worker must drain first, then the
    /// error must surface.
    #[tokio::test]
    async fn an_occupied_ops_port_drains_the_worker_and_returns_the_error() {
        let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("occupy a port");
        let addr = taken.local_addr().expect("its address").to_string();
        let stop = CancellationToken::new();
        let mut drained = false;

        let work = async {
            stop.cancelled().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            drained = true;
            Ok::<(), Infallible>(())
        };
        let listener = tankovault_service::serve(&addr, axum::Router::new(), stop.clone());
        let result = tokio::time::timeout(Duration::from_secs(10), run(listener, work, &stop))
            .await
            .expect("a failed listener stops the worker");

        assert!(result.is_err(), "the listener's error was lost");
        assert!(drained, "the error returned before the worker drained");
    }

    /// The other direction: a worker that failed to start must not leave the process answering
    /// its probes with nothing running behind them.
    #[tokio::test]
    async fn a_failed_worker_stops_the_listener_and_returns_the_error() {
        let stop = CancellationToken::new();
        let listener = tankovault_service::serve("127.0.0.1:0", axum::Router::new(), stop.clone());
        let work = async { Err::<(), _>(anyhow::anyhow!("lease too short")) };
        let result = tokio::time::timeout(Duration::from_secs(10), run(listener, work, &stop))
            .await
            .expect("a failed worker stops the listener");
        assert_eq!(
            result.expect_err("the worker's error was lost").to_string(),
            "lease too short"
        );
    }
}
