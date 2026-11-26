//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/messages.ts`:
//! the `message` and `part` tables.
//!
//! The rest-destructuring and spreads of the TypeScript (`const { id, sessionID, ...data } =
//! input`, `{ ...data, model }`) run on the JSON object form of the contracts value, so the
//! stored `data` text has the key order `JSON.stringify` gives the same object (keys the
//! TypeScript would set to `undefined` are left out, as `JSON.stringify` drops them).
//! `Date.now()` is the `clock` parameter.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::{
    CopyFrom, MessageInfo, MessagePart, MessageWithParts,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, SessionId};
use zc_rt::Clock;

use super::super::codecs::{decode_message_row, decode_part_row, part_created_at};
use super::super::errors::StorageError;
use super::super::json::{encode_json, parse_json};
use super::super::rows::{MessageRow, PartRow, SqliteDb, sql_params};
use super::sessions::touch_session;

/// Restores only the old snapshot fields, never merges the whole JSON: a recursive merge would
/// leave cleared metadata / options behind.
fn preserve_legacy_members(table: &str, keys: &[&str]) -> String {
    keys.iter().fold("excluded.data".to_string(), |sql, key| {
        format!(
            "(select case when json_type({table}.data, '$.{key}') is not null\n      then json_set(previous.data, '$.{key}', json_extract({table}.data, '$.{key}')) else previous.data end\n      from (select {sql} as data) as previous)"
        )
    })
}

static MESSAGE_DATA_UPDATE: LazyLock<String> = LazyLock::new(|| {
    preserve_legacy_members("message", &["model", "providerID", "modelID", "variant"])
});
static PART_DATA_UPDATE: LazyLock<String> =
    LazyLock::new(|| preserve_legacy_members("part", &["fromModel", "toModel", "model"]));

const MESSAGE_LEGACY_KEYS: [&str; 4] = ["model", "providerID", "modelID", "variant"];
const PART_LEGACY_KEYS: [&str; 3] = ["fromModel", "toModel", "model"];

fn object_of<T: serde::Serialize>(value: &T) -> Result<Map<String, Value>, StorageError> {
    match serde_json::to_value(value).map_err(|error| StorageError::json(&error))? {
        Value::Object(object) => Ok(object),
        _ => Err(StorageError::Error {
            name: "TypeError".to_string(),
            message: "a stored record must be a JSON object".to_string(),
        }),
    }
}

fn path_i64(value: &Map<String, Value>, first: &str, second: &str) -> Option<i64> {
    value
        .get(first)
        .and_then(|inner| inner.get(second))
        .and_then(Value::as_i64)
}

// The sequence rule of on-conflict: saving again in the same scope keeps the existing sequence
// exactly, NULL included. coalesce(existing, excluded) would move a NULL history row
// (migration gap / old binary) to the tail (excluded = max+1) on any re-save; the second save
// after an assistant completes is enough to trigger it and the timeline drifts. NULLs are
// repaired by the 0015 backfill. Only a move across scopes (an id conflict with another
// session/message, only in import upserts) takes the new scope's tail from excluded.

/// The `data` object `saveMessage` stores for a message's JSON form: `const { id, sessionID,
/// ...data } = input`, and for a user message `{ ...data, model }`.
pub(crate) fn message_storage_data(mut data: Map<String, Value>) -> Map<String, Value> {
    data.shift_remove("id");
    data.shift_remove("sessionID");
    // The frozen old protocol mapper reads user.model unconditionally; without the whole object
    // even the text cannot be opened. Only the required object is written; an old row's
    // original model survives through the conflict update / copy logic, and the new reader does
    // not use it.
    if data.get("role").and_then(Value::as_str) == Some("user") {
        let mut model = Map::new();
        if let Some(Value::Object(selection)) = data.get("modelSelection") {
            if let Some(provider_id) = selection.get("providerId") {
                model.insert("providerID".to_string(), provider_id.clone());
            }
            if let Some(model_id) = selection.get("modelId") {
                model.insert("modelID".to_string(), model_id.clone());
            }
            let level = selection
                .get("options")
                .and_then(|options| options.get("reasoningLevel"))
                .filter(|level| level.as_str().is_some_and(|level| !level.is_empty()));
            if let Some(level) = level {
                model.insert("variant".to_string(), level.clone());
            }
        }
        data.insert("model".to_string(), Value::Object(model));
    }
    data
}

/// Inserts or updates a message (`copy_from`: the record whose legacy snapshot members are
/// carried over).
pub fn save_message(
    db: &SqliteDb,
    input: &MessageInfo,
    copy_from: Option<&CopyFrom>,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let data = message_storage_data(object_of(input)?);
    let id = input.id().clone();
    let session_id = input.session_id().clone();
    let role = input.role();
    let time_created = input.created();
    let time_updated = if role == "assistant" {
        path_i64(&object_of(input)?, "time", "completed").unwrap_or_else(|| clock.wall_ms())
    } else {
        time_created
    };

    let stored = copy_legacy_members(db, "message", data, copy_from)?;
    db.run(
        &format!(
            r#"
      insert into message (id, session_id, time_created, time_updated, data, sequence)
      values (
        ?,
        ?,
        ?,
        ?,
        ?,
        (
          select coalesce(max(sequence), -1) + 1
          from message
          where session_id = ?
        )
      )
      on conflict(id) do update set
        session_id = excluded.session_id,
        time_updated = excluded.time_updated,
        -- 旧字段是回滚快照，不能因新版 Reader 隐藏了它们而在普通更新时丢掉。
        data = case when message.session_id = excluded.session_id then {} else excluded.data end,
        sequence = case
          when message.session_id = excluded.session_id then message.sequence
          else excluded.sequence
        end
      "#,
            *MESSAGE_DATA_UPDATE
        ),
        &sql_params![
            &id,
            &session_id,
            time_created,
            time_updated,
            encode_json(&Value::Object(stored)),
            &session_id,
        ],
    )?;
    touch_session(db, &session_id, time_updated)
}

/// Deletes a message (its parts cascade).
pub fn remove_message(
    db: &SqliteDb,
    session_id: &SessionId,
    message_id: &MessageId,
) -> Result<(), StorageError> {
    db.run(
        "delete from message where id = ? and session_id = ?",
        &sql_params![message_id, session_id],
    )?;
    Ok(())
}

/// Inserts or updates a part (`copy_from`: the record whose legacy snapshot members are carried
/// over).
pub fn save_part(
    db: &SqliteDb,
    input: &MessagePart,
    copy_from: Option<&CopyFrom>,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let (id, session_id, message_id) = {
        let (id, session_id, message_id) = input.ids();
        (id.clone(), session_id.clone(), message_id.clone())
    };
    let stored_data = part_storage_data(object_of(input)?);
    let now = clock.wall_ms();

    let stored = copy_legacy_members(db, "part", stored_data, copy_from)?;
    save_part_row(
        db,
        &id,
        &message_id,
        &session_id,
        part_created_at(input, now),
        now,
        stored,
    )
}

/// The `data` object `savePart` stores for a part's JSON form: `const { id, sessionID,
/// messageID, ...data } = input` with the legacy members of model-change timelines and subtasks.
pub(crate) fn part_storage_data(mut data: Map<String, Value>) -> Map<String, Value> {
    data.shift_remove("id");
    data.shift_remove("sessionID");
    data.shift_remove("messageID");
    let type_ = data.get("type").and_then(Value::as_str).map(str::to_string);
    if type_.as_deref() == Some("timeline")
        && data.get("timelineType").and_then(Value::as_str) == Some("model_change")
    {
        let mut part = data;
        let from_model = part.shift_remove("fromModel");
        let to_model = part.shift_remove("toModel");
        // The frozen old reader reads toModel.providerID directly; only this one required object
        // gets a minimal compatible write. The current reader does not read it; updating the
        // same old row keeps the original snapshot in SQL, with no continuous back-sync.
        let mut old_to_model = Map::new();
        if let Some(Value::Object(to)) = &to_model {
            if let Some(provider_id) = to.get("providerId") {
                old_to_model.insert("providerID".to_string(), provider_id.clone());
            }
            if let Some(model_id) = to.get("modelId") {
                old_to_model.insert("modelID".to_string(), model_id.clone());
            }
            let level = to
                .get("options")
                .and_then(|options| options.get("reasoningLevel"))
                .filter(|level| level.as_str().is_some_and(|level| !level.is_empty()));
            if let Some(level) = level {
                old_to_model.insert("variant".to_string(), level.clone());
            }
            if let Some(label) = to.get("label") {
                old_to_model.insert("label".to_string(), label.clone());
            }
        }
        part.insert("toModel".to_string(), Value::Object(old_to_model));
        if let Some(from_model) = from_model {
            part.insert("fromModelSelection".to_string(), from_model);
        }
        if let Some(to_model) = to_model {
            part.insert("toModelSelection".to_string(), to_model);
        }
        part
    } else if type_.as_deref() == Some("subtask") {
        let mut part = data;
        let model = part.shift_remove("model");
        if let Some(model) = model {
            part.insert("modelSelection".to_string(), model);
        }
        part
    } else {
        data
    }
}

fn save_part_row(
    db: &SqliteDb,
    id: &str,
    message_id: &str,
    session_id: &str,
    time_created: i64,
    now: i64,
    stored: Map<String, Value>,
) -> Result<(), StorageError> {
    db.run(
        &format!(
            r#"
      insert into part (id, message_id, session_id, time_created, time_updated, data, sequence)
      values (
        ?,
        ?,
        ?,
        ?,
        ?,
        ?,
        (
          select coalesce(max(sequence), -1) + 1
          from part
          where message_id = ?
        )
      )
      on conflict(id) do update set
        message_id = excluded.message_id,
        session_id = excluded.session_id,
        time_updated = excluded.time_updated,
        data = case when part.message_id = excluded.message_id and part.session_id = excluded.session_id
          then {} else excluded.data end,
        sequence = case
          when part.message_id = excluded.message_id and part.session_id = excluded.session_id
            then part.sequence
          else excluded.sequence
        end
      "#,
            *PART_DATA_UPDATE
        ),
        &sql_params![
            id,
            message_id,
            session_id,
            time_created,
            now,
            encode_json(&Value::Object(stored)),
            message_id,
        ],
    )?;
    touch_session(db, &session_id.to_string(), now)
}

fn copy_legacy_members(
    db: &SqliteDb,
    table: &str,
    data: Map<String, Value>,
    source: Option<&CopyFrom>,
) -> Result<Map<String, Value>, StorageError> {
    let Some(source) = source else {
        return Ok(data);
    };
    // A copy only carries the stored snapshot; the runtime never reads old fields and must not
    // rebuild old values from the current selection.
    let row = db.get(
        &format!("SELECT data FROM {table} WHERE id=? AND session_id=?"),
        &sql_params![&source.id, &source.session_id],
    )?;
    let Some(row) = row else {
        return Err(StorageError::error(format!(
            "Storage copy source missing: {table}/{}",
            source.id
        )));
    };
    let original = match parse_json(&row.text("data")?)? {
        Value::Object(original) => original,
        _ => Map::new(),
    };
    let mut result = data;
    let keys: &[&str] = if table == "message" {
        &MESSAGE_LEGACY_KEYS
    } else {
        &PART_LEGACY_KEYS
    };
    for key in keys {
        if let Some(value) = original.get(*key) {
            result.insert((*key).to_string(), value.clone());
        }
    }
    Ok(result)
}

/// Deletes a part.
pub fn remove_part(
    db: &SqliteDb,
    session_id: &SessionId,
    message_id: &MessageId,
    part_id: &PartId,
) -> Result<(), StorageError> {
    db.run(
        "delete from part where id = ? and message_id = ? and session_id = ?",
        &sql_params![part_id, message_id, session_id],
    )?;
    Ok(())
}

/// Every message of a session with its parts, in timeline order.
pub fn messages(
    db: &SqliteDb,
    session_id: &SessionId,
) -> Result<Vec<MessageWithParts>, StorageError> {
    let message_rows = db.all(
        r#"
      select * from message
      where session_id = ?
      order by sequence is null, sequence, time_created, rowid
      "#,
        &sql_params![session_id],
    )?;

    let part_rows = db.all(
        r#"
      select * from part
      where session_id = ?
      order by message_id, sequence is null, sequence, time_created, id
      "#,
        &sql_params![session_id],
    )?;
    let mut parts_by_message: HashMap<String, Vec<MessagePart>> = HashMap::new();

    for row in &part_rows {
        let row = PartRow::from_row(row)?;
        let part = decode_part_row(&row)?;
        parts_by_message
            .entry(row.message_id)
            .or_default()
            .push(part);
    }

    message_rows
        .iter()
        .map(|row| {
            let row = MessageRow::from_row(row)?;
            Ok(MessageWithParts {
                info: decode_message_row(&row)?,
                parts: parts_by_message.remove(&row.id).unwrap_or_default(),
            })
        })
        .collect()
}

/// One message with its parts.
pub fn message_with_parts(
    db: &SqliteDb,
    session_id: &SessionId,
    message_id: &MessageId,
) -> Result<Option<MessageWithParts>, StorageError> {
    let Some(message_row) = db.get(
        "select * from message where id = ? and session_id = ?",
        &sql_params![message_id, session_id],
    )?
    else {
        return Ok(None);
    };

    let part_rows = db.all(
        r#"
      select * from part
      where message_id = ? and session_id = ?
      order by sequence is null, sequence, time_created, id
      "#,
        &sql_params![message_id, session_id],
    )?;
    Ok(Some(MessageWithParts {
        info: decode_message_row(&MessageRow::from_row(&message_row)?)?,
        parts: part_rows
            .iter()
            .map(|row| decode_part_row(&PartRow::from_row(row)?))
            .collect::<Result<_, _>>()?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_member_update_sql_matches_the_reduce() {
        assert_eq!(
            preserve_legacy_members("part", &["model"]),
            "(select case when json_type(part.data, '$.model') is not null\n      then json_set(previous.data, '$.model', json_extract(part.data, '$.model')) else previous.data end\n      from (select excluded.data as data) as previous)"
        );
        assert!(
            MESSAGE_DATA_UPDATE
                .starts_with("(select case when json_type(message.data, '$.variant')")
        );
    }
}
