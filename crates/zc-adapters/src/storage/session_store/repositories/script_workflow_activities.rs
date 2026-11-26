//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/script-workflow-activities.ts`:
//! the legacy `workflow_activity`, `workflow_event` and `session_task_link` tables.
//! `Date.now()` is the `clock` parameter.

use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::workflow::script::{
    AppendScriptWorkflowEventInput, CreateScriptWorkflowActivityInput, CreateSessionTaskLinkInput,
    FindCachedScriptWorkflowActivityInput, ScriptWorkflowActivityRecord, ScriptWorkflowEventRecord,
    SessionTaskLinkRecord, UpdateScriptWorkflowActivityInput,
};
use zc_json::Maybe;
use zc_rt::Clock;

use super::super::errors::StorageError;
use super::super::json::encode_json_of;
use super::super::rows::{IntoSql, SqlValue, SqliteDb, sql_params};
use super::script_workflow_codecs::{
    SessionTaskLinkRow, WorkflowActivityRow, WorkflowEventRow, decode_activity, decode_event,
    decode_task_link,
};
use super::script_workflow_runs::{encode_maybe, wire};

/// Creates an activity (the next attempt of its call path) and returns it.
pub fn create_script_workflow_activity(
    db: &SqliteDb,
    input: &CreateScriptWorkflowActivityInput,
    clock: &dyn Clock,
) -> Result<ScriptWorkflowActivityRecord, StorageError> {
    let now = clock.wall_ms();
    let attempt_row = db.get(
        r#"
      select coalesce(max(attempt), 0) + 1 as next_attempt
      from workflow_activity where run_id = ? and call_path = ?
      "#,
        &sql_params![&input.run_id, &input.call_path],
    )?;
    let attempt = match attempt_row {
        Some(row) => row.int("next_attempt")?,
        None => 1,
    };
    db.run(
        r#"
      insert into workflow_activity (
        id, run_id, parent_activity_id, call_index, call_path, attempt, type, phase,
        label, input_hash, prompt, opts_json, status, child_session_id, result_json,
        error_json, time_created, time_started, time_updated, time_completed
      ) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, null, null, null, ?, null, ?, null)
      "#,
        &sql_params![
            &input.id,
            &input.run_id,
            input.parent_activity_id.as_deref(),
            input.call_index,
            &input.call_path,
            attempt,
            wire(&input.type_),
            input.phase.as_deref(),
            input.label.as_deref(),
            &input.input_hash,
            input.prompt.as_deref(),
            encode_json_of(input.opts.as_ref())?,
            input
                .status
                .map_or_else(|| "queued".to_string(), |status| wire(&status)),
            now,
            now,
        ],
    )?;
    must_get_activity(db, &input.id)
}

/// Updates an activity; fields the input leaves out keep their stored values.
pub fn update_script_workflow_activity(
    db: &SqliteDb,
    input: &UpdateScriptWorkflowActivityInput,
    clock: &dyn Clock,
) -> Result<ScriptWorkflowActivityRecord, StorageError> {
    let Some(current) = get_activity(db, &input.id)? else {
        return Err(StorageError::error(format!(
            "Workflow activity not found: {}",
            input.id
        )));
    };
    let now = clock.wall_ms();
    let maybe_int = |value: &Maybe<i64>, current: Option<i64>| match value {
        Maybe::Absent => current.into_sql(),
        Maybe::Null => SqlValue::Null,
        Maybe::Value(value) => SqlValue::Integer(*value),
    };
    db.run(
        r#"
      update workflow_activity set
        status = ?,
        child_session_id = ?,
        result_json = ?,
        error_json = ?,
        time_started = ?,
        time_updated = ?,
        time_completed = ?
      where id = ?
      "#,
        &sql_params![
            wire(&input.status.unwrap_or(current.status)),
            match &input.child_session_id {
                Maybe::Absent => current.child_session_id.clone().into_sql(),
                Maybe::Null => SqlValue::Null,
                Maybe::Value(id) => id.into_sql(),
            },
            match &input.result {
                Maybe::Absent => encode_maybe(&current.result),
                other => encode_maybe(other),
            },
            match &input.error {
                Maybe::Absent => encode_maybe(&current.error),
                other => encode_maybe(other),
            },
            maybe_int(&input.started_at, current.started_at),
            now,
            maybe_int(&input.completed_at, current.completed_at),
            &input.id,
        ],
    )?;
    must_get_activity(db, &input.id)
}

/// The newest completed or cached attempt of a call with the same input.
pub fn find_cached_script_workflow_activity(
    db: &SqliteDb,
    input: &FindCachedScriptWorkflowActivityInput,
) -> Result<Option<ScriptWorkflowActivityRecord>, StorageError> {
    let row = db.get(
        r#"
      select * from workflow_activity
      where run_id = ? and call_path = ? and input_hash = ? and status in ('completed', 'cached')
      order by attempt desc
      limit 1
      "#,
        &sql_params![&input.run_id, &input.call_path, &input.input_hash],
    )?;
    row.map(|row| decode_activity(&WorkflowActivityRow::from_row(&row)?))
        .transpose()
}

/// The activities of a run in call order.
pub fn list_script_workflow_activities(
    db: &SqliteDb,
    run_id: &str,
) -> Result<Vec<ScriptWorkflowActivityRecord>, StorageError> {
    let rows = db.all(
        "select * from workflow_activity where run_id = ? order by call_index asc, id asc",
        &sql_params![run_id],
    )?;
    rows.iter()
        .map(|row| decode_activity(&WorkflowActivityRow::from_row(row)?))
        .collect()
}

/// Appends an event with the run's next sequence and returns it.
pub fn append_script_workflow_event(
    db: &SqliteDb,
    input: &AppendScriptWorkflowEventInput,
    clock: &dyn Clock,
) -> Result<ScriptWorkflowEventRecord, StorageError> {
    let now = clock.wall_ms();
    let sequence_row = db.get(
        r#"
      select coalesce(max(sequence), 0) + 1 as next_sequence
      from workflow_event where run_id = ?
      "#,
        &sql_params![&input.run_id],
    )?;
    let sequence = match sequence_row {
        Some(row) => row.int("next_sequence")?,
        None => 1,
    };
    db.run(
        r#"
      insert into workflow_event (
        id, run_id, sequence, type, phase, activity_id, payload_json, time_created
      ) values (?, ?, ?, ?, ?, ?, ?, ?)
      "#,
        &sql_params![
            &input.id,
            &input.run_id,
            sequence,
            &input.type_,
            input.phase.as_deref(),
            input.activity_id.as_deref(),
            encode_maybe(&input.payload),
            now,
        ],
    )?;
    must_get_event(db, &input.run_id, sequence)
}

/// The events of a run in sequence order (the newest `limit` when given).
pub fn list_script_workflow_events(
    db: &SqliteDb,
    run_id: &str,
    limit: Option<i64>,
) -> Result<Vec<ScriptWorkflowEventRecord>, StorageError> {
    let rows = match limit.filter(|limit| *limit > 0) {
        Some(limit) => db.all(
            r#"
          select * from (
            select * from workflow_event where run_id = ? order by sequence desc limit ?
          ) order by sequence asc
          "#,
            &sql_params![run_id, limit],
        )?,
        None => db.all(
            "select * from workflow_event where run_id = ? order by sequence asc",
            &sql_params![run_id],
        )?,
    };
    rows.iter()
        .map(|row| decode_event(&WorkflowEventRow::from_row(row)?))
        .collect()
}

/// Creates (or refreshes the status of) the task link of a child session and returns it.
pub fn create_session_task_link(
    db: &SqliteDb,
    input: &CreateSessionTaskLinkInput,
    clock: &dyn Clock,
) -> Result<SessionTaskLinkRecord, StorageError> {
    let now = clock.wall_ms();
    db.run(
        r#"
      insert into session_task_link (
        id, root_workflow_run_id, parent_link_id, activity_id, parent_session_id,
        child_session_id, role, depth, path, phase, label, agent_type, model, status,
        time_created, time_updated
      ) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
      on conflict(child_session_id) do update set
        status = excluded.status,
        time_updated = excluded.time_updated
      "#,
        &sql_params![
            &input.id,
            input.root_workflow_run_id.as_deref(),
            input.parent_link_id.as_deref(),
            input.activity_id.as_deref(),
            input.parent_session_id.as_deref(),
            &input.child_session_id,
            &input.role,
            input.depth.unwrap_or(0),
            &input.path,
            input.phase.as_deref(),
            input.label.as_deref(),
            input.agent_type.as_deref(),
            input.model.as_deref(),
            &input.status,
            now,
            now,
        ],
    )?;
    must_get_task_link(db, &input.child_session_id)
}

fn get_activity(
    db: &SqliteDb,
    activity_id: &str,
) -> Result<Option<ScriptWorkflowActivityRecord>, StorageError> {
    let row = db.get(
        "select * from workflow_activity where id = ?",
        &sql_params![activity_id],
    )?;
    row.map(|row| decode_activity(&WorkflowActivityRow::from_row(&row)?))
        .transpose()
}

fn must_get_activity(
    db: &SqliteDb,
    activity_id: &str,
) -> Result<ScriptWorkflowActivityRecord, StorageError> {
    get_activity(db, activity_id)?.ok_or_else(|| {
        StorageError::error(format!(
            "Workflow activity not found after write: {activity_id}"
        ))
    })
}

fn must_get_event(
    db: &SqliteDb,
    run_id: &str,
    sequence: i64,
) -> Result<ScriptWorkflowEventRecord, StorageError> {
    let row = db.get(
        "select * from workflow_event where run_id = ? and sequence = ?",
        &sql_params![run_id, sequence],
    )?;
    let Some(row) = row else {
        return Err(StorageError::error(format!(
            "Workflow event not found after write: {run_id}:{sequence}"
        )));
    };
    decode_event(&WorkflowEventRow::from_row(&row)?)
}

fn must_get_task_link(
    db: &SqliteDb,
    child_session_id: &SessionId,
) -> Result<SessionTaskLinkRecord, StorageError> {
    let row = db.get(
        "select * from session_task_link where child_session_id = ?",
        &sql_params![child_session_id],
    )?;
    let Some(row) = row else {
        return Err(StorageError::error(format!(
            "Session task link not found after write: {child_session_id}"
        )));
    };
    Ok(decode_task_link(&SessionTaskLinkRow::from_row(&row)?))
}
