//! Port of `apps/zcode-cli/packages/core/src/tool/executor/background-tasks.ts`: the executor's
//! tracking of a tool call that went to the background. It registers the task in the runtime
//! task registry, publishes `background_task_started`, `background_task_updated` (when the
//! task's output facts change) and `background_task_completed`, writes every state into the
//! registry, and queues the completion notification for the model (claimed once, so that a
//! TaskOutput read of the same terminal state and the notification do not both reach it).
//!
//! Differences (threads, not async; docs/PORTING.md section 5):
//! - The original polls the snapshot every second (`setInterval`) and, beside that, awaits the
//!   port's direct waiter. Here one thread per task (spawned through `zc_rt::registry`) waits on
//!   the direct waiter with a one-second deadline and treats a running snapshot returned at the
//!   deadline as that second's poll; without a waiter it sleeps a second between polls. As in
//!   the original, the first poll runs before [`BackgroundTaskTracker::track_background_task`]
//!   returns. [`BackgroundTaskTracker::close`] ends every tracking thread.
//! - The dependencies are [`BackgroundTaskTrackerDeps`] (the original's `ToolExecutorDeps`, of
//!   which the tracker reads these fields); the logger calls are not ported (no logger port).
//! - NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task
//!   calls with `async_launched`, `subagentPort` snapshots, the already-notified agent check),
//!   the workflow branches (legacy `Workflow` and the workflow run dispatch names: their
//!   snapshots, waiters, cancel, the superseded-run suppression, `formatWorkflowTaskNotification`
//!   and its origin meta, which need `workflow_artifact.rs`, `workflow_published_artifacts.rs`
//!   and `workflow-script-path.ts`), and the subagent scope's maximum run time of a background
//!   Bash command (`subagentBackgroundBashMaxMs`). A call of such a tool is not tracked here.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{
    BackgroundResultOriginMeta, BackgroundSource, SessionEvent, SessionEventType,
};
use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionSnapshot, BackgroundExecutionStatus, ExecutionOptionalMethod, ExecutionPort,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::number::is_js_whitespace;
use zc_rt::{CancelToken, Clock};

use super::background_task_output::background_task_output_metadata;
use super::background_task_registry::{
    claim_runtime_background_task_notification, is_dynamic_workflow_run_dispatch_tool_name,
    register_runtime_background_task, release_runtime_background_task_notification,
    update_runtime_background_task,
};
use crate::runtime_task::notification::{TaskNotificationInput, format_task_notification};
use crate::runtime_task::registry::{RuntimeTaskRegistry, RuntimeTaskType};
use crate::tool::types::{ExecutableToolCall, ToolEventEmitter, ToolRuntimeScope};

/// How often a running task's snapshot is read.
const POLL_INTERVAL: Duration = Duration::from_millis(1_000);

/// The direct waiter of an execution port (`waitForBackgroundTask`, which the original finds on
/// the port at run time).
pub trait BackgroundTaskWaiter: Send + Sync {
    /// The snapshot once the task has ended, or its current snapshot as soon as `cancel` fires;
    /// `None` for an unknown task.
    fn wait_for_background_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<BackgroundExecutionSnapshot>, PortError>;
}

/// A completion notification for the model (`enqueueBackgroundTaskNotification`'s argument).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskNotificationRequest {
    /// How the result row is titled (Bash: `backgroundSource: "bash"`).
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// The task.
    pub task_id: String,
    /// The `<task-notification>` text.
    pub text: String,
    /// The tool that started the task.
    pub tool_name: String,
    /// The trace.
    pub trace_context: TraceContext,
}

/// The question a runtime policy answers before a notification is queued
/// (`shouldEnqueueBackgroundTaskNotification`'s argument).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskNotificationPolicyInput {
    /// Main agent or subagent.
    pub runtime_scope: Option<ToolRuntimeScope>,
    /// The tracker's status word.
    pub status: String,
    /// The task.
    pub task_id: String,
    /// The tool.
    pub tool_name: String,
    /// The trace.
    pub trace_context: TraceContext,
}

/// Queues a notification; an error releases its claim.
pub type BackgroundTaskNotificationQueue =
    Arc<dyn Fn(BackgroundTaskNotificationRequest) -> Result<(), String> + Send + Sync>;

/// `false` suppresses a notification.
pub type BackgroundTaskNotificationPolicy =
    Arc<dyn Fn(&BackgroundTaskNotificationPolicyInput) -> bool + Send + Sync>;

/// What the tracker uses of the executor's dependencies.
#[derive(Clone)]
pub struct BackgroundTaskTrackerDeps {
    /// The session the events belong to.
    pub session_id: String,
    /// The runtime task registry.
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
    /// The execution port (snapshots, cancel).
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The execution port's direct waiter.
    pub background_task_waiter: Option<Arc<dyn BackgroundTaskWaiter>>,
    /// Publishes the session events.
    pub emit_event: ToolEventEmitter,
    /// Queues completion notifications (absent: none is queued and none is claimed).
    pub enqueue_background_task_notification: Option<BackgroundTaskNotificationQueue>,
    /// The runtime's suppression policy.
    pub should_enqueue_background_task_notification: Option<BackgroundTaskNotificationPolicy>,
    /// Main agent or subagent.
    pub runtime_scope: Option<ToolRuntimeScope>,
    /// Time: the poll interval and the event timestamps.
    pub clock: Arc<dyn Clock>,
}

/// One tool's background lifecycle (`BackgroundTaskLifecycleProvider`).
struct LifecycleProvider {
    snapshot: Option<Arc<dyn ExecutionPort>>,
    waiter: Option<Arc<dyn BackgroundTaskWaiter>>,
    cancellable: bool,
}

/// What one tracked task needs on its thread.
struct Tracking {
    tool_call: ExecutableToolCall,
    task_id: String,
    output: Value,
    trace_context: TraceContext,
    turn_id: Option<String>,
    last_signature: String,
}

/// The executor's background tracking (`BackgroundTaskTracker`).
pub struct BackgroundTaskTracker {
    deps: BackgroundTaskTrackerDeps,
    background_pollers: Mutex<HashSet<String>>,
    shutdown: CancelToken,
}

impl BackgroundTaskTracker {
    /// A tracker over `deps`.
    pub fn new(deps: BackgroundTaskTrackerDeps) -> BackgroundTaskTracker {
        BackgroundTaskTracker {
            deps,
            background_pollers: Mutex::new(HashSet::new()),
            shutdown: CancelToken::new(),
        }
    }

    /// The runtime task registry the tracker writes.
    pub fn runtime_task_registry(&self) -> Option<Arc<dyn RuntimeTaskRegistry>> {
        self.deps.runtime_task_registry.clone()
    }

    /// Ends every tracking thread (the screen's exit); later calls track nothing.
    pub fn close(&self) {
        self.shutdown.cancel(zc_rt::CancelReason::Shutdown);
    }

    /// `trackBackgroundTask`: starts tracking the background task `output` names, when the call
    /// went to the background (`status: "backgrounded"`).
    pub fn track_background_task(
        self: &Arc<Self>,
        tool_call: &ExecutableToolCall,
        output: &Value,
        trace_context: &TraceContext,
        turn_id: Option<&str>,
    ) {
        if !output.is_object() || !is_background_task_launch(tool_call, output) {
            return;
        }
        let Some(task_id) = output
            .get("backgroundTaskId")
            .and_then(Value::as_str)
            .or_else(|| output.get("agentId").and_then(Value::as_str))
            .map(str::to_string)
        else {
            return;
        };
        if self.shutdown.is_cancelled() || !lock(&self.background_pollers).insert(task_id.clone()) {
            return;
        }
        register_runtime_background_task(
            self.deps.runtime_task_registry.as_deref(),
            tool_call,
            &task_id,
            output,
            turn_id,
            self.deps.clock.wall_ms(),
        );
        let mut tracking = Tracking {
            tool_call: tool_call.clone(),
            task_id: task_id.clone(),
            output: output.clone(),
            trace_context: trace_context.clone(),
            turn_id: turn_id.map(str::to_string),
            last_signature: String::new(),
        };
        let provider = self.lifecycle_provider(tool_call);
        self.emit(
            &tracking,
            SessionEventType::BackgroundTaskStarted,
            self.payload(&tracking, "running", None, &provider),
        );
        if provider.snapshot.is_none() && provider.waiter.is_none() {
            self.settle_lost(&tracking, &provider);
            return;
        }
        // The first poll runs before the call's result goes back, as the original awaits it.
        if let Some(port) = &provider.snapshot
            && let Ok(snapshot) = port.get_background_task(&task_id)
            && self.observe(&mut tracking, &provider, snapshot)
        {
            return;
        }
        let tracker = Arc::clone(self);
        let name = format!("background-task-tracker-{task_id}");
        zc_rt::registry::spawn(&name, move || tracker.follow(tracking, provider));
    }

    /// The tracking thread: waits (or polls) until the task ends or the tracker closes.
    fn follow(&self, mut tracking: Tracking, mut provider: LifecycleProvider) {
        loop {
            if self.shutdown.is_cancelled() {
                break;
            }
            let snapshot = match provider.waiter.clone() {
                Some(waiter) => {
                    let (tick, _timer) = match provider.snapshot {
                        Some(_) => {
                            let (token, timer) = self
                                .shutdown
                                .with_deadline(self.deps.clock.as_ref(), POLL_INTERVAL);
                            (token, Some(timer))
                        }
                        None => (self.shutdown.child(), None),
                    };
                    match waiter.wait_for_background_task(&tracking.task_id, &tick) {
                        Ok(snapshot) => snapshot,
                        // `waitForCompletion`'s catch: without a snapshot source the tracking
                        // ends; with one, the polls go on.
                        Err(_) if provider.snapshot.is_none() => break,
                        Err(_) => {
                            provider.waiter = None;
                            continue;
                        }
                    }
                }
                None => {
                    if self
                        .deps
                        .clock
                        .sleep(POLL_INTERVAL, &self.shutdown)
                        .is_err()
                    {
                        break;
                    }
                    let Some(port) = &provider.snapshot else {
                        break;
                    };
                    match port.get_background_task(&tracking.task_id) {
                        Ok(snapshot) => snapshot,
                        // A failed poll is skipped (the original logs it).
                        Err(_) => continue,
                    }
                }
            };
            if self.shutdown.is_cancelled() {
                break;
            }
            if self.observe(&mut tracking, &provider, snapshot) {
                break;
            }
        }
        lock(&self.background_pollers).remove(&tracking.task_id);
    }

    /// Handles one snapshot (`poll` and `emitTerminalSnapshot`); `true` when tracking ends.
    fn observe(
        &self,
        tracking: &mut Tracking,
        provider: &LifecycleProvider,
        snapshot: Option<BackgroundExecutionSnapshot>,
    ) -> bool {
        let Some(snapshot) = snapshot else {
            self.settle_lost(tracking, provider);
            return true;
        };
        let status = status_word(snapshot.status);
        if snapshot.status == BackgroundExecutionStatus::Running {
            self.emit_running_update(tracking, provider, &snapshot);
            // A waiter that answered "running" without a snapshot source ends the tracking.
            return provider.snapshot.is_none();
        }
        update_runtime_background_task(
            self.deps.runtime_task_registry.as_deref(),
            &tracking.tool_call,
            &tracking.task_id,
            status,
            Some(&snapshot),
            self.deps.clock.wall_ms(),
        );
        self.maybe_enqueue_background_task_notification(tracking, status, Some(&snapshot), None);
        self.emit(
            tracking,
            SessionEventType::BackgroundTaskCompleted,
            self.payload(tracking, status, Some(&snapshot), provider),
        );
        lock(&self.background_pollers).remove(&tracking.task_id);
        true
    }

    /// The task's state is gone (no snapshot source, or the snapshot disappeared).
    fn settle_lost(&self, tracking: &Tracking, provider: &LifecycleProvider) {
        update_runtime_background_task(
            self.deps.runtime_task_registry.as_deref(),
            &tracking.tool_call,
            &tracking.task_id,
            "lost",
            None,
            self.deps.clock.wall_ms(),
        );
        self.maybe_enqueue_background_task_notification(
            tracking,
            "lost",
            None,
            Some(&tracking.output),
        );
        self.emit(
            tracking,
            SessionEventType::BackgroundTaskCompleted,
            self.payload(tracking, "lost", None, provider),
        );
        lock(&self.background_pollers).remove(&tracking.task_id);
    }

    /// `emitRunningUpdate`: a running snapshot whose output facts changed.
    fn emit_running_update(
        &self,
        tracking: &mut Tracking,
        provider: &LifecycleProvider,
        snapshot: &BackgroundExecutionSnapshot,
    ) {
        let signature = background_snapshot_signature(snapshot);
        if signature == tracking.last_signature {
            return;
        }
        tracking.last_signature = signature;
        update_runtime_background_task(
            self.deps.runtime_task_registry.as_deref(),
            &tracking.tool_call,
            &tracking.task_id,
            "running",
            Some(snapshot),
            self.deps.clock.wall_ms(),
        );
        self.emit(
            tracking,
            SessionEventType::BackgroundTaskUpdated,
            self.payload(tracking, "running", Some(snapshot), provider),
        );
    }

    fn emit(&self, tracking: &Tracking, type_: SessionEventType, payload: Value) {
        (self.deps.emit_event)(SessionEvent {
            id: zc_libs::ids::uuid_v4(),
            session_id: self.deps.session_id.clone(),
            turn_id: tracking.turn_id.clone(),
            type_,
            timestamp: self.deps.clock.wall_ms(),
            trace_id: tracking.trace_context.trace_id.clone(),
            sequence_number: 0,
            payload,
        });
    }

    /// `backgroundTaskPayload` (the launch output always accompanies it).
    fn payload(
        &self,
        tracking: &Tracking,
        status: &str,
        snapshot: Option<&BackgroundExecutionSnapshot>,
        provider: &LifecycleProvider,
    ) -> Value {
        let tool_call = &tracking.tool_call;
        let input = Some(&tool_call.input).filter(|input| input.is_object());
        let text = |key: &str| {
            input
                .and_then(|input| input.get(key))
                .and_then(Value::as_str)
                .map(Value::from)
        };
        let snapshot_value = snapshot.and_then(|snapshot| serde_json::to_value(snapshot).ok());
        let metadata =
            background_task_output_metadata(snapshot_value.as_ref(), Some(&tracking.output));
        let mut payload = Map::new();
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                payload.insert(key.to_string(), value);
            }
        };
        put("taskId", Some(Value::from(tracking.task_id.clone())));
        put("toolCallId", Some(Value::from(tool_call.id.clone())));
        put("toolName", Some(Value::from(tool_call.name.clone())));
        put(
            "taskKind",
            Some(Value::from(background_task_kind(&tool_call.name))),
        );
        put("childSessionId", metadata.child_session_id.map(Value::from));
        put(
            "cancellable",
            Some(Value::from(status == "running" && provider.cancellable)),
        );
        put("command", text("command"));
        put("description", text("description"));
        put("status", Some(Value::from(status)));
        put(
            "pid",
            snapshot.and_then(|snapshot| snapshot.pid).map(Value::from),
        );
        put(
            "startedAt",
            snapshot.map(|snapshot| Value::from(zc_json::date::to_iso(snapshot.started_at))),
        );
        put(
            "completedAt",
            snapshot
                .and_then(|snapshot| snapshot.completed_at)
                .map(|ms| Value::from(zc_json::date::to_iso(ms))),
        );
        let number = |value: Option<f64>| {
            value
                .and_then(zc_json::number::canonical)
                .map(Value::Number)
        };
        put("outputPath", metadata.output_file.map(Value::from));
        put(
            "stderrPersistedOutputPath",
            metadata.stderr_file.map(Value::from),
        );
        put(
            "stdoutPersistedOutputPath",
            metadata.stdout_file.map(Value::from),
        );
        put("outputBytes", number(metadata.output_bytes));
        put(
            "outputTruncated",
            metadata.output_truncated.map(Value::from),
        );
        put("outputTail", metadata.output_tail.map(Value::from));
        put("stderrBytes", number(metadata.stderr_bytes));
        put("stderrTail", metadata.stderr_tail.map(Value::from));
        put("stdoutBytes", number(metadata.stdout_bytes));
        put("stdoutTail", metadata.stdout_tail.map(Value::from));
        put("terminalId", Some(Value::from(tracking.task_id.clone())));
        Value::Object(payload)
    }

    /// `maybeEnqueueBackgroundTaskNotification`.
    fn maybe_enqueue_background_task_notification(
        &self,
        tracking: &Tracking,
        status: &str,
        snapshot: Option<&BackgroundExecutionSnapshot>,
        output: Option<&Value>,
    ) {
        let Some(enqueue) = &self.deps.enqueue_background_task_notification else {
            return;
        };
        let tool_call = &tracking.tool_call;
        if let Some(policy) = &self.deps.should_enqueue_background_task_notification
            && !policy(&BackgroundTaskNotificationPolicyInput {
                runtime_scope: self.deps.runtime_scope,
                status: status.to_string(),
                task_id: tracking.task_id.clone(),
                tool_name: tool_call.name.clone(),
                trace_context: tracking.trace_context.clone(),
            })
        {
            return;
        }
        let Some(text) = format_background_task_notification(
            tool_call,
            &tracking.task_id,
            status,
            snapshot,
            output,
        ) else {
            return;
        };
        // A TaskOutput read of the terminal state marks the same registry task notified first;
        // only a successful claim queues the notification.
        let registry = self.deps.runtime_task_registry.as_deref();
        if !claim_runtime_background_task_notification(registry, tool_call, &tracking.task_id) {
            return;
        }
        let origin_meta = (tool_call.name == "Bash").then(|| BackgroundResultOriginMeta {
            background_source: BackgroundSource::Bash,
            work_id: tracking.task_id.clone(),
            title: resolve_bash_background_result_title(tool_call, &tracking.task_id),
            workflow_notification: None,
            workflow_blocked: None,
        });
        let request = BackgroundTaskNotificationRequest {
            origin_meta,
            task_id: tracking.task_id.clone(),
            text,
            tool_name: tool_call.name.clone(),
            trace_context: tracking.trace_context.clone(),
        };
        if enqueue(request).is_err() {
            release_runtime_background_task_notification(registry, tool_call, &tracking.task_id);
        }
    }

    /// `lifecycleProvider` (Bash and the execution port's generic background tasks).
    fn lifecycle_provider(&self, tool_call: &ExecutableToolCall) -> LifecycleProvider {
        let port = self.deps.execution_port.clone();
        let snapshot = port
            .clone()
            .filter(|port| port.implements(ExecutionOptionalMethod::GetBackgroundTask));
        let cancellable = port
            .as_ref()
            .is_some_and(|port| port.implements(ExecutionOptionalMethod::CancelBackgroundTask));
        let waiter = if tool_call.name == "Bash" {
            self.deps.background_task_waiter.clone()
        } else {
            None
        };
        LifecycleProvider {
            snapshot,
            waiter,
            cancellable,
        }
    }
}

/// `isBackgroundTaskLaunch` for the ported tools (the subagent and workflow calls are not
/// tracked, see the module text).
fn is_background_task_launch(tool_call: &ExecutableToolCall, output: &Value) -> bool {
    let name = tool_call.name.as_str();
    if matches!(name, "Agent" | "Task" | "Workflow")
        || is_dynamic_workflow_run_dispatch_tool_name(name)
    {
        return false;
    }
    output.get("status").and_then(Value::as_str) == Some("backgrounded")
}

/// `backgroundSnapshotSignature`: the facts whose change makes a `background_task_updated`.
fn background_snapshot_signature(snapshot: &BackgroundExecutionSnapshot) -> String {
    let mut signature = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            signature.insert(key.to_string(), value);
        }
    };
    put("pid", snapshot.pid.map(Value::from));
    put("stderrBytes", snapshot.stderr_bytes.map(Value::from));
    put("stderrTail", snapshot.stderr_tail.clone().map(Value::from));
    put("stdoutBytes", snapshot.stdout_bytes.map(Value::from));
    put("stdoutTail", snapshot.stdout_tail.clone().map(Value::from));
    Value::Object(signature).to_string()
}

/// The status word of a snapshot.
fn status_word(status: BackgroundExecutionStatus) -> &'static str {
    match status {
        BackgroundExecutionStatus::Running => "running",
        BackgroundExecutionStatus::Completed => "completed",
        BackgroundExecutionStatus::Failed => "failed",
        BackgroundExecutionStatus::TimedOut => "timed_out",
        BackgroundExecutionStatus::Cancelled => "cancelled",
        BackgroundExecutionStatus::SpawnError => "spawn_error",
    }
}

/// `formatBackgroundTaskNotification` for Bash (other tools: none).
fn format_background_task_notification(
    tool_call: &ExecutableToolCall,
    task_id: &str,
    status: &str,
    snapshot: Option<&BackgroundExecutionSnapshot>,
    output: Option<&Value>,
) -> Option<String> {
    if tool_call.name != "Bash" {
        return None;
    }
    let input = Some(&tool_call.input).filter(|input| input.is_object());
    let text = |key: &str| {
        input
            .and_then(|input| input.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let command = text("command");
    let description = text("description");
    let snapshot_value = snapshot.and_then(|snapshot| serde_json::to_value(snapshot).ok());
    let metadata = background_task_output_metadata(snapshot_value.as_ref(), output);
    let notification_status = normalize_background_task_notification_status(status);
    let summary = build_background_task_summary(
        command.as_deref(),
        description.as_deref(),
        snapshot
            .and_then(|snapshot| snapshot.result.as_ref())
            .and_then(|result| result.exit_code),
        status == "lost",
        notification_status,
    );
    Some(format_task_notification(&TaskNotificationInput {
        description,
        output_file: metadata.output_file,
        tool_use_id: Some(tool_call.id.clone()),
        ..TaskNotificationInput::new(
            task_id,
            RuntimeTaskType::LocalBash,
            notification_status,
            summary,
        )
    }))
}

/// `normalizeBackgroundTaskNotificationStatus`: `completed`, `killed` or `failed`.
fn normalize_background_task_notification_status(status: &str) -> &'static str {
    match status {
        "completed" => "completed",
        "cancelled" | "timed_out" | "killed" | "stopped" => "killed",
        _ => "failed",
    }
}

/// `resolveBashBackgroundResultTitle`: the description, the command, the tool name or the task.
fn resolve_bash_background_result_title(tool_call: &ExecutableToolCall, task_id: &str) -> String {
    let trimmed = |key: &str| {
        tool_call
            .input
            .get(key)
            .and_then(Value::as_str)
            .map(|text| text.trim_matches(is_js_whitespace).to_string())
            .filter(|text| !text.is_empty())
    };
    trimmed("description")
        .or_else(|| trimmed("command"))
        .or_else(|| Some(tool_call.name.clone()).filter(|name| !name.is_empty()))
        .unwrap_or_else(|| task_id.to_string())
}

/// `buildBackgroundTaskSummary`: one sentence for the model; the output file path is in the
/// notification's `output-file`.
fn build_background_task_summary(
    command: Option<&str>,
    description: Option<&str>,
    exit_code: Option<i64>,
    lost: bool,
    status: &str,
) -> String {
    let subject = description.or(command).unwrap_or("Bash background command");
    let prefix = format!("Background command \"{subject}\"");
    if lost {
        return format!("{prefix} failed because its in-process state was lost");
    }
    match status {
        "completed" => match exit_code {
            Some(code) => format!("{prefix} completed (exit code {code})"),
            None => format!("{prefix} completed"),
        },
        "killed" => format!("{prefix} was stopped"),
        _ => match exit_code {
            Some(code) => format!("{prefix} failed with exit code {code}"),
            None => format!("{prefix} failed"),
        },
    }
}

/// `backgroundTaskKind`.
fn background_task_kind(tool_name: &str) -> &'static str {
    if matches!(tool_name, "Agent" | "Task") {
        "subagent"
    } else if is_dynamic_workflow_run_dispatch_tool_name(tool_name) {
        "workflow"
    } else {
        "bash"
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    //! The summaries and statuses printed by the original (`./x js
    //! lanes/t2/task_tools_probe.ts`, lines `notification.*`); the whole tracker runs on the
    //! screen's adapter in crates/polybius/tests/bash_tool.rs.
    use super::*;
    use serde_json::json;

    #[test]
    fn summaries_and_titles_equal_the_original() {
        assert_eq!(
            build_background_task_summary(Some("echo hi; exit 3"), None, Some(3), false, "failed"),
            "Background command \"echo hi; exit 3\" failed with exit code 3"
        );
        assert_eq!(
            build_background_task_summary(
                Some("true"),
                Some("Quick one"),
                Some(0),
                false,
                "completed"
            ),
            "Background command \"Quick one\" completed (exit code 0)"
        );
        assert_eq!(
            build_background_task_summary(Some("sleep 30"), None, Some(137), false, "killed"),
            "Background command \"sleep 30\" was stopped"
        );
        // The adapter's snapshot statuses of the three runs: failed, completed, cancelled.
        for (status, expected) in [
            ("failed", "failed"),
            ("completed", "completed"),
            ("cancelled", "killed"),
        ] {
            assert_eq!(
                normalize_background_task_notification_status(status),
                expected
            );
        }
        let call = |input: Value| ExecutableToolCall {
            model_call_wrapper: None,
            id: "c".to_string(),
            name: "Bash".to_string(),
            input,
        };
        // originMeta.title of the three notifications.
        for (input, title) in [
            (json!({"command": "echo hi; exit 3"}), "echo hi; exit 3"),
            (
                json!({"command": "true", "description": "Quick one"}),
                "Quick one",
            ),
            (json!({"command": "sleep 30"}), "sleep 30"),
        ] {
            assert_eq!(
                resolve_bash_background_result_title(&call(input), "t"),
                title
            );
        }
    }
}
