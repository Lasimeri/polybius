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
//! Differences: the project's rules live in the chat session (ZCodium persists them in its
//! session store, which the port does not have yet; they last until the screen exits); the TUI
//! answers allow, deny, or (for questions) modify; `escalate` cannot arrive from it and would be
//! denied with its reason, as the executor does.

use std::sync::Arc;

use zc_contracts::interfaces::permission_port::{
    PermissionApprovalMode, PermissionBrokerRequest, PermissionRuleBehavior, PermissionRuleValue,
    PermissionUpdate, PermissionUpdateType,
};
use zc_core::tool::executor::permission_response::{
    AskingDecision, PermissionFlowResult, PermissionResponderOutcome, PermissionResponderSource,
    PermissionResponseTransition, interpret_permission_response,
};
use zc_core::tool::executor::permission_rules::apply_permission_updates;
use zc_rt::{CancelToken, Sender};
use zc_term::event::{KeyCode, KeyEvent, Mods};
use zc_term::theme::Role;
use zc_term::wrap::{self, Span};
use zc_tui::app_approval::{decisions_for_approval, preview_permission_input};
use zc_tui::app_approval_panel::{ApprovalRowTone, approval_panel};
use zc_tui::app_model::{ApprovalDecision, ApprovalPrompt, QuestionPromptState};
use zc_tui::app_permission::{
    ApprovalQueueUpdate, TuiPermissionRequesterInput, TuiRequestPermission,
    create_tui_permission_requester,
};
use zc_tui::app_question_panel::question_panel;
use zc_tui::app_selection_keyboard::TuiKeyEvent;
use zc_tui::app_terminal_width::word_wrapped_line_count;

use crate::chat_client::NetEvent;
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
}

impl ScreenPrompter {
    /// The prompter of `turn`, reporting to the screen through `tx`.
    pub fn new(tx: Sender<NetEvent>, turn: u64, session: ChatSession) -> ScreenPrompter {
        let queue_tx = tx.clone();
        let requester = create_tui_permission_requester(TuiPermissionRequesterInput {
            set_approval_queue: Arc::new(move |update| {
                let _ = queue_tx.send(NetEvent::Approval {
                    turn,
                    event: ApprovalEvent::Queue(update),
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
        }
    }
}

impl ApprovalPrompter for ScreenPrompter {
    fn ask(
        &self,
        request: &ToolPermissionRequest<'_>,
        ask: &PermissionAsk,
        cancel: &CancelToken,
    ) -> ToolPermissionAnswer {
        let broker = broker_request(request, ask, &self.session, self.turn, wall_ms());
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
                    let mut rules = self
                        .session
                        .project_permission
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *rules = apply_permission_updates(&rules, updates);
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
            | Err(error) => ToolPermissionAnswer::Deny {
                message: error.message,
            },
        }
    }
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
}
