//! Port of `apps/zcode-cli/packages/tui/src/app-permission.ts`: the TUI's permission requester.
//! A request from the executor becomes an approval prompt at the end of the queue (the panel
//! shows the first one) and waits for the user's decision; CreateWorkflow and AmendWorkflow are
//! allowed without a prompt (the documented CLI exception: their confirmation gate is bypassed on
//! the client side only, without permission updates, so nothing is remembered).
//!
//! Differences: the TypeScript requester returns a promise and changes React state; here it
//! blocks the calling thread (the turn's worker) until the decision, and the queue changes and
//! status texts go through the callbacks of [`TuiPermissionRequesterInput`], which the screen
//! points at its own thread. The prompt is identified by its request id where the TypeScript
//! compares objects (the executor makes every request id unique). An AskUserQuestion request is
//! parsed by the tool's input schema: an invalid one is denied at once with the first issue, a
//! valid one carries the question state, so that the panel asks the questions.
//! `TuiRequestPermission` (types.ts) is defined here, next to its only maker.

use std::fmt;
use std::sync::Arc;

use serde_json::Value;
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{PermissionBrokerRequest, PermissionBrokerResult};
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::ask_user_question::{
    ASK_USER_QUESTION_TOOL_NAME, AskUserQuestionInput, ask_user_question_input_schema,
};
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_rt::CancelToken;

use crate::app_model::{ApprovalDecision, ApprovalPrompt};
use crate::app_question_state::create_question_prompt_state;

/// A change of the approval queue (the updates the TypeScript hands to `setApprovalQueue`).
#[derive(Debug, Clone, PartialEq)]
pub enum ApprovalQueueUpdate {
    /// `[...current, approval]`.
    Push(Box<ApprovalPrompt>),
    /// `current.filter((item) => item !== approval)`: the prompt with this request id leaves.
    Remove(String),
}

/// Applies `update` to `queue`.
pub fn apply_approval_queue_update(queue: &mut Vec<ApprovalPrompt>, update: ApprovalQueueUpdate) {
    match update {
        ApprovalQueueUpdate::Push(approval) => queue.push(*approval),
        ApprovalQueueUpdate::Remove(request_id) => {
            queue.retain(|item| item.request.request_id != request_id)
        }
    }
}

/// The request was cancelled before the user decided (the turn stopped).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionRequestCancelled;

impl fmt::Display for PermissionRequestCancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Permission request cancelled")
    }
}

impl std::error::Error for PermissionRequestCancelled {}

/// Asks the user about one request and blocks until the decision (`TuiRequestPermission`).
/// `cancel` stops the wait: the prompt leaves the queue and the answer is
/// [`PermissionRequestCancelled`].
pub type TuiRequestPermission = Arc<
    dyn Fn(
            PermissionBrokerRequest,
            &CancelToken,
        ) -> Result<PermissionBrokerResult, PermissionRequestCancelled>
        + Send
        + Sync,
>;

/// What the requester needs from the screen.
#[derive(Clone)]
pub struct TuiPermissionRequesterInput {
    /// Changes the approval queue (called from the requesting thread).
    pub set_approval_queue: Arc<dyn Fn(ApprovalQueueUpdate) + Send + Sync>,
    /// Sets the status text (called from the requesting thread).
    pub set_status: Arc<dyn Fn(String) + Send + Sync>,
    /// The wall time in milliseconds (`new Date()`).
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

/// The answer for CreateWorkflow and AmendWorkflow: allowed, never with permission updates (a
/// remembered rule would turn "skip one confirmation" into a real grant).
fn create_workflow_bypass_result(tool_name: &str, now_ms: i64) -> PermissionBrokerResult {
    PermissionBrokerResult {
        decision: PermissionDecision::Allow,
        reason: Some(format!(
            "{tool_name} auto-allowed in CLI (confirmation gate bypass)"
        )),
        preserve_reason_formatting: None,
        reason_source: None,
        modified_input: None,
        permission_updates: None,
        session_permission_updates: None,
        input_adjustments: None,
        resolved_at: Some(now_ms),
    }
}

/// The requester of the TUI.
pub fn create_tui_permission_requester(input: TuiPermissionRequesterInput) -> TuiRequestPermission {
    Arc::new(
        move |request: PermissionBrokerRequest, cancel: &CancelToken| {
            if cancel.is_cancelled() {
                return Err(PermissionRequestCancelled);
            }
            // The bypass answers before an approval exists, so the panel is never drawn.
            if request.tool_name == CREATE_WORKFLOW_TOOL_NAME
                || request.tool_name == AMEND_WORKFLOW_TOOL_NAME
            {
                return Ok(create_workflow_bypass_result(
                    &request.tool_name,
                    (input.now_ms)(),
                ));
            }
            let question_state = if request.tool_name == ASK_USER_QUESTION_TOOL_NAME {
                match parse_question_input(&request.input) {
                    Ok(parsed) => Some(create_question_prompt_state(parsed)),
                    Err(reason) => {
                        return Ok(PermissionBrokerResult {
                            decision: PermissionDecision::Deny,
                            reason: Some(format!("Invalid AskUserQuestion input: {reason}")),
                            preserve_reason_formatting: None,
                            reason_source: None,
                            modified_input: None,
                            permission_updates: None,
                            session_permission_updates: None,
                            input_adjustments: None,
                            resolved_at: Some((input.now_ms)()),
                        });
                    }
                }
            } else {
                None
            };
            let (resolver, deferred) = zc_rt::deferred();
            let request_id = request.request_id.clone();
            let tool_name = request.tool_name.clone();
            let asks_questions = question_state.is_some();
            (input.set_approval_queue)(ApprovalQueueUpdate::Push(Box::new(ApprovalPrompt {
                question_state,
                // The screen attaches its plan review to an ExitPlanMode prompt
                // (`polybius::chat_approval::ScreenPrompter`); the original TUI has none.
                plan_review: None,
                request,
                resolve: resolver,
                selected_decision: ApprovalDecision::Deny,
            })));
            (input.set_status)(if asks_questions {
                "Answer the clarification question.".to_string()
            } else {
                format!("Approval required for {tool_name}.")
            });
            match deferred.wait(cancel) {
                Ok(mut result) => {
                    if result.resolved_at.is_none() {
                        result.resolved_at = Some((input.now_ms)());
                    }
                    Ok(result)
                }
                // Cancelled, or the screen dropped the prompt without deciding (it closed).
                Err(_) => {
                    (input.set_approval_queue)(ApprovalQueueUpdate::Remove(request_id));
                    Err(PermissionRequestCancelled)
                }
            }
        },
    )
}

/// `AskUserQuestionInputSchema.safeParse(input)`: the parsed input, or the first issue's message
/// (`schema validation failed` when there is none), in zod 3's words as the contracts package
/// is built with zod 3.
fn parse_question_input(input: &Value) -> Result<AskUserQuestionInput, String> {
    let parsed =
        zc_schema::zod3::parse(&ask_user_question_input_schema(), input).map_err(|error| {
            error.issues.first().map_or_else(
                || "schema validation failed".to_string(),
                |issue| issue.message.clone(),
            )
        })?;
    serde_json::from_value(parsed).map_err(|_| "schema validation failed".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_approval::{create_approval_result, handle_approval_key};
    use crate::app_selection_keyboard::TuiKeyEvent;
    use serde_json::{Value, json};
    use std::sync::Mutex;
    use zc_contracts::interfaces::session_port::{CollaborationMode, RiskLevel};

    fn request(id: &str, tool_name: &str) -> PermissionBrokerRequest {
        PermissionBrokerRequest {
            approval_mode: None,
            request_id: id.to_string(),
            session_id: "s".to_string(),
            turn_id: None,
            trace_id: "t".to_string(),
            tool_call_id: "call_1".to_string(),
            tool_name: tool_name.to_string(),
            input: json!({"name": "x"}),
            mode: CollaborationMode::Build,
            rule_id: "mode.build.sideEffect".to_string(),
            reason: "Tool has side effects and requires approval".to_string(),
            risk_level: RiskLevel::Medium,
            side_effect_scope: None,
            suggested_permission_updates: None,
            options_policy: None,
            requested_at: 0,
            origin: None,
        }
    }

    type Log = Arc<Mutex<(Vec<ApprovalPrompt>, Vec<String>)>>;

    fn requester() -> (TuiRequestPermission, Log) {
        let log: Log = Arc::new(Mutex::new((Vec::new(), Vec::new())));
        let queue_log = log.clone();
        let status_log = log.clone();
        let requester = create_tui_permission_requester(TuiPermissionRequesterInput {
            set_approval_queue: Arc::new(move |update| {
                apply_approval_queue_update(&mut queue_log.lock().unwrap().0, update)
            }),
            set_status: Arc::new(move |status| status_log.lock().unwrap().1.push(status)),
            now_ms: Arc::new(|| 9),
        });
        (requester, log)
    }

    fn without_time(result: &PermissionBrokerResult) -> Value {
        let mut value = serde_json::to_value(result).unwrap();
        value.as_object_mut().unwrap().remove("resolvedAt");
        value
    }

    /// The statuses, queue lengths and answers the original printed
    /// (lanes/t3/approval_probe.ts, `requester` lines).
    #[test]
    fn a_request_waits_in_the_queue_until_the_user_decides() {
        let (requester, log) = requester();
        let worker = {
            let requester = requester.clone();
            std::thread::spawn(move || requester(request("perm_a", "Write"), &CancelToken::new()))
        };
        // The prompt is queued first, then the status is set.
        while log.lock().unwrap().1.is_empty() {
            std::thread::yield_now();
        }
        {
            let mut guard = log.lock().unwrap();
            let (queue, statuses) = &mut *guard;
            assert_eq!(queue.len(), 1);
            assert_eq!(queue[0].selected_decision, ApprovalDecision::Deny);
            assert_eq!(statuses.as_slice(), ["Approval required for Write."]);
            handle_approval_key(&TuiKeyEvent::named("up"), queue, &mut |_| {}, 0);
            handle_approval_key(&TuiKeyEvent::named("up"), queue, &mut |_| {}, 0);
            let mut status = Vec::new();
            handle_approval_key(
                &TuiKeyEvent::named("return"),
                queue,
                &mut |text| status.push(text),
                3,
            );
            assert_eq!(status, ["Permission approved for Write."]);
            assert!(queue.is_empty());
        }
        let answer = worker.join().unwrap().unwrap();
        assert_eq!(
            without_time(&answer),
            json!({"decision": "allow", "reason": "Approved in TUI"})
        );
        assert_eq!(answer.resolved_at, Some(3));
        assert_eq!(
            create_approval_result(&request("x", "Write"), ApprovalDecision::AllowOnce, 3),
            answer
        );
    }

    #[test]
    fn workflows_bypass_the_panel_and_cancellation_empties_the_queue() {
        let (requester, log) = requester();
        let bypass = requester(request("perm_c", "CreateWorkflow"), &CancelToken::new()).unwrap();
        assert_eq!(
            without_time(&bypass),
            json!({"decision": "allow", "reason": "CreateWorkflow auto-allowed in CLI (confirmation gate bypass)"})
        );
        let amend = requester(request("perm_d", "AmendWorkflow"), &CancelToken::new()).unwrap();
        assert_eq!(
            amend.reason.as_deref(),
            Some("AmendWorkflow auto-allowed in CLI (confirmation gate bypass)")
        );
        assert!(log.lock().unwrap().0.is_empty());

        let cancel = CancelToken::new();
        let worker = {
            let requester = requester.clone();
            let cancel = cancel.clone();
            std::thread::spawn(move || requester(request("perm_b", "Bash"), &cancel))
        };
        while log.lock().unwrap().1.is_empty() {
            std::thread::yield_now();
        }
        cancel.cancel(zc_rt::CancelReason::User);
        let error = worker.join().unwrap().unwrap_err();
        assert_eq!(error.to_string(), "Permission request cancelled");
        assert!(log.lock().unwrap().0.is_empty());

        let cancelled = CancelToken::new();
        cancelled.cancel(zc_rt::CancelReason::User);
        assert_eq!(
            requester(request("perm_e", "Bash"), &cancelled),
            Err(PermissionRequestCancelled)
        );
        assert_eq!(log.lock().unwrap().1, ["Approval required for Bash."]);
    }

    /// An invalid AskUserQuestion input is denied with the schema's first issue; a valid one is
    /// queued with its question state (lanes/t3/block_a_probe.ts, `requester` lines).
    #[test]
    fn ask_user_question_requests_carry_their_questions() {
        let (requester, log) = requester();
        let ask = |input: Value| {
            let mut request = request("perm_q", "AskUserQuestion");
            request.input = input;
            request
        };
        let cases = [
            (
                json!({"questions": []}),
                "Invalid AskUserQuestion input: Array must contain at least 1 element(s)",
            ),
            (
                json!({"questions": [{"question": "q", "header": "h", "options": [{"label": "a", "description": "d"}]}]}),
                "Invalid AskUserQuestion input: Array must contain at least 2 element(s)",
            ),
            (
                json!({"nope": 1}),
                "Invalid AskUserQuestion input: Required",
            ),
        ];
        for (input, reason) in cases {
            let answer = requester(ask(input), &CancelToken::new()).unwrap();
            assert_eq!(answer.decision, PermissionDecision::Deny);
            assert_eq!(answer.reason.as_deref(), Some(reason));
        }
        assert!(log.lock().unwrap().0.is_empty());
        let worker = {
            let requester = requester.clone();
            std::thread::spawn(move || {
                requester(
                    ask(
                        json!({"questions": [{"question": "Which?", "header": "Pick", "multiSelect": false, "options": [{"label": "a", "description": "A"}, {"label": "b", "description": "B"}]}]}),
                    ),
                    &CancelToken::new(),
                )
            })
        };
        while log.lock().unwrap().1.is_empty() {
            std::thread::yield_now();
        }
        {
            let mut guard = log.lock().unwrap();
            let (queue, statuses) = &mut *guard;
            assert_eq!(statuses.as_slice(), ["Answer the clarification question."]);
            let state = queue[0].question_state.clone().expect("a question state");
            assert_eq!(state.input.questions[0].header, "Pick");
            for key in ["down", "return", "return"] {
                crate::app_question_state::handle_question_key(
                    &TuiKeyEvent::named(key),
                    queue,
                    &mut |_| {},
                    4,
                );
            }
            assert!(queue.is_empty());
        }
        let answer = worker.join().unwrap().unwrap();
        assert_eq!(answer.decision, PermissionDecision::Modify);
        assert_eq!(
            answer.modified_input.unwrap()["answers"],
            json!({"Which?": "b"})
        );
    }
}
