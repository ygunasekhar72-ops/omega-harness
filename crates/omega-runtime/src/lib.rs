//! Bounded async task ownership, cooperative cancellation, and graceful shutdown.
//!
//! There is no unbounded spawning. Intake closes before cancellation, and
//! shutdown is ordered: stop intake -> notify -> cancel -> drain -> report.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, watch},
    task::JoinHandle,
};

/// Receives the shutdown notification broadcast by a [`Runtime`].
#[derive(Debug, Clone)]
pub struct ShutdownSignal {
    rx: watch::Receiver<bool>,
}

impl ShutdownSignal {
    /// Resolves when shutdown has been requested.
    pub async fn cancelled(&mut self) {
        while !*self.rx.borrow() {
            if self.rx.changed().await.is_err() {
                break;
            }
        }
    }
}

/// Outcome of a graceful shutdown attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShutdownResult {
    /// True when the grace period expired and tasks had to be aborted.
    pub timed_out: bool,
    /// Number of supervised tasks that were outstanding when shutdown began.
    pub tasks_observed: usize,
    /// False when the runtime refused to accept new work during shutdown.
    pub intake_closed: bool,
}

/// A bounded supervisor for owned asynchronous tasks.
pub struct Runtime {
    intake_open: bool,
    limit: usize,
    semaphore: Arc<Semaphore>,
    cancel_tx: watch::Sender<bool>,
    tasks: Vec<(String, JoinHandle<()>)>,
}

impl Runtime {
    /// Creates a runtime with a hard limit on concurrent tasks.
    pub fn new(limit: usize) -> Result<Self> {
        if limit == 0 {
            return Err(OmegaError::new(
                "runtime.limit_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "task concurrency limit must be greater than zero",
            ));
        }
        let (cancel_tx, _) = watch::channel(false);
        Ok(Self {
            intake_open: true,
            limit,
            semaphore: Arc::new(Semaphore::new(limit)),
            cancel_tx,
            tasks: Vec::new(),
        })
    }

    /// Returns the configured concurrency limit.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Returns true while new work is accepted.
    pub fn is_intake_open(&self) -> bool {
        self.intake_open
    }

    /// Subscribes to the shutdown notification.
    pub fn subscribe(&self) -> ShutdownSignal {
        ShutdownSignal {
            rx: self.cancel_tx.subscribe(),
        }
    }

    /// Spawns supervised work. Acquiring a permit provides backpressure before
    /// a task is created, so the concurrency limit is never exceeded.
    pub async fn spawn<F>(&mut self, name: impl Into<String>, work: F) -> Result<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        if !self.intake_open {
            return Err(OmegaError::new(
                "runtime.intake_closed",
                ErrorCategory::Policy,
                Retryability::Never,
                "runtime is shutting down and accepts no new work",
            ));
        }

        let permit = Arc::clone(&self.semaphore)
            .acquire_owned()
            .await
            .map_err(|_| {
                OmegaError::new(
                    "runtime.semaphore_closed",
                    ErrorCategory::Internal,
                    Retryability::Never,
                    "task semaphore was closed",
                )
            })?;
        // Cancellation is cooperative: the work future observes ShutdownSignal.
        // A supervisor-level select here would race the work's own handler and
        // could drop it before it recorded cancellation. Tasks that ignore the
        // signal are aborted after the grace period in `shutdown`.
        let handle = tokio::spawn(async move {
            let _permit = permit;
            work.await;
        });
        self.tasks.push((name.into(), handle));
        Ok(())
    }

    /// Performs an ordered shutdown. Work that ignores cancellation is aborted
    /// after the grace period, and that outcome is reported truthfully.
    pub async fn shutdown(&mut self, grace: Duration) -> ShutdownResult {
        self.intake_open = false;
        let tasks_observed = self.tasks.len();
        let _ = self.cancel_tx.send(true);

        let mut tasks = std::mem::take(&mut self.tasks);
        let drain = async {
            for (_, handle) in &mut tasks {
                let _ = handle.await;
            }
        };
        let timed_out = tokio::time::timeout(grace, drain).await.is_err();
        if timed_out {
            for (_, handle) in tasks {
                handle.abort();
            }
        }

        ShutdownResult {
            timed_out,
            tasks_observed,
            intake_closed: true,
        }
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("intake_open", &self.intake_open)
            .field("limit", &self.limit)
            .field("tasks", &self.tasks.len())
            .finish_non_exhaustive()
    }
}

/// Rejects a zero limit at the boundary.
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use tokio::sync::oneshot;

    #[test]
    fn zero_limit_is_rejected() {
        let err = Runtime::new(0).expect_err("zero limit must fail");
        assert_eq!(err.code(), "runtime.limit_invalid");
        assert!(Runtime::new(1).is_ok());
    }

    #[tokio::test]
    async fn cancellation_is_observed_and_shutdown_is_clean() {
        let mut runtime = Runtime::new(2).expect("runtime");
        let observed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&observed);
        let signal = runtime.subscribe();
        runtime
            .spawn("worker", async move {
                let mut signal = signal;
                signal.cancelled().await;
                flag.store(true, Ordering::SeqCst);
            })
            .await
            .expect("spawn");

        let result = runtime.shutdown(Duration::from_millis(500)).await;
        assert!(!result.timed_out);
        assert_eq!(result.tasks_observed, 1);
        assert!(result.intake_closed);
        assert!(observed.load(Ordering::SeqCst));
        assert!(!runtime.is_intake_open());
    }

    #[tokio::test]
    async fn spawn_is_backpressured_at_the_limit() {
        let mut runtime = Runtime::new(1).expect("runtime");
        let (tx, rx) = oneshot::channel::<()>();
        runtime
            .spawn("holder", async move {
                let _ = rx.await;
            })
            .await
            .expect("first spawn");

        let blocked =
            tokio::time::timeout(Duration::from_millis(40), runtime.spawn("second", async {}))
                .await;
        assert!(blocked.is_err(), "second spawn must wait for a permit");

        tx.send(()).expect("release holder");
        tokio::time::timeout(
            Duration::from_millis(500),
            runtime.spawn("second", async {}),
        )
        .await
        .expect("permit should become available")
        .expect("spawn succeeds");
        let _ = runtime.shutdown(Duration::from_millis(500)).await;
    }

    #[tokio::test]
    async fn shutdown_rejects_new_work() {
        let mut runtime = Runtime::new(1).expect("runtime");
        let _ = runtime.shutdown(Duration::from_millis(10)).await;
        let err = runtime
            .spawn("late", async {})
            .await
            .expect_err("late spawn must be rejected");
        assert_eq!(err.code(), "runtime.intake_closed");
    }
}
