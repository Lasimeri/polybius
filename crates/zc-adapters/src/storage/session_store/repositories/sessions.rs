//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/sessions.ts`:
//! the `session` table.
//!
//! `Date.now()` is the `clock` parameter; the TypeScript `async` functions block.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::Value;
use zc_contracts::interfaces::session_store_port::{
    ClaimLegacySessionWorkspaceInput, CreateSessionInput, ListSessionsInput,
    RepairLegacyRemoteSessionWorkspaceInput, RepairRemoteSessionPathsInput, RevertSummary,
    SessionInfo, SessionRevert, SessionTaskType, UpdateSessionInput, UpdateSessionSummary,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_json::Maybe;
use zc_rt::Clock;

use super::super::codecs::decode_session_row;
use super::super::errors::StorageError;
use super::super::json::encode_json_of;
use super::super::rows::{IntoSql, SessionRow, SqlValue, SqliteDb, sql_params};

/// The wire string of a serializable string enum.
fn enum_text<T: Serialize>(value: &T) -> Option<String> {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// Inserts or updates a session and returns it as stored.
pub fn create_session(
    db: &SqliteDb,
    input: &CreateSessionInput,
    clock: &dyn Clock,
) -> Result<SessionInfo, StorageError> {
    let now = clock.wall_ms();
    let time_created = input.time.and_then(|time| time.created).unwrap_or(now);
    let time_updated = input
        .time
        .and_then(|time| time.updated)
        .unwrap_or(time_created);
    let title_updated = input.title_source.is_some()
        || input
            .title_message_id
            .as_deref()
            .is_some_and(|id| !id.is_empty());

    db.run(
        r#"
      insert into session (
        id, project_id, workspace_id, parent_id, trace_id, task_type, slug, directory, path,
        title, title_source, title_message_id, version,
        share_url, summary_additions, summary_deletions, summary_files, summary_diffs,
        revert, permission, time_created, time_updated, time_title_updated,
        time_compacting
      ) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, null, null, null, null, null, ?, ?, ?, ?, null)
      on conflict(id) do update set
        project_id = excluded.project_id,
        workspace_id = excluded.workspace_id,
        parent_id = excluded.parent_id,
        trace_id = coalesce(session.trace_id, excluded.trace_id),
        task_type = excluded.task_type,
        slug = excluded.slug,
        directory = excluded.directory,
        path = excluded.path,
        title = excluded.title,
        title_source = excluded.title_source,
        title_message_id = excluded.title_message_id,
        version = excluded.version,
        share_url = excluded.share_url,
        permission = coalesce(excluded.permission, session.permission),
        time_title_updated = excluded.time_title_updated,
        time_updated = excluded.time_updated
      "#,
        &sql_params![
            &input.id,
            &input.project_id,
            input.workspace_id.as_deref(),
            input.parent_id.as_deref(),
            input.trace_id.as_deref(),
            input.task_type.map_or("interactive", SessionTaskType::as_str),
            &input.slug,
            &input.directory,
            input.path.as_deref(),
            &input.title,
            input.title_source.map_or("first_input", |source| source.as_str()),
            input.title_message_id.as_deref(),
            &input.version,
            input.share_url.as_deref(),
            encode_json_of(input.permission.as_ref())?,
            time_created,
            time_updated,
            title_updated.then_some(time_updated),
        ],
    )?;

    must_get_session(db, &input.id)
}

/// Updates only the columns the input owns and returns the session as stored.
pub fn update_session(
    db: &SqliteDb,
    input: &UpdateSessionInput,
    clock: &dyn Clock,
) -> Result<SessionInfo, StorageError> {
    let mut fields: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    let mut set = |column: &str, value: Option<SqlValue>| {
        let Some(value) = value else {
            return;
        };
        fields.push(format!("{column} = ?"));
        values.push(value);
    };
    let maybe = |value: &Maybe<String>| match value {
        Maybe::Absent => None,
        Maybe::Null => Some(SqlValue::Null),
        Maybe::Value(text) => Some(SqlValue::Text(text.clone())),
    };
    // Root cause of a bug: reading the whole row and writing it back after an await overwrote
    // concurrent titles, permissions and outcomes with a stale snapshot; only the columns this
    // input owns are updated.
    set("directory", input.directory.clone().map(SqlValue::Text));
    set("path", maybe(&input.path));
    set("title", input.title.clone().map(SqlValue::Text));
    set(
        "title_source",
        input.title_source.map(|source| source.as_str().into_sql()),
    );
    set("title_message_id", maybe(&input.title_message_id));
    set("share_url", maybe(&input.share_url));
    set(
        "last_outcome",
        input
            .last_outcome
            .as_ref()
            .and_then(enum_text)
            .map(SqlValue::Text),
    );
    if !input.summary.is_absent() {
        let summary: Option<&UpdateSessionSummary> = input.summary.value_ref();
        set(
            "summary_additions",
            Some(summary.and_then(|s| s.additions).into_sql()),
        );
        set(
            "summary_deletions",
            Some(summary.and_then(|s| s.deletions).into_sql()),
        );
        set(
            "summary_files",
            Some(summary.and_then(|s| s.files).into_sql()),
        );
        set(
            "summary_diffs",
            Some(encode_json_of(summary.and_then(|s| s.diffs.as_ref()))?.into_sql()),
        );
    }
    if !input.revert.is_absent() {
        set(
            "revert",
            Some(encode_json_of(input.revert.value_ref())?.into_sql()),
        );
    }
    if !input.permission.is_absent() {
        set(
            "permission",
            Some(encode_json_of(input.permission.value_ref())?.into_sql()),
        );
    }
    set(
        "time_compacting",
        match input.time_compacting {
            Maybe::Absent => None,
            Maybe::Null => Some(SqlValue::Null),
            Maybe::Value(time) => Some(SqlValue::Integer(time)),
        },
    );
    if input.title.is_some() || input.title_source.is_some() || !input.title_message_id.is_absent()
    {
        set(
            "time_title_updated",
            Some(SqlValue::Integer(clock.wall_ms())),
        );
    }
    // Titles and organisation state are no session activity; the activity time is only
    // committed explicitly by messages / terminal states, and never goes back.
    if let Some(time_updated) = input.time_updated {
        fields.push("time_updated = max(time_updated, ?)".to_string());
        values.push(SqlValue::Integer(time_updated));
    }
    if !fields.is_empty() {
        values.push(SqlValue::Text(input.id.clone()));
        let sources = if input.title.is_some() {
            input.expected_title_sources.as_ref()
        } else {
            None
        };
        let guard = match sources {
            Some(sources) if !sources.is_empty() => format!(
                " and coalesce(title_source, 'first_input') in ({})",
                sources.iter().map(|_| "?").collect::<Vec<_>>().join(",")
            ),
            _ => String::new(),
        };
        if let Some(sources) = sources {
            values.extend(sources.iter().map(|source| source.as_str().into_sql()));
        }
        db.run(
            &format!("update session set {} where id=?{guard}", fields.join(",")),
            &values,
        )?;
    }
    must_get_session(db, &input.id)
}

/// Writes the deletion time once.
pub fn soft_delete_session(
    db: &SqliteDb,
    session_id: &SessionId,
    time_deleted: i64,
) -> Result<(), StorageError> {
    // Soft deletion stays idempotent and keeps messages, parts and the activity time; old
    // create/upsert paths cannot clear this field.
    db.run(
        "update session set time_deleted = coalesce(time_deleted, ?) where id = ?",
        &sql_params![time_deleted, session_id],
    )?;
    Ok(())
}

/// One session.
pub fn get_session(
    db: &SqliteDb,
    session_id: &SessionId,
) -> Result<Option<SessionInfo>, StorageError> {
    let row = db.get(
        "select * from session where id = ?",
        &sql_params![session_id],
    )?;
    row.map(|row| decode_session_row(&SessionRow::from_row(&row)?))
        .transpose()
}

/// The sessions matching the filter, newest first.
pub fn list_sessions(
    db: &SqliteDb,
    input: &ListSessionsInput,
) -> Result<Vec<SessionInfo>, StorageError> {
    let mut clauses: Vec<String> = vec!["time_deleted is null".to_string()];
    let mut values: Vec<SqlValue> = Vec::new();

    if let Some(project_id) = input.project_id.as_ref().filter(|id| !id.is_empty()) {
        clauses.push("project_id = ?".to_string());
        values.push(project_id.into_sql());
    }

    match &input.workspace_id {
        Maybe::Absent => {}
        Maybe::Null => clauses.push("workspace_id is null".to_string()),
        Maybe::Value(workspace_id) => {
            clauses.push("workspace_id = ?".to_string());
            values.push(workspace_id.into_sql());
        }
    }

    if let Some(directory) = input
        .directory
        .as_ref()
        .filter(|directory| !directory.is_empty())
    {
        clauses.push("directory = ?".to_string());
        values.push(directory.into_sql());
    }

    if let Some(path) = &input.path {
        if path.is_empty() {
            clauses.push("(path is null or path = '')".to_string());
        } else {
            clauses.push("(path = ? or path like ?)".to_string());
            values.push(path.into_sql());
            values.push(format!("{path}/%").into_sql());
        }
    }

    if input.roots == Some(true) {
        clauses.push("parent_id is null".to_string());
    }

    let task_types = normalize_session_task_types(input.task_types.as_deref());
    if !task_types.is_empty() {
        clauses.push(format!(
            "task_type in ({})",
            task_types
                .iter()
                .map(|_| "?")
                .collect::<Vec<_>>()
                .join(", ")
        ));
        values.extend(task_types.into_iter().map(IntoSql::into_sql));
    }

    let where_ = if clauses.is_empty() {
        String::new()
    } else {
        format!("where {}", clauses.join(" and "))
    };
    let limit_value = input.limit.filter(|limit| *limit > 0);
    let limit = if limit_value.is_none() {
        ""
    } else {
        " limit ?"
    };
    if let Some(limit_value) = limit_value {
        values.push(SqlValue::Integer(limit_value));
    }
    let rows = db.all(
        &format!("select * from session {where_} order by time_updated desc, id desc{limit}"),
        &values,
    )?;
    rows.iter()
        .map(|row| decode_session_row(&SessionRow::from_row(row)?))
        .collect()
}

/// Claims the workspace identity for the listed legacy sessions; returns how many changed.
pub fn claim_legacy_session_workspace(
    db: &SqliteDb,
    input: &ClaimLegacySessionWorkspaceInput,
) -> Result<i64, StorageError> {
    let mut seen = HashSet::new();
    let session_ids: Vec<&String> = input
        .session_ids
        .iter()
        .filter(|id| seen.insert(id.as_str()))
        .collect();
    if session_ids.is_empty() {
        return Ok(0);
    }
    // 3.3.6 SSH/WSL sessions have no workspace_id, and 3.4 sessions-index queries by the full
    // identity, so after the upgrade every historical task was invisible. Only the exact taskId
    // allowlist of the host tasks-index counts here, together with the real directory and a
    // NULL identity; it must never degrade into claiming by path in bulk.
    let mut values: Vec<SqlValue> = vec![
        (&input.workspace_id).into_sql(),
        (&input.directory).into_sql(),
    ];
    values.extend(session_ids.iter().map(|id| id.into_sql()));
    let result = db.run(
        &format!(
            "update session\n       set workspace_id = ?\n       where workspace_id is null\n         and directory = ?\n         and id in ({})",
            session_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ")
        ),
        &values,
    )?;
    Ok(result.changes)
}

/// Moves one legacy remote session to its workspace identity; `true` when it changed.
pub fn repair_legacy_remote_session_workspace(
    db: &SqliteDb,
    input: &RepairLegacyRemoteSessionWorkspaceInput,
) -> Result<bool, StorageError> {
    // 3.4.2 took the WSL identity for an execution path, and production paths may have been
    // resolved against the real cwd before they were stored. Only one session with its complete
    // old directory moves; no fuzzy search, no bulk claim.
    let result = db.run(
        "update session\n       set project_id = ?, workspace_id = ?, directory = ?, path = ?\n       where id = ?\n         and workspace_id is null\n         and directory = ?\n         and (path is null or path = ?)",
        &sql_params![
            &input.project_id,
            &input.workspace_id,
            &input.workspace_path,
            &input.workspace_path,
            &input.session_id,
            &input.legacy_workspace_directory,
            &input.legacy_workspace_directory,
        ],
    )?;
    Ok(result.changes == 1)
}

/// Compare-and-set of the paths of a session with a remote identity; `true` when it changed.
pub fn repair_remote_session_paths(
    db: &SqliteDb,
    input: &RepairRemoteSessionPathsInput,
) -> Result<bool, StorageError> {
    // Path self-healing once reused the all-fields updateSession and wrote the title,
    // permission, revert and archive state of a read snapshot over concurrent new values. A
    // maintenance migration owns only the path fields and uses the old path as its CAS guard.
    let result = db.run(
        "update session\n       set directory = ?, path = ?, time_updated = max(time_updated, ?)\n       where id = ?\n         and workspace_id = ?\n         and directory = ?\n         and ((? is null and path is null) or path = ?)",
        &sql_params![
            &input.directory,
            input.path.as_deref(),
            input.time_updated,
            &input.session_id,
            &input.workspace_id,
            &input.expected_directory,
            input.expected_path.as_deref(),
            input.expected_path.as_deref(),
        ],
    )?;
    Ok(result.changes == 1)
}

/// Sets a pending revert (and the summary totals when given).
pub fn set_revert(
    db: &SqliteDb,
    session_id: &SessionId,
    revert: &SessionRevert,
    summary: Option<&RevertSummary>,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    update_session(
        db,
        &UpdateSessionInput {
            id: session_id.clone(),
            revert: Maybe::Value(revert.clone()),
            summary: match summary {
                Some(summary) => Maybe::Value(UpdateSessionSummary {
                    additions: Some(summary.additions),
                    deletions: Some(summary.deletions),
                    files: Some(summary.files),
                    diffs: summary.diffs.clone(),
                }),
                None => Maybe::Absent,
            },
            ..UpdateSessionInput::default()
        },
        clock,
    )?;
    Ok(())
}

/// Clears the pending revert and the summary totals.
pub fn clear_revert(
    db: &SqliteDb,
    session_id: &SessionId,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    update_session(
        db,
        &UpdateSessionInput {
            id: session_id.clone(),
            revert: Maybe::Null,
            summary: Maybe::Null,
            ..UpdateSessionInput::default()
        },
        clock,
    )?;
    Ok(())
}

/// Moves the activity time forward (never back).
pub fn touch_session(
    db: &SqliteDb,
    session_id: &SessionId,
    time_updated: i64,
) -> Result<(), StorageError> {
    db.run(
        "update session set time_updated = max(time_updated, ?) where id = ?",
        &sql_params![time_updated, session_id],
    )?;
    Ok(())
}

fn normalize_session_task_types(task_types: Option<&[SessionTaskType]>) -> Vec<&'static str> {
    let Some(task_types) = task_types.filter(|task_types| !task_types.is_empty()) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    task_types
        .iter()
        .map(|task_type| task_type.as_str())
        .filter(|task_type| seen.insert(*task_type))
        .collect()
}

fn must_get_session(db: &SqliteDb, session_id: &SessionId) -> Result<SessionInfo, StorageError> {
    get_session(db, session_id)?
        .ok_or_else(|| StorageError::error(format!("Session not found after write: {session_id}")))
}
