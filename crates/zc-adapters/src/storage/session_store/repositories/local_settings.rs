//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/local-settings.ts`:
//! per-project permission settings in `local_setting` (with the legacy `permission` table as the
//! read fallback). `Date.now()` is the `clock` parameter.

use serde_json::{Map, Value};
use zc_contracts::interfaces::permission_port::PermissionRuleset;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::shared::ProjectId;
use zc_rt::Clock;

use super::super::codecs::collaboration_mode;
use super::super::errors::StorageError;
use super::super::json::decode_json;
use super::super::rows::{LocalSettingRow, PermissionRow, SqliteDb, sql_params};

/// The project's permission rules.
pub fn get_project_permission(
    db: &SqliteDb,
    project_id: &ProjectId,
) -> Result<Option<PermissionRuleset>, StorageError> {
    let setting = read_local_setting(db, "ruleset", "permission", "project", project_id)?;
    if let Some(setting) = setting {
        return decode_json::<PermissionRuleset>(Some(&setting.value));
    }

    let row = db.get(
        "select * from permission where project_id = ?",
        &sql_params![project_id],
    )?;
    match row {
        Some(row) => decode_json::<PermissionRuleset>(Some(&PermissionRow::from_row(&row)?.data)),
        None => Ok(None),
    }
}

/// Saves the project's permission rules and returns them as stored.
pub fn save_project_permission(
    db: &SqliteDb,
    project_id: &ProjectId,
    permission: &PermissionRuleset,
    clock: &dyn Clock,
) -> Result<PermissionRuleset, StorageError> {
    let now = clock.wall_ms();
    let value =
        zc_json::stringify::stringify(permission).map_err(|error| StorageError::json(&error))?;
    write_local_setting(
        db,
        &WriteLocalSettingInput {
            key: "ruleset",
            namespace: "permission",
            schema_version: 1,
            scope: "project",
            scope_id: project_id,
            time: now,
            value: &value,
        },
    )?;

    get_project_permission(db, project_id)?.ok_or_else(|| {
        StorageError::error(format!(
            "Project permission not found after write: {project_id}"
        ))
    })
}

/// The project's permission mode, if saved.
pub fn get_project_permission_mode(
    db: &SqliteDb,
    project_id: &ProjectId,
) -> Result<Option<CollaborationMode>, StorageError> {
    let Some(setting) = read_local_setting(db, "mode", "permission", "project", project_id)? else {
        return Ok(None);
    };

    let value = decode_json::<Value>(Some(&setting.value))?;
    Ok(value
        .as_ref()
        .and_then(|value| value.get("mode"))
        .and_then(collaboration_mode))
}

/// Saves the project's permission mode and returns it.
pub fn save_project_permission_mode(
    db: &SqliteDb,
    mode: CollaborationMode,
    project_id: &ProjectId,
    clock: &dyn Clock,
) -> Result<CollaborationMode, StorageError> {
    let now = clock.wall_ms();
    let mut value = Map::new();
    value.insert("mode".to_string(), Value::from(mode.as_str()));
    write_local_setting(
        db,
        &WriteLocalSettingInput {
            key: "mode",
            namespace: "permission",
            schema_version: 1,
            scope: "project",
            scope_id: project_id,
            time: now,
            value: &zc_json::stringify::to_string(&Value::Object(value)),
        },
    )?;
    Ok(mode)
}

fn read_local_setting(
    db: &SqliteDb,
    key: &str,
    namespace: &str,
    scope: &str,
    scope_id: &str,
) -> Result<Option<LocalSettingRow>, StorageError> {
    db.get(
        r#"
      select value from local_setting
      where scope = ? and scope_id = ? and namespace = ? and key = ?
      "#,
        &sql_params![scope, scope_id, namespace, key],
    )?
    .map(|row| LocalSettingRow::from_row(&row))
    .transpose()
}

/// The input of [`write_local_setting`].
#[derive(Clone, Copy)]
struct WriteLocalSettingInput<'a> {
    key: &'a str,
    namespace: &'a str,
    schema_version: i64,
    scope: &'a str,
    scope_id: &'a str,
    time: i64,
    value: &'a str,
}

fn write_local_setting(
    db: &SqliteDb,
    input: &WriteLocalSettingInput<'_>,
) -> Result<(), StorageError> {
    let WriteLocalSettingInput {
        key,
        namespace,
        schema_version,
        scope,
        scope_id,
        time,
        value,
    } = *input;
    db.run(
        r#"
      insert into local_setting (
        scope, scope_id, namespace, key, value, schema_version, time_created, time_updated
      ) values (?, ?, ?, ?, ?, ?, ?, ?)
      on conflict(scope, scope_id, namespace, key) do update set
        value = excluded.value,
        schema_version = excluded.schema_version,
        time_updated = excluded.time_updated
      "#,
        &sql_params![
            scope,
            scope_id,
            namespace,
            key,
            value,
            schema_version,
            time,
            time
        ],
    )?;
    Ok(())
}
