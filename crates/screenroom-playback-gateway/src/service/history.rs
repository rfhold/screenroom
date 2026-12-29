use super::*;
use futures_util::FutureExt;
use std::collections::VecDeque;
use tokio::time::{Instant, timeout, timeout_at};

const MAX_WORKERS: usize = 16;
const BACKLOG: usize = 8;
const DEADLINE: Duration = Duration::from_secs(12);

struct Work {
    session: Session,
    operation: Operation,
    runtime: Arc<TransportRuntime>,
    report: Option<provider::PlaybackReport>,
    deadline: Instant,
}

#[derive(Default)]
pub(super) struct Queue(Mutex<HashMap<Uuid, VecDeque<Work>>>);

impl PlaybackService {
    pub(super) async fn defer(
        &self,
        session: Session,
        operation: Operation,
        runtime: Arc<TransportRuntime>,
        report: Option<provider::PlaybackReport>,
    ) {
        let id = session.id;
        let work = Work {
            session,
            operation,
            runtime,
            report,
            deadline: Instant::now() + DEADLINE,
        };
        let mut queues = self.history.0.lock().await;
        if let Some(queue) = queues.get_mut(&id) {
            if work.operation.kind == "stop" {
                // The transport is already revoked. No queued event may use it.
                queue.clear();
            }
            if queue.len() < BACKLOG {
                queue.push_back(work);
            } else {
                tracing::warn!(
                    error_code = "history_queue_full",
                    "playback history skipped"
                );
            }
            return;
        }
        if queues.len() >= MAX_WORKERS {
            tracing::warn!(error_code = "history_capacity", "playback history skipped");
            return;
        }
        let mut service = self.clone();
        service.owned_operation = None;
        // Register before publishing the queue. The new task waits on this same
        // mutex, so cancellation during admission cannot strand queued work.
        if self
            .owned_tasks
            .spawn(Default::default(), move || async move {
                loop {
                    let work = {
                        let mut queues = service.history.0.lock().await;
                        let Some(work) = queues.get_mut(&id).and_then(VecDeque::pop_front) else {
                            queues.remove(&id);
                            break;
                        };
                        work
                    };
                    let operation = work.operation.clone();
                    let ping = work.report.is_none();
                    let mut fence = None;
                    let attempt =
                        std::panic::AssertUnwindSafe(service.send_history(work, &mut fence))
                            .catch_unwind();
                    let completed = matches!(attempt.await, Ok(Ok(())));
                    let outcome = if completed {
                        db::HistoryOutcome::Completed
                    } else if fence.is_some_and(|f| f.dispatched.load(Ordering::Acquire)) {
                        db::HistoryOutcome::Unknown
                    } else {
                        db::HistoryOutcome::NotDispatched
                    };
                    if !ping
                        && !matches!(
                            timeout(
                                Duration::from_secs(5),
                                service.repository.finish_history(&operation, outcome)
                            )
                            .await,
                            Ok(Ok(()))
                        )
                    {
                        tracing::warn!(
                            error_code = "history_finalize_failed",
                            "playback history remains fenced"
                        );
                    } else if !completed {
                        tracing::warn!(
                            error_code = "history_unconfirmed",
                            "playback history unconfirmed"
                        );
                    }
                }
            })
            .await
            .is_ok()
        {
            queues.insert(id, VecDeque::from([work]));
        }
    }

    async fn send_history(
        &self,
        work: Work,
        fence: &mut Option<Arc<OperationFence>>,
    ) -> Result<(), Status> {
        if self.stopping.load(Ordering::Acquire) || Instant::now() >= work.deadline {
            return Err(records::unavailable());
        }
        timeout_at(work.deadline, async {
            let (_, _, guard, adapter) = self.assembly(&work.session, &work.operation).await?;
            *fence = Some(guard);
            let runtime = work.runtime;
            if let Some(report) = work.report {
                self.repository
                    .prepare_history(&work.operation)
                    .await
                    .map_err(records::database)?;
                adapter
                    .report(&runtime.auth, &runtime.negotiated, report)
                    .await
            } else {
                adapter
                    .ping_encoding(&runtime.auth, &runtime.negotiated)
                    .await
            }
            .map_err(|_| records::unavailable())
        })
        .await
        .map_err(|_| records::unavailable())?
    }
}
