//! Port of `packages/shared/src/zcode-protocol-v4/input-intent.ts`: the self-contained input
//! facts after CLI admission. Queue / guide / runtime / transcript may only carry the same
//! intent; no layer may rebuild its fields.
//!
//! Differences from the TypeScript: the types of the exported schemas are written out
//! (`ConversationInputDelivery`, `ConversationInputOrder`, `ConversationInputSteer`,
//! `ConversationInputDispatch`, `ConversationInputIntent`, with named enums for their inline
//! `z.enum`s); the source union is a serde enum tagged by `kind`.

use serde::{Deserialize, Serialize};
use zc_schema::schema::{Schema, array, boolean, enum_, literal, number, object, string};

use crate::bots::{BotGroupInputSource, bot_group_input_source_schema};
use crate::conversation_selection::{ConversationSelectionText, conversation_quotes_schema};
use crate::highspeed::{HighspeedMessageMeta, highspeed_message_meta_schema};
use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::zcode_protocol_v4::attachment_ref::{AttachmentRef, attachment_ref_schema};
use crate::zcode_protocol_v4::core::timestamp_schema;
use crate::zcode_protocol_v4::shared_context_ref::{SharedContextRef, shared_context_ref_schema};
use crate::zcode_protocol_v4::submission::{SubmissionMode, submission_mode_schema};
use crate::zcode_task_types_core::ZCodeInputOrigin;

/// The structured source of a user input: a plugin UI sends it on the user's behalf through
/// `ui/message`, and after persisting the card shows "from plugin X". Absent means the user typed
/// it.
fn plugin_ui_input_source_schema() -> Schema {
    object([
        ("kind", literal("pluginUi")),
        ("pluginId", string().min(1)),
        ("toolCallId", string().min(1)),
    ])
    .strict()
}

/// The source of an input (`conversationInputSourceSchema`).
pub fn conversation_input_source_schema() -> Schema {
    zc_schema::discriminated_union(
        "kind",
        vec![
            plugin_ui_input_source_schema(),
            object([
                ("kind", literal("genUi")),
                ("path", string().min(1).max(4096)),
                ("title", string().max(250).optional()),
            ])
            .strict(),
        ],
    )
}

/// The type inferred from [`conversation_input_source_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum ConversationInputSource {
    /// Sent by a plugin UI.
    #[serde(rename = "pluginUi")]
    PluginUi {
        /// The plugin.
        plugin_id: String,
        /// The tool call that rendered the UI.
        tool_call_id: String,
    },
    /// Sent by a generated UI.
    #[serde(rename = "genUi")]
    GenUi {
        /// The path of the generated UI.
        path: String,
        /// Its title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
}

/// How an input was delivered (`conversationInputDeliverySchema`).
pub fn conversation_input_delivery_schema() -> Schema {
    object([
        ("requested", enum_(&["auto", "startNow", "queue", "guide"])),
        ("admitted", enum_(&["startNow", "queue", "guide"])),
        ("fallbackReasonCode", string().optional()),
    ])
    .strict()
}

/// The delivery an input requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationInputRequestedDelivery {
    /// Let the CLI decide.
    Auto,
    /// Start now.
    StartNow,
    /// Queue.
    Queue,
    /// Guide the running turn.
    Guide,
}

/// The delivery the CLI admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationInputAdmittedDelivery {
    /// Start now.
    StartNow,
    /// Queue.
    Queue,
    /// Guide the running turn.
    Guide,
}

/// The type inferred from [`conversation_input_delivery_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInputDelivery {
    /// Requested.
    pub requested: ConversationInputRequestedDelivery,
    /// Admitted.
    pub admitted: ConversationInputAdmittedDelivery,
    /// Why the admitted delivery differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason_code: Option<String>,
}

/// The order of an input (`conversationInputOrderSchema`).
pub fn conversation_input_order_schema() -> Schema {
    object([
        ("admissionSeq", number().int().nonnegative()),
        ("queuePosition", number().int().nonnegative().optional()),
    ])
    .strict()
}

/// The type inferred from [`conversation_input_order_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInputOrder {
    /// The admission sequence.
    pub admission_seq: u64,
    /// The position in the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<u64>,
}

/// The steer state of an input (`conversationInputSteerSchema`).
pub fn conversation_input_steer_schema() -> Schema {
    object([
        (
            "state",
            enum_(&[
                "notRequested",
                "submitting",
                "steering",
                "guided",
                "fellBack",
            ]),
        ),
        ("reasonCode", string().optional()),
    ])
    .strict()
}

/// The steer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationInputSteerState {
    /// No steer requested.
    NotRequested,
    /// Submitting.
    Submitting,
    /// Steering.
    Steering,
    /// Guided.
    Guided,
    /// Fell back.
    FellBack,
}

/// The type inferred from [`conversation_input_steer_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInputSteer {
    /// The state.
    pub state: ConversationInputSteerState,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

/// The dispatch state of an input (`conversationInputDispatchSchema`).
pub fn conversation_input_dispatch_schema() -> Schema {
    object([
        (
            "state",
            enum_(&["admitted", "queued", "reserved", "promoting", "drained"]),
        ),
        ("reservationId", string().optional()),
    ])
    .strict()
}

/// The dispatch state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationInputDispatchState {
    /// Admitted.
    Admitted,
    /// Queued.
    Queued,
    /// Reserved.
    Reserved,
    /// Promoting.
    Promoting,
    /// Drained.
    Drained,
}

/// The type inferred from [`conversation_input_dispatch_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInputDispatch {
    /// The state.
    pub state: ConversationInputDispatchState,
    /// The reservation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_id: Option<String>,
}

/// The kind of an input intent. compact is a queueable maintenance intent; consuming it goes
/// through the compact lifecycle and is not projected as a user row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationInputKind {
    /// Send text.
    SendText,
    /// Send a goal command.
    SendGoalCommand,
    /// Compact.
    Compact,
}

/// The provenance of an input intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInputProvenance {
    /// The source command.
    pub source_command_id: String,
    /// The queue item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_item_id: Option<String>,
    /// The client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

/// The input intent (`conversationInputIntentSchema`).
pub fn conversation_input_intent_schema() -> Schema {
    object([
        ("inputOrigin", enum_(&["desktop", "mobile"]).optional()),
        ("botGroupSource", bot_group_input_source_schema().optional()),
        (
            "conversationQuotes",
            conversation_quotes_schema().optional(),
        ),
        ("sourceCommandId", string().min(1)),
        ("queueItemId", string().min(1)),
        ("clientId", string().min(1)),
        ("kind", enum_(&["sendText", "sendGoalCommand", "compact"])),
        ("text", string()),
        (
            "attachments",
            array(attachment_ref_schema()).default_(serde_json::json!([])),
        ),
        ("modelSelection", model_selection_schema().optional()),
        ("mode", submission_mode_schema().optional()),
        ("planEnabled", boolean().optional()),
        (
            "sharedContextRefs",
            array(shared_context_ref_schema()).max(1).optional(),
        ),
        ("delivery", conversation_input_delivery_schema()),
        ("order", conversation_input_order_schema()),
        ("steer", conversation_input_steer_schema()),
        ("dispatch", conversation_input_dispatch_schema()),
        ("admittedAt", timestamp_schema()),
        ("highspeed", highspeed_message_meta_schema().optional()),
        (
            "provenance",
            object([
                ("sourceCommandId", string().min(1)),
                ("queueItemId", string().min(1).optional()),
                ("clientId", string().min(1).optional()),
            ])
            .strict()
            .optional(),
        ),
        ("source", conversation_input_source_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`conversation_input_intent_schema`] (`ConversationInputIntent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInputIntent {
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_origin: Option<ZCodeInputOrigin>,
    /// The bot group source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_group_source: Option<BotGroupInputSource>,
    /// The quoted conversation selections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_quotes: Option<Vec<ConversationSelectionText>>,
    /// The source command.
    pub source_command_id: String,
    /// The queue item.
    pub queue_item_id: String,
    /// The client.
    pub client_id: String,
    /// The kind.
    pub kind: ConversationInputKind,
    /// The text.
    pub text: String,
    /// The attachments (defaults to empty).
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    /// Optional only for hydrating old snapshots; a new admission must fill the complete
    /// Submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The submission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SubmissionMode>,
    /// Plan mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// Shared context references (at most one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context_refs: Option<Vec<SharedContextRef>>,
    /// The delivery.
    pub delivery: ConversationInputDelivery,
    /// The order.
    pub order: ConversationInputOrder,
    /// The steer state.
    pub steer: ConversationInputSteer,
    /// The dispatch state.
    pub dispatch: ConversationInputDispatch,
    /// When it was admitted.
    pub admitted_at: i64,
    /// The highspeed meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed: Option<HighspeedMessageMeta>,
    /// The provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<ConversationInputProvenance>,
    /// The structured source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ConversationInputSource>,
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn intent() -> Value {
        json!({
            "sourceCommandId": "c1",
            "queueItemId": "q1",
            "clientId": "k",
            "kind": "sendText",
            "text": "hello",
            "delivery": {"requested": "auto", "admitted": "startNow"},
            "order": {"admissionSeq": 0},
            "steer": {"state": "notRequested"},
            "dispatch": {"state": "admitted"},
            "admittedAt": 10,
            "source": {"kind": "genUi", "path": "/ui", "title": "t"}
        })
    }

    #[test]
    fn attachments_default_to_empty() {
        let parsed = conversation_input_intent_schema()
            .parse(&intent())
            .expect("the intent is valid");
        assert_eq!(parsed["attachments"], json!([]));
        let typed: ConversationInputIntent =
            zc_schema::typed::from_value(parsed.clone()).expect("the intent deserializes");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(parsed));
        assert!(matches!(
            typed.source,
            Some(ConversationInputSource::GenUi { .. })
        ));
    }

    #[test]
    fn the_intent_is_strict() {
        let mut extra = intent();
        extra["unknown"] = json!(1);
        assert!(conversation_input_intent_schema().parse(&extra).is_err());
        let mut plugin = intent();
        plugin["source"] = json!({"kind": "pluginUi", "pluginId": "p", "toolCallId": "t"});
        assert!(conversation_input_intent_schema().parse(&plugin).is_ok());
        plugin["source"]["extra"] = json!(true);
        assert!(conversation_input_intent_schema().parse(&plugin).is_err());
    }

    /// The `baseIntent` of test/zcodeProtocolV4CommandQuery.test.ts.
    pub(crate) fn base_intent() -> Value {
        json!({
            "sourceCommandId": "cmd-input-1", "queueItemId": "queue-1", "clientId": "client-a",
            "kind": "sendText", "text": "原文",
            "delivery": {"requested": "guide", "admitted": "queue"},
            "order": {"admissionSeq": 3, "queuePosition": 1},
            "steer": {"state": "fellBack", "reasonCode": "guide.attachmentsUnsupported"},
            "dispatch": {"state": "queued"}, "admittedAt": 1000
        })
    }

    // From test/zcodeProtocolV4CommandQuery.test.ts (authoritative input intent).
    #[test]
    fn authoritative_intent_defaults_and_strictness() {
        let schema = conversation_input_intent_schema();
        let mut expected = base_intent();
        expected["attachments"] = json!([]);
        assert_eq!(schema.parse(&base_intent()).expect("valid"), expected);
        let mut with_attachment = base_intent();
        with_attachment["attachments"] = json!([{"ref": "artifact:1", "fileName": "note.txt",
            "mime": "text/plain", "bytes": 4}]);
        with_attachment["dispatch"] = json!({"state": "reserved",
            "reservationId": "reservation-1"});
        let parsed = schema.parse(&with_attachment).expect("valid");
        assert_eq!(parsed["attachments"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            parsed["dispatch"],
            json!({"state": "reserved", "reservationId": "reservation-1"})
        );
        let mut extra = base_intent();
        extra["unknownField"] = json!(true);
        assert!(!schema.safe_parse(&extra).success);
        let mut order = base_intent();
        order["order"] = json!({"admissionSeq": -1});
        assert!(!schema.safe_parse(&order).success);
    }
}
