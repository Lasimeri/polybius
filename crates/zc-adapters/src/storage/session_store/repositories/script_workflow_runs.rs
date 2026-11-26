//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/script-workflow-runs.ts`:
//! the legacy `workflow_definition` and `workflow_run` tables. `Date.now()` is the `clock`
//! parameter.

use serde::Serialize;
use serde_json::Value;
use zc_contracts::workflow::script::{
    CreateScriptWorkflowRunInput, ListScriptWorkflowRunsInput, ScriptWorkflowDefinitionRecord,
    ScriptWorkflowDefinitionScope, ScriptWorkflowRunRecord, ScriptWorkflowSource,
    UpdateScriptWorkflowRunInput, UpsertScriptWorkflowDefinitionInput,
};
use zc_json::Maybe;
use zc_rt::Clock;

use super::super::errors::StorageError;
use super::super::json::{encode_json, encode_json_of};
use super::super::rows::{IntoSql, SqlValue, SqliteDb, sql_params};
use super::script_workflow_codecs::{
    WorkflowDefinitionRow, WorkflowRunRow, decode_definition, decode_run,
};

pub(crate) fn wire<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// `encodeJson` of an optional `unknown` value (`undefined` and `null` are SQL `NULL`).
pub(crate) fn encode_maybe(value: &Maybe<Value>) -> Option<String> {
    value.value_ref().and_then(encode_json)
}

/// Inserts or updates a workflow definition and returns it.
pub fn upsert_script_workflow_definition(
    db: &SqliteDb,
    input: &UpsertScriptWorkflowDefinitionInput,
    clock: &dyn Clock,
) -> Result<ScriptWorkflowDefinitionRecord, StorageError> {
    let now = clock.wall_ms();
    let scope = input
        .scope
        .unwrap_or(if input.source == ScriptWorkflowSource::Builtin {
            ScriptWorkflowDefinitionScope::Builtin
        } else {
            ScriptWorkflowDefinitionScope::Explicit
        });
    db.run(
        r#"
      insert into workflow_definition (
        id, name, source, scope, trusted, enabled, script_path, script_hash, meta_json,
        time_created, time_updated
      ) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
      on conflict(id) do update set
        name = excluded.name,
        source = excluded.source,
        scope = excluded.scope,
        trusted = excluded.trusted,
        enabled = excluded.enabled,
        script_path = excluded.script_path,
        script_hash = excluded.script_hash,
        meta_json = excluded.meta_json,
        time_updated = excluded.time_updated
      "#,
        &sql_params![
            &input.id,
            &input.name,
            wire(&input.source),
            scope.as_str(),
            i64::from(input.trusted == Some(true)),
            i64::from(input.enabled != Some(false)),
            input.script_path.as_deref(),
            &input.script_hash,
            zc_json::stringify::stringify(&input.meta)
                .map_err(|error| StorageError::json(&error))?,
            now,
            now,
        ],
    )?;
    must_get_definition(db, &input.id)
}

/// Creates a workflow run and returns it.
pub fn create_script_workflow_run(
    db: &SqliteDb,
    input: &CreateScriptWorkflowRunInput,
    clock: &dyn Clock,
) -> Result<ScriptWorkflowRunRecord, StorageError> {
    let now = clock.wall_ms();
    db.run(
        r#"
      insert into workflow_run (
        id, definition_id, name, kind, parent_session_id, cwd, script_path, script_hash,
        args_json, args_hash, status, current_phase, budget_total, budget_spent,
        stats_json, failure_json, time_created, time_started, time_updated, time_completed
      ) values (?, ?, ?, 'script', ?, ?, ?, ?, ?, ?, ?, null, ?, 0, ?, null, ?, null, ?, null)
      "#,
        &sql_params![
            &input.id,
            input.definition_id.as_deref(),
            &input.name,
            input.parent_session_id.as_deref(),
            &input.cwd,
            input.script_path.as_deref(),
            &input.script_hash,
            encode_maybe(&input.args),
            input.args_hash.as_deref(),
            input
                .status
                .map_or_else(|| "pending".to_string(), |status| wire(&status)),
            input.budget_total,
            encode_json_of(input.stats.as_ref())?,
            now,
            now,
        ],
    )?;
    must_get_run(db, &input.id)
}

/// Updates a workflow run; fields the input leaves out keep their stored values.
pub fn update_script_workflow_run(
    db: &SqliteDb,
    input: &UpdateScriptWorkflowRunInput,
    clock: &dyn Clock,
) -> Result<ScriptWorkflowRunRecord, StorageError> {
    let Some(current) = get_script_workflow_run(db, &input.id)? else {
        return Err(StorageError::error(format!(
            "Workflow run not found: {}",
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
      update workflow_run set
        status = ?,
        current_phase = ?,
        budget_spent = ?,
        stats_json = ?,
        failure_json = ?,
        time_started = ?,
        time_updated = ?,
        time_completed = ?
      where id = ?
      "#,
        &sql_params![
            wire(&input.status.unwrap_or(current.status)),
            match &input.current_phase {
                Maybe::Absent => current.current_phase.clone().into_sql(),
                Maybe::Null => SqlValue::Null,
                Maybe::Value(phase) => phase.into_sql(),
            },
            input.budget_spent.unwrap_or(current.budget_spent),
            match &input.stats {
                None => encode_json_of(current.stats.as_ref())?,
                Some(stats) => encode_json_of(Some(stats))?,
            },
            match &input.failure {
                Maybe::Absent => encode_maybe(&current.failure),
                other => encode_maybe(other),
            },
            maybe_int(&input.started_at, current.started_at),
            now,
            maybe_int(&input.completed_at, current.completed_at),
            &input.id,
        ],
    )?;
    must_get_run(db, &input.id)
}

/// One workflow run.
pub fn get_script_workflow_run(
    db: &SqliteDb,
    run_id: &str,
) -> Result<Option<ScriptWorkflowRunRecord>, StorageError> {
    let row = db.get(
        "select * from workflow_run where id = ?",
        &sql_params![run_id],
    )?;
    row.map(|row| decode_run(&WorkflowRunRow::from_row(&row)?))
        .transpose()
}

/// Workflow runs, newest first.
pub fn list_script_workflow_runs(
    db: &SqliteDb,
    input: Option<&ListScriptWorkflowRunsInput>,
) -> Result<Vec<ScriptWorkflowRunRecord>, StorageError> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<SqlValue> = Vec::new();
    if let Some(cwd) = input
        .and_then(|input| input.cwd.as_ref())
        .filter(|cwd| !cwd.is_empty())
    {
        clauses.push("cwd = ?".to_string());
        values.push(cwd.into_sql());
    }
    if let Some(statuses) = input
        .and_then(|input| input.statuses.as_ref())
        .filter(|statuses| !statuses.is_empty())
    {
        clauses.push(format!(
            "status in ({})",
            statuses.iter().map(|_| "?").collect::<Vec<_>>().join(", ")
        ));
        values.extend(statuses.iter().map(|status| wire(status).into_sql()));
    }
    let limit = input
        .and_then(|input| input.limit)
        .filter(|limit| *limit > 0);
    if let Some(limit) = limit {
        values.push(SqlValue::Integer(limit));
    }
    let where_ = if clauses.is_empty() {
        String::new()
    } else {
        format!("where {}", clauses.join(" and "))
    };
    let limit_sql = if limit.is_none() { "" } else { " limit ?" };
    let rows = db.all(
        &format!(
            "select * from workflow_run {where_} order by time_updated desc, id desc{limit_sql}"
        ),
        &values,
    )?;
    rows.iter()
        .map(|row| decode_run(&WorkflowRunRow::from_row(row)?))
        .collect()
}

fn must_get_definition(
    db: &SqliteDb,
    definition_id: &str,
) -> Result<ScriptWorkflowDefinitionRecord, StorageError> {
    let row = db.get(
        "select * from workflow_definition where id = ?",
        &sql_params![definition_id],
    )?;
    let Some(row) = row else {
        return Err(StorageError::error(format!(
            "Workflow definition not found after write: {definition_id}"
        )));
    };
    decode_definition(&WorkflowDefinitionRow::from_row(&row)?)
}

fn must_get_run(db: &SqliteDb, run_id: &str) -> Result<ScriptWorkflowRunRecord, StorageError> {
    get_script_workflow_run(db, run_id)?
        .ok_or_else(|| StorageError::error(format!("Workflow run not found after write: {run_id}")))
}
