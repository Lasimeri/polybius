//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/codecs.ts`: rows of the
//! session tables to the contracts shapes.
//!
//! Differences from the TypeScript:
//! - The TypeScript casts the decoded JSON (`as MessageInfo`); here the object is built with the
//!   same spreads (same key order, as a JSON object) and then deserialized into the contracts
//!   type, so a row whose JSON does not have the stored shape is a `TypeError` instead of a value
//!   of the wrong shape.
//! - `last_outcome` and `title_source` values outside their vocabularies decode as absent and
//!   `"first_input"` (the TypeScript passes an unknown outcome string through).
//! - `partCreatedAt` reads the part's JSON form, so every variant answers exactly like the
//!   TypeScript property reads.

use serde_json::{Map, Value};
use zc_contracts::interfaces::permission_port::PermissionRuleset;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{
    EntryTime, FileDiff, MessageInfo, MessagePart, SESSION_ENTRY_MODEL_SELECTION,
    SESSION_TASK_TYPES, SESSION_TITLE_SOURCES, SessionEntryInfo, SessionInfo, SessionLastOutcome,
    SessionRevert, SessionTaskType, SessionTime, SessionTitleSource,
};
use zc_contracts::model::model::parse_model_selection_value;
use zc_contracts::tools::todo::TodoItem;

use super::errors::StorageError;
use super::json::{decode_json, parse_json};
use super::rows::{MessageRow, PartRow, SessionEntryRow, SessionRow, TodoRow};

/// Whether a value is a [`CollaborationMode`] name.
pub fn is_collaboration_mode(value: &Value) -> bool {
    matches!(
        value.as_str(),
        Some("plan" | "build" | "edit" | "yolo" | "guarded" | "auto")
    )
}

/// The collaboration mode a name stands for.
pub fn collaboration_mode(value: &Value) -> Option<CollaborationMode> {
    if !is_collaboration_mode(value) {
        return None;
    }
    serde_json::from_value(value.clone()).ok()
}

fn decode_session_task_type(value: &str) -> SessionTaskType {
    if SESSION_TASK_TYPES.contains(&value) {
        serde_json::from_value(Value::from(value)).unwrap_or(SessionTaskType::Interactive)
    } else {
        SessionTaskType::Interactive
    }
}

fn decode_session_title_source(value: Option<&str>) -> SessionTitleSource {
    match value {
        Some(value) if SESSION_TITLE_SOURCES.contains(&value) => {
            serde_json::from_value(Value::from(value)).unwrap_or(SessionTitleSource::FirstInput)
        }
        _ => SessionTitleSource::FirstInput,
    }
}

fn non_empty(value: &Option<String>) -> Option<String> {
    value.as_ref().filter(|value| !value.is_empty()).cloned()
}

/// A `session` row as a [`SessionInfo`].
pub fn decode_session_row(row: &SessionRow) -> Result<SessionInfo, StorageError> {
    Ok(SessionInfo {
        id: row.id.clone(),
        project_id: row.project_id.clone(),
        workspace_id: non_empty(&row.workspace_id),
        parent_id: non_empty(&row.parent_id),
        trace_id: non_empty(&row.trace_id),
        task_type: decode_session_task_type(&row.task_type),
        slug: row.slug.clone(),
        directory: row.directory.clone(),
        path: row.path.clone(),
        title: row.title.clone(),
        last_outcome: row.last_outcome.as_ref().and_then(|outcome| {
            serde_json::from_value::<SessionLastOutcome>(Value::from(outcome.as_str())).ok()
        }),
        title_source: Some(decode_session_title_source(row.title_source.as_deref())),
        title_message_id: non_empty(&row.title_message_id),
        version: row.version.clone(),
        share_url: row.share_url.clone(),
        summary_additions: row.summary_additions,
        summary_deletions: row.summary_deletions,
        summary_files: row.summary_files,
        summary_diffs: decode_json::<Vec<FileDiff>>(row.summary_diffs.as_deref())?,
        revert: decode_json::<SessionRevert>(row.revert.as_deref())?,
        permission: decode_json::<PermissionRuleset>(row.permission.as_deref())?,
        time: SessionTime {
            created: row.time_created,
            updated: row.time_updated,
            title_updated: row.time_title_updated,
            compacting: row.time_compacting,
            deleted: row.time_deleted,
        },
    })
}

fn decoded<T: serde::de::DeserializeOwned>(what: &str, value: Value) -> Result<T, StorageError> {
    serde_json::from_value(value).map_err(|error| StorageError::Error {
        name: "TypeError".to_string(),
        message: format!("stored {what} does not decode: {error}"),
    })
}

/// `{ ...object, key: value }`: an existing key keeps its place.
fn assign(object: &mut Map<String, Value>, key: &str, value: Value) {
    object.insert(key.to_string(), value);
}

/// A `message` row as a [`MessageInfo`].
pub fn decode_message_row(row: &MessageRow) -> Result<MessageInfo, StorageError> {
    let mut message = decode_stored_message(parse_json(&row.data)?);
    assign(&mut message, "id", Value::from(row.id.clone()));
    assign(
        &mut message,
        "sessionID",
        Value::from(row.session_id.clone()),
    );
    decoded("message", Value::Object(message))
}

/// The object `decodeStoredMessage` builds from a stored `data` value (before `id` and
/// `sessionID` are assigned).
pub(crate) fn decode_stored_message(value: Value) -> Map<String, Value> {
    let Value::Object(mut message) = value else {
        return Map::new();
    };
    match message.get("role").and_then(Value::as_str) {
        Some("user") => {
            message.shift_remove("model");
            let raw_selection = message
                .shift_remove("modelSelection")
                .unwrap_or(Value::Null);
            // A migration that could not determine the identity may leave null; a rollback may
            // drop the field. A broken configuration must not block reading the whole message:
            // only the new structure is validated, nothing is checked for eligibility or read
            // back from old snapshots, and the disk content stays unchanged.
            if let Some(selection) = parse_model_selection_value(&raw_selection)
                && let Ok(selection) = serde_json::to_value(selection)
            {
                message.insert("modelSelection".to_string(), selection);
            }
            message
        }
        Some("assistant") => {
            message.shift_remove("providerID");
            message.shift_remove("modelID");
            message.shift_remove("variant");
            message
        }
        _ => message,
    }
}

/// A `part` row as a [`MessagePart`].
pub fn decode_part_row(row: &PartRow) -> Result<MessagePart, StorageError> {
    let mut part = decode_stored_part(parse_json(&row.data)?);
    assign(&mut part, "id", Value::from(row.id.clone()));
    assign(&mut part, "sessionID", Value::from(row.session_id.clone()));
    assign(&mut part, "messageID", Value::from(row.message_id.clone()));
    decoded("part", Value::Object(part))
}

/// The object `decodeStoredPart` builds from a stored `data` value (before the ids are
/// assigned).
pub(crate) fn decode_stored_part(value: Value) -> Map<String, Value> {
    let Value::Object(mut part) = value else {
        return Map::new();
    };
    let type_ = part.get("type").and_then(Value::as_str).map(str::to_string);
    if type_.as_deref() == Some("timeline")
        && part.get("timelineType").and_then(Value::as_str) == Some("model_change")
    {
        part.shift_remove("fromModel");
        part.shift_remove("toModel");
        let from_model_selection = part.shift_remove("fromModelSelection");
        let to_model_selection = part.shift_remove("toModelSelection");
        if let Some(from_model) = decode_timeline_selection(from_model_selection.as_ref()) {
            part.insert("fromModel".to_string(), from_model);
        }
        if let Some(to_model) = decode_timeline_selection(to_model_selection.as_ref()) {
            part.insert("toModel".to_string(), to_model);
        }
        return part;
    }
    if type_.as_deref() == Some("subtask") {
        part.shift_remove("model");
        let model_selection = part.shift_remove("modelSelection").unwrap_or(Value::Null);
        if let Some(model) = parse_model_selection_value(&model_selection)
            && let Ok(model) = serde_json::to_value(model)
        {
            part.insert("model".to_string(), model);
        }
        return part;
    }
    part
}

fn decode_timeline_selection(value: Option<&Value>) -> Option<Value> {
    let Some(Value::Object(object)) = value else {
        return None;
    };
    // The label is only timeline display information, not part of the strict Selection; a
    // legitimate labelled history must not be dropped.
    let mut raw_selection = object.clone();
    let label = raw_selection.shift_remove("label");
    let selection = parse_model_selection_value(&Value::Object(raw_selection))?;
    let Ok(Value::Object(mut selection)) = serde_json::to_value(selection) else {
        return None;
    };
    if let Some(Value::String(label)) = label {
        selection.insert("label".to_string(), Value::String(label));
    }
    Some(Value::Object(selection))
}

/// A `session_entry` row as a [`SessionEntryInfo`].
pub fn decode_session_entry_row(row: &SessionEntryRow) -> Result<SessionEntryInfo, StorageError> {
    let raw_data = parse_json(&row.data)?;
    Ok(SessionEntryInfo {
        id: row.id.clone(),
        session_id: row.session_id.clone(),
        type_: row.type_.clone(),
        touch_session: None,
        time: EntryTime {
            created: row.time_created,
            updated: row.time_updated,
        },
        data: if row.type_ == SESSION_ENTRY_MODEL_SELECTION {
            decode_stored_session_model_selection(raw_data)
        } else {
            raw_data
        },
    })
}

fn decode_stored_session_model_selection(value: Value) -> Value {
    // The old flat fields only belong to the upgrade entry. A new member that is empty or
    // invalid must not be filled from an old snapshot. The unwrapping happens at the storage
    // boundary; core / bootstrap / fork only consume the port's current logical Selection.
    let Value::Object(object) = value else {
        return Value::Null;
    };
    let selection = object.get("modelSelection").cloned().unwrap_or(Value::Null);
    parse_model_selection_value(&selection)
        .and_then(|parsed| serde_json::to_value(parsed).ok())
        .unwrap_or(selection)
}

/// A `todo` row as a [`TodoItem`].
pub fn decode_todo_row(row: &TodoRow) -> Result<TodoItem, StorageError> {
    let mut object = Map::new();
    object.insert("content".to_string(), Value::from(row.content.clone()));
    object.insert("status".to_string(), Value::from(row.status.clone()));
    object.insert("priority".to_string(), Value::from(row.priority.clone()));
    decoded("todo", Value::Object(object))
}

/// The creation time a part is stored with: its own start time where it has one, otherwise
/// `fallback`.
pub fn part_created_at(part: &MessagePart, fallback: i64) -> i64 {
    let Ok(value) = serde_json::to_value(part) else {
        return fallback;
    };
    let at = |path: &[&str]| zc_json::value::get_path(&value, path).and_then(Value::as_i64);
    match value.get("type").and_then(Value::as_str) {
        Some("text" | "reasoning" | "compaction" | "timeline") => {
            at(&["time", "start"]).unwrap_or(fallback)
        }
        Some("tool") => {
            match zc_json::value::get_path(&value, &["state", "status"]).and_then(Value::as_str) {
                Some("running" | "completed" | "error") => {
                    at(&["state", "time", "start"]).unwrap_or(fallback)
                }
                _ => fallback,
            }
        }
        Some("retry") => at(&["time", "created"]).unwrap_or(fallback),
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message_row(data: &str) -> MessageRow {
        MessageRow {
            id: "msg_1".into(),
            session_id: "ses_1".into(),
            sequence: Some(0),
            time_created: 1,
            time_updated: 1,
            data: data.into(),
        }
    }

    #[test]
    fn user_message_drops_the_legacy_model_and_keeps_a_valid_selection() {
        let row = message_row(
            r#"{"role":"user","time":{"created":1},"agent":"build","model":{"providerID":"p","modelID":"m"},"modelSelection":{"providerId":"p","modelId":"m"}}"#,
        );
        let info = decode_message_row(&row).expect("decodes");
        let value = serde_json::to_value(&info).expect("serializes");
        assert!(value.get("model").is_none());
        assert_eq!(value["modelSelection"]["providerId"], "p");
        assert_eq!(value["id"], "msg_1");
    }

    #[test]
    fn invalid_selection_is_dropped_not_fatal() {
        let row = message_row(
            r#"{"role":"user","time":{"created":1},"agent":"build","modelSelection":null}"#,
        );
        let value = serde_json::to_value(decode_message_row(&row).expect("decodes")).expect("ser");
        assert!(value.get("modelSelection").is_none());
    }

    #[test]
    fn entry_model_selection_is_unwrapped() {
        let row = SessionEntryRow {
            id: "e".into(),
            session_id: "s".into(),
            type_: SESSION_ENTRY_MODEL_SELECTION.into(),
            time_created: 1,
            time_updated: 2,
            data: r#"{"modelSelection":{"providerId":"p","modelId":"m"},"providerId":"old"}"#
                .into(),
        };
        let entry = decode_session_entry_row(&row).expect("decodes");
        assert_eq!(
            entry.data,
            serde_json::json!({"providerId":"p","modelId":"m"})
        );
        let broken = SessionEntryRow {
            data: r#"{"modelSelection":{"x":1}}"#.into(),
            ..row
        };
        assert_eq!(
            decode_session_entry_row(&broken).expect("decodes").data,
            serde_json::json!({"x":1})
        );
    }

    #[test]
    fn timeline_selection_keeps_its_label() {
        let selection = decode_timeline_selection(Some(
            &serde_json::json!({"label":"GLM","providerId":"p","modelId":"m"}),
        ));
        assert_eq!(
            selection,
            Some(serde_json::json!({"providerId":"p","modelId":"m","label":"GLM"}))
        );
        assert_eq!(
            decode_timeline_selection(Some(&serde_json::json!({"label":"x"}))),
            None
        );
    }

    #[test]
    fn collaboration_modes() {
        assert!(is_collaboration_mode(&Value::from("guarded")));
        assert!(!is_collaboration_mode(&Value::from("other")));
        assert_eq!(
            collaboration_mode(&Value::from("yolo")),
            Some(CollaborationMode::Yolo)
        );
    }

    // Ported from tests/session-store-model-selection-codec.test.ts. The TypeScript decodes
    // partial rows by casting; the object-level transformation (`decode_stored_*`) is what
    // those cases check, so they run against it.

    fn entry(data: Value) -> SessionEntryInfo {
        decode_session_entry_row(&SessionEntryRow {
            id: "entry".into(),
            session_id: "session-1".into(),
            type_: SESSION_ENTRY_MODEL_SELECTION.into(),
            time_created: 1,
            time_updated: 1,
            data: data.to_string(),
        })
        .expect("decodes")
    }

    #[test]
    fn timeline_selection_is_not_filled_from_the_old_identity() {
        let part = decode_stored_part(serde_json::json!({
            "type": "timeline", "timelineType": "model_change", "display": "separator",
            "toModel": {"providerID": "old-provider", "modelID": "old-model", "variant": "high"},
            "toModelSelection": {"providerId": "current"}
        }));
        assert!(!part.contains_key("toModel"));
        assert!(!Value::Object(part).to_string().contains("old-provider"));
        let kept = decode_stored_part(serde_json::json!({
            "type": "timeline", "timelineType": "model_change",
            "toModelSelection": {"providerId": "removed-provider", "modelId": "removed-model", "label": "\u{5386}\u{53f2}"}
        }));
        assert_eq!(
            kept["toModel"],
            serde_json::json!({"providerId": "removed-provider", "modelId": "removed-model", "label": "\u{5386}\u{53f2}"})
        );
        let upgraded = decode_stored_part(serde_json::json!({
            "type": "timeline", "timelineType": "model_change", "display": "separator",
            "fromModel": {"providerID": "provider-a", "modelID": "model-a", "variant": "low"},
            "toModel": {"providerID": "provider-b", "modelID": "model-b", "variant": "high", "label": "Model B"}
        }));
        assert_eq!(upgraded["type"], "timeline");
        assert!(!upgraded.contains_key("fromModel") && !upgraded.contains_key("toModel"));
    }

    #[test]
    fn incomplete_user_selections_do_not_read_back_the_old_model() {
        let cases = [
            Value::Null,
            serde_json::json!({}),
            serde_json::json!({"providerId": "new-provider"}),
        ];
        for model_selection in cases {
            let message = decode_stored_message(serde_json::json!({
                "role": "user", "modelSelection": model_selection,
                "model": {"providerID": "old-provider", "modelID": "old-model", "variant": "high"}
            }));
            assert!(!message.contains_key("model") && !message.contains_key("modelSelection"));
            assert!(!Value::Object(message).to_string().contains("old-provider"));
        }
    }

    #[test]
    fn invalid_subtask_selections_keep_the_body() {
        let cases = [
            None,
            Some(Value::Null),
            Some(serde_json::json!({})),
            Some(serde_json::json!({"providerId": "p"})),
            Some(
                serde_json::json!({"providerId": "p", "modelId": "m", "options": {"reasoningLevel": 3}}),
            ),
        ];
        for model_selection in cases {
            let mut data = serde_json::json!({"type": "subtask", "prompt": "keep", "description": "d", "agent": "worker"});
            if let (Some(selection), Value::Object(object)) = (model_selection, &mut data) {
                object.insert("modelSelection".into(), selection);
            }
            let part = decode_stored_part(data);
            assert_eq!(part["prompt"], "keep");
            assert!(!part.contains_key("model"));
        }
    }

    #[test]
    fn assistant_identity_is_not_filled_from_old_fields() {
        let message = decode_stored_message(serde_json::json!({
            "role": "assistant", "providerId": "", "modelId": "current",
            "providerID": "old-provider", "modelID": "old-model", "variant": "high"
        }));
        assert!(!message.contains_key("providerID") && !message.contains_key("variant"));
        let row = MessageRow {
            id: "message-2".into(),
            session_id: "session-1".into(),
            sequence: Some(1),
            time_created: 1,
            time_updated: 1,
            data: serde_json::json!({
                "role": "assistant", "time": {"created": 2}, "parentID": "message-1",
                "providerID": "provider-a", "modelID": "model-a", "variant": "high", "mode": "build",
                "agent": "zcode-agent", "path": {"cwd": "/workspace", "root": "/workspace"}, "cost": 0,
                "tokens": {"input": 0, "output": 0, "reasoning": 0, "cache": {"read": 0, "write": 0}}
            })
            .to_string(),
        };
        let value = serde_json::to_value(decode_message_row(&row).expect("decodes")).expect("ser");
        for key in ["providerId", "modelId", "providerID", "modelID", "variant"] {
            assert!(value.get(key).is_none(), "{key}");
        }
        assert_eq!(value["parentID"], "message-1");
    }

    #[test]
    fn entry_options_win_over_thought_level() {
        let cases = [
            serde_json::json!({}),
            serde_json::json!({"reasoningLevel": "low"}),
            serde_json::json!({"reasoningLevel": 3}),
        ];
        for options in cases {
            let decoded = entry(serde_json::json!({
                "providerId": "legacy-provider", "modelId": "legacy-model",
                "modelSelection": {"providerId": "provider-a", "modelId": "model-a", "options": options},
                "thoughtLevel": "high"
            }));
            assert!(decoded.data.get("thoughtLevel").is_none());
            assert_eq!(decoded.data["providerId"], "provider-a");
            assert_eq!(decoded.data["options"], options);
        }
        let legacy = entry(
            serde_json::json!({"providerId": "provider-a", "modelId": "model-a", "thoughtLevel": "high"}),
        );
        assert_eq!(
            legacy.data,
            Value::Null,
            "undefined: the flat legacy fields are not imported"
        );
    }
}
