//! `chat_approval`: approving tool calls on the chat screen, as ZCodium's TUI does it.
//!
//! A call the gate answers with "ask" (`chat_tools::DefaultModeGate`) goes to the
//! [`ScreenPrompter`] on the turn's worker thread. It builds the permission request the executor
//! builds (`permission-request.ts`: the decision's reason, rule, risk and scope, the suggested
//! rules of `permission-suggestions.ts`) and hands it to the TUI's requester
//! (`zc_tui::app_permission`), which queues an approval prompt for the screen and waits. The
//! screen (`chat::App`) keeps the queue, draws the first prompt as the approval panel in place of
//! the input box ([`bottom_panel`], from `zc_tui::app_approval_panel`) and routes every key to it
//! (`zc_tui::app_approval::handle_approval_key`: up and down choose, Enter confirms, Escape
//! denies). The decision travels back to the worker; the model reads the original's texts:
//! the tool's result after an approval, `Denied in TUI` after a denial, `Permission request
//! cancelled` when the turn stopped while the prompt was open. "Always allow in this project"
//! adds the request's rules to the project's ruleset (`apply_permission_updates`), which the gate
//! consults on every later call.
//!
//! Differences: the project's rules live in the chat session (ZCodium persists them in its
//! session store, which the port does not have yet); the request's `optionsPolicy` is not set
//! (the TUI panel does not read it); the TUI answers allow or deny only, so `modify` (an input the
//! user edited) and `escalate` cannot arrive from it: `modify` would run the call unchanged and
//! `escalate` is denied with its reason, as the executor does.

use std::sync::Arc;

use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{PermissionApprovalMode, PermissionBrokerRequest};
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_core::tool::executor::permission_rules::apply_permission_updates;
use zc_core::tool::executor::permission_suggestions::build_default_permission_updates;
use zc_rt::{CancelToken, Sender};
use zc_term::event::{KeyCode, KeyEvent};
use zc_term::theme::Role;
use zc_term::wrap::{self, Span};
use zc_tui::app_approval_panel::{ApprovalRowTone, approval_panel};
use zc_tui::app_model::ApprovalPrompt;
use zc_tui::app_permission::{
    ApprovalQueueUpdate, TuiPermissionRequesterInput, TuiRequestPermission,
    create_tui_permission_requester,
};

use crate::chat_client::NetEvent;
use crate::chat_session::ChatSession;
use crate::chat_tools::{
    ApprovalPrompter, PermissionAsk, ToolPermissionAnswer, ToolPermissionRequest,
};
use crate::chat_view::{BottomPanel, PanelRow};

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
        let tool_name = broker.tool_name.clone();
        match (self.requester)(broker, cancel) {
            Ok(result) => match result.decision {
                PermissionDecision::Allow | PermissionDecision::Modify => {
                    if let Some(updates) = result.permission_updates.filter(|u| !u.is_empty()) {
                        let mut rules = self
                            .session
                            .project_permission
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        *rules = apply_permission_updates(&rules, &updates);
                    }
                    ToolPermissionAnswer::Allow
                }
                PermissionDecision::Deny => ToolPermissionAnswer::Deny {
                    message: result
                        .reason
                        .unwrap_or_else(|| format!("Permission denied for {tool_name}")),
                },
                PermissionDecision::Escalate => ToolPermissionAnswer::Deny {
                    message: result
                        .reason
                        .unwrap_or_else(|| "Permission escalation requested".to_string()),
                },
            },
            Err(cancelled) => ToolPermissionAnswer::Deny {
                message: cancelled.to_string(),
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
        build_default_permission_updates(&call.name, &call.input, None)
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
        mode: CollaborationMode::Build,
        rule_id: ask.rule_id.clone(),
        reason: ask
            .reason
            .clone()
            .unwrap_or_else(|| "Tool requires approval".to_string()),
        risk_level: ask.risk_level,
        side_effect_scope: Some(ask.side_effect_scope),
        suggested_permission_updates: Some(suggested),
        options_policy: None,
        requested_at: now_ms,
        origin: None,
    }
}

/// The approval panel of `approval` for `content_width` columns of text.
pub fn bottom_panel(
    approval: &ApprovalPrompt,
    content_width: usize,
    status: Option<String>,
) -> BottomPanel {
    let view = approval_panel(approval, Some(content_width as f64));
    BottomPanel {
        title: view.title,
        border: role_of(view.border),
        rows: view
            .rows
            .into_iter()
            .map(|row| {
                // The original's height (`wordWrappedLineCount`), or more when the screen's
                // wrapping needs more rows (it keeps indentation the count trims): a row is never
                // cut, so the whole command of the scope row stays readable.
                let drawn =
                    wrap::wrap(&[Span::plain(row.text.clone())], content_width.max(1)).len();
                PanelRow {
                    height: u16::try_from(row.height.max(drawn)).unwrap_or(u16::MAX),
                    text: row.text,
                    role: role_of(row.fg),
                }
            })
            .collect(),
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

/// The name opentui gives a key (`KeyEvent.name`), for the keys the approval panel reads; every
/// other key has a name the panel ignores.
pub fn key_name(key: &KeyEvent) -> &'static str {
    match key.code {
        KeyCode::Up => "up",
        KeyCode::Down => "down",
        KeyCode::Enter => "return",
        KeyCode::Esc => "escape",
        _ => "",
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
    use zc_term::event::Mods;
    use zc_tui::app_model::ApprovalDecision;

    #[test]
    fn the_panel_reads_up_down_enter_and_escape_only() {
        let name = |code| {
            key_name(&KeyEvent {
                code,
                mods: Mods::NONE,
            })
        };
        assert_eq!(name(KeyCode::Up), "up");
        assert_eq!(name(KeyCode::Down), "down");
        assert_eq!(name(KeyCode::Enter), "return");
        assert_eq!(name(KeyCode::Esc), "escape");
        assert_eq!(name(KeyCode::Char('c')), "");
        assert_eq!(name(KeyCode::Tab), "");
    }

    /// The request carries the decision's fields and the default rule of the call's subject; a
    /// single-use approval suggests none; a decision without a reason gets the executor's text.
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
        };
        let broker = broker_request(&request, &ask, &session, 3, 7);
        assert!(broker.request_id.starts_with("perm_"));
        assert_eq!(broker.reason, "Tool has side effects and requires approval");
        assert_eq!(broker.rule_id, "mode.build.sideEffect");
        assert_eq!(broker.tool_call_id, "call_1");
        assert_eq!(broker.turn_id.as_deref(), Some("3"));
        assert_eq!(broker.requested_at, 7);
        assert_eq!(
            serde_json::to_value(&broker.suggested_permission_updates).unwrap(),
            json!([{"type": "addRules", "behavior": "allow", "rules": [{"toolName": "Write", "ruleContent": "/w/a.txt"}]}])
        );
        ask.reason = None;
        ask.approval_mode = Some(PermissionApprovalMode::UserOnce);
        let once = broker_request(&request, &ask, &session, 3, 7);
        assert_eq!(once.reason, "Tool requires approval");
        assert_eq!(once.suggested_permission_updates, Some(Vec::new()));

        let (resolver, _deferred) = zc_rt::deferred();
        let panel = bottom_panel(
            &ApprovalPrompt {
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
                Role::Text,
                Role::Text,
                Role::Accent,
                Role::TextMuted
            ]
        );
        assert_eq!(panel.height(), 10);
    }
}
