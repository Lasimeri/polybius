//! Port of `apps/zcode-cli/packages/cli/src/headless-workflow.ts` (381 lines): what the
//! headless prompt mode (`-p`) adds so dynamic workflows work without an interactive host.
//!
//! - [`create_headless_permission_broker`]: headless has no approval surface, so core falls back
//!   to the deny broker and `CreateWorkflow`'s always-ask gate would always be refused ("No
//!   permission client configured"). This broker allows `CreateWorkflow` and `AmendWorkflow` by
//!   tool name and hands every other tool to the same deny broker, unchanged.
//! - [`create_headless_session_observer`]: the single writer of session events (stream-json
//!   lines, workflow progress lines on standard error in text mode) and the collector of the
//!   turns that finish while the CLI waits for a workflow run to settle.
//! - [`wait_for_headless_workflow_settle`]: the wait that keeps a running workflow from being
//!   orphaned by the process exit (narrow trigger: workflow activity was observed; wide drain:
//!   the runtime's two busy facts).
//!
//! Differences from the TypeScript: the writers are callbacks (`HeadlessWrite`); the runtime
//! facts are read from the typed `AgentRuntime` (no dynamic member lookup).

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::permission_port::{
    PermissionBrokerPort, PermissionBrokerRequest, PermissionBrokerRequestOptions,
    PermissionBrokerResult,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_core::permission::broker::create_deny_permission_broker;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;
use zc_core::runtime::internal_turn_methods::AgentRuntimeTurnMethods;
use zc_rt::CancelToken;
use zc_shared_types::index::{GlobalOptions, GlobalOutputFormat};

/// Writes one chunk to a stream (standard output or standard error).
pub type HeadlessWrite = Arc<dyn Fn(&str) + Send + Sync>;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

struct HeadlessPermissionBroker {
    deny: Arc<dyn PermissionBrokerPort>,
}

impl PermissionBrokerPort for HeadlessPermissionBroker {
    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        options: &PermissionBrokerRequestOptions,
    ) -> Result<PermissionBrokerResult, PortError> {
        if request.tool_name != CREATE_WORKFLOW_TOOL_NAME
            && request.tool_name != AMEND_WORKFLOW_TOOL_NAME
        {
            return self.deny.request_permission(request, options);
        }
        let mut result: PermissionBrokerResult = serde_json::from_value(json!({
            "decision": "allow",
            "reason": format!(
                "Headless CLI auto-approves {}: no interactive gate exists in -p mode.",
                request.tool_name
            ),
        }))
        .map_err(|error| PortError::failed(error.to_string()))?;
        result.resolved_at = Some(now_ms());
        Ok(result)
    }
}

/// `createHeadlessPermissionBroker()`.
pub fn create_headless_permission_broker() -> Arc<dyn PermissionBrokerPort> {
    Arc::new(HeadlessPermissionBroker {
        deny: create_deny_permission_broker(),
    })
}

/// `WORKFLOW_RUN_PROGRESS_STREAM_TYPE`.
pub const WORKFLOW_RUN_PROGRESS_STREAM_TYPE: &str = "workflow.run.progress";

/// `isDynamicWorkflowRunProgressEvent(event)`.
pub fn is_dynamic_workflow_run_progress_event(event: &SessionEvent) -> bool {
    event.type_ == SessionEventType::DynamicWorkflowRunProgress
}

/// `mapWorkflowRunProgressStreamLine(event)`: the stream-json line of a workflow progress event
/// (the protocol mapper has no frame for it).
pub fn map_workflow_run_progress_stream_line(event: &SessionEvent) -> Value {
    json!({
        "type": WORKFLOW_RUN_PROGRESS_STREAM_TYPE,
        "eventId": event.id.to_string(),
        "sessionId": event.session_id.to_string(),
        "seq": event.sequence_number,
        "timestamp": event.timestamp,
        "traceId": event.trace_id.to_string(),
        "payload": event.payload,
    })
}

fn as_record(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

fn instance_label(payload: &Map<String, Value>) -> Option<String> {
    let instance = as_record(payload.get("instance"));
    let site_id = instance.get("siteId")?.as_str()?;
    match instance.get("ordinal") {
        Some(Value::Number(ordinal)) => Some(format!(
            "{site_id}@{}",
            zc_json::number::to_js_string(ordinal.as_f64().unwrap_or(0.0))
        )),
        _ => Some(site_id.to_string()),
    }
}

fn describe_progress(payload: &Map<String, Value>) -> Option<String> {
    let inner = as_record(payload.get("payload"));
    let event_type = payload.get("eventType")?.as_str()?;
    match event_type {
        "run-started" => Some("started".to_string()),
        "run-settled" => {
            let raw_status = inner
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("settled");
            let status = match inner.get("stopReason").and_then(Value::as_str) {
                Some(reason) => format!("{raw_status}/{reason}"),
                None => raw_status.to_string(),
            };
            let error = as_record(inner.get("error"));
            Some(match error.get("message").and_then(Value::as_str) {
                Some(message) => format!("{status}: {message}"),
                None => status,
            })
        }
        "log" => inner
            .get("message")
            .and_then(Value::as_str)
            .map(|message| format!("log: {message}")),
        "node-queued" | "node-dispatched" | "node-repairing" | "node-nudged" => {
            instance_label(&inner).map(|label| format!("{} {label}", &event_type["node-".len()..]))
        }
        "node-settled" => {
            let outcome = inner
                .get("outcome")
                .and_then(Value::as_str)
                .unwrap_or("settled");
            instance_label(&inner).map(|label| format!("settled {label} ({outcome})"))
        }
        _ => None,
    }
}

fn is_unthrottled_progress(event_type: &str) -> bool {
    matches!(event_type, "run-started" | "run-settled" | "log")
}

const DEFAULT_WORKFLOW_PROGRESS_THROTTLE_MS: i64 = 400;

/// `createWorkflowProgressReporter({ write, now, throttleMs })`: one line per progress event on
/// `write`; node events at most once per `throttle_ms`.
pub fn create_workflow_progress_reporter(
    write: HeadlessWrite,
    now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    throttle_ms: Option<i64>,
) -> impl Fn(&SessionEvent) + Send + Sync {
    let now = now.unwrap_or_else(|| Arc::new(now_ms));
    let throttle_ms = throttle_ms.unwrap_or(DEFAULT_WORKFLOW_PROGRESS_THROTTLE_MS);
    let last_throttled_at: Mutex<Option<i64>> = Mutex::new(None);
    move |event: &SessionEvent| {
        if !is_dynamic_workflow_run_progress_event(event) {
            return;
        }
        let payload = as_record(Some(&event.payload));
        let Some(description) = describe_progress(&payload) else {
            return;
        };
        let event_type = payload
            .get("eventType")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !is_unthrottled_progress(event_type) {
            let at = now();
            let mut last = last_throttled_at
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if last.is_some_and(|last| at - last < throttle_ms) {
                return;
            }
            *last = Some(at);
        }
        let run_id = payload.get("runId").and_then(Value::as_str).unwrap_or("");
        write(&format!("workflow {run_id}: {description}\n"));
    }
}

/// Maps one session event to its stream-json line (`mapSessionEvent` of the bootstrap module).
pub type MapSessionEvent = Arc<dyn Fn(&SessionEvent) -> Value + Send + Sync>;

/// What `createWorkflowProgressReporter` returns, held by the observer.
type ProgressReporter = Box<dyn Fn(&SessionEvent) + Send + Sync>;

/// `HeadlessSessionObserverInput`.
pub struct HeadlessSessionObserverInput {
    /// `options` (`json`, `outputFormat`).
    pub options: GlobalOptions,
    /// `stderr`.
    pub stderr: HeadlessWrite,
    /// `stdout`.
    pub stdout: HeadlessWrite,
    /// `mapSessionEvent`: given only for stream-json.
    pub map_session_event: Option<MapSessionEvent>,
}

#[derive(Default)]
struct ObserverState {
    workflow_activity: bool,
    waiting: bool,
    excluded_turn_id: Option<String>,
    turn_responses: Vec<String>,
}

/// `HeadlessSessionObserver`.
pub struct HeadlessSessionObserver {
    write_stream_event: Option<(HeadlessWrite, MapSessionEvent)>,
    report_progress: Option<ProgressReporter>,
    state: Mutex<ObserverState>,
}

impl HeadlessSessionObserver {
    fn state(&self) -> std::sync::MutexGuard<'_, ObserverState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `hasWorkflowActivity()`.
    pub fn has_workflow_activity(&self) -> bool {
        self.state().workflow_activity
    }

    /// `beginWaitPhase(excludeTurnId)`.
    pub fn begin_wait_phase(&self, exclude_turn_id: Option<String>) {
        let mut state = self.state();
        state.waiting = true;
        state.excluded_turn_id = exclude_turn_id;
    }

    /// `waitPhaseTurnResponses()`.
    pub fn wait_phase_turn_responses(&self) -> Vec<String> {
        self.state().turn_responses.clone()
    }

    /// `observe(event)`.
    pub fn observe(&self, event: &SessionEvent) {
        if let Some((stdout, map)) = &self.write_stream_event {
            let line = if is_dynamic_workflow_run_progress_event(event) {
                map_workflow_run_progress_stream_line(event)
            } else {
                map(event)
            };
            stdout(&format!("{}\n", zc_json::stringify::to_string(&line)));
        }
        if let Some(report) = &self.report_progress {
            report(event);
        }
        let mut state = self.state();
        if is_workflow_activity_event(event) {
            state.workflow_activity = true;
        }
        if !state.waiting || event.type_ != SessionEventType::TurnComplete {
            return;
        }
        if let Some(turn_id) = &event.turn_id
            && Some(turn_id.to_string()) == state.excluded_turn_id
        {
            return;
        }
        if let Some(response) = event.payload.get("response").and_then(Value::as_str)
            && !response.trim().is_empty()
        {
            state.turn_responses.push(response.to_string());
        }
    }
}

/// `createHeadlessSessionObserver(input)`.
pub fn create_headless_session_observer(
    input: HeadlessSessionObserverInput,
) -> HeadlessSessionObserver {
    let report_progress: Option<ProgressReporter> =
        if input.map_session_event.is_none() && wants_workflow_progress(&input.options) {
            Some(Box::new(create_workflow_progress_reporter(
                input.stderr.clone(),
                None,
                None,
            )))
        } else {
            None
        };
    HeadlessSessionObserver {
        write_stream_event: input
            .map_session_event
            .map(|map| (input.stdout.clone(), map)),
        report_progress,
        state: Mutex::new(ObserverState::default()),
    }
}

fn is_workflow_activity_event(event: &SessionEvent) -> bool {
    if is_dynamic_workflow_run_progress_event(event) {
        return true;
    }
    event.type_ == SessionEventType::BackgroundTaskStarted
        && event.payload.get("taskKind").and_then(Value::as_str) == Some("workflow")
}

/// `HeadlessWorkflowRuntimeFacts`: the runtime's two busy facts.
pub trait HeadlessWorkflowRuntimeFacts {
    /// `hasActiveOrQueuedTurnWork()`.
    fn has_active_or_queued_turn_work(&self) -> bool;
    /// `hasRunningBackgroundTasks()`.
    fn has_running_background_tasks(&self) -> bool;
}

/// `readHeadlessRuntimeFacts(runtime)` over the typed runtime.
pub struct RuntimeFacts(pub Arc<AgentRuntime>);

impl HeadlessWorkflowRuntimeFacts for RuntimeFacts {
    fn has_active_or_queued_turn_work(&self) -> bool {
        AgentRuntimeCoreMethods::has_active_or_queued_turn_work(&*self.0)
    }
    fn has_running_background_tasks(&self) -> bool {
        AgentRuntimeTurnMethods::has_running_background_tasks(&*self.0)
    }
}

const HEADLESS_WORKFLOW_POLL_INTERVAL_MS: u64 = 100;

/// `waitForHeadlessWorkflowSettle({ runtime, signal, intervalMs })`: polls until neither fact
/// holds or the token is cancelled.
pub fn wait_for_headless_workflow_settle(
    runtime: &dyn HeadlessWorkflowRuntimeFacts,
    cancel: &CancelToken,
    interval_ms: Option<u64>,
) {
    let interval = Duration::from_millis(interval_ms.unwrap_or(HEADLESS_WORKFLOW_POLL_INTERVAL_MS));
    while !cancel.is_cancelled() {
        if !runtime.has_running_background_tasks() && !runtime.has_active_or_queued_turn_work() {
            return;
        }
        // Ends early on a cancel, which the loop condition then sees.
        cancel.wait(interval);
    }
}

fn wants_workflow_progress(options: &GlobalOptions) -> bool {
    match options.output_format {
        None => !options.json,
        Some(format) => format == GlobalOutputFormat::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(type_: &str, payload: Value, turn: Option<&str>) -> SessionEvent {
        let mut value = json!({
            "id": "evt_1", "sessionId": "ses_1", "type": type_, "timestamp": 5,
            "traceId": "trace_1", "sequenceNumber": 3, "payload": payload,
        });
        if let Some(turn) = turn {
            value["turnId"] = json!(turn);
        }
        serde_json::from_value(value).expect("a session event")
    }

    #[test]
    fn progress_lines_are_described_and_throttled() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let clock = Arc::new(Mutex::new(0i64));
        let read = clock.clone();
        let report = create_workflow_progress_reporter(
            Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_string())),
            Some(Arc::new(move || *read.lock().unwrap())),
            None,
        );
        let progress = |kind: &str, inner: Value| {
            event(
                "dynamic_workflow_run_progress",
                json!({"runId": "r1", "eventType": kind, "payload": inner}),
                None,
            )
        };
        report(&progress("run-started", json!({})));
        report(&progress(
            "node-queued",
            json!({"instance": {"siteId": "s", "ordinal": 2}}),
        ));
        report(&progress(
            "node-dispatched",
            json!({"instance": {"siteId": "s"}}),
        ));
        *clock.lock().unwrap() = 400;
        report(&progress(
            "node-settled",
            json!({"instance": {"siteId": "s"}, "outcome": "ok"}),
        ));
        report(&progress(
            "run-settled",
            json!({"status": "failed", "stopReason": "x", "error": {"message": "boom"}}),
        ));
        assert_eq!(
            *lines.lock().unwrap(),
            vec![
                "workflow r1: started\n",
                "workflow r1: queued s@2\n",
                "workflow r1: settled s (ok)\n",
                "workflow r1: failed/x: boom\n",
            ]
        );
    }

    #[test]
    fn the_wait_phase_collects_later_turns_only() {
        let observer = create_headless_session_observer(HeadlessSessionObserverInput {
            options: GlobalOptions::default(),
            stderr: Arc::new(|_: &str| {}),
            stdout: Arc::new(|_: &str| {}),
            map_session_event: None,
        });
        let complete =
            |turn: &str, text: &str| event("turn_complete", json!({"response": text}), Some(turn));
        observer.observe(&complete("turn_a", "early"));
        assert!(!observer.has_workflow_activity());
        observer.begin_wait_phase(Some("turn_a".to_string()));
        observer.observe(&complete("turn_a", "same turn"));
        observer.observe(&complete("turn_b", "summary"));
        observer.observe(&complete("turn_c", "  "));
        observer.observe(&event(
            "background_task_started",
            json!({"taskKind": "workflow"}),
            None,
        ));
        assert_eq!(observer.wait_phase_turn_responses(), vec!["summary"]);
        assert!(observer.has_workflow_activity());
    }
}
