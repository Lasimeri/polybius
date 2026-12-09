//! `chat_approval`: approving tool calls on the chat screen, as ZCodium's TUI does it.
//!
//! A call the gate answers with "ask" (`chat_tools::SessionGate`) goes to the
//! [`ScreenPrompter`] on the turn's worker thread. It builds the permission request the executor
//! builds (`permission-request.ts`: the decision's reason, rule, risk and scope, the session's
//! mode, the options policy, the suggested rules) and hands it to the TUI's requester
//! (`zc_tui::app_permission`), which queues an approval prompt for the screen and waits. The
//! screen (`chat::App`) keeps the queue, draws the first prompt as the approval panel in place of
//! the input box ([`bottom_panel`], from `zc_tui::app_approval_panel`) and routes every key to it
//! (`zc_tui::app_approval::handle_approval_key`: up and down choose, Enter confirms, Escape
//! denies). An AskUserQuestion request is drawn as the question panel instead
//! (`zc_tui::app_question_panel`, keys of `zc_tui::app_question_state`); its answer is `modify`
//! with the collected answers. The answer travels back to the worker and is read as the executor
//! reads it (`interpret_permission_response`): the model reads the tool's result after an
//! approval or answers, `Denied in TUI` after a denial, `Permission request cancelled` when the
//! turn stopped while the prompt was open. "Always allow in this project" adds the request's
//! rules to the project's ruleset (`apply_permission_updates`), which the gate consults on every
//! later call.
//!
//! THE USER'S ORDER (a deliberate deviation): "Always allow in this project" grants the whole tool
//! ([`tool_wide_permission_updates`]), and the panel says so in a row under the input
//! ([`tool_wide_scope_row`]); the original suggests a rule for the call's subject (path, command,
//! command prefix from the tool's rule policy) and shows Bash's scope rows.
//!
//! ExitPlanMode is reviewed instead of approved: the plan as wrapped text that scrolls, the
//! option "Approve", a feedback field, Escape declines (the original's protocol broker's question
//! to its desktop client, see the section "The plan review of ExitPlanMode" below). Feedback
//! denies the call with the source `plan_approval_feedback`; `chat_tools` then hands it to the
//! turn as a user message, and a decline stops the turn (`zc_core::tool::executor::turn_control`).
//!
//! Differences: the project's rules live in the chat session (ZCodium persists them in its
//! session store, which the port does not have yet; they last until the screen exits); the TUI
//! answers allow, deny, or (for questions) modify; `escalate` cannot arrive from it and would be
//! denied with its reason, as the executor does.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{
    PermissionApprovalMode, PermissionBrokerReasonSource, PermissionBrokerRequest,
    PermissionBrokerResult, PermissionRuleBehavior, PermissionRuleValue, PermissionUpdate,
    PermissionUpdateType,
};
use zc_contracts::interfaces::shared::InteractionRequestOrigin;
use zc_contracts::tools::plan_mode::EXIT_PLAN_MODE_TOOL_NAME;
use zc_core::runtime::helpers::subagent_interaction_broker::with_subagent_origin;
use zc_core::subagent::interaction_origin::SubagentInteractionOriginContext;
use zc_core::tool::executor::permission_response::{
    AskingDecision, PermissionFlowResult, PermissionResponderOutcome, PermissionResponderSource,
    PermissionResponseTransition, interpret_permission_response,
};
use zc_core::tool::executor::permission_rules::apply_permission_updates;
use zc_rt::{CancelToken, Sender};
use zc_shared::zcode_protocol::index::{
    ZCodeUserInputAction, ZCodeUserInputOption, ZCodeUserInputQuestion, ZCodeUserInputResponse,
};
use zc_term::event::{KeyCode, KeyEvent, Mods};
use zc_term::theme::Role;
use zc_term::wrap::{self, Span};
use zc_tui::app_approval::{decisions_for_approval, preview_permission_input};
use zc_tui::app_approval_panel::{ApprovalRowTone, approval_panel};
use zc_tui::app_model::{
    ApprovalDecision, ApprovalPrompt, PlanReviewChoice, PlanReviewState, QuestionPromptState,
};
use zc_tui::app_permission::{
    ApprovalQueueUpdate, TuiPermissionRequesterInput, TuiRequestPermission,
    create_tui_permission_requester,
};
use zc_tui::app_question_panel::question_panel;
use zc_tui::app_selection_keyboard::TuiKeyEvent;
use zc_tui::app_terminal_width::word_wrapped_line_count;

use crate::chat_client::NetEvent;
use crate::chat_mcp::{WorkspaceServerAnswer, WorkspaceServerQuestion};
use crate::chat_session::ChatSession;
use crate::chat_tools::{
    ApprovalPrompter, PermissionAsk, ToolPermissionAnswer, ToolPermissionRequest,
};
use crate::chat_view::{BottomPanel, PANEL_CHROME_ROWS, PanelRow};

/// What the requester of a turn tells the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum ApprovalEvent {
    /// The approval queue changed.
    Queue(ApprovalQueueUpdate),
    /// A status text (`Approval required for Write.`).
    Status(String),
}

/// The prompter of one turn: asks the user through the screen's approval panel.
pub struct ScreenPrompter {
    requester: TuiRequestPermission,
    session: ChatSession,
    turn: u64,
    /// The subagent that asks through this prompter (`None`: the main agent).
    origin: Option<SubagentInteractionOriginContext>,
}

impl ScreenPrompter {
    /// The prompter of `turn`, reporting to the screen through `tx`.
    pub fn new(tx: Sender<NetEvent>, turn: u64, session: ChatSession) -> ScreenPrompter {
        let queue_tx = tx.clone();
        let requester = create_tui_permission_requester(TuiPermissionRequesterInput {
            set_approval_queue: Arc::new(move |update| {
                let _ = queue_tx.send(NetEvent::Approval {
                    turn,
                    event: ApprovalEvent::Queue(with_plan_review(update)),
                });
            }),
            set_status: Arc::new(move |status| {
                let _ = tx.send(NetEvent::Approval {
                    turn,
                    event: ApprovalEvent::Status(status),
                });
            }),
            now_ms: Arc::new(wall_ms),
        });
        ScreenPrompter {
            requester,
            session,
            turn,
            origin: None,
        }
    }

    /// The prompter of a question asked while no turn runs (a background subagent after its
    /// parent's turn ended): the CLI's broker has no active approval handler and answers deny
    /// with [`no_approval_handler_reason`] (cli tui-prompt-handler.ts), interpreted as every
    /// broker answer is (the model reads the reason; lanes/t3/background_agent_probe.ts).
    pub fn without_handler(
        session: ChatSession,
        origin: Option<SubagentInteractionOriginContext>,
    ) -> ScreenPrompter {
        let requester: TuiRequestPermission = Arc::new(|request, _cancel| {
            Ok(PermissionBrokerResult {
                decision: PermissionDecision::Deny,
                reason: Some(no_approval_handler_reason(&request.tool_name)),
                preserve_reason_formatting: None,
                reason_source: None,
                modified_input: None,
                permission_updates: None,
                session_permission_updates: None,
                input_adjustments: None,
                resolved_at: Some(wall_ms()),
            })
        });
        ScreenPrompter {
            requester,
            session,
            turn: 0,
            origin,
        }
    }
}

/// The CLI broker's reason when no turn's approval handler is active.
pub fn no_approval_handler_reason(tool_name: &str) -> String {
    format!("No interactive approval handler configured for {tool_name}")
}

impl ApprovalPrompter for ScreenPrompter {
    fn ask(
        &self,
        request: &ToolPermissionRequest<'_>,
        ask: &PermissionAsk,
        cancel: &CancelToken,
    ) -> ToolPermissionAnswer {
        let mut broker = broker_request(request, ask, &self.session, self.turn, wall_ms());
        if let Some(origin) = &self.origin {
            // A subagent asks under the parent's session with its own origin.
            broker = with_subagent_origin(&broker, origin);
        }
        let request_id = broker.request_id.clone();
        let mode = broker.mode;
        let result = match (self.requester)(broker, cancel) {
            Ok(result) => result,
            Err(cancelled) => {
                return ToolPermissionAnswer::Deny {
                    message: cancelled.to_string(),
                };
            }
        };
        let outcome = PermissionResponderOutcome {
            result,
            source: PermissionResponderSource::Broker,
        };
        let transition = interpret_permission_response(
            request.call,
            request.entry,
            &request.call.input,
            mode,
            AskingDecision {
                rule_id: &ask.rule_id,
                approval_mode: ask.approval_mode,
            },
            &outcome,
            &request_id,
        );
        match transition {
            Ok(PermissionResponseTransition::Complete(PermissionFlowResult::Allowed {
                execution_input,
                ..
            }))
            | Ok(PermissionResponseTransition::Rewrite {
                input: execution_input,
            }) => {
                if let Some(updates) = outcome
                    .result
                    .permission_updates
                    .as_ref()
                    .filter(|updates| !updates.is_empty())
                {
                    {
                        let mut rules = self
                            .session
                            .project_permission
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        *rules = apply_permission_updates(&rules, updates);
                    }
                    // The user's order of 2026-12-01: the whole-tool grant survives a restart
                    // (stored for the project when the screen saves).
                    for rule in updates
                        .iter()
                        .filter(|update| update.behavior == PermissionRuleBehavior::Allow)
                        .flat_map(|update| &update.rules)
                        .filter(|rule| rule.rule_content.is_none())
                    {
                        self.session.store_project_grant(&rule.tool_name);
                    }
                }
                if execution_input == request.call.input {
                    ToolPermissionAnswer::Allow
                } else {
                    ToolPermissionAnswer::Modify {
                        input: execution_input,
                    }
                }
            }
            Ok(PermissionResponseTransition::Complete(PermissionFlowResult::Denied(error)))
            | Err(error) => {
                // A denial that carries the user's feedback keeps its source (plan review).
                let source = error
                    .context
                    .as_ref()
                    .and_then(|context| context.get("reasonSource"))
                    .and_then(|source| serde_json::from_value(source.clone()).ok());
                match source {
                    Some(reason_source) => ToolPermissionAnswer::DenyWithFeedback {
                        message: error.message,
                        reason_source,
                    },
                    None => ToolPermissionAnswer::Deny {
                        message: error.message,
                    },
                }
            }
        }
    }

    fn for_child(
        &self,
        session: &ChatSession,
        origin: &SubagentInteractionOriginContext,
    ) -> Option<Arc<dyn ApprovalPrompter>> {
        Some(Arc::new(ScreenPrompter {
            requester: self.requester.clone(),
            session: session.clone(),
            turn: self.turn,
            origin: Some(origin.clone()),
        }))
    }
}

/// THE COORDINATOR'S DECISION D1 (a deviation: the original's panel does not show where a
/// request comes from): the panel row that names the subagent asking, `Agent <type>:
/// <description>`.
pub fn origin_row(origin: &InteractionRequestOrigin) -> String {
    format!(
        "Agent {}: {}",
        origin.agent_type,
        origin.description.as_deref().unwrap_or_default()
    )
}

/// The request the executor hands to the broker for a call the gate asks about
/// (`requestPermissionResponse` in permission-request.ts): a single-use approval suggests no
/// rules, any other one the default rule of the call's subject.
pub fn broker_request(
    request: &ToolPermissionRequest<'_>,
    ask: &PermissionAsk,
    session: &ChatSession,
    turn: u64,
    now_ms: i64,
) -> PermissionBrokerRequest {
    let call = request.call;
    let suggested = if ask.approval_mode == Some(PermissionApprovalMode::UserOnce) {
        Vec::new()
    } else {
        tool_wide_permission_updates(&call.name)
    };
    PermissionBrokerRequest {
        approval_mode: ask.approval_mode,
        request_id: format!("perm_{}", zc_libs::ids::uuid_v4()),
        session_id: session.session_id.clone(),
        turn_id: Some(turn.to_string()),
        trace_id: session.session_id.clone(),
        tool_call_id: call.id.clone(),
        tool_name: call.name.clone(),
        input: call.input.clone(),
        mode: session.mode().mode,
        rule_id: ask.rule_id.clone(),
        reason: ask
            .reason
            .clone()
            .unwrap_or_else(|| "Tool requires approval".to_string()),
        risk_level: ask.risk_level,
        side_effect_scope: Some(ask.side_effect_scope),
        suggested_permission_updates: Some(suggested),
        options_policy: ask.options_policy,
        requested_at: now_ms,
        origin: None,
    }
}

/// THE USER'S ORDER (a deliberate deviation from the original, which suggests the call's
/// subject: the path, the command or a command prefix): "Always allow in this project" grants
/// the whole tool, a rule without content. The permission service then allows every later call
/// of the tool in this project (a rule for Edit also covers Write, as the original's rule
/// matching has it); a dangerous Bash command still asks (`chat_tools::SessionGate`).
pub fn tool_wide_permission_updates(tool_name: &str) -> Vec<PermissionUpdate> {
    vec![PermissionUpdate {
        type_: PermissionUpdateType::AddRules,
        behavior: PermissionRuleBehavior::Allow,
        rules: vec![PermissionRuleValue {
            tool_name: tool_name.to_string(),
            rule_content: None,
        }],
    }]
}

/// The panel row that says what "Always allow in this project" grants (the user's order; the
/// original shows `Exact command only: ...` or `Command prefix: ...` for Bash and nothing else).
pub fn tool_wide_scope_row(tool_name: &str) -> String {
    match tool_name {
        "Bash" => {
            "Always allow grants: every Bash command in this project (dangerous commands still ask)"
                .to_string()
        }
        "Edit" => "Always allow grants: every Edit and Write call in this project".to_string(),
        other => format!("Always allow grants: every {other} call in this project"),
    }
}

/// The question panel of an AskUserQuestion prompt: the original's box of fixed height (ten
/// rows: six of text inside the border and padding); rows are word-wrapped to the content width.
/// What does not fit in the six rows is cut, the help row first, then the question's extra
/// wrapped rows, so that the options and "Other" stay visible (four options and "Other" with a
/// one-row question fill the six rows exactly); the original's box cuts from the bottom.
fn question_bottom_panel(
    state: &QuestionPromptState,
    content_width: usize,
    status: Option<String>,
) -> BottomPanel {
    let view = question_panel(state);
    let width = content_width.max(1);
    let room = view.height.saturating_sub(usize::from(PANEL_CHROME_ROWS));
    let mut rows: Vec<PanelRow> = view
        .rows
        .into_iter()
        .map(|row| {
            let drawn = wrap::wrap(&[Span::plain(row.text.clone())], width)
                .len()
                .max(1);
            PanelRow {
                text: row.text,
                role: role_of(row.fg),
                height: u16::try_from(drawn).unwrap_or(u16::MAX),
            }
        })
        .collect();
    let total = |rows: &[PanelRow]| {
        rows.iter()
            .map(|row| usize::from(row.height))
            .sum::<usize>()
    };
    // THE COORDINATOR'S ORDER (the original lets its fixed box cut the bottom rows, options
    // included): what does not fit goes in this order: the help row, then the wrapped rows of the
    // question text beyond its first, then rows from the bottom.
    if total(&rows) > room
        && rows.len() > 1
        && rows.last().is_some_and(|row| row.role == Role::TextMuted)
    {
        rows.pop();
    }
    let excess = total(&rows).saturating_sub(room);
    if excess > 0
        && let Some(first) = rows.first_mut()
    {
        let keep = usize::from(first.height).saturating_sub(excess).max(1);
        first.height = u16::try_from(keep).unwrap_or(1);
    }
    let mut left = room;
    rows.retain_mut(|row| {
        if left == 0 {
            return false;
        }
        let height = usize::from(row.height).min(left);
        row.height = u16::try_from(height).unwrap_or(u16::MAX);
        left -= height;
        true
    });
    let room = left;
    if room > 0 {
        rows.push(PanelRow {
            text: String::new(),
            role: Role::Text,
            height: u16::try_from(room).unwrap_or(u16::MAX),
        });
    }
    BottomPanel {
        title: view.title.unwrap_or_default(),
        border: role_of(view.border),
        rows,
        status,
    }
}

/// The panel of `approval` for `content_width` columns of text: the question panel for an
/// AskUserQuestion prompt, else the approval panel.
pub fn bottom_panel(
    approval: &ApprovalPrompt,
    content_width: usize,
    status: Option<String>,
) -> BottomPanel {
    if let Some(state) = &approval.question_state {
        return question_bottom_panel(state, content_width, status);
    }
    if let Some(review) = &approval.plan_review {
        return plan_review_bottom_panel(review, content_width, status);
    }
    let view = approval_panel(approval, Some(content_width as f64));
    let width = content_width.max(1);
    let row_of = |text: String, role: Role, height: usize| {
        // The original's height (`wordWrappedLineCount`), or more when the screen's wrapping
        // needs more rows (it keeps indentation the count trims): a row is never cut, so the
        // whole command stays readable.
        let drawn = wrap::wrap(&[Span::plain(text.clone())], width).len();
        PanelRow {
            height: u16::try_from(height.max(drawn)).unwrap_or(u16::MAX),
            text,
            role,
        }
    };
    let mut rows = Vec::new();
    if let Some(origin) = &approval.request.origin {
        let text = origin_row(origin);
        let height = word_wrapped_line_count(&text, width as f64);
        rows.push(row_of(text, Role::Accent, height));
    }
    for row in view.rows {
        let key = row.key.clone();
        // The whole command, never cut: the original cuts the input row at 120 cells but shows
        // the whole command in its scope row (`Exact command only: <command>`); with the user's
        // tool-wide rule that row is gone, so the input row carries the whole command instead.
        let text = if key == "input" && approval.request.tool_name == "Bash" {
            preview_permission_input(&approval.request.input)
        } else {
            row.text
        };
        let height = word_wrapped_line_count(&text, width as f64);
        rows.push(row_of(text, role_of(row.fg), height));
        // The user's order: say what "Always allow in this project" grants, under the input.
        if key == "input"
            && decisions_for_approval(&approval.request).contains(&ApprovalDecision::AllowProject)
        {
            let text = tool_wide_scope_row(&approval.request.tool_name);
            let height = word_wrapped_line_count(&text, width as f64);
            rows.push(row_of(text, Role::TextMuted, height));
        }
    }
    BottomPanel {
        title: view.title,
        border: role_of(view.border),
        rows,
        status,
    }
}

// ---------------------------------------------------------------------------------------------
// The question before a workspace-declared MCP server starts (R26 item 4, decision O2: the
// screen's own; the original starts such a server without asking)
// ---------------------------------------------------------------------------------------------

/// The help row of the MCP server question.
pub const MCP_QUESTION_HELP: &str = "Up/Down choose, Enter confirms, Esc does not start it";

/// The answer selected when a question opens: "Do not start" (as the approval panel opens on
/// Deny).
pub const MCP_QUESTION_DEFAULT: usize = 2;

/// The panel that asks before workspace server `question` starts, in the approval panel's
/// style: the title `Start MCP server <name>?` in a warning border, the file that declares it,
/// the command line, the directory, the environment keys and the warning line, the three
/// answers with `selected` marked, the help row. `content_width` is the panel's inner width.
pub fn mcp_question_panel(
    question: &WorkspaceServerQuestion,
    selected: usize,
    content_width: usize,
) -> BottomPanel {
    let width = content_width.max(1);
    let row_of = |text: String, role: Role| {
        let height = wrap::wrap(&[Span::plain(text.clone())], width).len().max(1);
        PanelRow {
            height: u16::try_from(height).unwrap_or(u16::MAX),
            text,
            role,
        }
    };
    let info = question.rows();
    let last = info.len().saturating_sub(1);
    let mut rows: Vec<PanelRow> = info
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let role = if index == last {
                Role::Warning
            } else {
                Role::Text
            };
            row_of(text, role)
        })
        .collect();
    for (index, (label, _)) in WorkspaceServerQuestion::OPTIONS.iter().enumerate() {
        let chosen = index == selected;
        rows.push(row_of(
            format!("{} {label}", if chosen { ">" } else { " " }),
            if chosen { Role::Accent } else { Role::Text },
        ));
    }
    rows.push(row_of(MCP_QUESTION_HELP.to_string(), Role::TextMuted));
    BottomPanel {
        title: question.title(),
        border: Role::Warning,
        rows,
        status: Some(format!(
            "MCP server {} waits for your answer; the session runs without it until then.",
            question.name
        )),
    }
}

/// A key on the MCP server question: Up and Down move `selected` (round), Enter gives the
/// selected answer, Escape "Do not start"; every other key does nothing.
pub fn mcp_question_key(key: &KeyEvent, selected: &mut usize) -> Option<WorkspaceServerAnswer> {
    let count = WorkspaceServerQuestion::OPTIONS.len();
    match key.code {
        KeyCode::Up => {
            *selected = (*selected + count - 1) % count;
            None
        }
        KeyCode::Down => {
            *selected = (*selected + 1) % count;
            None
        }
        KeyCode::Enter => WorkspaceServerQuestion::OPTIONS
            .get(*selected)
            .map(|(_, answer)| *answer),
        KeyCode::Esc => Some(WorkspaceServerAnswer::DoNotStart),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// The plan review of ExitPlanMode
// ---------------------------------------------------------------------------------------------
//
// A DELIBERATE USE OF THE ORIGINAL'S DESKTOP PATH (the coordinator's brief of 2026-12-01): the
// original's terminal UI approves ExitPlanMode like any tool (its panel shows the input as one
// line of JSON cut at 120 cells). Its protocol broker (bootstrap/src/zcode-protocol/
// interaction-broker.ts, `requestExitPlanModeApproval`) asks the desktop client one question
// instead, ported here because zc-bootstrap is not this lane's: header "Plan", "Review this
// implementation plan.", one option "Approve", typed text as feedback, anything else a decline.
// No standing grant: both of the v4 approvals (`allowOnce`, `allowAlways`) approve once. The
// screen draws the plan as wrapped text that scrolls, the option, a feedback field and a help
// row; Escape declines. Pinned by lanes/t3/plan_review_probe.ts.

/// The question of the plan review (`EXIT_PLAN_MODE_APPROVAL_QUESTION`).
pub const EXIT_PLAN_MODE_APPROVAL_QUESTION: &str = "Review this implementation plan.";

/// The value of the "Approve" option (`EXIT_PLAN_MODE_APPROVAL_APPROVE`).
pub const EXIT_PLAN_MODE_APPROVAL_APPROVE: &str = "approve";

/// The question the broker sends for ExitPlanMode (`createExitPlanModeApprovalQuestion`).
pub fn exit_plan_mode_approval_question() -> ZCodeUserInputQuestion {
    ZCodeUserInputQuestion {
        question: EXIT_PLAN_MODE_APPROVAL_QUESTION.to_string(),
        header: "Plan".to_string(),
        options: vec![ZCodeUserInputOption {
            value: EXIT_PLAN_MODE_APPROVAL_APPROVE.to_string(),
            label: "Approve".to_string(),
            description: Some("Exit plan mode and start implementation.".to_string()),
            preview: None,
        }],
        multi_select: None,
    }
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// `normalizeAnswerValue`: a non-blank string trimmed, the trimmed non-blank strings of an
/// array joined by `, `; nothing else.
fn normalize_answer_value(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(js_trim(text).to_string()).filter(|text| !text.is_empty()),
        Value::Array(items) => Some(
            items
                .iter()
                .map(|item| item.as_str().map(js_trim).unwrap_or(""))
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        _ => None,
    }
}

/// `normalizePlanApprovalAnswer`: the answer to the review question, else `answer_0`, else
/// `answer` (the first that is present and not null), trimmed; blank is none.
fn normalize_plan_approval_answer(content: Option<&Map<String, Value>>) -> Option<String> {
    let content = content?;
    let present = |value: Option<&Value>| value.filter(|value| !value.is_null()).cloned();
    let answers = content.get("answers").and_then(Value::as_object);
    let picked = present(answers.and_then(|answers| answers.get(EXIT_PLAN_MODE_APPROVAL_QUESTION)))
        .or_else(|| present(content.get("answer_0")))
        .or_else(|| present(content.get("answer")))?;
    normalize_answer_value(&picked)
        .map(|answer| js_trim(&answer).to_string())
        .filter(|answer| !answer.is_empty())
}

/// `planApprovalResponseToBrokerResult`: "approve" allows, other text denies with the text as
/// the reason and `plan_approval_feedback` as its source, anything else denies.
pub fn plan_approval_response_to_broker_result(
    response: &ZCodeUserInputResponse,
    now_ms: i64,
) -> PermissionBrokerResult {
    let result = |decision, reason: Option<String>, reason_source| PermissionBrokerResult {
        decision,
        reason,
        preserve_reason_formatting: None,
        reason_source,
        modified_input: None,
        permission_updates: None,
        session_permission_updates: None,
        input_adjustments: None,
        resolved_at: Some(now_ms),
    };
    if response.action != ZCodeUserInputAction::Accept {
        return result(PermissionDecision::Deny, response.reason.clone(), None);
    }
    match normalize_plan_approval_answer(response.content.as_ref()) {
        Some(answer) if answer == EXIT_PLAN_MODE_APPROVAL_APPROVE => {
            result(PermissionDecision::Allow, response.reason.clone(), None)
        }
        None => result(PermissionDecision::Deny, response.reason.clone(), None),
        Some(feedback) => result(
            PermissionDecision::Deny,
            Some(feedback),
            Some(PermissionBrokerReasonSource::PlanApprovalFeedback),
        ),
    }
}

/// The answer the screen gives as the desktop client would: the option's value, the typed
/// feedback, or a decline.
fn plan_review_response(answer: Option<&str>) -> ZCodeUserInputResponse {
    match answer {
        Some(answer) => {
            let mut content = Map::new();
            content.insert("answer".to_string(), Value::from(answer));
            ZCodeUserInputResponse {
                action: ZCodeUserInputAction::Accept,
                content: Some(content),
                reason: None,
            }
        }
        None => ZCodeUserInputResponse {
            action: ZCodeUserInputAction::Decline,
            content: None,
            reason: None,
        },
    }
}

/// Attaches the plan review to a queued ExitPlanMode prompt; other updates pass unchanged.
pub fn with_plan_review(update: ApprovalQueueUpdate) -> ApprovalQueueUpdate {
    match update {
        ApprovalQueueUpdate::Push(mut prompt)
            if prompt.request.tool_name == EXIT_PLAN_MODE_TOOL_NAME =>
        {
            prompt.plan_review = Some(PlanReviewState {
                plan: prompt
                    .request
                    .input
                    .get("plan")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                ..PlanReviewState::default()
            });
            ApprovalQueueUpdate::Push(prompt)
        }
        other => other,
    }
}

/// Rows of the terminal the plan review leaves to everything but the plan (the transcript keeps
/// at least six, the review's other rows, the frame and the status row take the rest).
const PLAN_REVIEW_OTHER_ROWS: usize = 22;

/// The plan rows a review shows on a terminal of `screen_rows` rows: what is left after
/// [`PLAN_REVIEW_OTHER_ROWS`], at least three.
pub fn plan_view_rows(screen_rows: u16) -> usize {
    usize::from(screen_rows)
        .saturating_sub(PLAN_REVIEW_OTHER_ROWS)
        .max(3)
}

/// The plan wrapped to `content_width` columns (`\n` breaks; an empty plan is one empty row).
fn plan_rows(plan: &str, content_width: usize) -> Vec<String> {
    wrap::wrap_plain(plan, content_width.max(1))
}

/// Fits the review to the panel: the wrapped plan's height at `content_width`, the rows shown on
/// a terminal of `screen_rows` rows, and the scroll position within them.
pub fn fit_plan_review(review: &mut PlanReviewState, content_width: usize, screen_rows: u16) {
    review.total_rows = plan_rows(&review.plan, content_width).len();
    review.view_rows = review.total_rows.min(plan_view_rows(screen_rows));
    review.scroll = review
        .scroll
        .min(review.total_rows.saturating_sub(review.view_rows));
}

/// What a key did in the plan review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanReviewOutcome {
    /// The review stays open (scrolled, typed, switched).
    Open,
    /// The review stays open and says why (Enter on an empty feedback field).
    Hint(String),
    /// The user answered; the prompt left the queue with this status.
    Answered(String),
}

/// A key while the first prompt of `queue` is a plan review: Up and Down scroll a row, Page Up
/// and Page Down a page, Tab and Shift+Tab switch between Approve and the feedback, typed text
/// goes into the feedback (Backspace deletes, Ctrl+U clears), Enter answers with the highlighted
/// choice, Escape declines.
pub fn plan_review_key(
    key: &KeyEvent,
    queue: &mut Vec<ApprovalPrompt>,
    now_ms: i64,
) -> PlanReviewOutcome {
    let Some(review) = queue
        .first_mut()
        .and_then(|prompt| prompt.plan_review.as_mut())
    else {
        return PlanReviewOutcome::Open;
    };
    let page = review.view_rows.max(1);
    let last = review.total_rows.saturating_sub(review.view_rows);
    let ctrl = key.mods.contains(Mods::CTRL);
    let answer = match key.code {
        KeyCode::Esc => None,
        KeyCode::Enter => match review.selected {
            PlanReviewChoice::Approve => Some(EXIT_PLAN_MODE_APPROVAL_APPROVE.to_string()),
            PlanReviewChoice::Feedback if js_trim(&review.feedback).is_empty() => {
                return PlanReviewOutcome::Hint(
                    "Type what the plan should change, or choose Approve.".to_string(),
                );
            }
            PlanReviewChoice::Feedback => Some(review.feedback.clone()),
        },
        code => {
            match code {
                KeyCode::Up => review.scroll = review.scroll.saturating_sub(1),
                KeyCode::Down => review.scroll = (review.scroll + 1).min(last),
                KeyCode::PageUp => review.scroll = review.scroll.saturating_sub(page),
                KeyCode::PageDown => review.scroll = (review.scroll + page).min(last),
                KeyCode::Tab | KeyCode::BackTab => {
                    review.selected = match review.selected {
                        PlanReviewChoice::Approve => PlanReviewChoice::Feedback,
                        PlanReviewChoice::Feedback => PlanReviewChoice::Approve,
                    };
                }
                KeyCode::Backspace => {
                    review.feedback.pop();
                    review.selected = PlanReviewChoice::Feedback;
                }
                KeyCode::Char('u') if ctrl => {
                    review.feedback.clear();
                    review.selected = PlanReviewChoice::Feedback;
                }
                KeyCode::Char(character) if !ctrl && !key.mods.contains(Mods::ALT) => {
                    review.feedback.push(character);
                    review.selected = PlanReviewChoice::Feedback;
                }
                _ => {}
            }
            return PlanReviewOutcome::Open;
        }
    };
    let prompt = queue.remove(0);
    let result =
        plan_approval_response_to_broker_result(&plan_review_response(answer.as_deref()), now_ms);
    let status = match (&result.decision, &result.reason_source) {
        (PermissionDecision::Allow, _) => "Plan approved.",
        (_, Some(_)) => "Feedback sent; plan mode stays on.",
        _ => "Plan declined; the turn stops.",
    };
    prompt.resolve.resolve(result);
    PlanReviewOutcome::Answered(status.to_string())
}

/// Pasted text goes into the feedback of a plan review at the head of `queue`; false when there
/// is none.
pub fn plan_review_paste(queue: &mut [ApprovalPrompt], text: &str) -> bool {
    let Some(review) = queue
        .first_mut()
        .and_then(|prompt| prompt.plan_review.as_mut())
    else {
        return false;
    };
    review.feedback.push_str(text);
    review.selected = PlanReviewChoice::Feedback;
    true
}

/// The help row of the plan review.
pub const PLAN_REVIEW_HELP: &str = "Enter confirms, Tab switches, type to give feedback, arrows and PgUp/PgDn scroll, Esc declines";

/// The panel of a plan review: the question, the plan rows the review shows (all of them before
/// the first fit), where they are in the plan when it does not fit, the option, the feedback
/// field and the help row.
fn plan_review_bottom_panel(
    review: &PlanReviewState,
    content_width: usize,
    status: Option<String>,
) -> BottomPanel {
    let width = content_width.max(1);
    let row = |text: String, role: Role| {
        let height = wrap::wrap(&[Span::plain(text.clone())], width).len().max(1);
        PanelRow {
            text,
            role,
            height: u16::try_from(height).unwrap_or(u16::MAX),
        }
    };
    let plan = plan_rows(&review.plan, width);
    let shown = if review.view_rows == 0 {
        plan.len()
    } else {
        review.view_rows.min(plan.len())
    };
    let first = review.scroll.min(plan.len().saturating_sub(shown));
    let mut rows = vec![row(
        EXIT_PLAN_MODE_APPROVAL_QUESTION.to_string(),
        Role::Text,
    )];
    rows.extend(
        plan[first..first + shown]
            .iter()
            .map(|text| row(text.clone(), Role::Text)),
    );
    if shown < plan.len() {
        rows.push(row(
            format!(
                "plan rows {}-{} of {}",
                first + 1,
                first + shown,
                plan.len()
            ),
            Role::TextMuted,
        ));
    }
    let question = exit_plan_mode_approval_question();
    let option = &question.options[0];
    let marked = |choice: PlanReviewChoice| {
        if review.selected == choice {
            ("> ", Role::Accent)
        } else {
            ("  ", Role::Text)
        }
    };
    let (marker, role) = marked(PlanReviewChoice::Approve);
    rows.push(row(
        format!(
            "{marker}{} - {}",
            option.label,
            option.description.as_deref().unwrap_or("")
        ),
        role,
    ));
    let (marker, role) = marked(PlanReviewChoice::Feedback);
    let field = if review.feedback.is_empty() && review.selected != PlanReviewChoice::Feedback {
        format!("{marker}Feedback - type what the plan should change")
    } else if review.selected == PlanReviewChoice::Feedback {
        format!("{marker}Feedback: {}_", review.feedback)
    } else {
        format!("{marker}Feedback: {}", review.feedback)
    };
    rows.push(row(field, role));
    rows.push(row(PLAN_REVIEW_HELP.to_string(), Role::TextMuted));
    BottomPanel {
        title: question.header,
        border: Role::Warning,
        rows,
        status,
    }
}

/// The theme role of a panel colour.
pub fn role_of(tone: ApprovalRowTone) -> Role {
    match tone {
        ApprovalRowTone::Warning => Role::Warning,
        ApprovalRowTone::Muted => Role::TextMuted,
        ApprovalRowTone::Accent => Role::Accent,
        ApprovalRowTone::Text => Role::Text,
    }
}

/// A key as opentui reports it (`KeyEvent`: name, modifiers, typed text), for the approval and
/// question panels: arrows, Enter (`return`), Escape, Tab, Page Up/Down, Backspace, Space and
/// the characters (letters by their lower-case name, Shift in `shift`); other keys have an empty
/// name, which the panels ignore.
pub fn tui_key(key: &KeyEvent) -> TuiKeyEvent {
    let ctrl = key.mods.contains(Mods::CTRL);
    let meta = key.mods.contains(Mods::ALT);
    let shift = key.mods.contains(Mods::SHIFT);
    let named = |name: &str, shift: bool| TuiKeyEvent {
        name: name.to_string(),
        ctrl,
        meta,
        shift,
        sequence: String::new(),
    };
    match key.code {
        KeyCode::Up => named("up", shift),
        KeyCode::Down => named("down", shift),
        KeyCode::Enter => named("return", shift),
        KeyCode::Esc => named("escape", shift),
        KeyCode::Tab => named("tab", shift),
        KeyCode::BackTab => named("tab", true),
        KeyCode::PageUp => named("pageup", shift),
        KeyCode::PageDown => named("pagedown", shift),
        KeyCode::Backspace => named("backspace", shift),
        KeyCode::Char(' ') => TuiKeyEvent {
            sequence: " ".to_string(),
            ..named("space", shift)
        },
        KeyCode::Char(character) => TuiKeyEvent {
            name: character.to_lowercase().collect(),
            ctrl,
            meta,
            shift: shift || character.is_uppercase(),
            sequence: if ctrl {
                String::new()
            } else {
                character.to_string()
            },
        },
        _ => named("", shift),
    }
}

/// Milliseconds since the epoch.
pub fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::interfaces::session_port::RiskLevel;
    use zc_contracts::tools::contract::ToolSideEffectScope;
    use zc_core::tool::handlers::write::write_tool_entry;
    use zc_core::tool::types::ExecutableToolCall;

    #[test]
    fn keys_reach_the_panels_with_opentui_names() {
        let key = |code, mods| tui_key(&KeyEvent { code, mods });
        assert_eq!(key(KeyCode::Up, Mods::NONE).name, "up");
        assert_eq!(key(KeyCode::Down, Mods::NONE).name, "down");
        assert_eq!(key(KeyCode::Enter, Mods::NONE).name, "return");
        assert_eq!(key(KeyCode::Esc, Mods::NONE).name, "escape");
        assert_eq!(key(KeyCode::Tab, Mods::NONE).name, "tab");
        assert_eq!(key(KeyCode::PageUp, Mods::NONE).name, "pageup");
        assert_eq!(key(KeyCode::Backspace, Mods::NONE).name, "backspace");
        assert_eq!(key(KeyCode::Char(' '), Mods::NONE).name, "space");
        assert_eq!(key(KeyCode::F(5), Mods::NONE).name, "");
        let upper = key(KeyCode::Char('O'), Mods::SHIFT);
        assert_eq!(
            (upper.name.as_str(), upper.shift, upper.sequence.as_str()),
            ("o", true, "O")
        );
        let clear = key(KeyCode::Char('u'), Mods::CTRL);
        assert_eq!(
            (clear.name.as_str(), clear.ctrl, clear.sequence.as_str()),
            ("u", true, "")
        );
    }

    /// The question panel in place of the input box: the original's title, warning border,
    /// rows and fixed height of ten (six rows of text; a fourth option cuts the help row, as
    /// the fixed box cuts it).
    #[test]
    fn a_question_prompt_draws_the_question_panel() {
        let state = zc_tui::app_question_state::create_question_prompt_state(
            serde_json::from_value(json!({"questions": [{"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server"}]}]}))
                .unwrap(),
        );
        let (resolver, _deferred) = zc_rt::deferred();
        let session = ChatSession::new("/w");
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "call_q".to_string(),
            name: "AskUserQuestion".to_string(),
            input: json!({}),
        };
        let entry = write_tool_entry();
        let request = ToolPermissionRequest {
            call: &call,
            entry: &entry,
            working_directory: "/w",
        };
        let ask = PermissionAsk {
            reason: Some("Tool AskUserQuestion requires user interaction".to_string()),
            rule_id: "tool.userInteraction".to_string(),
            risk_level: RiskLevel::Low,
            side_effect_scope: ToolSideEffectScope::UserInteraction,
            approval_mode: None,
            options_policy: None,
        };
        let panel = bottom_panel(
            &ApprovalPrompt {
                question_state: Some(state),
                plan_review: None,
                request: broker_request(&request, &ask, &session, 1, 0),
                resolve: resolver,
                selected_decision: ApprovalDecision::Deny,
            },
            56,
            Some("Answer the clarification question.".to_string()),
        );
        assert_eq!(panel.title, "Question 1/1: Database");
        assert_eq!(panel.border, Role::Warning);
        assert_eq!(panel.height(), 10);
        let texts: Vec<&str> = panel.rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Which database should we use?",
                "> (*) SQLite (Recommended) - One file, no server",
                "  ( ) Postgres - A server",
                "  ( ) Other - Type a custom answer",
                "Enter answers, s skips, o edits Other, Esc declines",
                ""
            ]
        );
        assert_eq!(panel.rows[1].role, Role::Accent);
    }

    /// Four options (the most a question has) and "Other" always stay visible: the help row
    /// goes first, then the question's extra wrapped rows, even on a narrow panel.
    #[test]
    fn a_question_with_four_options_shows_every_option() {
        let options = json!([
            {"label": "SQLite", "description": "one file"},
            {"label": "Postgres", "description": "a server"},
            {"label": "MySQL", "description": "another server"},
            {"label": "DuckDB", "description": "columns"}
        ]);
        for question in [
            "Which database?",
            "Which database should the service use for its records, its queue and its cache?",
        ] {
            for width in [56, 30] {
                let state = zc_tui::app_question_state::create_question_prompt_state(
                    serde_json::from_value(json!({"questions": [{"question": question, "header": "Database", "multiSelect": false, "options": options}]}))
                        .unwrap(),
                );
                let (resolver, _deferred) = zc_rt::deferred();
                let session = ChatSession::new("/w");
                let call = ExecutableToolCall {
                    model_call_wrapper: None,
                    id: "call_q".to_string(),
                    name: "AskUserQuestion".to_string(),
                    input: json!({}),
                };
                let entry = write_tool_entry();
                let request = ToolPermissionRequest {
                    call: &call,
                    entry: &entry,
                    working_directory: "/w",
                };
                let ask = PermissionAsk {
                    reason: None,
                    rule_id: "tool.userInteraction".to_string(),
                    risk_level: RiskLevel::Low,
                    side_effect_scope: ToolSideEffectScope::UserInteraction,
                    approval_mode: None,
                    options_policy: None,
                };
                let panel = bottom_panel(
                    &ApprovalPrompt {
                        question_state: Some(state),
                        plan_review: None,
                        request: broker_request(&request, &ask, &session, 1, 0),
                        resolve: resolver,
                        selected_decision: ApprovalDecision::Deny,
                    },
                    width,
                    None,
                );
                assert_eq!(panel.height(), 10, "{question} at {width}");
                let texts: Vec<&str> = panel.rows.iter().map(|row| row.text.as_str()).collect();
                for label in ["SQLite", "Postgres", "MySQL", "DuckDB", "Other"] {
                    assert!(
                        texts
                            .iter()
                            .any(|text| text.contains(&format!(" {label} - "))),
                        "{label} is shown for {question} at {width}: {texts:?}"
                    );
                }
                assert_eq!(texts[0], question);
                assert!(!texts.iter().any(|text| text.starts_with("Enter answers")));
            }
        }
    }

    /// The request carries the decision's fields, the session's mode and the tool-wide rule (the
    /// user's order); a single-use approval suggests none; a decision without a reason gets the
    /// executor's text; the panel says what "Always allow" grants.
    #[test]
    fn the_broker_request_is_the_executors() {
        let session = ChatSession::new("/w");
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "call_1".to_string(),
            name: "Write".to_string(),
            input: json!({"file_path": "/w/a.txt", "content": "x"}),
        };
        let entry = write_tool_entry();
        let request = ToolPermissionRequest {
            call: &call,
            entry: &entry,
            working_directory: "/w",
        };
        let mut ask = PermissionAsk {
            reason: Some("Tool has side effects and requires approval".to_string()),
            rule_id: "mode.build.sideEffect".to_string(),
            risk_level: RiskLevel::Medium,
            side_effect_scope: ToolSideEffectScope::Workspace,
            approval_mode: None,
            options_policy: None,
        };
        session.set_mode(zc_contracts::interfaces::session_port::CollaborationMode::Guarded);
        let broker = broker_request(&request, &ask, &session, 3, 7);
        assert_eq!(
            broker.mode,
            zc_contracts::interfaces::session_port::CollaborationMode::Guarded
        );
        assert!(broker.request_id.starts_with("perm_"));
        assert_eq!(broker.reason, "Tool has side effects and requires approval");
        assert_eq!(broker.rule_id, "mode.build.sideEffect");
        assert_eq!(broker.tool_call_id, "call_1");
        assert_eq!(broker.turn_id.as_deref(), Some("3"));
        assert_eq!(broker.requested_at, 7);
        assert_eq!(
            serde_json::to_value(&broker.suggested_permission_updates).unwrap(),
            json!([{"type": "addRules", "behavior": "allow", "rules": [{"toolName": "Write"}]}])
        );
        ask.reason = None;
        ask.approval_mode = Some(PermissionApprovalMode::UserOnce);
        let once = broker_request(&request, &ask, &session, 3, 7);
        assert_eq!(once.reason, "Tool requires approval");
        assert_eq!(once.suggested_permission_updates, Some(Vec::new()));

        let (resolver, _deferred) = zc_rt::deferred();
        let panel = bottom_panel(
            &ApprovalPrompt {
                question_state: None,
                plan_review: None,
                request: broker,
                resolve: resolver,
                selected_decision: ApprovalDecision::Deny,
            },
            56,
            Some("Approval required for Write.".to_string()),
        );
        assert_eq!(panel.title, "Approval required: Write");
        assert_eq!(panel.border, Role::Warning);
        let roles: Vec<Role> = panel.rows.iter().map(|row| row.role).collect();
        assert_eq!(
            roles,
            [
                Role::Warning,
                Role::TextMuted,
                Role::TextMuted,
                Role::Text,
                Role::Text,
                Role::Accent,
                Role::TextMuted
            ]
        );
        assert_eq!(
            panel.rows[2].text,
            "Always allow grants: every Write call in this project"
        );
        assert_eq!(panel.height(), 11);
        assert_eq!(
            tool_wide_scope_row("Bash"),
            "Always allow grants: every Bash command in this project (dangerous commands still ask)"
        );
        assert_eq!(
            tool_wide_scope_row("Edit"),
            "Always allow grants: every Edit and Write call in this project"
        );
    }

    /// The broker's answers, pinned by lanes/t3/plan_review_probe.ts (`request`, `client ...`):
    /// the question it sends, and the result of every kind of answer.
    #[test]
    fn the_plan_review_answers_as_the_original_broker() {
        assert_eq!(
            serde_json::to_value(exit_plan_mode_approval_question()).unwrap(),
            json!({"header": "Plan", "options": [{"description": "Exit plan mode and start implementation.", "label": "Approve", "value": "approve"}], "question": "Review this implementation plan."})
        );
        let answer = |value: Value| {
            let response: ZCodeUserInputResponse = serde_json::from_value(value).unwrap();
            let mut result =
                serde_json::to_value(plan_approval_response_to_broker_result(&response, 5))
                    .unwrap();
            assert_eq!(result["resolvedAt"], json!("1970-01-01T00:00:00.005Z"));
            result.as_object_mut().unwrap().remove("resolvedAt");
            result
        };
        let allow = json!({"decision": "allow"});
        let deny = json!({"decision": "deny"});
        let feedback = |text: &str| json!({"decision": "deny", "reason": text, "reasonSource": "plan_approval_feedback"});
        let cases = [
            (
                json!({"action": "accept", "content": {"answer": "approve"}}),
                allow.clone(),
            ),
            (
                json!({"action": "accept", "content": {"answer": "  approve \n"}}),
                allow,
            ),
            (
                json!({"action": "accept", "content": {"answer": "Approve"}}),
                feedback("Approve"),
            ),
            (
                json!({"action": "accept", "content": {"answer": "  Use smaller steps.\n"}}),
                feedback("Use smaller steps."),
            ),
            (
                json!({"action": "accept", "content": {"answers": {"Review this implementation plan.": "Split step 2"}}}),
                feedback("Split step 2"),
            ),
            (
                json!({"action": "accept", "content": {"answer_0": "From answer_0"}}),
                feedback("From answer_0"),
            ),
            (
                json!({"action": "accept", "content": {"answer": "   "}}),
                deny.clone(),
            ),
            (json!({"action": "accept"}), deny.clone()),
            (json!({"action": "decline"}), deny.clone()),
            (json!({"action": "cancel"}), deny),
            (
                json!({"action": "decline", "reason": "closed"}),
                json!({"decision": "deny", "reason": "closed"}),
            ),
        ];
        for (response, expected) in cases {
            assert_eq!(answer(response.clone()), expected, "{response}");
        }
    }

    fn plan_prompt(plan: &str) -> (ApprovalPrompt, zc_rt::Deferred<PermissionBrokerResult>) {
        let session = ChatSession::new("/w");
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "call_x".to_string(),
            name: "ExitPlanMode".to_string(),
            input: json!({ "plan": plan }),
        };
        let entry = zc_core::tool::handlers::plan_mode::exit_plan_mode_tool_entry();
        let request = ToolPermissionRequest {
            call: &call,
            entry: &entry,
            working_directory: "/w",
        };
        let ask = PermissionAsk {
            reason: Some("Tool ExitPlanMode requires user interaction".to_string()),
            rule_id: "tool.userInteraction".to_string(),
            risk_level: RiskLevel::Low,
            side_effect_scope: ToolSideEffectScope::UserInteraction,
            approval_mode: None,
            options_policy: None,
        };
        let (resolver, deferred) = zc_rt::deferred();
        let prompt = ApprovalPrompt {
            question_state: None,
            plan_review: None,
            request: broker_request(&request, &ask, &session, 1, 0),
            resolve: resolver,
            selected_decision: ApprovalDecision::Deny,
        };
        let ApprovalQueueUpdate::Push(prompt) =
            with_plan_review(ApprovalQueueUpdate::Push(Box::new(prompt)))
        else {
            panic!("a push stays a push");
        };
        (*prompt, deferred)
    }

    fn press(queue: &mut Vec<ApprovalPrompt>, code: KeyCode, mods: Mods) -> PlanReviewOutcome {
        plan_review_key(&KeyEvent { code, mods }, queue, 9)
    }

    fn texts(panel: &BottomPanel) -> Vec<String> {
        panel.rows.iter().map(|row| row.text.clone()).collect()
    }

    /// A plan longer than the panel scrolls by rows and pages and says where it is; Tab and
    /// typing move to the feedback, Backspace and Ctrl+U edit it, Enter on an empty field only
    /// hints; Enter sends the feedback, Approve approves, Escape declines; only ExitPlanMode gets
    /// the review.
    #[test]
    fn the_plan_review_scrolls_edits_and_answers() {
        let plan = (1..=10)
            .map(|step| format!("{step}. Step number {step}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (prompt, deferred) = plan_prompt(&plan);
        let mut queue = vec![prompt];
        let review = queue[0].plan_review.as_mut().unwrap();
        assert_eq!(review.plan, plan);
        // 26 terminal rows leave 4 plan rows (at least 3 on any terminal).
        fit_plan_review(review, 40, 26);
        assert_eq!((review.view_rows, review.total_rows), (4, 10));
        assert_eq!(plan_view_rows(10), 3);
        let panel = bottom_panel(&queue[0], 40, None);
        assert_eq!(panel.title, "Plan");
        assert_eq!(panel.border, Role::Warning);
        assert_eq!(
            texts(&panel)[..8],
            [
                "Review this implementation plan.",
                "1. Step number 1",
                "2. Step number 2",
                "3. Step number 3",
                "4. Step number 4",
                "plan rows 1-4 of 10",
                "> Approve - Exit plan mode and start implementation.",
                "  Feedback - type what the plan should change",
            ]
        );
        assert_eq!(texts(&panel)[8], PLAN_REVIEW_HELP);
        let roles: Vec<Role> = panel.rows.iter().map(|row| row.role).collect();
        assert_eq!(
            roles[5..],
            [Role::TextMuted, Role::Accent, Role::Text, Role::TextMuted]
        );
        // At 40 columns the Approve and feedback rows wrap to two rows each, the help row to
        // three; the question, the four plan rows and the position row take one each.
        assert_eq!(panel.height(), 4 + 6 + 2 + 2 + 3);

        assert_eq!(
            press(&mut queue, KeyCode::Down, Mods::NONE),
            PlanReviewOutcome::Open
        );
        assert_eq!(
            press(&mut queue, KeyCode::PageDown, Mods::NONE),
            PlanReviewOutcome::Open
        );
        assert_eq!(queue[0].plan_review.as_ref().unwrap().scroll, 5);
        press(&mut queue, KeyCode::PageDown, Mods::NONE);
        assert_eq!(queue[0].plan_review.as_ref().unwrap().scroll, 6);
        assert_eq!(
            texts(&bottom_panel(&queue[0], 40, None))[1],
            "7. Step number 7"
        );
        assert_eq!(
            texts(&bottom_panel(&queue[0], 40, None))[5],
            "plan rows 7-10 of 10"
        );
        press(&mut queue, KeyCode::Up, Mods::NONE);
        press(&mut queue, KeyCode::PageUp, Mods::NONE);
        assert_eq!(queue[0].plan_review.as_ref().unwrap().scroll, 1);

        press(&mut queue, KeyCode::Tab, Mods::NONE);
        let panel = bottom_panel(&queue[0], 40, None);
        assert_eq!(
            texts(&panel)[6],
            "  Approve - Exit plan mode and start implementation."
        );
        assert_eq!(texts(&panel)[7], "> Feedback: _");
        assert_eq!(
            press(&mut queue, KeyCode::Enter, Mods::NONE),
            PlanReviewOutcome::Hint(
                "Type what the plan should change, or choose Approve.".to_string()
            )
        );
        press(&mut queue, KeyCode::BackTab, Mods::SHIFT);
        for character in "Shorter".chars() {
            press(&mut queue, KeyCode::Char(character), Mods::NONE);
        }
        press(&mut queue, KeyCode::Backspace, Mods::NONE);
        assert_eq!(
            texts(&bottom_panel(&queue[0], 40, None))[7],
            "> Feedback: Shorte_"
        );
        press(&mut queue, KeyCode::Char('u'), Mods::CTRL);
        assert!(plan_review_paste(&mut queue, "Keep the old API."));
        press(&mut queue, KeyCode::Tab, Mods::NONE);
        assert_eq!(
            texts(&bottom_panel(&queue[0], 40, None))[7],
            "  Feedback: Keep the old API."
        );
        press(&mut queue, KeyCode::Tab, Mods::NONE);
        assert_eq!(
            press(&mut queue, KeyCode::Enter, Mods::NONE),
            PlanReviewOutcome::Answered("Feedback sent; plan mode stays on.".to_string())
        );
        assert!(queue.is_empty());
        let cancel = CancelToken::new();
        let result = deferred.wait(&cancel).unwrap();
        assert_eq!(
            (
                result.decision,
                result.reason.as_deref(),
                result.reason_source
            ),
            (
                PermissionDecision::Deny,
                Some("Keep the old API."),
                Some(PermissionBrokerReasonSource::PlanApprovalFeedback)
            )
        );
        assert_eq!(result.permission_updates, None);

        let (prompt, deferred) = plan_prompt("x");
        let mut queue = vec![prompt];
        assert_eq!(
            press(&mut queue, KeyCode::Enter, Mods::NONE),
            PlanReviewOutcome::Answered("Plan approved.".to_string())
        );
        let result = deferred.wait(&cancel).unwrap();
        assert_eq!(
            (result.decision, result.reason, result.permission_updates),
            (PermissionDecision::Allow, None, None)
        );
        // Typed "approve" approves, as the broker reads the answer.
        let (prompt, deferred) = plan_prompt("x");
        let mut queue = vec![prompt];
        assert!(plan_review_paste(&mut queue, " approve "));
        press(&mut queue, KeyCode::Enter, Mods::NONE);
        assert_eq!(
            deferred.wait(&cancel).unwrap().decision,
            PermissionDecision::Allow
        );
        let (prompt, deferred) = plan_prompt("x");
        let mut queue = vec![prompt];
        assert_eq!(
            press(&mut queue, KeyCode::Esc, Mods::NONE),
            PlanReviewOutcome::Answered("Plan declined; the turn stops.".to_string())
        );
        let result = deferred.wait(&cancel).unwrap();
        assert_eq!(
            (result.decision, result.reason),
            (PermissionDecision::Deny, None)
        );

        // Other tools get no review.
        let (resolver, _deferred) = zc_rt::deferred();
        let (other, _) = plan_prompt("x");
        let mut other = ApprovalPrompt {
            resolve: resolver,
            ..other
        };
        other.request.tool_name = "Write".to_string();
        other.plan_review = None;
        let ApprovalQueueUpdate::Push(other) =
            with_plan_review(ApprovalQueueUpdate::Push(Box::new(other)))
        else {
            panic!("a push stays a push");
        };
        assert_eq!(other.plan_review, None);
    }
}
