//! Port of `apps/zcode-cli/packages/core/src/subagent/tool-event-mirror.ts` (186 lines).
//!
//! A subagent's tool and permission events, re-addressed to the parent session: the child's
//! tool call id becomes `tool_subagent_<agentId>_<childId>` (also inside a schedule's
//! dependencies, execution order and parallel groups), and the payload names the agent.
//!
//! Two places where the shape differs from the original, both from the caller lane t12 is
//! written against (R-T12-2): the event's wall clock is the system clock (the original reads
//! `Date.now()` inside `createSessionEvent`), and the optional `Map` of tool names per child
//! tool call is a required `&mut Vec<(child id, tool name)>` (an absent map behaves like an
//! empty one whose writes are dropped, which the caller never needs).

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{
    CreateSessionEventOptions, SessionEvent, SessionEventType, create_session_event,
};
use zc_contracts::interfaces::shared::{SessionId, TurnId};
use zc_rt::clock::SystemClock;

use super::interaction_origin::{
    SubagentInteractionOriginContext, build_subagent_interaction_origin,
};

const SUBAGENT_TOOL_CALL_ID_PREFIX: &str = "tool_subagent";
const SUBAGENT_EVENT_SOURCE: &str = "subagent";

/// `MIRRORED_TOOL_EVENT_TYPES`.
fn is_mirrored_tool_event_type(type_: SessionEventType) -> bool {
    matches!(
        type_,
        SessionEventType::ToolCallScheduled
            | SessionEventType::ToolCallStarted
            | SessionEventType::ToolCallProgress
            | SessionEventType::ToolCallResult
            | SessionEventType::ToolCallError
    )
}

/// `MIRRORED_INTERACTION_EVENT_TYPES`.
fn is_mirrored_interaction_event_type(type_: SessionEventType) -> bool {
    matches!(
        type_,
        SessionEventType::PermissionRequested
            | SessionEventType::PermissionResolved
            | SessionEventType::PermissionDenied
    )
}

/// `SubagentToolEventMirrorContext`: `SubagentInteractionOriginContext` plus `background` and
/// the tool names seen per child tool call id.
#[derive(Debug)]
pub struct MirrorSubagentToolEventContext<'a> {
    /// `agentId`.
    pub agent_id: String,
    /// `agentType`.
    pub agent_type: String,
    /// `background`.
    pub background: bool,
    /// `childSessionId`.
    pub child_session_id: SessionId,
    /// `description`.
    pub description: String,
    /// `parentSessionId`.
    pub parent_session_id: SessionId,
    /// `parentToolCallId?`.
    pub parent_tool_call_id: Option<String>,
    /// `parentTurnId?`.
    pub parent_turn_id: Option<TurnId>,
    /// `toolNameByChildToolCallId`, in insertion order.
    pub tool_name_by_child_tool_call_id: &'a mut Vec<(String, String)>,
}

impl MirrorSubagentToolEventContext<'_> {
    fn origin_context(&self) -> SubagentInteractionOriginContext {
        SubagentInteractionOriginContext {
            agent_id: self.agent_id.clone(),
            agent_type: self.agent_type.clone(),
            child_session_id: self.child_session_id.clone(),
            description: self.description.clone(),
            parent_session_id: self.parent_session_id.clone(),
            parent_tool_call_id: self.parent_tool_call_id.clone(),
            parent_turn_id: self.parent_turn_id.clone(),
        }
    }

    fn tool_name_of(&self, child_tool_call_id: &str) -> Option<String> {
        self.tool_name_by_child_tool_call_id
            .iter()
            .find(|(id, _)| id == child_tool_call_id)
            .map(|(_, name)| name.clone())
    }

    /// `Map.prototype.set`: replaces in place, appends when new.
    fn set_tool_name(&mut self, child_tool_call_id: &str, tool_name: &str) {
        let names = &mut *self.tool_name_by_child_tool_call_id;
        match names.iter_mut().find(|(id, _)| id == child_tool_call_id) {
            Some(entry) => entry.1 = tool_name.to_string(),
            None => names.push((child_tool_call_id.to_string(), tool_name.to_string())),
        }
    }
}

/// `mirrorSubagentToolEvent`.
pub fn mirror_subagent_tool_event(
    event: &SessionEvent,
    context: &mut MirrorSubagentToolEventContext<'_>,
) -> Option<SessionEvent> {
    let interaction = is_mirrored_interaction_event_type(event.type_);
    if !is_mirrored_tool_event_type(event.type_) && !interaction {
        return None;
    }

    let payload = as_record(&event.payload);
    let child_tool_call_id = string_field(&payload, "toolCallId")?;
    let tool_call_id = mirrored_tool_call_id(&context.agent_id, &child_tool_call_id);
    let tool_name =
        string_field(&payload, "toolName").or_else(|| context.tool_name_of(&child_tool_call_id));
    if let Some(tool_name) = tool_name.as_deref().filter(|name| !name.is_empty()) {
        context.set_tool_name(&child_tool_call_id, tool_name);
    }

    if interaction {
        return Some(mirror_interaction(
            event,
            payload,
            tool_call_id,
            tool_name,
            &context.origin_context(),
            context.background,
        ));
    }

    let mut mirrored = payload;
    let schedule_fields = mirror_schedule_fields(&mirrored, &context.agent_id);
    mirrored.insert("toolCallId".to_string(), Value::String(tool_call_id));
    if let Some(tool_name) = tool_name.filter(|name| !name.is_empty()) {
        mirrored.insert("toolName".to_string(), Value::String(tool_name));
    }
    for (key, value) in schedule_fields {
        mirrored.insert(key, value);
    }
    let text = |value: &str| Value::String(value.to_string());
    mirrored.insert("agentId".to_string(), text(&context.agent_id));
    mirrored.insert("agentType".to_string(), text(&context.agent_type));
    if context.background {
        mirrored.insert("background".to_string(), Value::Bool(true));
    }
    mirrored.insert(
        "childSessionId".to_string(),
        text(&context.child_session_id),
    );
    mirrored.insert(
        "childToolCallId".to_string(),
        Value::String(child_tool_call_id),
    );
    mirrored.insert("description".to_string(), text(&context.description));
    insert_defined(
        &mut mirrored,
        "parentToolCallId",
        context.parent_tool_call_id.as_deref(),
    );
    mirrored.insert("source".to_string(), text(SUBAGENT_EVENT_SOURCE));

    Some(create_mirrored_event(
        event,
        &context.parent_session_id,
        context.parent_turn_id.clone(),
        mirrored,
    ))
}

/// `mirrorSubagentInteractionEvent`: mirrors only the interaction events (permission
/// requested, resolved, denied), never tool activity. For child runtimes built outside the
/// runtime object (the dynamic workflow's actors): their tool activity has its own surface,
/// but the confirmation window is built only from the parent session's live projection, so
/// the interaction must come over.
pub fn mirror_subagent_interaction_event(
    event: &SessionEvent,
    context: &SubagentInteractionOriginContext,
) -> Option<SessionEvent> {
    if !is_mirrored_interaction_event_type(event.type_) {
        return None;
    }
    let payload = as_record(&event.payload);
    let child_tool_call_id = string_field(&payload, "toolCallId")?;
    let tool_name = string_field(&payload, "toolName");
    Some(mirror_interaction(
        event,
        payload,
        mirrored_tool_call_id(&context.agent_id, &child_tool_call_id),
        tool_name,
        context,
        false,
    ))
}

/// `mirrorInteraction`: the parent's live projection is the only source of blocking
/// interactions, so a child's permission request or question must reach the parent session.
fn mirror_interaction(
    event: &SessionEvent,
    payload: Map<String, Value>,
    tool_call_id: String,
    tool_name: Option<String>,
    context: &SubagentInteractionOriginContext,
    background: bool,
) -> SessionEvent {
    let mut mirrored = payload;
    mirrored.insert("toolCallId".to_string(), Value::String(tool_call_id));
    if let Some(tool_name) = tool_name.filter(|name| !name.is_empty()) {
        mirrored.insert("toolName".to_string(), Value::String(tool_name));
    }
    mirrored.insert(
        "childSessionId".to_string(),
        Value::String(context.child_session_id.clone()),
    );
    if background {
        mirrored.insert("background".to_string(), Value::Bool(true));
    }
    if event.type_ == SessionEventType::PermissionRequested {
        let origin = build_subagent_interaction_origin(context, event.turn_id.as_deref());
        mirrored.insert(
            "origin".to_string(),
            serde_json::to_value(origin).expect("an interaction origin serializes to JSON"),
        );
    }
    create_mirrored_event(
        event,
        &context.parent_session_id,
        context.parent_turn_id.clone(),
        mirrored,
    )
}

/// `createSessionEvent(event.type, parentSessionId, payload, { traceId, turnId })`.
fn create_mirrored_event(
    event: &SessionEvent,
    parent_session_id: &SessionId,
    parent_turn_id: Option<TurnId>,
    payload: Map<String, Value>,
) -> SessionEvent {
    create_session_event(
        &SystemClock::new(),
        event.type_,
        parent_session_id,
        &Value::Object(payload),
        CreateSessionEventOptions {
            turn_id: parent_turn_id,
            trace_id: Some(event.trace_id.clone()),
            sequence_number: None,
        },
    )
}

/// `mirrorScheduleFields`.
fn mirror_schedule_fields(payload: &Map<String, Value>, agent_id: &str) -> Map<String, Value> {
    let mut fields = Map::new();
    let mirror_ids = |values: &[Value]| -> Value {
        Value::Array(
            values
                .iter()
                .filter_map(Value::as_str)
                .map(|id| Value::String(mirrored_tool_call_id(agent_id, id)))
                .collect(),
        )
    };
    if let Some(Value::Array(dependencies)) = payload.get("dependencies") {
        fields.insert("dependencies".to_string(), mirror_ids(dependencies));
    }

    let schedule = as_record(payload.get("schedule").unwrap_or(&Value::Null));
    if !schedule.is_empty() {
        let execution_order = mirror_ids(array_field(&schedule, "executionOrder"));
        let parallel_groups = Value::Array(
            array_field(&schedule, "parallelGroups")
                .iter()
                .map(|group| match group {
                    Value::Array(group) => mirror_ids(group),
                    other => other.clone(),
                })
                .collect(),
        );
        let mut mirrored = schedule;
        mirrored.insert("executionOrder".to_string(), execution_order);
        mirrored.insert("parallelGroups".to_string(), parallel_groups);
        fields.insert("schedule".to_string(), Value::Object(mirrored));
    }
    fields
}

/// `mirroredToolCallId`.
fn mirrored_tool_call_id(agent_id: &str, child_tool_call_id: &str) -> String {
    format!("{SUBAGENT_TOOL_CALL_ID_PREFIX}_{agent_id}_{child_tool_call_id}")
}

/// `asRecord`: a copy of the object, or an empty one.
fn as_record(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(record) => record.clone(),
        _ => Map::new(),
    }
}

/// `stringField`. The original's callers test the result for truth, so an empty string acts
/// as absent where it matters (`if (!childToolCallId)`, `toolName ? ... : {}`).
fn string_field(record: &Map<String, Value>, key: &str) -> Option<String> {
    match record.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    }
    .filter(|value| key != "toolCallId" || !value.is_empty())
}

/// `arrayField`.
fn array_field<'a>(record: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    match record.get(key) {
        Some(Value::Array(values)) => values,
        _ => &[],
    }
}

/// A spread of `{ key: value }` where `value` may be `undefined`: the undefined value
/// overwrites a payload's own key and JSON then drops it, so the key is removed.
fn insert_defined(record: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    match value {
        Some(value) => {
            record.insert(key.to_string(), Value::String(value.to_string()));
        }
        None => {
            record.shift_remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(type_: SessionEventType, payload: Value, turn_id: Option<&str>) -> SessionEvent {
        SessionEvent {
            id: "e".to_string(),
            session_id: "child".to_string(),
            turn_id: turn_id.map(str::to_string),
            type_,
            timestamp: 1,
            trace_id: "tr-1".to_string(),
            sequence_number: 3,
            payload,
        }
    }

    fn ctx(
        background: bool,
        names: &mut Vec<(String, String)>,
    ) -> MirrorSubagentToolEventContext<'_> {
        MirrorSubagentToolEventContext {
            agent_id: "ag".to_string(),
            agent_type: "explore".to_string(),
            background,
            child_session_id: "child".to_string(),
            description: "Look".to_string(),
            parent_session_id: "parent".to_string(),
            parent_tool_call_id: Some("call-p".to_string()),
            parent_turn_id: Some("turn-p".to_string()),
            tool_name_by_child_tool_call_id: names,
        }
    }

    /// The probe's `strip`: session, turn, type, trace and payload (the payload's key order
    /// is compared through its serialized text).
    fn strip(event: Option<SessionEvent>) -> String {
        match event {
            None => "null".to_string(),
            Some(event) => {
                assert_eq!(event.sequence_number, 0);
                serde_json::to_string(&json!({"sessionId": event.session_id,
                    "turnId": event.turn_id, "type": event.type_, "traceId": event.trace_id,
                    "payload": event.payload}))
                .unwrap()
            }
        }
    }

    // Every expected text is the output of lanes/t8/step16_probe.ts.
    #[test]
    fn tool_events_match_the_original() {
        use SessionEventType as T;
        let mut names = Vec::new();
        let scheduled = ev(
            T::ToolCallScheduled,
            json!({"toolCallId": "c1", "toolName": "Read", "dependencies": ["c0", 3, "c2"],
                "schedule": {"mode": "x", "executionOrder": ["c1", 5, "c0"],
                    "parallelGroups": [["c1", 2], "keep", ["c0"]]},
                "agentId": "old", "background": false, "extra": 1}),
            None,
        );
        assert_eq!(
            strip(mirror_subagent_tool_event(
                &scheduled,
                &mut ctx(true, &mut names)
            )),
            r#"{"sessionId":"parent","turnId":"turn-p","type":"tool_call_scheduled","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c1","toolName":"Read","dependencies":["tool_subagent_ag_c0","tool_subagent_ag_c2"],"schedule":{"mode":"x","executionOrder":["tool_subagent_ag_c1","tool_subagent_ag_c0"],"parallelGroups":[["tool_subagent_ag_c1"],"keep",["tool_subagent_ag_c0"]]},"agentId":"ag","background":true,"extra":1,"agentType":"explore","childSessionId":"child","childToolCallId":"c1","description":"Look","parentToolCallId":"call-p","source":"subagent"}}"#
        );
        assert_eq!(names, [("c1".to_string(), "Read".to_string())]);
        let started = ev(T::ToolCallStarted, json!({"toolCallId": "c1"}), None);
        assert_eq!(
            strip(mirror_subagent_tool_event(
                &started,
                &mut ctx(false, &mut names)
            )),
            r#"{"sessionId":"parent","turnId":"turn-p","type":"tool_call_started","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c1","toolName":"Read","agentId":"ag","agentType":"explore","childSessionId":"child","childToolCallId":"c1","description":"Look","parentToolCallId":"call-p","source":"subagent"}}"#
        );
        let mut fresh = Vec::new();
        let result = ev(
            T::ToolCallResult,
            json!({"toolCallId": "c9", "schedule": {}, "dependencies": "no"}),
            None,
        );
        assert_eq!(
            strip(mirror_subagent_tool_event(
                &result,
                &mut ctx(false, &mut fresh)
            )),
            r#"{"sessionId":"parent","turnId":"turn-p","type":"tool_call_result","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c9","schedule":{},"dependencies":"no","agentId":"ag","agentType":"explore","childSessionId":"child","childToolCallId":"c9","description":"Look","parentToolCallId":"call-p","source":"subagent"}}"#
        );
        for event in [
            ev(T::ToolCallError, json!({"toolName": "x"}), None),
            ev(T::ToolCallError, json!(["a"]), None),
            ev(T::TurnStarted, json!({"toolCallId": "c1"}), None),
        ] {
            assert_eq!(
                strip(mirror_subagent_tool_event(
                    &event,
                    &mut ctx(false, &mut fresh)
                )),
                "null"
            );
        }
    }

    #[test]
    fn interaction_events_match_the_original() {
        use SessionEventType as T;
        let mut names = vec![("c1".to_string(), "Read".to_string())];
        let requested = ev(
            T::PermissionRequested,
            json!({"toolCallId": "c2", "toolName": "Bash", "requestId": "r"}),
            Some("turn-c"),
        );
        assert_eq!(
            strip(mirror_subagent_tool_event(
                &requested,
                &mut ctx(true, &mut names)
            )),
            r#"{"sessionId":"parent","turnId":"turn-p","type":"permission_requested","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c2","toolName":"Bash","requestId":"r","childSessionId":"child","background":true,"origin":{"kind":"subagent","agentId":"ag","agentType":"explore","childSessionId":"child","childTurnId":"turn-c","description":"Look","parentSessionId":"parent","parentToolCallId":"call-p","parentTurnId":"turn-p"}}}"#
        );
        let resolved = ev(
            T::PermissionResolved,
            json!({"toolCallId": "c1", "decision": "allow"}),
            None,
        );
        assert_eq!(
            strip(mirror_subagent_tool_event(
                &resolved,
                &mut ctx(false, &mut names)
            )),
            r#"{"sessionId":"parent","turnId":"turn-p","type":"permission_resolved","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c1","decision":"allow","toolName":"Read","childSessionId":"child"}}"#
        );
        assert_eq!(
            names,
            [
                ("c1".to_string(), "Read".to_string()),
                ("c2".to_string(), "Bash".to_string())
            ]
        );

        let bare = SubagentInteractionOriginContext {
            agent_id: "ag".to_string(),
            agent_type: "explore".to_string(),
            child_session_id: "child".to_string(),
            description: "Look".to_string(),
            parent_session_id: "parent".to_string(),
            parent_tool_call_id: None,
            parent_turn_id: None,
        };
        let request = ev(
            T::PermissionRequested,
            json!({"toolCallId": "c3", "requestId": "r"}),
            None,
        );
        assert_eq!(
            strip(mirror_subagent_interaction_event(&request, &bare)),
            r#"{"sessionId":"parent","turnId":null,"type":"permission_requested","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c3","requestId":"r","childSessionId":"child","origin":{"kind":"subagent","agentId":"ag","agentType":"explore","childSessionId":"child","description":"Look","parentSessionId":"parent"}}}"#
        );
        let full = ctx(true, &mut names).origin_context();
        let tool = ev(T::ToolCallStarted, json!({"toolCallId": "c3"}), None);
        assert_eq!(
            strip(mirror_subagent_interaction_event(&tool, &full)),
            "null"
        );
        // The original's `mirrorSubagentInteractionEvent` never sets `background` (its context
        // type has none), although the probe passed one.
        let denied = ev(
            T::PermissionDenied,
            json!({"toolCallId": "c4", "toolName": "Edit"}),
            None,
        );
        assert_eq!(
            strip(mirror_subagent_interaction_event(&denied, &full)),
            r#"{"sessionId":"parent","turnId":"turn-p","type":"permission_denied","traceId":"tr-1","payload":{"toolCallId":"tool_subagent_ag_c4","toolName":"Edit","childSessionId":"child"}}"#
        );
    }
}
