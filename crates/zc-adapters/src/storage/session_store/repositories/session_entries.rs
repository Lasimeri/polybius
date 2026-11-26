//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/session-entries.ts`:
//! the `session_entry` table.

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::{
    SESSION_ENTRY_MODEL_SELECTION, SessionEntryInfo,
};
use zc_contracts::interfaces::shared::SessionId;

use super::super::codecs::decode_session_entry_row;
use super::super::errors::StorageError;
use super::super::json::encode_json;
use super::super::rows::{SessionEntryRow, SqliteDb, sql_params};
use super::sessions::touch_session;

/// Inserts or updates an entry.
pub fn save_session_entry(db: &SqliteDb, input: &SessionEntryInfo) -> Result<(), StorageError> {
    let is_model_selection = input.type_ == SESSION_ENTRY_MODEL_SELECTION;
    // Old versions read the flat identity of data; the new port still passes the logical
    // Selection, and the wrapping belongs to the storage adapter only. Both undefined and the
    // null of existing forks are written as an explicit empty value, so a restart does not
    // import the old fields again.
    let encoded = encode_json(&if is_model_selection {
        let mut wrapper = Map::new();
        wrapper.insert("modelSelection".to_string(), input.data.clone());
        Value::Object(wrapper)
    } else {
        input.data.clone()
    });
    let Some(encoded) = encoded else {
        return Err(StorageError::error(
            "Session entry data must be JSON-serializable",
        ));
    };

    db.run(
        r#"
      insert into session_entry (id, session_id, type, time_created, time_updated, data)
      values (?, ?, ?, ?, ?, ?)
      on conflict(id) do update set
        session_id = excluded.session_id,
        type = excluded.type,
        time_updated = excluded.time_updated,
        data = case
          when ? and session_entry.type = excluded.type
            and session_entry.session_id = excluded.session_id
            and json_type(session_entry.data) = 'object'
          then json_set(session_entry.data, '$.modelSelection', json_extract(excluded.data, '$.modelSelection'))
          else excluded.data
        end
      "#,
        &sql_params![
            &input.id,
            &input.session_id,
            &input.type_,
            input.time.created,
            input.time.updated,
            encoded,
            i64::from(is_model_selection),
        ],
    )?;
    if input.touch_session != Some(false) {
        touch_session(db, &input.session_id, input.time.updated)?;
    }
    Ok(())
}

/// The entries of a session (optionally of one type) in creation order.
pub fn session_entries(
    db: &SqliteDb,
    session_id: &SessionId,
    type_: Option<&str>,
) -> Result<Vec<SessionEntryInfo>, StorageError> {
    let rows = match type_.filter(|type_| !type_.is_empty()) {
        Some(type_) => db.all(
            r#"
          select * from session_entry
          where session_id = ? and type = ?
          order by time_created, rowid
          "#,
            &sql_params![session_id, type_],
        )?,
        None => db.all(
            r#"
          select * from session_entry
          where session_id = ?
          order by time_created, rowid
          "#,
            &sql_params![session_id],
        )?,
    };

    rows.iter()
        .map(|row| decode_session_entry_row(&SessionEntryRow::from_row(row)?))
        .collect()
}
