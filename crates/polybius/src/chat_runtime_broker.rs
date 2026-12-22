//! `chat_runtime_broker`: the screen's approval panel as the runtime's `PermissionBrokerPort`,
//! for turns on the ported runtime (`chat_runtime`).
//!
//! The original (cli/src/tui-prompt-handler.ts lines 83 to 96) gives the app one broker that
//! forwards each request to the active turn's `requestPermission` and denies with `No
//! interactive approval handler configured for <tool>` when no turn has one. [`ScreenBroker`]
//! is that broker: [`ScreenBroker::activate`] installs the turn's requester (the TUI requester
//! of `zc_tui::app_permission`, reporting to the screen through the same `NetEvent::Approval`
//! events the screen's own loop sends, `chat_approval::ScreenPrompter`), and
//! [`ScreenBroker::deactivate`] removes it when the turn ends. A request blocks the runtime's
//! thread until the panel answers or the turn's cancel token fires; a cancelled request is
//! denied with the requester's cancellation text, as `ScreenPrompter` answers it.

use std::sync::{Arc, Mutex};

use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{
    PermissionBrokerPort, PermissionBrokerRequest, PermissionBrokerRequestOptions,
    PermissionBrokerResult, PermissionRuleBehavior,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_rt::{CancelToken, Sender};
use zc_tui::app_permission::{
    TuiPermissionRequesterInput, TuiRequestPermission, create_tui_permission_requester,
};

use crate::chat_approval::{ApprovalEvent, no_approval_handler_reason, wall_ms, with_plan_review};
use crate::chat_client::NetEvent;

/// The active turn's requester and its cancel token.
#[derive(Clone)]
struct ActiveTurn {
    requester: TuiRequestPermission,
    cancel: CancelToken,
}

/// The broker of one screen session.
#[derive(Default)]
pub struct ScreenBroker {
    active: Mutex<Option<ActiveTurn>>,
    /// (run 6) The screen session whose grants the broker holds (ruling R-T18-6: the screen's
    /// rule stays in the screen). `None`: every request reaches the panel.
    grants: Mutex<Option<crate::chat_session::ChatSession>>,
}

/// (run 6) Whether `request` is covered by a whole-tool grant of `session` (path A's
/// `SessionGate` rule: `rule.project.allow` with a rule without content). A dangerous Bash
/// command is never covered (THE USER'S ORDER: "dangerous commands still ask").
fn granted(session: &crate::chat_session::ChatSession, request: &PermissionBrokerRequest) -> bool {
    if !session.project_tool_grants().contains(&request.tool_name) {
        return false;
    }
    if request.tool_name != "Bash" {
        return true;
    }
    use zc_core::tool::types::ToolRuntimePermissionCapabilityContext;
    let dangerous = zc_core::tool::handlers::bash::resolve_bash_permission_capability(
        &request.input,
        Some(&ToolRuntimePermissionCapabilityContext {
            mode: Some(zc_contracts::interfaces::session_port::CollaborationMode::Guarded),
            bash_shell_selection: None,
            runtime_scope: None,
            working_directory: Some(session.working_directory.clone()),
            workspace_root: Some(session.workspace_root.clone()),
        }),
    )
    .and_then(|capability| capability.user_approval_rule)
    .is_some();
    !dangerous
}

fn allow() -> PermissionBrokerResult {
    PermissionBrokerResult {
        decision: PermissionDecision::Allow,
        reason: None,
        ..deny(String::new())
    }
}

fn deny(reason: String) -> PermissionBrokerResult {
    PermissionBrokerResult {
        decision: PermissionDecision::Deny,
        reason: Some(reason),
        preserve_reason_formatting: None,
        reason_source: None,
        modified_input: None,
        permission_updates: None,
        session_permission_updates: None,
        input_adjustments: None,
        resolved_at: Some(wall_ms()),
    }
}

impl ScreenBroker {
    /// A broker without an active turn.
    pub fn new() -> Arc<ScreenBroker> {
        Arc::new(ScreenBroker::default())
    }

    /// Turn `turn` starts: its requests go to the screen through `tx` and stop with `cancel`.
    pub fn activate(&self, tx: Sender<NetEvent>, turn: u64, cancel: CancelToken) {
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
        *self.active.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(ActiveTurn { requester, cancel });
    }

    /// The turn ended: later requests are denied.
    pub fn deactivate(&self) {
        *self.active.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// (run 6) The broker holds `session`'s grants: a request for a granted tool is allowed
    /// without the panel, and an answer that grants a whole tool is stored in `session` (its
    /// run's rules and, when saving, the project row), as path A's `ScreenPrompter` stores it.
    pub fn hold_grants(&self, session: crate::chat_session::ChatSession) {
        *self.grants.lock().unwrap_or_else(|p| p.into_inner()) = Some(session);
    }

    /// Stores the whole-tool allow rules of `result` in the held session and takes every rule
    /// update off the answer, so that the runtime keeps none of its own (the screen's
    /// `/permissions remove` then reaches both paths).
    fn keep_grants(&self, mut result: PermissionBrokerResult) -> PermissionBrokerResult {
        let session = self
            .grants
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Some(session) = session else {
            return result;
        };
        if result.decision == PermissionDecision::Allow
            && let Some(updates) = result
                .permission_updates
                .as_ref()
                .filter(|updates| !updates.is_empty())
        {
            {
                let mut rules = session
                    .project_permission
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                *rules = zc_core::tool::executor::permission_rules::apply_permission_updates(
                    &rules, updates,
                );
            }
            for rule in updates
                .iter()
                .filter(|update| update.behavior == PermissionRuleBehavior::Allow)
                .flat_map(|update| &update.rules)
                .filter(|rule| rule.rule_content.is_none())
            {
                session.store_project_grant(&rule.tool_name);
            }
        }
        result.permission_updates = None;
        result.session_permission_updates = None;
        result
    }
}

impl PermissionBrokerPort for ScreenBroker {
    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        _options: &PermissionBrokerRequestOptions,
    ) -> Result<PermissionBrokerResult, PortError> {
        // Run 6: a granted tool runs without a question, as on path A.
        let held = self
            .grants
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(session) = &held
            && granted(session, request)
        {
            return Ok(allow());
        }
        // The lock is released before the requester blocks.
        let active = self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Some(active) = active else {
            return Ok(deny(no_approval_handler_reason(&request.tool_name)));
        };
        // Run 5: the screen's grant rule (THE USER'S ORDER, `chat_approval::broker_request`):
        // "Always allow in this project" grants the whole tool, as on path A, whatever the
        // runtime suggested (the Bash entry's rule policy, an exact command); a single-use
        // request suggests nothing.
        let mut request = request.clone();
        request.suggested_permission_updates = Some(
            if request.approval_mode
                == Some(zc_contracts::interfaces::permission_port::PermissionApprovalMode::UserOnce)
            {
                Vec::new()
            } else {
                crate::chat_approval::tool_wide_permission_updates(&request.tool_name)
            },
        );
        match (active.requester)(request, &active.cancel) {
            Ok(result) => Ok(self.keep_grants(result)),
            Err(cancelled) => Ok(deny(cancelled.to_string())),
        }
    }
}
