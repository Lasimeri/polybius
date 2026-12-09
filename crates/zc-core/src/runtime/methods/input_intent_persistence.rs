//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/input-intent-persistence.ts` (73
//! lines): the complete input fact the transcript and the input ledger share, and the group
//! task permission scope.
//!
//! Mapping: the original's `Record<string, unknown>` is a JSON object built in the literal's
//! key order; a spread guarded by a truthy test keeps JavaScript truthiness (an empty array or
//! object is kept, an empty string is not). A thrown `Error` is `RuntimeError::new`.

use serde::Serialize;
use zc_contracts::interfaces::permission_port::{
    PermissionRuleset, PermissionRulesetScope, PermissionRulesetVersion1,
};
use zc_contracts::interfaces::session_port::{AdmittedDelivery, CollaborationMode};
use zc_contracts::interfaces::session_store_port::{SessionStorePort, UpdateSessionInput};
use zc_contracts::interfaces::shared::SessionId;
use zc_json::Maybe;
use zc_json::value::{Map, Value, json};

use crate::runtime::deps::TurnInputIntentMetadata;
use crate::runtime::types::RuntimeError;

/// The dispatch state of a persisted input (`"queued" | "drained"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputDispatchState {
    /// `"queued"`
    Queued,
    /// `"drained"`
    Drained,
}

impl InputDispatchState {
    /// The literal.
    pub fn as_str(self) -> &'static str {
        match self {
            InputDispatchState::Queued => "queued",
            InputDispatchState::Drained => "drained",
        }
    }
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("contract values serialize to JSON")
}

/// Assembles the runtime's protocol-neutral arguments into the complete input fact the
/// transcript and the ledger share.
///
/// Saving the text and a set of metadata separately would make the recovering side infer
/// delivery, steer and dispatch again, and the live projection and the cold snapshot could end
/// in different states. It is fixed once at the admission / drain boundary; later consumers
/// only read it and never guess again.
pub fn build_persisted_conversation_input_intent(
    text: &str,
    intent: Option<&TurnInputIntentMetadata>,
    dispatch_state: InputDispatchState,
) -> Option<Map<String, Value>> {
    let intent = intent?;
    let fallback_reason_code = intent
        .fallback_reason_code
        .as_deref()
        .filter(|code| !code.is_empty());

    let steer = if let Some(reason_code) = fallback_reason_code {
        json!({ "state": "fellBack", "reasonCode": reason_code })
    } else if intent.admitted_delivery == AdmittedDelivery::Guide {
        json!({
            "state": if dispatch_state == InputDispatchState::Drained {
                "guided"
            } else {
                "steering"
            }
        })
    } else {
        json!({ "state": "notRequested" })
    };

    let mut record = Map::new();
    if let Some(input_origin) = &intent.input_origin {
        record.insert("inputOrigin".to_string(), to_json(input_origin));
    }
    if let Some(conversation_quotes) = &intent.conversation_quotes {
        record.insert(
            "conversationQuotes".to_string(),
            to_json(conversation_quotes),
        );
    }
    if let Some(bot_group_source) = &intent.bot_group_source {
        record.insert("botGroupSource".to_string(), to_json(bot_group_source));
    }
    record.insert(
        "sourceCommandId".to_string(),
        Value::String(intent.source_command_id.clone()),
    );
    record.insert(
        "queueItemId".to_string(),
        Value::String(intent.queue_item_id.clone()),
    );
    record.insert(
        "clientId".to_string(),
        Value::String(intent.client_id.clone()),
    );
    record.insert("kind".to_string(), to_json(&intent.kind));
    // A goal's message text can be the `/goal ...` display text; the admission already holds
    // the canonical objective the runtime parsed, and persistence must prefer it so that live
    // and cold are equivalent.
    record.insert(
        "text".to_string(),
        Value::String(intent.text.clone().unwrap_or_else(|| text.to_string())),
    );
    record.insert(
        "attachments".to_string(),
        intent
            .attachment_refs
            .as_ref()
            .map_or_else(|| Value::Array(Vec::new()), to_json),
    );
    if let Some(model_selection) = &intent.model_selection {
        record.insert("modelSelection".to_string(), to_json(model_selection));
    }
    if let Some(mode) = &intent.mode {
        record.insert("mode".to_string(), to_json(mode));
    }
    if let Some(plan_enabled) = intent.plan_enabled {
        record.insert("planEnabled".to_string(), Value::Bool(plan_enabled));
    }
    if let Some(shared_context_refs) = &intent.shared_context_refs {
        record.insert(
            "sharedContextRefs".to_string(),
            to_json(shared_context_refs),
        );
    }
    let mut delivery = Map::new();
    delivery.insert("requested".to_string(), to_json(&intent.requested_delivery));
    delivery.insert("admitted".to_string(), to_json(&intent.admitted_delivery));
    if let Some(reason_code) = fallback_reason_code {
        delivery.insert(
            "fallbackReasonCode".to_string(),
            Value::String(reason_code.to_string()),
        );
    }
    record.insert("delivery".to_string(), Value::Object(delivery));
    let mut order = Map::new();
    order.insert("admissionSeq".to_string(), json!(intent.admission_seq));
    if let Some(queue_position) = intent.queue_position {
        order.insert("queuePosition".to_string(), json!(queue_position));
    }
    record.insert("order".to_string(), Value::Object(order));
    record.insert("steer".to_string(), steer);
    record.insert(
        "dispatch".to_string(),
        json!({ "state": dispatch_state.as_str() }),
    );
    record.insert("admittedAt".to_string(), json!(intent.admitted_at));
    if let Some(highspeed) = &intent.highspeed {
        record.insert("highspeed".to_string(), to_json(highspeed));
    }
    if let Some(provenance) = &intent.provenance {
        record.insert("provenance".to_string(), to_json(provenance));
    }
    if let Some(source) = &intent.source {
        record.insert("source".to_string(), to_json(source));
    }
    Some(record)
}

/// Tightens a group task's authorization before tools run; ordinary text cannot change this
/// trusted metadata mark.
pub fn ensure_group_task_permission_scope(
    store: Option<&dyn SessionStorePort>,
    session_id: &SessionId,
    intent: Option<&TurnInputIntentMetadata>,
) -> Result<(), RuntimeError> {
    if intent.is_none_or(|intent| intent.bot_group_source.is_none()) {
        return Ok(());
    }
    let Some(store) = store else {
        return Err(RuntimeError::new(
            "Group task permission scope requires persistence",
        ));
    };
    let Some(session) = store.get_session(session_id)? else {
        return Err(RuntimeError::new(
            "Group task permission scope requires a persisted session",
        ));
    };
    if session
        .permission
        .as_ref()
        .is_some_and(|permission| permission.scope == Some(PermissionRulesetScope::Session))
    {
        return Ok(());
    }
    store.update_session(&UpdateSessionInput {
        id: session_id.clone(),
        permission: Maybe::Value(PermissionRuleset {
            version: Some(PermissionRulesetVersion1),
            scope: Some(PermissionRulesetScope::Session),
            mode: Some(CollaborationMode::Build),
            ..PermissionRuleset::default()
        }),
        ..UpdateSessionInput::default()
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent(value: Value) -> TurnInputIntentMetadata {
        serde_json::from_value(value).expect("the intent fixture parses")
    }

    /// Pinned by `lanes/t5/part2_probe.ts` (section `intent`): the original's records, compared
    /// as serialized strings (key order is visible in the ledger).
    #[test]
    fn the_persisted_input_intent_is_the_originals() {
        assert!(
            build_persisted_conversation_input_intent("hi", None, InputDispatchState::Queued)
                .is_none()
        );
        let minimal = intent(json!({
            "sourceCommandId": "cmd_1",
            "queueItemId": "q_1",
            "clientId": "client_1",
            "kind": "sendText",
            "admissionSeq": 3,
            "admittedAt": 1000,
            "requestedDelivery": "queue",
            "admittedDelivery": "queue"
        }));
        let cases = [
            (&minimal, InputDispatchState::Queued, INTENT_MINIMAL_QUEUED),
            (
                &minimal,
                InputDispatchState::Drained,
                INTENT_MINIMAL_DRAINED,
            ),
        ];
        for (intent, state, expected) in cases {
            let record = build_persisted_conversation_input_intent("hi", Some(intent), state)
                .expect("an intent gives a record");
            assert_eq!(
                serde_json::to_string(&record).expect("record serializes"),
                expected
            );
        }
        let guided = intent(json!({
            "sourceCommandId": "cmd_2",
            "queueItemId": "q_2",
            "clientId": "client_2",
            "kind": "sendText",
            "text": "canonical",
            "admissionSeq": 4,
            "admittedAt": 2000,
            "requestedDelivery": "guide",
            "admittedDelivery": "guide",
            "queuePosition": 0,
            "planEnabled": false,
            "attachmentRefs": []
        }));
        for (state, expected) in [
            (InputDispatchState::Queued, INTENT_GUIDED_QUEUED),
            (InputDispatchState::Drained, INTENT_GUIDED_DRAINED),
        ] {
            let record = build_persisted_conversation_input_intent("shown", Some(&guided), state)
                .expect("an intent gives a record");
            assert_eq!(
                serde_json::to_string(&record).expect("record serializes"),
                expected
            );
        }
        let fell_back = intent(json!({
            "sourceCommandId": "cmd_3",
            "queueItemId": "q_3",
            "clientId": "client_3",
            "kind": "sendText",
            "admissionSeq": 5,
            "admittedAt": 3000,
            "requestedDelivery": "guide",
            "admittedDelivery": "queue",
            "fallbackReasonCode": "turn_not_steerable"
        }));
        let record = build_persisted_conversation_input_intent(
            "x",
            Some(&fell_back),
            InputDispatchState::Queued,
        )
        .expect("an intent gives a record");
        assert_eq!(
            serde_json::to_string(&record).expect("record serializes"),
            INTENT_FELL_BACK
        );
    }

    const INTENT_MINIMAL_QUEUED: &str = r#"{"sourceCommandId":"cmd_1","queueItemId":"q_1","clientId":"client_1","kind":"sendText","text":"hi","attachments":[],"delivery":{"requested":"queue","admitted":"queue"},"order":{"admissionSeq":3},"steer":{"state":"notRequested"},"dispatch":{"state":"queued"},"admittedAt":1000}"#;
    const INTENT_MINIMAL_DRAINED: &str = r#"{"sourceCommandId":"cmd_1","queueItemId":"q_1","clientId":"client_1","kind":"sendText","text":"hi","attachments":[],"delivery":{"requested":"queue","admitted":"queue"},"order":{"admissionSeq":3},"steer":{"state":"notRequested"},"dispatch":{"state":"drained"},"admittedAt":1000}"#;
    const INTENT_GUIDED_QUEUED: &str = r#"{"sourceCommandId":"cmd_2","queueItemId":"q_2","clientId":"client_2","kind":"sendText","text":"canonical","attachments":[],"planEnabled":false,"delivery":{"requested":"guide","admitted":"guide"},"order":{"admissionSeq":4,"queuePosition":0},"steer":{"state":"steering"},"dispatch":{"state":"queued"},"admittedAt":2000}"#;
    const INTENT_GUIDED_DRAINED: &str = r#"{"sourceCommandId":"cmd_2","queueItemId":"q_2","clientId":"client_2","kind":"sendText","text":"canonical","attachments":[],"planEnabled":false,"delivery":{"requested":"guide","admitted":"guide"},"order":{"admissionSeq":4,"queuePosition":0},"steer":{"state":"guided"},"dispatch":{"state":"drained"},"admittedAt":2000}"#;
    const INTENT_FELL_BACK: &str = r#"{"sourceCommandId":"cmd_3","queueItemId":"q_3","clientId":"client_3","kind":"sendText","text":"x","attachments":[],"delivery":{"requested":"guide","admitted":"queue","fallbackReasonCode":"turn_not_steerable"},"order":{"admissionSeq":5},"steer":{"state":"fellBack","reasonCode":"turn_not_steerable"},"dispatch":{"state":"queued"},"admittedAt":3000}"#;
}
