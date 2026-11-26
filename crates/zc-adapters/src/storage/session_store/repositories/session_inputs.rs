//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/session-inputs.ts`:
//! the `session_input` ledger.
//!
//! Semantics: admitted (accepted) -> promoted (persisted to the transcript in the same
//! transaction as the user message and parts) / cancelled / discarded / failed. Atomic promotion
//! is a hard requirement: it closes the orphan window of "queue consumed but no user message in
//! the transcript" (the old drain had no transaction across stores).
//!
//! Payload edits run on the JSON object form, so the stored text keeps the key order the
//! TypeScript spreads give. A stored payload whose `text` is not a string decodes as `{ text:
//! "" }` (the typed payload cannot carry another type there). `Date.now()` is the `clock`
//! parameter.

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, SessionEntryInfo, SessionInputDelivery, SessionInputPayload,
    SessionInputRecord, SessionInputStatus, SessionInputUpdate, SettledSessionInputStatus,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_rt::Clock;

use super::super::errors::StorageError;
use super::super::json::encode_json;
use super::super::rows::{Row, SqliteDb, sql_params};
use super::messages::{messages as read_messages, save_message, save_part};
use super::session_entries;

/// A `session_input` row.
struct SessionInputRow {
    id: String,
    session_id: String,
    kind: String,
    delivery: String,
    payload: String,
    admitted_sequence: i64,
    promoted_sequence: Option<i64>,
    promoted_message_id: Option<String>,
    status: String,
    status_reason: Option<String>,
    time_created: i64,
    time_updated: i64,
}

impl SessionInputRow {
    fn from_row(row: &Row) -> Result<SessionInputRow, StorageError> {
        Ok(SessionInputRow {
            id: row.text("id")?,
            session_id: row.text("session_id")?,
            kind: row.text("kind")?,
            delivery: row.text("delivery")?,
            payload: row.text("payload")?,
            admitted_sequence: row.int("admitted_sequence")?,
            promoted_sequence: row.opt_int("promoted_sequence")?,
            promoted_message_id: row.opt_text("promoted_message_id")?,
            status: row.text("status")?,
            status_reason: row.opt_text("status_reason")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

fn wire<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

fn to_object<T: serde::Serialize>(value: &T) -> Result<Map<String, Value>, StorageError> {
    match serde_json::to_value(value).map_err(|error| StorageError::json(&error))? {
        Value::Object(object) => Ok(object),
        _ => Ok(Map::new()),
    }
}

/// Admission: records the input durably; idempotent per id.
pub fn save_session_input(
    db: &SqliteDb,
    id: &str,
    session_id: &SessionId,
    kind: &str,
    delivery: SessionInputDelivery,
    payload: &SessionInputPayload,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let now = clock.wall_ms();
    // admitted_sequence grows monotonically in the session's ledger; re-entering the same id
    // corrects the pre-admission with the runtime's actual kind/delivery/payload while keeping
    // the original order and status (idempotent).
    let payload =
        encode_json(&Value::Object(to_object(payload)?)).unwrap_or_else(|| "{}".to_string());
    db.run(
        r#"
      insert into session_input (
        id, session_id, kind, delivery, payload,
        admitted_sequence, status, time_created, time_updated
      )
      values (
        ?, ?, ?, ?, ?,
        (
          select coalesce(max(admitted_sequence), -1) + 1
          from session_input
          where session_id = ?
        ),
        'admitted', ?, ?
      )
      on conflict(id) do update set
        kind = excluded.kind,
        delivery = excluded.delivery,
        payload = excluded.payload,
        time_updated = excluded.time_updated
      "#,
        &sql_params![
            id,
            session_id,
            kind,
            wire(&delivery),
            payload,
            session_id,
            now,
            now
        ],
    )?;
    Ok(())
}

/// `{ text: "", ...parsed }` of a stored payload; `{ text: "" }` for anything but an object.
fn decode_payload(raw: &str) -> Map<String, Value> {
    let mut payload = Map::new();
    payload.insert("text".to_string(), Value::from(""));
    if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(raw) {
        for (key, value) in parsed {
            payload.insert(key, value);
        }
    }
    payload
}

fn patch_object(value: &Value, patch: &SessionInputUpdate) -> Result<Value, StorageError> {
    let Value::Object(current) = value else {
        return Ok(value.clone());
    };
    let intent = patch.intent.as_ref().map(to_object).transpose()?;
    let intent_queue_position = intent
        .as_ref()
        .and_then(|intent| intent.get("queuePosition"))
        .cloned();
    let mut result = current.clone();
    if let Some(text) = &patch.text {
        result.insert("text".to_string(), Value::from(text.clone()));
    }
    if patch.queue_position.is_some() || intent_queue_position.is_some() {
        let queue_position = patch
            .queue_position
            .map(Value::from)
            .or(intent_queue_position)
            .unwrap_or(Value::Null);
        let mut order = match current.get("order") {
            Some(Value::Object(order)) => order.clone(),
            _ => Map::new(),
        };
        order.insert("queuePosition".to_string(), queue_position);
        result.insert("order".to_string(), Value::Object(order));
    }
    if let Some(intent) = &intent {
        let fallback_reason_code = intent
            .get("fallbackReasonCode")
            .filter(|code| code.as_str().is_some_and(|code| !code.is_empty()))
            .cloned();
        let mut delivery = Map::new();
        delivery.insert(
            "requested".to_string(),
            intent
                .get("requestedDelivery")
                .cloned()
                .unwrap_or(Value::Null),
        );
        delivery.insert(
            "admitted".to_string(),
            intent
                .get("admittedDelivery")
                .cloned()
                .unwrap_or(Value::Null),
        );
        if let Some(code) = &fallback_reason_code {
            delivery.insert("fallbackReasonCode".to_string(), code.clone());
        }
        result.insert("delivery".to_string(), Value::Object(delivery));
        if let Some(code) = fallback_reason_code {
            let mut steer = Map::new();
            steer.insert("state".to_string(), Value::from("fellBack"));
            steer.insert("reasonCode".to_string(), code);
            result.insert("steer".to_string(), Value::Object(steer));
        }
    }
    Ok(Value::Object(result))
}

/// Queue edits and reordering also update the durable intent, so a CLI restart does not
/// restore an old payload.
pub fn update_session_inputs(
    db: &SqliteDb,
    session_id: &SessionId,
    updates: &[SessionInputUpdate],
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    if updates.is_empty() {
        return Ok(());
    }
    db.immediate(|| {
        let now = clock.wall_ms();
        for update in updates {
            let Some(row) = db.get(
                "select delivery, payload from session_input where id = ? and session_id = ? and status = 'admitted'",
                &sql_params![&update.id, session_id],
            )?
            else {
                continue;
            };
            let mut payload = decode_payload(&row.text("payload")?);
            if let Some(text) = &update.text {
                payload.insert("text".to_string(), Value::from(text.clone()));
            }
            if let Some(intent) = payload.get("conversationInputIntent").cloned() {
                payload.insert("conversationInputIntent".to_string(), patch_object(&intent, update)?);
            }
            // Compatible with the current runtime metadata; the authoritative format of new
            // writes is still conversationInputIntent.
            if let Some(intent) = &update.intent {
                payload.insert("intent".to_string(), Value::Object(to_object(intent)?));
            } else if let (Some(queue_position), Some(Value::Object(intent))) =
                (update.queue_position, payload.get("intent").cloned())
            {
                let mut intent = intent;
                intent.insert("queuePosition".to_string(), Value::from(queue_position));
                payload.insert("intent".to_string(), Value::Object(intent));
            }
            let delivery = match update.delivery {
                Some(delivery) => wire(&delivery),
                None => row.text("delivery")?,
            };
            db.run(
                "update session_input set delivery = ?, payload = ?, time_updated = ? where id = ? and session_id = ? and status = 'admitted'",
                &sql_params![
                    delivery,
                    encode_json(&Value::Object(payload)).unwrap_or_else(|| "{}".to_string()),
                    now,
                    &update.id,
                    session_id,
                ],
            )?;
        }
        Ok(())
    })
}

/// Promotion: the user message, its parts and the ledger's promoted state in one transaction.
pub fn promote_session_input(
    db: &SqliteDb,
    id: &str,
    session_id: &SessionId,
    message: &MessageInfo,
    parts: &[MessagePart],
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let now = clock.wall_ms();
    db.immediate(|| {
        save_message(db, message, None, clock)?;
        for part in parts {
            save_part(db, part, None, clock)?;
        }
        let message_value = Value::Object(to_object(message)?);
        let refs = match message_value.get("metadata") {
            Some(Value::Object(metadata)) => match metadata.get("inputIntent") {
                Some(Value::Object(intent)) => intent.get("sharedContextRefs").cloned(),
                _ => None,
            },
            _ => None,
        };
        if let Some(Value::Array(refs)) = refs {
            for reference in &refs {
                let Value::Object(reference) = reference else {
                    continue;
                };
                if reference.get("kind").and_then(Value::as_str) != Some("shared_context_import") {
                    continue;
                }
                let Some(context_id) = reference.get("context_id").and_then(Value::as_str) else {
                    continue;
                };
                attach_shared_context(db, session_id, message.id(), context_id, now, clock)?;
            }
        }
        db.run(
            r#"
        update session_input
        set status = 'promoted',
            promoted_message_id = ?,
            promoted_sequence = (
              select coalesce(max(promoted_sequence), -1) + 1
              from session_input
              where session_id = ?
            ),
            time_updated = ?
        where id = ? and session_id = ?
        "#,
            &sql_params![message.id(), session_id, now, id, session_id],
        )?;
        Ok(())
    })
}

/// Marks a shared context import attached to `message_id` and flags its context message.
fn attach_shared_context(
    db: &SqliteDb,
    session_id: &SessionId,
    message_id: &str,
    context_id: &str,
    now: i64,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let entry = session_entries::session_entries(db, session_id, Some("v4/shared_context_import"))?
        .into_iter()
        .find(|candidate| {
            candidate
                .data
                .as_object()
                .and_then(|data| data.get("contextId"))
                .and_then(Value::as_str)
                == Some(context_id)
        });
    let Some(entry) = entry else {
        return Err(StorageError::error("shared context import is missing"));
    };
    let mut data = entry.data.as_object().cloned().unwrap_or_default();
    let status = match data.get("status") {
        Some(Value::String(status)) => status.clone(),
        Some(other) => zc_json::stringify::to_string(other),
        None => "undefined".to_string(),
    };
    if status != "pending" && status != "reserved" {
        return Err(StorageError::error(
            "shared context import is no longer attachable",
        ));
    }
    data.insert("status".to_string(), Value::from("attached"));
    data.insert("attachedMessageId".to_string(), Value::from(message_id));
    session_entries::save_session_entry(
        db,
        &SessionEntryInfo {
            time: zc_contracts::interfaces::session_store_port::EntryTime {
                created: entry.time.created,
                updated: now,
            },
            data: Value::Object(data),
            ..entry
        },
    )?;
    let context_message = read_messages(db, session_id)?
        .into_iter()
        .find(|candidate| {
            let Ok(Value::Object(info)) = serde_json::to_value(&candidate.info) else {
                return false;
            };
            info.get("metadata")
                .and_then(|metadata| metadata.get("contextId"))
                .and_then(Value::as_str)
                == Some(context_id)
        });
    if let Some(context_message) = context_message {
        let mut info = to_object(&context_message.info)?;
        let mut metadata = match info.get("metadata") {
            Some(Value::Object(metadata)) => metadata.clone(),
            _ => Map::new(),
        };
        metadata.insert("sharedContextStatus".to_string(), Value::from("attached"));
        info.insert("metadata".to_string(), Value::Object(metadata));
        let info: MessageInfo = serde_json::from_value(Value::Object(info))
            .map_err(|error| StorageError::json(&error))?;
        save_message(db, &info, None, clock)?;
    }
    Ok(())
}

/// Non-atomic promotion mark (the message was persisted elsewhere).
pub fn mark_session_input_promoted(
    db: &SqliteDb,
    id: &str,
    session_id: &SessionId,
    promoted_message_id: &str,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    db.run(
        r#"
      update session_input
      set status = 'promoted',
          promoted_message_id = ?,
          promoted_sequence = (
            select coalesce(max(promoted_sequence), -1) + 1
            from session_input
            where session_id = ?
          ),
          time_updated = ?
      where id = ? and session_id = ? and status = 'admitted'
      "#,
        &sql_params![
            promoted_message_id,
            session_id,
            clock.wall_ms(),
            id,
            session_id
        ],
    )?;
    Ok(())
}

/// Terminal settlement of a still admitted record.
pub fn settle_session_input(
    db: &SqliteDb,
    id: &str,
    session_id: &SessionId,
    status: SettledSessionInputStatus,
    reason: Option<&str>,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    // Only records not yet terminal are settled: a late discard after promotion must not move
    // the state back.
    db.run(
        r#"
      update session_input
      set status = ?, status_reason = ?, time_updated = ?
      where id = ? and session_id = ? and status = 'admitted'
      "#,
        &sql_params![wire(&status), reason, clock.wall_ms(), id, session_id],
    )?;
    Ok(())
}

/// The ledger of a session (optionally of one status) in admission order.
pub fn list_session_inputs(
    db: &SqliteDb,
    session_id: &SessionId,
    status: Option<SessionInputStatus>,
) -> Result<Vec<SessionInputRecord>, StorageError> {
    let rows = match status {
        Some(status) => db.all(
            r#"
            select * from session_input
            where session_id = ? and status = ?
            order by admitted_sequence
            "#,
            &sql_params![session_id, wire(&status)],
        )?,
        None => db.all(
            r#"
            select * from session_input
            where session_id = ?
            order by admitted_sequence
            "#,
            &sql_params![session_id],
        )?,
    };
    rows.iter()
        .map(|row| decode_session_input_row(&SessionInputRow::from_row(row)?))
        .collect()
}

/// One ledger record by id.
pub fn get_session_input_by_id(
    db: &SqliteDb,
    id: &str,
) -> Result<Option<SessionInputRecord>, StorageError> {
    let row = db.get("select * from session_input where id = ?", &sql_params![id])?;
    row.map(|row| decode_session_input_row(&SessionInputRow::from_row(&row)?))
        .transpose()
}

fn decode_session_input_row(row: &SessionInputRow) -> Result<SessionInputRecord, StorageError> {
    let payload: SessionInputPayload =
        serde_json::from_value(Value::Object(decode_payload(&row.payload))).unwrap_or_else(|_| {
            SessionInputPayload {
                text: String::new(),
                extra: Map::new(),
            }
        });
    let delivery = match row.delivery.as_str() {
        "startNow" => SessionInputDelivery::StartNow,
        "guide" => SessionInputDelivery::Guide,
        _ => SessionInputDelivery::Queue,
    };
    let status = match row.status.as_str() {
        "promoted" => SessionInputStatus::Promoted,
        "cancelled" => SessionInputStatus::Cancelled,
        "discarded" => SessionInputStatus::Discarded,
        "failed" => SessionInputStatus::Failed,
        _ => SessionInputStatus::Admitted,
    };
    let mut record = serde_json::Map::new();
    record.insert("id".to_string(), Value::from(row.id.clone()));
    record.insert("sessionID".to_string(), Value::from(row.session_id.clone()));
    record.insert("kind".to_string(), Value::from(row.kind.clone()));
    record.insert(
        "delivery".to_string(),
        serde_json::to_value(delivery).map_err(|e| StorageError::json(&e))?,
    );
    record.insert(
        "payload".to_string(),
        serde_json::to_value(&payload).map_err(|e| StorageError::json(&e))?,
    );
    record.insert(
        "admittedSequence".to_string(),
        Value::from(row.admitted_sequence),
    );
    if let Some(promoted_sequence) = row.promoted_sequence {
        record.insert(
            "promotedSequence".to_string(),
            Value::from(promoted_sequence),
        );
    }
    if let Some(promoted_message_id) = &row.promoted_message_id {
        record.insert(
            "promotedMessageID".to_string(),
            Value::from(promoted_message_id.clone()),
        );
    }
    record.insert(
        "status".to_string(),
        serde_json::to_value(status).map_err(|e| StorageError::json(&e))?,
    );
    if let Some(status_reason) = &row.status_reason {
        record.insert(
            "statusReason".to_string(),
            Value::from(status_reason.clone()),
        );
    }
    let mut time = Map::new();
    time.insert("created".to_string(), Value::from(row.time_created));
    time.insert("updated".to_string(), Value::from(row.time_updated));
    record.insert("time".to_string(), Value::Object(time));
    serde_json::from_value(Value::Object(record)).map_err(|error| StorageError::Error {
        name: "TypeError".to_string(),
        message: format!("stored session input does not decode: {error}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_decodes_with_text_first() {
        let payload = decode_payload(r#"{"order":{"queuePosition":1},"text":"hi"}"#);
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(payload)),
            r#"{"text":"hi","order":{"queuePosition":1}}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(decode_payload("[1]"))),
            r#"{"text":""}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(decode_payload("{"))),
            r#"{"text":""}"#
        );
    }

    #[test]
    fn patch_object_moves_the_queue_position_into_order() {
        let update = SessionInputUpdate {
            delivery: None,
            id: "q".into(),
            intent: None,
            text: Some("new".into()),
            queue_position: Some(3),
        };
        let patched = patch_object(&serde_json::json!({"text":"old","order":{"a":1}}), &update)
            .expect("patches");
        assert_eq!(
            zc_json::stringify::to_string(&patched),
            r#"{"text":"new","order":{"a":1,"queuePosition":3}}"#
        );
        assert_eq!(
            patch_object(&Value::from(1), &update).expect("ok"),
            Value::from(1)
        );
    }
}
