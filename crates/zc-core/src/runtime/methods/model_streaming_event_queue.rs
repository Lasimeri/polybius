//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model-streaming-event-queue.ts` (74
//! lines): an ordered write queue for ModelStreaming events, so that the provider stream reader
//! is not held up by each event's persistence.
//!
//! Mapping (lanes/t5/STATUS.md section 2): the original chains every write on one promise
//! (`tail`), so writes run one at a time, in order, while the caller goes on. Here one named
//! registry thread runs the writes in order from a channel; `pendingWrites` and `writeFailure`
//! are shared state behind one mutex with a condition variable, and `await tail` is a wait until
//! no write is pending. The queue owns its thread: dropping the queue closes the channel and
//! joins the thread. The writer is a closure, so the queue itself compiles before the runtime
//! does: [`create_model_streaming_event_queue_with_writer`] is the queue,
//! [`create_model_streaming_event_queue`] gives it the runtime's `emitModelStreamingEvent`.
//! The writer of [`create_model_streaming_event_queue`] holds the runtime strongly, as the
//! original's closure holds `this`; the queue lives for one model request.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use zc_contracts::events::session_events::{ModelStreamingPayload, SessionEvent};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::registry::{self, Handle};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::model_streaming_event::emit_model_streaming_event;
use crate::runtime::types::RuntimeError;

const MODEL_STREAMING_EVENT_WRITE_HIGH_WATER_MARK: usize = 128;

/// `ModelStreamingEventQueue`.
pub trait ModelStreamingEventQueue {
    /// `drain()`.
    fn drain(&self) -> Result<(), RuntimeError>;
    /// `enqueue(payload)`.
    fn enqueue(&self, payload: ModelStreamingPayload) -> Result<(), RuntimeError>;
    /// `maybeApplyBackpressure()`.
    fn maybe_apply_backpressure(&self) -> Result<(), RuntimeError>;
}

/// The write of one payload (the runtime's `emitModelStreamingEvent` in the original).
pub type ModelStreamingEventWriter =
    Box<dyn FnMut(ModelStreamingPayload) -> Result<(), RuntimeError> + Send>;

/// `pendingWrites` and `writeFailure`.
#[derive(Default)]
struct QueueState {
    pending_writes: usize,
    write_failure: Option<RuntimeError>,
}

struct Shared {
    state: Mutex<QueueState>,
    settled: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The queue returned by `createModelStreamingEventQueue`.
pub struct SerialModelStreamingEventQueue {
    high_water_mark: usize,
    shared: Arc<Shared>,
    sender: Option<Sender<ModelStreamingPayload>>,
    writer: Option<Handle<()>>,
}

/// The `params` of `createModelStreamingEventQueue`.
pub struct CreateModelStreamingEventQueueParams {
    /// `events`.
    pub events: Arc<Mutex<Vec<SessionEvent>>>,
    /// `highWaterMark?`.
    pub high_water_mark: Option<usize>,
    /// `runtime`.
    pub runtime: Arc<AgentRuntime>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `createModelStreamingEventQueue(params)`.
pub fn create_model_streaming_event_queue(
    params: CreateModelStreamingEventQueueParams,
) -> SerialModelStreamingEventQueue {
    let CreateModelStreamingEventQueueParams {
        events,
        high_water_mark,
        runtime,
        trace_context,
    } = params;
    create_model_streaming_event_queue_with_writer(
        high_water_mark,
        Box::new(move |payload| {
            let mut written = Vec::new();
            let result =
                emit_model_streaming_event(&runtime, payload, &trace_context, &mut written);
            events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .extend(written);
            result
        }),
    )
}

/// The queue of `createModelStreamingEventQueue` over any writer.
pub fn create_model_streaming_event_queue_with_writer(
    high_water_mark: Option<usize>,
    mut write: ModelStreamingEventWriter,
) -> SerialModelStreamingEventQueue {
    let high_water_mark = high_water_mark.unwrap_or(MODEL_STREAMING_EVENT_WRITE_HIGH_WATER_MARK);
    let shared = Arc::new(Shared {
        state: Mutex::new(QueueState::default()),
        settled: Condvar::new(),
    });
    let (sender, receiver) = channel::<ModelStreamingPayload>();
    let thread_shared = Arc::clone(&shared);
    let writer = registry::spawn("model-streaming-event-queue", move || {
        while let Ok(payload) = receiver.recv() {
            let failed = thread_shared.lock().write_failure.is_some();
            if !failed && let Err(error) = write(payload) {
                let mut state = thread_shared.lock();
                if state.write_failure.is_none() {
                    state.write_failure = Some(error);
                }
            }
            let mut state = thread_shared.lock();
            state.pending_writes -= 1;
            drop(state);
            thread_shared.settled.notify_all();
        }
    });
    SerialModelStreamingEventQueue {
        high_water_mark,
        shared,
        sender: Some(sender),
        writer: Some(writer),
    }
}

impl SerialModelStreamingEventQueue {
    /// `assertNoWriteFailure()`.
    fn assert_no_write_failure(&self) -> Result<(), RuntimeError> {
        match &self.shared.lock().write_failure {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    /// The inner `drain`: `await tail`, then `assertNoWriteFailure()`.
    fn drain_inner(&self) -> Result<(), RuntimeError> {
        let mut state = self.shared.lock();
        while state.pending_writes > 0 {
            state = self
                .shared
                .settled
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        drop(state);
        self.assert_no_write_failure()
    }
}

impl ModelStreamingEventQueue for SerialModelStreamingEventQueue {
    fn drain(&self) -> Result<(), RuntimeError> {
        self.drain_inner()
    }

    fn enqueue(&self, payload: ModelStreamingPayload) -> Result<(), RuntimeError> {
        self.assert_no_write_failure()?;
        self.shared.lock().pending_writes += 1;
        // Appending each token synchronously would hold the provider SSE reader outside
        // iterator.next(): frames that already arrived would wait for persistence and
        // notification. The appends are chained into an ordered write queue instead, the reader
        // keeps draining the provider queue, and the finish / error / tool_call boundaries drain
        // explicitly, keeping the original order semantics.
        let sender = self
            .sender
            .as_ref()
            .expect("the sender lives until the queue is dropped");
        if sender.send(payload).is_err() {
            let mut state = self.shared.lock();
            state.pending_writes -= 1;
        }
        Ok(())
    }

    fn maybe_apply_backpressure(&self) -> Result<(), RuntimeError> {
        self.assert_no_write_failure()?;
        if self.shared.lock().pending_writes < self.high_water_mark {
            return Ok(());
        }
        self.drain_inner()
    }
}

impl Drop for SerialModelStreamingEventQueue {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(delta: &str) -> ModelStreamingPayload {
        serde_json::from_value(serde_json::json!({ "delta": delta, "done": false }))
            .expect("payload parses")
    }

    /// Rows "queue ..." of `lanes/t5/run5_probe.ts`: writes in order, the enqueue of the failing
    /// write succeeds, drain / enqueue / backpressure then report "write failed", nothing more is
    /// written. Dropping the queue joins its thread.
    #[test]
    fn writes_in_order_and_keeps_the_first_failure() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&written);
        let queue = create_model_streaming_event_queue_with_writer(
            Some(2),
            Box::new(move |payload| {
                let text = payload.delta;
                if text == "boom" {
                    return Err(RuntimeError::new("write failed"));
                }
                sink.lock().unwrap_or_else(|p| p.into_inner()).push(text);
                Ok(())
            }),
        );
        for delta in ["a", "b", "c"] {
            queue.enqueue(payload(delta)).expect("no failure yet");
            queue.maybe_apply_backpressure().expect("no failure yet");
        }
        queue.drain().expect("drained");
        assert_eq!(
            *written.lock().unwrap_or_else(|p| p.into_inner()),
            ["a", "b", "c"]
        );
        queue
            .enqueue(payload("boom"))
            .expect("accepted before the write runs");
        assert_eq!(
            queue.drain().map_err(|error| error.message()),
            Err("write failed".to_string())
        );
        assert!(queue.enqueue(payload("d")).is_err());
        assert!(queue.maybe_apply_backpressure().is_err());
        drop(queue);
        assert_eq!(written.lock().unwrap_or_else(|p| p.into_inner()).len(), 3);
    }
}
