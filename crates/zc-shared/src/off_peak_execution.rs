//! Port of `packages/shared/src/off-peak-execution.ts` (a Z.ai account feature: off-peak
//! execution): the protocol shapes only (PORTING.md section 7).
//!
//! The lifecycle event members keep the TypeScript key order (`executionId`, `offPeakTaskId`
//! before `type`), so they are structs dispatched on `type`; a notification is an event plus
//! `sessionId`.

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::{boolean, discriminated_union, enum_, literal, number, object, string};

use crate::model_execution::{ModelExecutionRequestAuth, model_execution_schema};
use crate::zcode_task_types_core::{literal_tag, tagged_union};

fn identity() -> Vec<(&'static str, Schema)> {
    vec![
        ("executionId", string().min(1)),
        ("offPeakTaskId", string().min(1)),
    ]
}

fn event(kind: &'static str, fields: Vec<(&'static str, Schema)>) -> Schema {
    let mut shape = identity();
    shape.push(("type", literal(kind)));
    shape.extend(fields);
    object(shape).strict()
}

/// The lifecycle states.
pub fn off_peak_lifecycle_state_schema() -> Schema {
    enum_(&[
        "running_idle",
        "waiting_background",
        "waiting_ticket",
        "running_user",
        "completed",
        "cancelled",
    ])
}

/// The outcomes.
pub fn off_peak_outcome_schema() -> Schema {
    enum_(&["succeeded", "failed", "stopped"])
}

fn event_members() -> Vec<Schema> {
    vec![
        event(
            "state_changed",
            vec![("state", off_peak_lifecycle_state_schema())],
        ),
        event("user_takeover", Vec::new()),
        event(
            "ticket_needed",
            vec![
                ("renewalId", number().int().positive()),
                ("expiredTicketId", string().min(1)),
            ],
        ),
        event("ticket_released", vec![("ticketId", string().min(1))]),
        event("completed", vec![("outcome", off_peak_outcome_schema())]),
    ]
}

/// A lifecycle event.
pub fn off_peak_lifecycle_event_schema() -> Schema {
    discriminated_union("type", event_members())
}

/// A lifecycle notification: an event plus its session.
pub fn off_peak_lifecycle_notification_schema() -> Schema {
    discriminated_union(
        "type",
        event_members()
            .into_iter()
            .map(|member| member.extend([("sessionId", string().min(1))]))
            .collect(),
    )
}

/// The control requests.
pub fn off_peak_control_params_schema() -> Schema {
    let request_auth = model_execution_schema()
        .shape()
        .and_then(|shape| shape.iter().find(|(key, _)| key == "requestAuth"))
        .and_then(|(_, schema)| schema.unwrap_schema())
        .cloned()
        .expect("modelExecutionSchema has an optional requestAuth field");
    discriminated_union(
        "action",
        vec![
            object([
                ("sessionId", string().min(1)),
                ("executionId", string().min(1)),
                ("action", literal("replace_ticket")),
                ("renewalId", number().int().positive()),
                ("ticketId", string().min(1)),
                ("requestAuth", request_auth),
            ])
            .strict(),
            object([
                ("sessionId", string().min(1)),
                ("executionId", string().min(1)),
                ("action", literal("cancel")),
            ])
            .strict(),
        ],
    )
}

/// The answer to a control request.
pub fn off_peak_control_result_schema() -> Schema {
    object([("accepted", boolean())]).strict()
}

/// A lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffPeakLifecycleState {
    /// `"running_idle"`
    RunningIdle,
    /// `"waiting_background"`
    WaitingBackground,
    /// `"waiting_ticket"`
    WaitingTicket,
    /// `"running_user"`
    RunningUser,
    /// `"completed"`
    Completed,
    /// `"cancelled"`
    Cancelled,
}

/// An outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OffPeakOutcome {
    /// `"succeeded"`
    Succeeded,
    /// `"failed"`
    Failed,
    /// `"stopped"`
    Stopped,
}

literal_tag!(
    /// The tag of a state change.
    OffPeakStateChangedType => "state_changed"
);
literal_tag!(
    /// The tag of a user takeover.
    OffPeakUserTakeoverType => "user_takeover"
);
literal_tag!(
    /// The tag of a ticket request.
    OffPeakTicketNeededType => "ticket_needed"
);
literal_tag!(
    /// The tag of a ticket release.
    OffPeakTicketReleasedType => "ticket_released"
);
literal_tag!(
    /// The tag of a completion.
    OffPeakCompletedType => "completed"
);

macro_rules! off_peak_member {
    (
        $(#[$meta:meta])* $event:ident, $notification:ident, $tag:ty { $($(#[$fmeta:meta])* $field:ident: $fty:ty,)* }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $event {
            /// The execution.
            pub execution_id: String,
            /// The off-peak task.
            pub off_peak_task_id: String,
            /// The tag.
            #[serde(rename = "type")]
            pub type_: $tag,
            $($(#[$fmeta])* pub $field: $fty,)*
        }

        $(#[$meta])*
        #[doc = ""]
        #[doc = "The notification form: the event plus its session."]
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $notification {
            /// The execution.
            pub execution_id: String,
            /// The off-peak task.
            pub off_peak_task_id: String,
            /// The tag.
            #[serde(rename = "type")]
            pub type_: $tag,
            $($(#[$fmeta])* pub $field: $fty,)*
            /// The session.
            pub session_id: String,
        }
    };
}

off_peak_member!(
    /// The state changed.
    OffPeakStateChangedEvent,
    OffPeakStateChangedNotification,
    OffPeakStateChangedType {
        /// The new state.
        state: OffPeakLifecycleState,
    }
);
off_peak_member!(
    /// The user took over.
    OffPeakUserTakeoverEvent,
    OffPeakUserTakeoverNotification,
    OffPeakUserTakeoverType {}
);
off_peak_member!(
    /// A new ticket is needed.
    OffPeakTicketNeededEvent,
    OffPeakTicketNeededNotification,
    OffPeakTicketNeededType {
        /// The renewal.
        renewal_id: u64,
        /// The expired ticket.
        expired_ticket_id: String,
    }
);
off_peak_member!(
    /// A ticket was released.
    OffPeakTicketReleasedEvent,
    OffPeakTicketReleasedNotification,
    OffPeakTicketReleasedType {
        /// The ticket.
        ticket_id: String,
    }
);
off_peak_member!(
    /// The execution completed.
    OffPeakCompletedEvent,
    OffPeakCompletedNotification,
    OffPeakCompletedType {
        /// The outcome.
        outcome: OffPeakOutcome,
    }
);

tagged_union!(
    /// The type of [`off_peak_lifecycle_event_schema`].
    pub enum OffPeakLifecycleEvent("type") {
        /// The state changed.
        StateChanged(OffPeakStateChangedEvent) = "state_changed",
        /// The user took over.
        UserTakeover(OffPeakUserTakeoverEvent) = "user_takeover",
        /// A new ticket is needed.
        TicketNeeded(OffPeakTicketNeededEvent) = "ticket_needed",
        /// A ticket was released.
        TicketReleased(OffPeakTicketReleasedEvent) = "ticket_released",
        /// The execution completed.
        Completed(OffPeakCompletedEvent) = "completed",
    }
);

tagged_union!(
    /// The type of [`off_peak_lifecycle_notification_schema`].
    pub enum OffPeakLifecycleNotification("type") {
        /// The state changed.
        StateChanged(OffPeakStateChangedNotification) = "state_changed",
        /// The user took over.
        UserTakeover(OffPeakUserTakeoverNotification) = "user_takeover",
        /// A new ticket is needed.
        TicketNeeded(OffPeakTicketNeededNotification) = "ticket_needed",
        /// A ticket was released.
        TicketReleased(OffPeakTicketReleasedNotification) = "ticket_released",
        /// The execution completed.
        Completed(OffPeakCompletedNotification) = "completed",
    }
);

literal_tag!(
    /// The action of [`OffPeakReplaceTicketParams`].
    OffPeakReplaceTicketAction => "replace_ticket"
);
literal_tag!(
    /// The action of [`OffPeakCancelParams`].
    OffPeakCancelAction => "cancel"
);

/// Replaces the ticket of an execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OffPeakReplaceTicketParams {
    /// The session.
    pub session_id: String,
    /// The execution.
    pub execution_id: String,
    /// Always `"replace_ticket"`.
    pub action: OffPeakReplaceTicketAction,
    /// The renewal.
    pub renewal_id: u64,
    /// The new ticket.
    pub ticket_id: String,
    /// The request credentials of the ticket.
    pub request_auth: ModelExecutionRequestAuth,
}

/// Cancels an execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OffPeakCancelParams {
    /// The session.
    pub session_id: String,
    /// The execution.
    pub execution_id: String,
    /// Always `"cancel"`.
    pub action: OffPeakCancelAction,
}

tagged_union!(
    /// The type of [`off_peak_control_params_schema`].
    pub enum OffPeakControlParams("action") {
        /// Replace the ticket.
        ReplaceTicket(OffPeakReplaceTicketParams) = "replace_ticket",
        /// Cancel.
        Cancel(OffPeakCancelParams) = "cancel",
    }
);

/// The type of [`off_peak_control_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OffPeakControlResult {
    /// Whether the control was accepted.
    pub accepted: bool,
}

/// Off-peak allows Agent / Bash / SendMessage; the workflow runner and recursive dispatch are
/// not managed by this ticket yet.
pub const OFF_PEAK_EXECUTION_TOOL_DENYLIST: [&str; 6] = [
    "OffPeakCreate",
    "Workflow",
    "CreateWorkflow",
    "AmendWorkflow",
    "ResumeWorkflowRun",
    "EvalWorkflowSnippet",
];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn events_and_notifications_round_trip() {
        let event = json!({"executionId": "e", "offPeakTaskId": "t", "type": "ticket_needed",
            "renewalId": 2, "expiredTicketId": "old"});
        assert!(off_peak_lifecycle_event_schema().safe_parse(&event).success);
        let typed: OffPeakLifecycleEvent = serde_json::from_value(event.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), event);
        let mut notification = event;
        notification["sessionId"] = json!("s");
        assert!(
            off_peak_lifecycle_notification_schema()
                .safe_parse(&notification)
                .success
        );
        let typed: OffPeakLifecycleNotification =
            serde_json::from_value(notification.clone()).expect("typed");
        assert_eq!(
            serde_json::to_value(&typed).expect("serializes"),
            notification
        );
        let control = json!({"sessionId": "s", "executionId": "e", "action": "replace_ticket",
            "renewalId": 1, "ticketId": "t", "requestAuth": {"apiKey": "k"}});
        assert!(
            off_peak_control_params_schema()
                .safe_parse(&control)
                .success
        );
        let mut missing_auth = control;
        missing_auth
            .as_object_mut()
            .expect("object")
            .remove("requestAuth");
        assert!(
            !off_peak_control_params_schema()
                .safe_parse(&missing_auth)
                .success
        );
    }
}
