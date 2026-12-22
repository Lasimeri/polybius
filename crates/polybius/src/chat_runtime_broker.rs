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
    PermissionBrokerResult,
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
}

impl PermissionBrokerPort for ScreenBroker {
    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        _options: &PermissionBrokerRequestOptions,
    ) -> Result<PermissionBrokerResult, PortError> {
        // The lock is released before the requester blocks.
        let active = self
            .active
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Some(active) = active else {
            return Ok(deny(no_approval_handler_reason(&request.tool_name)));
        };
        match (active.requester)(request.clone(), &active.cancel) {
            Ok(result) => Ok(result),
            Err(cancelled) => Ok(deny(cancelled.to_string())),
        }
    }
}
