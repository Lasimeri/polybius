//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-supervisor.ts` (47 lines):
//! somebody waits for the end of every review of the workspace's hooks.
//!
//! NAMED DIFFERENCE: the cancel token has no counterpart in the original, whose wait is a promise.
//! Here the function blocks, on a thread of its caller, until the flow is settled or the token
//! fires; a cancelled wait is `Err(RuntimeError::Cancelled)` and shows nothing outside.
//!
//! The rows are lanes/t23/hook_review_supervisor_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use zc_contracts::events::session_events::{
    WorkspaceHookReviewSettledPayload, WorkspaceHookReviewSettledState,
};
use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookReasonCode;
use zc_core::hooks::workspace_hook_review_flow::{
    WorkspaceHookReviewFlow, WorkspaceHookReviewFlowRegistry,
};
use zc_core::runtime::types::RuntimeError;
use zc_rt::CancelToken;

use super::workspace_hook_review_telemetry::WorkspaceHookReviewTelemetry;
use super::workspace_hook_review_types::{
    WorkspaceHookReviewHostPort, WorkspaceHookReviewLifecycleEvent,
};

/// The parameter of [`supervise_workspace_hook_review_flow`].
pub struct SuperviseWorkspaceHookReviewFlowInput<'a> {
    /// `flow`: the one to begin with.
    pub flow: WorkspaceHookReviewFlow,
    /// `host`: is told when a review timed out.
    pub host: &'a dyn WorkspaceHookReviewHostPort,
    /// `registry`: knows the flow that took the place of a superseded one.
    pub registry: &'a WorkspaceHookReviewFlowRegistry,
    /// `sessionId`.
    pub session_id: &'a str,
    /// `telemetry`.
    pub telemetry: &'a WorkspaceHookReviewTelemetry,
    /// The port's own: returns once the host has been told of the review whose timeout is to be
    /// told, or fails when that wait is cancelled. In the original one thread does both.
    pub announced: &'a (dyn Fn() -> Result<(), RuntimeError> + Sync),
}

/// `superviseWorkspaceHookReviewFlow(input)`: watches one review until it is over. It follows the
/// chain of flows that supersede each other, and on a timeout it writes the telemetry and tells
/// the host that the review is settled.
///
/// This is the ONLY place that waits for a flow's result. Without it the flow would settle as
/// timed out inside the registry when its ten minutes are over, and nobody would hear of it: the
/// panel would go on showing the review as pending, and every answer after that would be refused
/// as superseded (measured by the original's authors: nine answers in a row, and the review was
/// not opened again by itself).
///
/// It is a module of its own because two ways open a flow, the request of a review and the
/// opening again after a revoke. Whoever opens a flow must hand it over to this function, or the
/// flow is an orphan of that kind.
pub fn supervise_workspace_hook_review_flow(
    input: SuperviseWorkspaceHookReviewFlowInput<'_>,
    cancel: &CancelToken,
) -> Result<(), RuntimeError> {
    let mut flow = input.flow;
    loop {
        let outcome = flow.result(cancel)?;
        match outcome.reason_code {
            Some(WorkspaceHookReasonCode::ReviewSuperseded) => {
                match input.registry.get_current_flow(input.session_id) {
                    Some(current) if current != flow => flow = current,
                    _ => return Ok(()),
                }
            }
            Some(reason @ WorkspaceHookReasonCode::InteractionTimeout) => {
                (input.announced)()?;
                input.telemetry.timeout(flow.request());
                let settled = WorkspaceHookReviewSettledPayload {
                    interaction_id: flow.request().interaction_id.clone(),
                    state: WorkspaceHookReviewSettledState::TimedOut,
                    reason_code: Some(reason.as_str().to_string()),
                };
                let event = WorkspaceHookReviewLifecycleEvent::Settled(settled);
                return input.host.emit(event);
            }
            _ => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_contracts::errors::index::ContractsError;
    use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
    use zc_core::hooks::workspace_hook_runtime_admission::{
        WorkspaceHookActivationSource, WorkspaceHookDispatchDecision, WorkspaceHookDispatchInput,
        WorkspaceHookRuntimeAdmissionPort,
    };
    use zc_json::stringify::to_string;
    use zc_rt::CancelReason;
    use zc_rt::clock::FakeClock;
    use zc_shared::zcode_protocol_v4::workspace_hook_review::WorkspaceHookReviewRequestPayload;

    use super::*;
    use crate::app::workspace_hook_review_request::to_workspace_hook_review_target;
    use crate::startup_logging::tests::Recorder;

    /// The admission of the probe: always the workspace `local:/w`.
    struct Admission;

    impl WorkspaceHookRuntimeAdmissionPort for Admission {
        fn activate(
            &self,
            _: WorkspaceHookActivationSource,
            _: Option<&CancelToken>,
        ) -> Result<(), CancelReason> {
            unreachable!("the supervisor activates nothing")
        }
        fn evaluate_dispatch(
            &self,
            _: &WorkspaceHookDispatchInput,
        ) -> Result<WorkspaceHookDispatchDecision, ContractsError> {
            unreachable!("the supervisor dispatches nothing")
        }
        fn get_current_snapshot(&self) -> WorkspaceHookBundleSnapshot {
            read(&json!({
                "schemaVersion": 1, "workspaceIdentity": "local:/w",
                "discoveredAt": "2026-08-06T00:00:00.000Z", "sourceFiles": [], "hooks": [],
                "digestAlgorithm": "sha256", "bundleDigest": "b".repeat(64),
            }))
        }
        fn replace_snapshot(&self, _: WorkspaceHookBundleSnapshot) -> Result<(), ContractsError> {
            unreachable!("the supervisor replaces nothing")
        }
        fn invalidate(&self, _: WorkspaceHookReasonCode) {
            unreachable!("the supervisor invalidates nothing")
        }
    }

    /// The host of a row. What it is told stands in one list with the lines of the log.
    struct Host {
        events: Arc<Recorder>,
        fails: bool,
    }

    impl WorkspaceHookReviewHostPort for Host {
        fn task_id(&self) -> &str {
            "task-1"
        }
        fn run_id(&self) -> &str {
            "run-1"
        }
        fn workspace_label(&self) -> &str {
            "w"
        }
        fn remote_session_id(&self) -> Option<&str> {
            None
        }
        fn emit(&self, event: WorkspaceHookReviewLifecycleEvent) -> Result<(), RuntimeError> {
            let WorkspaceHookReviewLifecycleEvent::Settled(payload) = event else {
                unreachable!("the supervisor tells only of the end");
            };
            let event = json!({ "type": "workspace_hook_review_settled", "payload": payload });
            let mut events = self.events.0.lock().expect("the events");
            events.push(json!(["emit", event]));
            if self.fails {
                return Err(RuntimeError::new("the host fails"));
            }
            Ok(())
        }
    }

    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("the type")
    }

    /// One step of a row on the registry.
    fn step(
        step: &Value,
        requests: &[WorkspaceHookReviewRequestPayload],
        registry: &WorkspaceHookReviewFlowRegistry,
        clock: &FakeClock,
    ) {
        let index = |member: &str| step[member].as_u64().expect("an index") as usize;
        let target = |member: &str| to_workspace_hook_review_target(&requests[index(member)]);
        match step["do"].as_str().expect("a step") {
            "supersede" => {
                let next = registry.supersede(&target("from"), &requests[index("to")]);
                assert!(next.expect("an answer").is_some(), "one was pending");
            }
            "resolve" => {
                let decision = json!({ "action": "trust_selected", "reviewItemIds": ["item-0"] });
                let resolved = registry.resolve(&target("at"), &read(&decision));
                assert!(resolved.expect("an answer").accepted());
            }
            "fail" => {
                let failed = registry.fail(&target("at"), read(&step["reason"]));
                assert!(failed.expect("an answer"));
            }
            "close" => {
                let closed = registry.close_without_decision(&target("at"));
                assert!(closed.expect("an answer"));
            }
            "tick" => {
                clock.advance(Duration::from_millis(step["ms"].as_u64().expect("a time")));
            }
            other => unreachable!("no step {other}"),
        }
    }

    /// Plays a row and answers what was seen outside and how the supervisor ended. One that the
    /// original leaves waiting is cancelled after the last step. For the others ten seconds are
    /// the test's own guard against a supervisor that never ends.
    fn play(row: &Value) -> (Value, Value) {
        let requests: Vec<WorkspaceHookReviewRequestPayload> = read(&row["requests"]);
        let clock = FakeClock::new(1000);
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(clock.clone()));
        let events = Arc::new(Recorder::default());
        let telemetry =
            WorkspaceHookReviewTelemetry::new(Arc::new(Admission), Some(events.clone()));
        let host = Host {
            events: events.clone(),
            fails: row["hostFails"] == true,
        };
        let input = SuperviseWorkspaceHookReviewFlowInput {
            flow: registry.open(&requests[0]).expect("a flow"),
            host: &host,
            registry: &registry,
            session_id: row["sessionId"].as_str().expect("a session"),
            telemetry: &telemetry,
            announced: &|| Ok(()),
        };
        let cancel = CancelToken::new();
        let end = std::thread::scope(|scope| {
            let (sender, ended) = mpsc::channel();
            let token = &cancel;
            scope.spawn(move || sender.send(supervise_workspace_hook_review_flow(input, token)));
            for made in row["steps"].as_array().expect("the steps") {
                step(made, &requests, &registry, &clock);
            }
            if row["end"] != "waiting"
                && let Ok(end) = ended.recv_timeout(Duration::from_secs(10))
            {
                return end;
            }
            cancel.cancel(CancelReason::User);
            ended.recv().expect("an end")
        });
        let end = match end {
            Ok(()) => json!("ended"),
            Err(RuntimeError::Cancelled(_)) => json!("waiting"),
            Err(error) => json!({ "fails": error.to_string() }),
        };
        let events = events.0.lock().expect("the events").clone();
        (Value::Array(events), end)
    }

    /// lanes/t23/hook_review_supervisor_probe.out: 18 reviews of the original, the order of what is
    /// seen outside included.
    #[test]
    fn a_review_ends_as_that_of_the_original() {
        let record = include_str!("../../../../lanes/t23/hook_review_supervisor_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let (events, end) = play(&row);
            let expected = row["events"].as_array().expect("the events").iter();
            let expected = expected.map(|event| {
                let mut parts = event.as_array().expect("the parts").clone();
                if parts[0] == "line" {
                    parts.remove(0);
                }
                Value::Array(parts)
            });
            asked += 1;
            if to_string(&events) != to_string(&Value::Array(expected.collect())) {
                wrong.push(format!("{}: events", row["case"]));
            }
            if row["end"] != end {
                wrong.push(format!("{}: end", row["case"]));
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 18);
    }
}
