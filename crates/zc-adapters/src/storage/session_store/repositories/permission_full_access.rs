//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/permission-full-access.ts`:
//! the full-access approval transaction.
//!
//! The SQLite adapter's synchronous transaction does not await, so there is no asynchronous
//! re-entry window between the cancellation check and the commit. `signal?.throwIfAborted()` is
//! `cancel.check()`; `Date.now()` is the `clock` parameter.

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::CommitPermissionFullAccessInput;
use zc_rt::{CancelToken, Clock, RtError};

use super::super::errors::StorageError;
use super::super::json::parse_json;
use super::super::rows::{SqlValue, SqliteDb, sql_params};
use super::session_entries::save_session_entry;

/// Commits the execution entry, the yolo mode of the fixed queue items and the idempotency
/// receipt in one transaction.
pub fn commit_permission_full_access(
    db: &SqliteDb,
    input: &CommitPermissionFullAccessInput,
    cancel: &CancelToken,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    cancel.check().map_err(|error| match error {
        RtError::Cancelled(reason) => StorageError::Cancelled(reason),
        other => StorageError::error(other.to_string()),
    })?;
    if input.execution.session_id != input.session_id
        || input.receipt.session_id != input.session_id
    {
        return Err(StorageError::error("Permission commit session mismatch"));
    }
    db.immediate(|| {
        let existing =
            db.get("select session_id from session_entry where id = ?", &sql_params![&input.receipt.id])?;
        if let Some(existing) = existing {
            if existing.get("session_id") != Some(&SqlValue::Text(input.session_id.clone())) {
                return Err(StorageError::error("Permission receipt session mismatch"));
            }
            return Ok(());
        }
        for id in &input.queue_item_ids {
            let row = db.get(
                "select payload from session_input where id = ? and session_id = ? and status = 'admitted'",
                &sql_params![id, &input.session_id],
            )?;
            let Some(SqlValue::Text(raw)) = row.as_ref().and_then(|row| row.get("payload")).cloned()
            else {
                return Err(StorageError::error(format!("Pending input unavailable: {id}")));
            };
            let mut payload = match parse_json(&raw)? {
                Value::Object(payload) => payload,
                _ => Map::new(),
            };
            for key in ["intent", "conversationInputIntent"] {
                if let Some(Value::Object(intent)) = payload.get(key) {
                    let mut intent = intent.clone();
                    intent.insert("mode".to_string(), Value::from("yolo"));
                    payload.insert(key.to_string(), Value::Object(intent));
                }
            }
            db.run(
                "update session_input set payload = ?, time_updated = ? where id = ? and session_id = ? and status = 'admitted'",
                &sql_params![
                    zc_json::stringify::to_string(&Value::Object(payload)),
                    clock.wall_ms(),
                    id,
                    &input.session_id,
                ],
            )?;
        }
        save_session_entry(db, &input.execution)?;
        save_session_entry(db, &input.receipt)?;
        Ok(())
    })
}
