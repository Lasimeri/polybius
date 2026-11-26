//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/script-workflow-codecs.ts`:
//! rows of the legacy script workflow tables to their records.
//!
//! `decodeJson` keeps a stored JSON `null` as a present `null` here ([`Maybe::Null`]), as the
//! TypeScript does for these `unknown` columns; `NULL` columns are absent.

use serde::de::DeserializeOwned;
use serde_json::Value;
use zc_contracts::workflow::script::{
    ScriptWorkflowActivityRecord, ScriptWorkflowDefinitionRecord, ScriptWorkflowEventRecord,
    ScriptWorkflowRunKind, ScriptWorkflowRunRecord, SessionTaskLinkRecord,
};
use zc_json::Maybe;

use super::super::errors::StorageError;
use super::super::json::{decode_json, parse_json};
use super::super::rows::Row;

/// A `workflow_definition` row.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowDefinitionRow {
    pub enabled: i64,
    pub id: String,
    pub meta_json: String,
    pub name: String,
    pub scope: String,
    pub script_hash: String,
    pub script_path: Option<String>,
    pub source: String,
    pub time_created: i64,
    pub time_updated: i64,
    pub trusted: i64,
}

impl WorkflowDefinitionRow {
    /// Reads a `select *` row.
    pub fn from_row(row: &Row) -> Result<WorkflowDefinitionRow, StorageError> {
        Ok(WorkflowDefinitionRow {
            enabled: row.int("enabled")?,
            id: row.text("id")?,
            meta_json: row.text("meta_json")?,
            name: row.text("name")?,
            scope: row.text("scope")?,
            script_hash: row.text("script_hash")?,
            script_path: row.opt_text("script_path")?,
            source: row.text("source")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            trusted: row.int("trusted")?,
        })
    }
}

/// A `workflow_run` row.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowRunRow {
    pub args_hash: Option<String>,
    pub args_json: Option<String>,
    pub budget_spent: i64,
    pub budget_total: Option<i64>,
    pub current_phase: Option<String>,
    pub cwd: String,
    pub definition_id: Option<String>,
    pub failure_json: Option<String>,
    pub id: String,
    pub kind: String,
    pub name: String,
    pub parent_session_id: Option<String>,
    pub script_hash: String,
    pub script_path: Option<String>,
    pub stats_json: Option<String>,
    pub status: String,
    pub time_completed: Option<i64>,
    pub time_created: i64,
    pub time_started: Option<i64>,
    pub time_updated: i64,
}

impl WorkflowRunRow {
    /// Reads a `select *` row.
    pub fn from_row(row: &Row) -> Result<WorkflowRunRow, StorageError> {
        Ok(WorkflowRunRow {
            args_hash: row.opt_text("args_hash")?,
            args_json: row.opt_text("args_json")?,
            budget_spent: row.int("budget_spent")?,
            budget_total: row.opt_int("budget_total")?,
            current_phase: row.opt_text("current_phase")?,
            cwd: row.text("cwd")?,
            definition_id: row.opt_text("definition_id")?,
            failure_json: row.opt_text("failure_json")?,
            id: row.text("id")?,
            kind: row.text("kind")?,
            name: row.text("name")?,
            parent_session_id: row.opt_text("parent_session_id")?,
            script_hash: row.text("script_hash")?,
            script_path: row.opt_text("script_path")?,
            stats_json: row.opt_text("stats_json")?,
            status: row.text("status")?,
            time_completed: row.opt_int("time_completed")?,
            time_created: row.int("time_created")?,
            time_started: row.opt_int("time_started")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

/// A `workflow_activity` row.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowActivityRow {
    pub attempt: i64,
    pub call_index: i64,
    pub call_path: String,
    pub child_session_id: Option<String>,
    pub error_json: Option<String>,
    pub id: String,
    pub input_hash: String,
    pub label: Option<String>,
    pub opts_json: Option<String>,
    pub parent_activity_id: Option<String>,
    pub phase: Option<String>,
    pub prompt: Option<String>,
    pub result_json: Option<String>,
    pub run_id: String,
    pub status: String,
    pub time_completed: Option<i64>,
    pub time_created: i64,
    pub time_started: Option<i64>,
    pub time_updated: i64,
    pub type_: String,
}

impl WorkflowActivityRow {
    /// Reads a `select *` row.
    pub fn from_row(row: &Row) -> Result<WorkflowActivityRow, StorageError> {
        Ok(WorkflowActivityRow {
            attempt: row.int("attempt")?,
            call_index: row.int("call_index")?,
            call_path: row.text("call_path")?,
            child_session_id: row.opt_text("child_session_id")?,
            error_json: row.opt_text("error_json")?,
            id: row.text("id")?,
            input_hash: row.text("input_hash")?,
            label: row.opt_text("label")?,
            opts_json: row.opt_text("opts_json")?,
            parent_activity_id: row.opt_text("parent_activity_id")?,
            phase: row.opt_text("phase")?,
            prompt: row.opt_text("prompt")?,
            result_json: row.opt_text("result_json")?,
            run_id: row.text("run_id")?,
            status: row.text("status")?,
            time_completed: row.opt_int("time_completed")?,
            time_created: row.int("time_created")?,
            time_started: row.opt_int("time_started")?,
            time_updated: row.int("time_updated")?,
            type_: row.text("type")?,
        })
    }
}

/// A `workflow_event` row.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowEventRow {
    pub activity_id: Option<String>,
    pub id: String,
    pub payload_json: Option<String>,
    pub phase: Option<String>,
    pub run_id: String,
    pub sequence: i64,
    pub time_created: i64,
    pub type_: String,
}

impl WorkflowEventRow {
    /// Reads a `select *` row.
    pub fn from_row(row: &Row) -> Result<WorkflowEventRow, StorageError> {
        Ok(WorkflowEventRow {
            activity_id: row.opt_text("activity_id")?,
            id: row.text("id")?,
            payload_json: row.opt_text("payload_json")?,
            phase: row.opt_text("phase")?,
            run_id: row.text("run_id")?,
            sequence: row.int("sequence")?,
            time_created: row.int("time_created")?,
            type_: row.text("type")?,
        })
    }
}

/// A `session_task_link` row.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionTaskLinkRow {
    pub activity_id: Option<String>,
    pub agent_type: Option<String>,
    pub child_session_id: String,
    pub depth: i64,
    pub id: String,
    pub label: Option<String>,
    pub model: Option<String>,
    pub parent_link_id: Option<String>,
    pub parent_session_id: Option<String>,
    pub path: String,
    pub phase: Option<String>,
    pub role: String,
    pub root_workflow_run_id: Option<String>,
    pub status: String,
    pub time_created: i64,
    pub time_updated: i64,
}

impl SessionTaskLinkRow {
    /// Reads a `select *` row.
    pub fn from_row(row: &Row) -> Result<SessionTaskLinkRow, StorageError> {
        Ok(SessionTaskLinkRow {
            activity_id: row.opt_text("activity_id")?,
            agent_type: row.opt_text("agent_type")?,
            child_session_id: row.text("child_session_id")?,
            depth: row.int("depth")?,
            id: row.text("id")?,
            label: row.opt_text("label")?,
            model: row.opt_text("model")?,
            parent_link_id: row.opt_text("parent_link_id")?,
            parent_session_id: row.opt_text("parent_session_id")?,
            path: row.text("path")?,
            phase: row.opt_text("phase")?,
            role: row.text("role")?,
            root_workflow_run_id: row.opt_text("root_workflow_run_id")?,
            status: row.text("status")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

/// `decodeJson(text)` of an `unknown` column: absent for `NULL` / empty text, otherwise the
/// parsed value (a stored `null` stays present).
pub(crate) fn decode_maybe(text: Option<&str>) -> Result<Maybe<Value>, StorageError> {
    match text {
        None | Some("") => Ok(Maybe::Absent),
        Some(text) => Ok(match parse_json(text)? {
            Value::Null => Maybe::Null,
            value => Maybe::Value(value),
        }),
    }
}

fn vocabulary<T: DeserializeOwned>(what: &str, text: &str) -> Result<T, StorageError> {
    serde_json::from_value(Value::from(text)).map_err(|error| StorageError::Error {
        name: "TypeError".to_string(),
        message: format!("stored {what} does not decode: {error}"),
    })
}

/// A definition row as its record.
pub fn decode_definition(
    row: &WorkflowDefinitionRow,
) -> Result<ScriptWorkflowDefinitionRecord, StorageError> {
    Ok(ScriptWorkflowDefinitionRecord {
        enabled: row.enabled == 1,
        id: row.id.clone(),
        meta: serde_json::from_value(parse_json(&row.meta_json)?)
            .map_err(|error| StorageError::json(&error))?,
        name: row.name.clone(),
        scope: vocabulary("workflow definition scope", &row.scope)?,
        script_hash: row.script_hash.clone(),
        script_path: row.script_path.clone(),
        source: vocabulary("workflow definition source", &row.source)?,
        time_created: row.time_created,
        time_updated: row.time_updated,
        trusted: row.trusted == 1,
    })
}

/// A run row as its record.
pub fn decode_run(row: &WorkflowRunRow) -> Result<ScriptWorkflowRunRecord, StorageError> {
    let kind: ScriptWorkflowRunKind = vocabulary("workflow run kind", &row.kind)?;
    Ok(ScriptWorkflowRunRecord {
        args: decode_maybe(row.args_json.as_deref())?,
        args_hash: row.args_hash.clone(),
        budget_spent: row.budget_spent,
        budget_total: row.budget_total,
        completed_at: row.time_completed,
        created_at: row.time_created,
        current_phase: row.current_phase.clone(),
        cwd: row.cwd.clone(),
        definition_id: row.definition_id.clone(),
        failure: decode_maybe(row.failure_json.as_deref())?,
        id: row.id.clone(),
        kind,
        name: row.name.clone(),
        parent_session_id: row.parent_session_id.clone(),
        script_hash: row.script_hash.clone(),
        script_path: row.script_path.clone(),
        started_at: row.time_started,
        stats: decode_json(row.stats_json.as_deref())?,
        status: vocabulary("workflow run status", &row.status)?,
        updated_at: row.time_updated,
    })
}

/// An activity row as its record.
pub fn decode_activity(
    row: &WorkflowActivityRow,
) -> Result<ScriptWorkflowActivityRecord, StorageError> {
    Ok(ScriptWorkflowActivityRecord {
        attempt: row.attempt,
        call_index: row.call_index,
        call_path: row.call_path.clone(),
        child_session_id: row.child_session_id.clone(),
        completed_at: row.time_completed,
        created_at: row.time_created,
        error: decode_maybe(row.error_json.as_deref())?,
        id: row.id.clone(),
        input_hash: row.input_hash.clone(),
        label: row.label.clone(),
        opts: decode_json(row.opts_json.as_deref())?,
        parent_activity_id: row.parent_activity_id.clone(),
        phase: row.phase.clone(),
        prompt: row.prompt.clone(),
        result: decode_maybe(row.result_json.as_deref())?,
        run_id: row.run_id.clone(),
        started_at: row.time_started,
        status: vocabulary("workflow activity status", &row.status)?,
        type_: vocabulary("workflow activity type", &row.type_)?,
        updated_at: row.time_updated,
    })
}

/// An event row as its record.
pub fn decode_event(row: &WorkflowEventRow) -> Result<ScriptWorkflowEventRecord, StorageError> {
    Ok(ScriptWorkflowEventRecord {
        activity_id: row.activity_id.clone(),
        created_at: row.time_created,
        id: row.id.clone(),
        payload: decode_maybe(row.payload_json.as_deref())?,
        phase: row.phase.clone(),
        run_id: row.run_id.clone(),
        sequence: row.sequence,
        type_: row.type_.clone(),
    })
}

/// A task link row as its record.
pub fn decode_task_link(row: &SessionTaskLinkRow) -> SessionTaskLinkRecord {
    SessionTaskLinkRecord {
        activity_id: row.activity_id.clone(),
        agent_type: row.agent_type.clone(),
        child_session_id: row.child_session_id.clone(),
        created_at: row.time_created,
        depth: row.depth,
        id: row.id.clone(),
        label: row.label.clone(),
        model: row.model.clone(),
        parent_link_id: row.parent_link_id.clone(),
        parent_session_id: row.parent_session_id.clone(),
        path: row.path.clone(),
        phase: row.phase.clone(),
        role: row.role.clone(),
        root_workflow_run_id: row.root_workflow_run_id.clone(),
        status: row.status.clone(),
        updated_at: row.time_updated,
    }
}
