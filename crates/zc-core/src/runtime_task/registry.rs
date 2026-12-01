//! Port of `apps/zcode-cli/packages/core/src/runtime-task/registry.ts`: the in-process registry
//! of a runtime's tasks (background Bash commands, background agents, workflows), the waits on
//! them, and the messages queued for them.
//!
//! Differences (threads, not async; docs/PORTING.md section 5):
//! - `waitForBackgroundRequest` and `waitForTerminal` block the calling thread. A waiter gets the
//!   snapshot it was resolved with (or `None`); a fired cancel token makes the wait return
//!   `Err(reason)` (the original rejects with `signal.reason`), and the waiter is dropped.
//! - `update`'s patcher runs under the registry's lock, so that a read-modify-write (the claim of
//!   a notification) stays atomic as it is in single-threaded JavaScript: a patcher must not call
//!   the registry. Listeners run after the lock is released.
//! - `subscribe` returns a [`RuntimeTaskSubscription`] whose `unsubscribe` removes the listener
//!   (the original returns the function). A listener is identified by its `Arc` (a `Set`).
//! - `RuntimeTaskSnapshot extends SubagentTaskSnapshot`: the fields of the contract's snapshot
//!   are repeated flat here, dates are epoch milliseconds, `messageSink` is shared by `Arc`.
//! - `isTerminalRuntimeTask(task)` takes the status (`Pick<RuntimeTaskSnapshot, "status">`).

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use zc_contracts::errors::index::CoreError;
use zc_contracts::interfaces::shared::{SessionId, ToolCallId, TurnId};
use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
use zc_contracts::model::index::ModelUsage;
use zc_contracts::tools::agent::AgentOutput;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::latch::{Deferred, Resolver, deferred};
use zc_rt::{CancelReason, CancelToken, RtError};
use zc_shared::zcode_task_types_core::js_number_opt;

/// What kind of task (`RuntimeTaskType`). `local_dynamic_workflow` and `local_workflow` are kept
/// apart on purpose: the latter is the legacy `Workflow` tool (not cancellable), the former a
/// workflow run (cancellable through `DynamicWorkflowRunPort.cancel`); one merged type could not
/// tell the cancel dispatch which is which.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeTaskType {
    /// `"local_agent"`
    #[serde(rename = "local_agent")]
    LocalAgent,
    /// `"local_bash"`
    #[serde(rename = "local_bash")]
    LocalBash,
    /// `"local_workflow"`
    #[serde(rename = "local_workflow")]
    LocalWorkflow,
    /// `"local_dynamic_workflow"`
    #[serde(rename = "local_dynamic_workflow")]
    LocalDynamicWorkflow,
    /// `"monitor_mcp"`
    #[serde(rename = "monitor_mcp")]
    MonitorMcp,
}

impl RuntimeTaskType {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeTaskType::LocalAgent => "local_agent",
            RuntimeTaskType::LocalBash => "local_bash",
            RuntimeTaskType::LocalWorkflow => "local_workflow",
            RuntimeTaskType::LocalDynamicWorkflow => "local_dynamic_workflow",
            RuntimeTaskType::MonitorMcp => "monitor_mcp",
        }
    }
}

/// Usage of a task (`RuntimeTaskUsageSnapshot`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeTaskUsageSnapshot {
    /// Milliseconds.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// The model's usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_usage: Option<ModelUsage>,
    /// Tool calls made.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub tool_use_count: Option<f64>,
    /// Tokens in all.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub total_tokens: Option<f64>,
}

/// Where a queued message comes from (`origin`; the only kind is the coordinator).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeTaskPendingMessageOrigin {
    /// The coordinator's tool call.
    pub tool_call_id: Option<String>,
}

/// A message queued for a task (`RuntimeTaskPendingMessage`).
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeTaskPendingMessage {
    /// The message id.
    pub id: String,
    /// A meta message.
    pub is_meta: Option<bool>,
    /// The text.
    pub message: String,
    /// `{ kind: "coordinator", toolCallId? }`.
    pub origin: Option<RuntimeTaskPendingMessageOrigin>,
    /// When it was queued (epoch ms).
    pub queued_at: i64,
    /// A summary.
    pub summary: Option<String>,
    /// The trace it belongs to.
    pub trace_context: Option<TraceContext>,
}

/// What a message sink did with a message (`"queued" | "steered"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeTaskMessageDelivery {
    /// `"queued"`
    Queued,
    /// `"steered"`
    Steered,
}

/// Delivers messages to a running task (`RuntimeTaskMessageSink`).
pub trait RuntimeTaskMessageSink: Send + Sync {
    /// Sends `message` (blocking).
    fn send(
        &self,
        message: &RuntimeTaskPendingMessage,
    ) -> Result<RuntimeTaskMessageDelivery, Box<CoreError>>;
}

/// A shared message sink; two are equal when they are the same object.
#[derive(Clone)]
pub struct RuntimeTaskMessageSinkRef(pub Arc<dyn RuntimeTaskMessageSink>);

impl std::fmt::Debug for RuntimeTaskMessageSinkRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RuntimeTaskMessageSink")
    }
}

impl PartialEq for RuntimeTaskMessageSinkRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Who asked a task to stop (`"user"` = the GUI or the background panel, `"model"` = TaskStop).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeTaskStopInitiator {
    /// `"user"`
    #[serde(rename = "user")]
    User,
    /// `"model"`
    #[serde(rename = "model")]
    Model,
}

/// A task of the runtime (`RuntimeTaskSnapshot extends SubagentTaskSnapshot`).
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeTaskSnapshot {
    /// The task id.
    pub task_id: String,
    /// The agent id.
    pub agent_id: String,
    /// The agent type.
    pub agent_type: String,
    /// What the task does.
    pub description: String,
    /// The state.
    pub status: SubagentTaskStatus,
    /// Started (epoch ms).
    pub started_at: i64,
    /// Finished (epoch ms).
    pub completed_at: Option<i64>,
    /// The child session of an agent.
    pub child_session_id: Option<SessionId>,
    /// The tool call that started it.
    pub parent_tool_call_id: Option<ToolCallId>,
    /// The process.
    pub pid: Option<i64>,
    /// The failure.
    pub error: Option<String>,
    /// An agent's output.
    pub output: Option<AgentOutput>,
    /// The file that holds the output.
    pub output_file: Option<String>,
    /// The completion was delivered (the claim of the notification).
    pub notified: Option<bool>,
    /// The off-peak execution it belongs to (in memory; a restart does not bring it back).
    pub off_peak_execution_id: Option<String>,
    /// The off-peak execution was cancelled.
    pub off_peak_cancelled: Option<bool>,
    /// The conversation branch active when the task was registered (fences late completions).
    pub branch_generation: Option<i64>,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The kind (`type`).
    pub type_: RuntimeTaskType,
    /// The task was moved to the background.
    pub is_backgrounded: Option<bool>,
    /// Delivers messages to it.
    pub message_sink: Option<RuntimeTaskMessageSinkRef>,
    /// The session that started it.
    pub parent_session_id: Option<SessionId>,
    /// Messages queued for it.
    pub pending_messages: Option<Vec<RuntimeTaskPendingMessage>>,
    /// The prompt of an agent.
    pub prompt: Option<String>,
    /// The serialized product of a workflow run (TaskOutput's projection reads only the
    /// registry entry, so the product is stored here at the terminal update).
    pub result_text: Option<String>,
    /// Who asked it to stop (written before the port's cancel; read by the terminal
    /// notification; reset when a run is re-armed).
    pub stop_initiator: Option<RuntimeTaskStopInitiator>,
    /// The kind again (`taskType`).
    pub task_type: Option<RuntimeTaskType>,
    /// The trace.
    pub trace_context: Option<TraceContext>,
    /// The turn.
    pub turn_id: Option<TurnId>,
    /// Usage.
    pub usage: Option<RuntimeTaskUsageSnapshot>,
}

impl RuntimeTaskSnapshot {
    /// A running task with empty agent fields and every optional field absent.
    pub fn new(task_id: impl Into<String>, type_: RuntimeTaskType, started_at: i64) -> Self {
        RuntimeTaskSnapshot {
            task_id: task_id.into(),
            agent_id: String::new(),
            agent_type: String::new(),
            description: String::new(),
            status: SubagentTaskStatus::Running,
            started_at,
            completed_at: None,
            child_session_id: None,
            parent_tool_call_id: None,
            pid: None,
            error: None,
            output: None,
            output_file: None,
            notified: None,
            off_peak_execution_id: None,
            off_peak_cancelled: None,
            branch_generation: None,
            exit_code: None,
            type_,
            is_backgrounded: None,
            message_sink: None,
            parent_session_id: None,
            pending_messages: None,
            prompt: None,
            result_text: None,
            stop_initiator: None,
            task_type: None,
            trace_context: None,
            turn_id: None,
            usage: None,
        }
    }
}

/// A change listener (`() => void`).
pub type RuntimeTaskListener = Arc<dyn Fn() + Send + Sync>;

/// The handle `subscribe` returns.
pub struct RuntimeTaskSubscription {
    listeners: Arc<Mutex<Vec<RuntimeTaskListener>>>,
    listener: RuntimeTaskListener,
}

impl RuntimeTaskSubscription {
    /// Removes the listener.
    pub fn unsubscribe(&self) {
        lock(&self.listeners).retain(|existing| !Arc::ptr_eq(existing, &self.listener));
    }
}

/// The registry of a runtime's tasks (`RuntimeTaskRegistry`).
pub trait RuntimeTaskRegistry: Send + Sync {
    /// Calls `listener` after every change (optional: `None` when not supported).
    fn subscribe(&self, listener: RuntimeTaskListener) -> Option<RuntimeTaskSubscription> {
        let _ = listener;
        None
    }
    /// The off-peak execution new tasks are stamped with (optional).
    fn set_off_peak_execution_id(&self, execution_id: Option<String>) {
        let _ = execution_id;
    }
    /// Every task, in the order of a JavaScript object (`Object.fromEntries`).
    fn all(&self) -> Vec<(String, RuntimeTaskSnapshot)>;
    /// One task.
    fn get(&self, id: &str) -> Option<RuntimeTaskSnapshot>;
    /// Takes the queued messages of a task.
    fn drain_messages(&self, id: &str) -> Vec<RuntimeTaskPendingMessage>;
    /// Queues a message for a task.
    fn queue_message(
        &self,
        id: &str,
        message: RuntimeTaskPendingMessage,
    ) -> Option<RuntimeTaskSnapshot>;
    /// Adds or replaces a task.
    fn register(&self, task: RuntimeTaskSnapshot);
    /// Removes a task.
    fn remove(&self, id: &str);
    /// Marks a running task as moved to the background.
    fn request_background(&self, id: &str) -> bool;
    /// The conversation branch new tasks are stamped with (optional).
    fn set_active_branch_generation(&self, generation: i64) {
        let _ = generation;
    }
    /// Replaces a task with what `patcher` makes of it.
    fn update(
        &self,
        id: &str,
        patcher: &mut dyn FnMut(&RuntimeTaskSnapshot) -> RuntimeTaskSnapshot,
    ) -> Option<RuntimeTaskSnapshot>;
    /// Waits until the task is moved to the background (`None` when it ends first or is gone).
    fn wait_for_background_request(
        &self,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<RuntimeTaskSnapshot>, CancelReason>;
    /// Waits until the task ends (`None` when it is gone).
    fn wait_for_terminal(
        &self,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<RuntimeTaskSnapshot>, CancelReason>;
}

type Waiters = Vec<(String, u64, Resolver<Option<RuntimeTaskSnapshot>>)>;

#[derive(Default)]
struct RegistryState {
    off_peak_execution_id: Option<String>,
    active_branch_generation: i64,
    background_waiters: Waiters,
    tasks: Vec<(String, RuntimeTaskSnapshot)>,
    terminal_waiters: Waiters,
    next_waiter: u64,
}

impl RegistryState {
    fn get(&self, id: &str) -> Option<&RuntimeTaskSnapshot> {
        self.tasks
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, task)| task)
    }

    /// `Map.set`: an existing key keeps its place.
    fn set(&mut self, id: &str, task: RuntimeTaskSnapshot) {
        match self.tasks.iter_mut().find(|(key, _)| key == id) {
            Some(slot) => slot.1 = task,
            None => self.tasks.push((id.to_string(), task)),
        }
    }
}

/// Which waiters a resolution reaches.
#[derive(Clone, Copy)]
enum WaitKind {
    Background,
    Terminal,
}

/// Resolutions collected under the lock and delivered after it is released.
type Resolutions = Vec<(
    Resolver<Option<RuntimeTaskSnapshot>>,
    Option<RuntimeTaskSnapshot>,
)>;

/// The registry of one runtime, in memory (`InMemoryRuntimeTaskRegistry`).
#[derive(Default)]
pub struct InMemoryRuntimeTaskRegistry {
    state: Mutex<RegistryState>,
    listeners: Arc<Mutex<Vec<RuntimeTaskListener>>>,
}

impl InMemoryRuntimeTaskRegistry {
    /// An empty registry.
    pub fn new() -> InMemoryRuntimeTaskRegistry {
        InMemoryRuntimeTaskRegistry::default()
    }

    fn changed(&self) {
        let listeners: Vec<RuntimeTaskListener> = lock(&self.listeners).clone();
        for listener in listeners {
            listener();
        }
    }

    fn resolve_if_backgrounded(
        state: &mut RegistryState,
        id: &str,
        task: &RuntimeTaskSnapshot,
        out: &mut Resolutions,
    ) {
        if task.is_backgrounded == Some(true) {
            take_waiters(state, WaitKind::Background, id, Some(task), out);
        }
    }

    fn resolve_if_terminal(
        state: &mut RegistryState,
        id: &str,
        task: &RuntimeTaskSnapshot,
        out: &mut Resolutions,
    ) {
        if is_terminal_runtime_task(task.status) {
            take_waiters(state, WaitKind::Terminal, id, Some(task), out);
            take_waiters(state, WaitKind::Background, id, None, out);
        }
    }

    fn wait_for(
        &self,
        kind: WaitKind,
        id: &str,
        waiter: (u64, Deferred<Option<RuntimeTaskSnapshot>>),
        cancel: &CancelToken,
    ) -> Result<Option<RuntimeTaskSnapshot>, CancelReason> {
        let (waiter_id, deferred) = waiter;
        match deferred.wait(cancel) {
            Ok(task) => Ok(task),
            Err(RtError::Cancelled(reason)) => {
                let mut state = lock(&self.state);
                waiters_of(&mut state, kind)
                    .retain(|(key, existing, _)| !(key == id && *existing == waiter_id));
                Err(reason)
            }
            // Every resolver was dropped: the registry itself is gone, so is the task.
            Err(_) => Ok(None),
        }
    }

    fn add_waiter(
        state: &mut RegistryState,
        kind: WaitKind,
        id: &str,
    ) -> (u64, Deferred<Option<RuntimeTaskSnapshot>>) {
        let (resolver, deferred) = deferred();
        state.next_waiter += 1;
        let waiter_id = state.next_waiter;
        waiters_of(state, kind).push((id.to_string(), waiter_id, resolver));
        (waiter_id, deferred)
    }

    #[cfg(test)]
    fn waiter_count(&self, id: &str) -> usize {
        let state = lock(&self.state);
        state
            .background_waiters
            .iter()
            .chain(state.terminal_waiters.iter())
            .filter(|(key, _, _)| key == id)
            .count()
    }
}

impl RuntimeTaskRegistry for InMemoryRuntimeTaskRegistry {
    fn subscribe(&self, listener: RuntimeTaskListener) -> Option<RuntimeTaskSubscription> {
        {
            let mut listeners = lock(&self.listeners);
            if !listeners
                .iter()
                .any(|existing| Arc::ptr_eq(existing, &listener))
            {
                listeners.push(Arc::clone(&listener));
            }
        }
        Some(RuntimeTaskSubscription {
            listeners: Arc::clone(&self.listeners),
            listener,
        })
    }

    fn set_off_peak_execution_id(&self, execution_id: Option<String>) {
        lock(&self.state).off_peak_execution_id = execution_id;
    }

    fn register(&self, task: RuntimeTaskSnapshot) {
        let mut out = Resolutions::new();
        {
            let mut state = lock(&self.state);
            let mut stamped = task;
            // `task.offPeakExecutionId ?? this.offPeakExecutionId`, spread only when truthy.
            if stamped.off_peak_execution_id.is_none() {
                stamped.off_peak_execution_id = state
                    .off_peak_execution_id
                    .clone()
                    .filter(|id| !id.is_empty());
            }
            stamped.branch_generation = Some(
                stamped
                    .branch_generation
                    .unwrap_or(state.active_branch_generation),
            );
            let id = stamped.task_id.clone();
            state.set(&id, stamped.clone());
            Self::resolve_if_terminal(&mut state, &id, &stamped, &mut out);
            Self::resolve_if_backgrounded(&mut state, &id, &stamped, &mut out);
        }
        deliver(out);
        self.changed();
    }

    fn set_active_branch_generation(&self, generation: i64) {
        lock(&self.state).active_branch_generation = generation;
    }

    fn update(
        &self,
        id: &str,
        patcher: &mut dyn FnMut(&RuntimeTaskSnapshot) -> RuntimeTaskSnapshot,
    ) -> Option<RuntimeTaskSnapshot> {
        let mut out = Resolutions::new();
        let next = {
            let mut state = lock(&self.state);
            let next = patcher(state.get(id)?);
            state.set(id, next.clone());
            Self::resolve_if_terminal(&mut state, id, &next, &mut out);
            Self::resolve_if_backgrounded(&mut state, id, &next, &mut out);
            next
        };
        deliver(out);
        self.changed();
        Some(next)
    }

    fn request_background(&self, id: &str) -> bool {
        let mut out = Resolutions::new();
        {
            let mut state = lock(&self.state);
            let Some(task) = state.get(id) else {
                return false;
            };
            if is_terminal_runtime_task(task.status) {
                return false;
            }
            let next = RuntimeTaskSnapshot {
                is_backgrounded: Some(true),
                ..task.clone()
            };
            state.set(id, next.clone());
            take_waiters(&mut state, WaitKind::Background, id, Some(&next), &mut out);
        }
        deliver(out);
        self.changed();
        true
    }

    fn remove(&self, id: &str) {
        let mut out = Resolutions::new();
        {
            let mut state = lock(&self.state);
            state.tasks.retain(|(key, _)| key != id);
            take_waiters(&mut state, WaitKind::Terminal, id, None, &mut out);
            take_waiters(&mut state, WaitKind::Background, id, None, &mut out);
        }
        deliver(out);
        self.changed();
    }

    fn get(&self, id: &str) -> Option<RuntimeTaskSnapshot> {
        lock(&self.state).get(id).cloned()
    }

    fn all(&self) -> Vec<(String, RuntimeTaskSnapshot)> {
        js_object_order(lock(&self.state).tasks.clone())
    }

    fn queue_message(
        &self,
        id: &str,
        message: RuntimeTaskPendingMessage,
    ) -> Option<RuntimeTaskSnapshot> {
        let mut message = Some(message);
        self.update(id, &mut |task| {
            let mut pending = task.pending_messages.clone().unwrap_or_default();
            pending.extend(message.take());
            RuntimeTaskSnapshot {
                pending_messages: Some(pending),
                ..task.clone()
            }
        })
    }

    fn drain_messages(&self, id: &str) -> Vec<RuntimeTaskPendingMessage> {
        let messages = {
            let mut state = lock(&self.state);
            let Some(task) = state.get(id) else {
                return Vec::new();
            };
            let messages = match &task.pending_messages {
                Some(messages) if !messages.is_empty() => messages.clone(),
                _ => return Vec::new(),
            };
            let next = RuntimeTaskSnapshot {
                pending_messages: Some(Vec::new()),
                ..task.clone()
            };
            state.set(id, next);
            messages
        };
        self.changed();
        messages
    }

    fn wait_for_background_request(
        &self,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<RuntimeTaskSnapshot>, CancelReason> {
        let waiter = {
            let mut state = lock(&self.state);
            match state.get(id) {
                None => return Ok(None),
                Some(current)
                    if current.is_backgrounded == Some(true)
                        || is_terminal_runtime_task(current.status) =>
                {
                    return Ok((current.is_backgrounded == Some(true)).then(|| current.clone()));
                }
                Some(_) => {}
            }
            if let Some(reason) = cancel.reason() {
                return Err(reason);
            }
            Self::add_waiter(&mut state, WaitKind::Background, id)
        };
        self.wait_for(WaitKind::Background, id, waiter, cancel)
    }

    fn wait_for_terminal(
        &self,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<RuntimeTaskSnapshot>, CancelReason> {
        let waiter = {
            let mut state = lock(&self.state);
            match state.get(id) {
                None => return Ok(None),
                Some(current) if is_terminal_runtime_task(current.status) => {
                    return Ok(Some(current.clone()));
                }
                Some(_) => {}
            }
            if let Some(reason) = cancel.reason() {
                return Err(reason);
            }
            Self::add_waiter(&mut state, WaitKind::Terminal, id)
        };
        self.wait_for(WaitKind::Terminal, id, waiter, cancel)
    }
}

fn waiters_of(state: &mut RegistryState, kind: WaitKind) -> &mut Waiters {
    match kind {
        WaitKind::Background => &mut state.background_waiters,
        WaitKind::Terminal => &mut state.terminal_waiters,
    }
}

/// `resolveWaiters`: takes every waiter of `id` of one kind, to be resolved with `task`.
fn take_waiters(
    state: &mut RegistryState,
    kind: WaitKind,
    id: &str,
    task: Option<&RuntimeTaskSnapshot>,
    out: &mut Resolutions,
) {
    let waiters = waiters_of(state, kind);
    let mut index = 0;
    while index < waiters.len() {
        if waiters[index].0 == id {
            let (_, _, resolver) = waiters.remove(index);
            out.push((resolver, task.cloned()));
        } else {
            index += 1;
        }
    }
}

fn deliver(resolutions: Resolutions) {
    for (resolver, task) in resolutions {
        resolver.resolve(task);
    }
}

/// The key order of a JavaScript object: canonical array indices ascending, then the other keys
/// in insertion order.
fn js_object_order(
    mut entries: Vec<(String, RuntimeTaskSnapshot)>,
) -> Vec<(String, RuntimeTaskSnapshot)> {
    fn array_index(key: &str) -> Option<u32> {
        let canonical = !key.is_empty()
            && key.len() <= 10
            && key.bytes().all(|byte| byte.is_ascii_digit())
            && (key == "0" || !key.starts_with('0'));
        let value: u64 = key.parse().ok().filter(|_| canonical)?;
        u32::try_from(value).ok().filter(|index| *index != u32::MAX)
    }
    // A stable sort keeps the insertion order of the other keys.
    entries.sort_by_key(|(key, _)| match array_index(key) {
        Some(index) => (0, index),
        None => (1, 0),
    });
    entries
}

/// `isTerminalRuntimeTask`: the task has ended.
pub fn is_terminal_runtime_task(status: SubagentTaskStatus) -> bool {
    match status {
        SubagentTaskStatus::Running => false,
        SubagentTaskStatus::Completed
        | SubagentTaskStatus::Failed
        | SubagentTaskStatus::Cancelled
        | SubagentTaskStatus::Killed
        | SubagentTaskStatus::Stopped
        | SubagentTaskStatus::Lost => true,
    }
}

/// `hasRunningBackgroundRuntimeTask`: a task moved to the background still runs.
pub fn has_running_background_runtime_task(registry: &dyn RuntimeTaskRegistry) -> bool {
    registry.all().iter().any(|(_, task)| {
        task.is_backgrounded == Some(true) && task.status == SubagentTaskStatus::Running
    })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    //! Every expected value below was printed by the original (`./x js
    //! lanes/t2/runtime_task_probe.ts`, the lines before `note.`).
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn task(id: &str) -> RuntimeTaskSnapshot {
        RuntimeTaskSnapshot {
            agent_id: id.to_string(),
            agent_type: "local_bash".to_string(),
            description: format!("d-{id}"),
            ..RuntimeTaskSnapshot::new(id, RuntimeTaskType::LocalBash, 0)
        }
    }

    fn with_status(id: &str, status: SubagentTaskStatus) -> RuntimeTaskSnapshot {
        RuntimeTaskSnapshot { status, ..task(id) }
    }

    fn message(id: &str) -> RuntimeTaskPendingMessage {
        RuntimeTaskPendingMessage {
            id: id.to_string(),
            is_meta: None,
            message: format!("m-{id}"),
            origin: None,
            queued_at: 0,
            summary: None,
            trace_context: None,
        }
    }

    /// The probe's `settle`: `status/isBackgrounded`, `undefined`, or the rejection.
    fn settled(result: Result<Option<RuntimeTaskSnapshot>, CancelReason>) -> String {
        match result {
            Ok(Some(task)) => format!(
                "{}/{}",
                serde_json::to_value(task.status).unwrap().as_str().unwrap(),
                task.is_backgrounded
                    .map_or("-".to_string(), |b| b.to_string())
            ),
            Ok(None) => "undefined".to_string(),
            Err(_) => "rejected".to_string(),
        }
    }

    /// Runs `wait` on its own thread, waits until it is registered, runs `act`, and returns
    /// what the wait settled with.
    fn waiting(
        registry: &InMemoryRuntimeTaskRegistry,
        id: &str,
        waits: usize,
        wait: impl Fn(&InMemoryRuntimeTaskRegistry) -> Vec<String> + Send + Sync,
        act: impl FnOnce(),
    ) -> Vec<String> {
        std::thread::scope(|scope| {
            let handle = scope.spawn(|| wait(registry));
            while registry.waiter_count(id) < waits {
                std::thread::sleep(Duration::from_millis(1));
            }
            act();
            handle.join().unwrap()
        })
    }

    #[test]
    fn registration_stamps_orders_and_notifies() {
        let r = InMemoryRuntimeTaskRegistry::new();
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        let subscription = r
            .subscribe(Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            }))
            .unwrap();
        let count = || changes.load(Ordering::SeqCst);
        r.set_active_branch_generation(3);
        r.set_off_peak_execution_id(Some("op-1".to_string()));
        r.register(task("b"));
        let b = r.get("b").unwrap();
        // b.stamp [3,"op-1"]
        assert_eq!(
            (b.branch_generation, b.off_peak_execution_id.as_deref()),
            (Some(3), Some("op-1"))
        );
        r.register(RuntimeTaskSnapshot {
            branch_generation: Some(7),
            off_peak_execution_id: Some("mine".to_string()),
            ..task("own")
        });
        let own = r.get("own").unwrap();
        // own.stamp [7,"mine"]
        assert_eq!(
            (own.branch_generation, own.off_peak_execution_id.as_deref()),
            (Some(7), Some("mine"))
        );
        r.set_off_peak_execution_id(None);
        r.register(task("c"));
        // c.hasOffPeak false
        assert_eq!(r.get("c").unwrap().off_peak_execution_id, None);
        r.register(task("10"));
        r.register(task("2"));
        let keys: Vec<String> = r.all().into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["2", "10", "b", "own", "c"]);
        assert_eq!(count(), 5);
        // requestBackground.b [true,true]
        assert!(r.request_background("b"));
        assert_eq!(r.get("b").unwrap().is_backgrounded, Some(true));
        r.register(with_status("done", SubagentTaskStatus::Completed));
        // requestBackground.done [false,null]; missing false
        assert!(!r.request_background("done"));
        assert_eq!(r.get("done").unwrap().is_backgrounded, None);
        assert!(!r.request_background("missing"));
        assert_eq!(count(), 7);
        r.queue_message("b", message("m1"));
        r.queue_message("b", message("m2"));
        assert_eq!(r.get("b").unwrap().pending_messages.unwrap().len(), 2);
        assert_eq!(r.queue_message("missing", message("m3")), None);
        let ids = |messages: Vec<RuntimeTaskPendingMessage>| -> Vec<String> {
            messages.into_iter().map(|m| m.id).collect()
        };
        assert_eq!(ids(r.drain_messages("b")), ["m1", "m2"]);
        assert!(r.drain_messages("b").is_empty());
        assert!(r.drain_messages("missing").is_empty());
        assert_eq!(count(), 10);
        assert_eq!(r.update("missing", &mut |t| t.clone()), None);
        let updated = r
            .update("c", &mut |t| RuntimeTaskSnapshot {
                description: "new".to_string(),
                ..t.clone()
            })
            .unwrap();
        assert_eq!(
            (
                updated.description.as_str(),
                r.get("c").unwrap().description
            ),
            ("new", "new".to_string())
        );
        assert_eq!(count(), 11);
        // hasRunningBackground.withB true, afterB false
        assert!(has_running_background_runtime_task(&r));
        r.update("b", &mut |t| RuntimeTaskSnapshot {
            status: SubagentTaskStatus::Completed,
            ..t.clone()
        });
        assert!(!has_running_background_runtime_task(&r));
        // unsubscribed true
        subscription.unsubscribe();
        let before = count();
        r.register(task("quiet"));
        assert_eq!(count(), before);
    }

    #[test]
    fn terminal_statuses() {
        let cases = [
            (SubagentTaskStatus::Running, false),
            (SubagentTaskStatus::Completed, true),
            (SubagentTaskStatus::Failed, true),
            (SubagentTaskStatus::Cancelled, true),
            (SubagentTaskStatus::Killed, true),
            (SubagentTaskStatus::Stopped, true),
            (SubagentTaskStatus::Lost, true),
        ];
        for (status, expected) in cases {
            assert_eq!(is_terminal_runtime_task(status), expected, "{status:?}");
        }
    }

    #[test]
    fn waiters_settle_as_in_the_original() {
        let r = InMemoryRuntimeTaskRegistry::new();
        let never = CancelToken::new();
        let both = |id: &'static str| {
            let never = never.clone();
            move |r: &InMemoryRuntimeTaskRegistry| {
                std::thread::scope(|scope| {
                    let terminal = scope.spawn(|| settled(r.wait_for_terminal(id, &never)));
                    let background =
                        scope.spawn(|| settled(r.wait_for_background_request(id, &never)));
                    vec![terminal.join().unwrap(), background.join().unwrap()]
                })
            }
        };
        // wait.w1 ["failed/-","undefined"]
        r.register(task("w1"));
        let got = waiting(&r, "w1", 2, both("w1"), || {
            r.update("w1", &mut |t| RuntimeTaskSnapshot {
                status: SubagentTaskStatus::Failed,
                ..t.clone()
            });
        });
        assert_eq!(got, ["failed/-", "undefined"]);
        // wait.w2 running/true
        r.register(task("w2"));
        let got = waiting(
            &r,
            "w2",
            1,
            |r| vec![settled(r.wait_for_background_request("w2", &never))],
            || {
                r.request_background("w2");
            },
        );
        assert_eq!(got, ["running/true"]);
        // wait.w3.removed ["undefined","undefined",null]
        r.register(task("w3"));
        let got = waiting(&r, "w3", 2, both("w3"), || r.remove("w3"));
        assert_eq!(got, ["undefined", "undefined"]);
        assert_eq!(r.get("w3"), None);
        // wait.w4.reregistered ["killed/true","undefined"]
        r.register(task("w4"));
        let got = waiting(&r, "w4", 2, both("w4"), || {
            r.register(RuntimeTaskSnapshot {
                is_backgrounded: Some(true),
                ..with_status("w4", SubagentTaskStatus::Killed)
            });
        });
        assert_eq!(got, ["killed/true", "undefined"]);
        // wait.w5.updateBackgrounded running/true
        r.register(task("w5"));
        let got = waiting(
            &r,
            "w5",
            1,
            |r| vec![settled(r.wait_for_background_request("w5", &never))],
            || {
                r.update("w5", &mut |t| RuntimeTaskSnapshot {
                    is_backgrounded: Some(true),
                    ..t.clone()
                });
            },
        );
        assert_eq!(got, ["running/true"]);
        // wait.immediate
        r.register(with_status("done", SubagentTaskStatus::Completed));
        let immediate = [
            settled(r.wait_for_terminal("done", &never)),
            settled(r.wait_for_terminal("missing", &never)),
            settled(r.wait_for_background_request("done", &never)),
            settled(r.wait_for_background_request("w4", &never)),
            settled(r.wait_for_background_request("w5", &never)),
            settled(r.wait_for_background_request("missing", &never)),
        ];
        assert_eq!(
            immediate,
            [
                "completed/-",
                "undefined",
                "undefined",
                "killed/true",
                "running/true",
                "undefined"
            ]
        );
        // wait.preAborted ["rejected:gone","completed/-"]
        r.register(task("w6"));
        let aborted = CancelToken::new();
        aborted.cancel(CancelReason::User);
        assert_eq!(
            [
                settled(r.wait_for_terminal("w6", &aborted)),
                settled(r.wait_for_terminal("done", &aborted)),
            ],
            ["rejected", "completed/-"]
        );
        assert_eq!(r.wait_for_terminal("w6", &aborted), Err(CancelReason::User));
        // wait.abortDuring rejected:later; the later update finds no waiter
        let later = CancelToken::new();
        let got = waiting(
            &r,
            "w6",
            1,
            |r| vec![settled(r.wait_for_terminal("w6", &later))],
            || {
                later.cancel(CancelReason::User);
            },
        );
        assert_eq!(got, ["rejected"]);
        assert_eq!(r.waiter_count("w6"), 0);
        r.update("w6", &mut |t| RuntimeTaskSnapshot {
            status: SubagentTaskStatus::Completed,
            ..t.clone()
        });
        assert_eq!(r.get("w6").unwrap().status, SubagentTaskStatus::Completed);
    }

    /// listener.twice [1,1]
    #[test]
    fn a_listener_subscribed_twice_is_called_once() {
        let r = InMemoryRuntimeTaskRegistry::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let listener: RuntimeTaskListener = Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let first = r.subscribe(Arc::clone(&listener)).unwrap();
        let _second = r.subscribe(listener).unwrap();
        r.register(task("x"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        first.unsubscribe();
        r.register(task("y"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
