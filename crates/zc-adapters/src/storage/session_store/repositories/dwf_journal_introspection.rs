//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-introspection.ts`:
//! the host-side run introspection reads (the data source of the read-only `ListWorkflowRuns` /
//! `GetWorkflowRun` tools, the board, the workspace transcript).
//!
//! The engine's `JournalStorePort` is deliberately not widened with these: the engine reads and
//! writes only its own run by id and never enumerates or aggregates. Consumers probe for the
//! capability; [`DwfRunIntrospectionQueries`] is the single signature source between host and
//! adapter.

use serde::{Deserialize, Serialize};
use zc_dwf::{NodeRecord, NodeRecordStatus, RunStatus, StoredEvent};

use super::super::errors::StorageError;
use super::super::rows::{IntoSql, SqlValue, SqliteDb, sql_params};
use super::dwf_journal_artifacts::{DwfArtifactItem, DwfArtifactItemsQuery};
use super::dwf_journal_codecs::{
    DwfNodeRow, DwfRunDetailRow, DwfRunListItem, DwfRunMetadataRow, DwfRunRow,
    DwfRunSessionListItem, DwfWorldNodeRow, decode_event, decode_node, decode_run_detail_row,
    decode_run_list_item, decode_run_session_list_item, encode_run_status_predicate,
};
use super::dwf_journal_pages::DwfEventPageQuery;

/// The query of [`DwfRunIntrospectionQueries::list_runs`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DwfListRunsQuery {
    /// The project key, a literal match of `dwf_run.cwd`. Optional: absent enumerates across
    /// all projects (the global variant of `workflows/runs`).
    pub cwd: Option<String>,
    /// The row limit, required. Clamping belongs to the caller; the store adds no ceiling of
    /// its own (callers legitimately pass "clamp limit + 1" to detect truncation).
    pub limit: i64,
    /// An optional status subset; absent = no filter, empty = matches nothing.
    pub statuses: Option<Vec<RunStatus>>,
    /// An optional run name (`dwf_run.name`, literal match), pushed into SQL.
    pub name: Option<String>,
}

/// Node counts by status (every `NodeRecordStatus` key is always present).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DwfNodeStatusCounts {
    pub completed: i64,
    pub failed: i64,
    pub running: i64,
}

/// One life of a run (one `run-started` up to its last event), epoch ms; both times come from
/// `dwf_event.time_created`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DwfRunLifeSpan {
    pub started_at: i64,
    pub last_activity_at: i64,
}

/// The host-side run introspection surface.
pub trait DwfRunIntrospectionQueries {
    fn count_nodes_by_status(&self, run_id: &str) -> Result<DwfNodeStatusCounts, StorageError>;
    fn get_run_row(&self, run_id: &str) -> Result<Option<DwfRunDetailRow>, StorageError>;
    fn list_artifact_items(
        &self,
        run_id: &str,
        artifact_id: &str,
        query: &DwfArtifactItemsQuery,
    ) -> Result<(Vec<DwfArtifactItem>, bool), StorageError>;
    /// One page of the event log with both bounds; `hasMore` is decided by the store.
    fn list_event_page(
        &self,
        run_id: &str,
        query: &DwfEventPageQuery,
    ) -> Result<(Vec<StoredEvent>, bool), StorageError>;
    fn list_artifact_rows(&self, run_id: &str) -> Result<Vec<NodeRecord>, StorageError>;
    /// The tagged report count of each preset artifact (`group by artifact_id`).
    fn count_tagged_reports(&self, run_id: &str) -> Result<Vec<(String, i64)>, StorageError>;
    fn list_recent_log_events(
        &self,
        run_id: &str,
        limit: i64,
    ) -> Result<Vec<StoredEvent>, StorageError>;
    fn list_runs(&self, query: &DwfListRunsQuery) -> Result<Vec<DwfRunListItem>, StorageError>;
    /// The activity interval of each life of the run, in order (a run has one life per
    /// resume).
    fn list_run_life_spans(&self, run_id: &str) -> Result<Vec<DwfRunLifeSpan>, StorageError>;
    /// The run's world-read / world-run rows in insertion order with journal timestamps,
    /// without `result_json`.
    fn list_world_nodes(&self, run_id: &str) -> Result<Vec<DwfWorldNodeRow>, StorageError>;
}

/// Runs by project, most recently updated first; cwd, statuses, order and limit all in SQL.
/// Rows are the narrow projection (no failure / result).
pub fn list_runs(
    db: &SqliteDb,
    query: &DwfListRunsQuery,
) -> Result<Vec<DwfRunListItem>, StorageError> {
    // An empty status set matches nothing (treating it as "no filter" would silently disable an
    // explicit filter); limit <= 0 is an empty page. The floor is here, no ceiling.
    if query.statuses.as_ref().is_some_and(Vec::is_empty) {
        return Ok(Vec::new());
    }
    if query.limit <= 0 {
        return Ok(Vec::new());
    }

    let cwd_filter = if query.cwd.is_none() {
        ""
    } else {
        " and cwd = ?"
    };
    let status_predicate = query.statuses.as_deref().map(encode_run_status_predicate);
    let status_filter = match &status_predicate {
        None => String::new(),
        Some((sql, _)) => format!(" and {sql}"),
    };
    let name_filter = if query.name.is_none() {
        ""
    } else {
        " and name = ?"
    };
    let mut params: Vec<SqlValue> = Vec::new();
    if let Some(cwd) = &query.cwd {
        params.push(cwd.into_sql());
    }
    if let Some((_, status_params)) = &status_predicate {
        params.extend(status_params.iter().map(|param| param.into_sql()));
    }
    if let Some(name) = &query.name {
        params.push(name.into_sql());
    }
    params.push(SqlValue::Integer(query.limit));
    let rows = db.all(
        &format!(
            r#"
      select
        id, parent_session_id, cwd, name, script_text, script_hash, tool_call_id,
        args_json, resumed_from, caps_max_concurrency,
        spent_tokens, status, failure_json, time_created, time_updated
      from dwf_run
      where 1 = 1{cwd_filter}{status_filter}{name_filter}
      order by time_updated desc
      limit ?
      "#
        ),
        &params,
    )?;
    rows.iter()
        .map(|row| decode_run_list_item(&DwfRunMetadataRow::from_row(row)?))
        .collect()
}

/// One run's whole row with journal timestamps (read from the journal, never a memory
/// snapshot).
pub fn get_run_row(db: &SqliteDb, run_id: &str) -> Result<Option<DwfRunDetailRow>, StorageError> {
    let row = db.get("select * from dwf_run where id = ?", &sql_params![run_id])?;
    row.map(|row| decode_run_detail_row(&DwfRunRow::from_row(&row)?))
        .transpose()
}

/// The run's nodes counted by status in SQL (all three keys present).
pub fn count_nodes_by_status(
    db: &SqliteDb,
    run_id: &str,
) -> Result<DwfNodeStatusCounts, StorageError> {
    let rows = db.all(
        "select status, count(*) as total from dwf_node where run_id = ? group by status",
        &sql_params![run_id],
    )?;
    let mut counts = DwfNodeStatusCounts::default();
    for row in &rows {
        let total = row.int("total")?;
        match NodeRecordStatus::parse(&row.text("status")?) {
            Some(NodeRecordStatus::Running) => counts.running = total,
            Some(NodeRecordStatus::Completed) => counts.completed = total,
            Some(NodeRecordStatus::Failed) => counts.failed = total,
            None => {}
        }
    }
    Ok(counts)
}

/// The run's last N `log` events in order (read newest first with a limit, then reversed).
pub fn list_recent_log_events(
    db: &SqliteDb,
    run_id: &str,
    limit: i64,
) -> Result<Vec<StoredEvent>, StorageError> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    let rows = db.all(
        "select * from dwf_event where run_id = ? and type = 'log' order by sequence desc limit ?",
        &sql_params![run_id, limit],
    )?;
    rows.iter()
        .rev()
        .map(|row| {
            decode_event(
                &row.text("payload_json")?,
                row.int("sequence")?,
                row.int("time_created")?,
            )
        })
        .collect()
}

/// Each life of the run (`run-started` time -> the time of that life's last event), in order,
/// in one SQL query without decoding a payload.
pub fn list_run_life_spans(
    db: &SqliteDb,
    run_id: &str,
) -> Result<Vec<DwfRunLifeSpan>, StorageError> {
    let rows = db.all(
        r#"
      with lives as (
        select sequence, time_created,
               lead(sequence) over (order by sequence) as next_sequence
        from dwf_event
        where run_id = ? and type = 'run-started'
      )
      select
        l.time_created as started_at,
        (
          select e.time_created
          from dwf_event e
          where e.run_id = ?
            and e.sequence >= l.sequence
            and (l.next_sequence is null or e.sequence < l.next_sequence)
          order by e.sequence desc
          limit 1
        ) as last_activity_at
      from lives l
      order by l.sequence
      "#,
        &sql_params![run_id, run_id],
    )?;
    rows.iter()
        .map(|row| {
            let started_at = row.int("started_at")?;
            Ok(DwfRunLifeSpan {
                started_at,
                last_activity_at: row.opt_int("last_activity_at")?.unwrap_or(started_at),
            })
        })
        .collect()
}

/// The runs of a parent session (most recently updated first, at most `limit`), without
/// `result_json` but with `failure_json` (the resumable predicate needs the failure code).
pub fn list_runs_by_parent_session(
    db: &SqliteDb,
    parent_session_id: &str,
    limit: i64,
) -> Result<Vec<DwfRunSessionListItem>, StorageError> {
    let rows = db.all(
        r#"
      select
        id, parent_session_id, cwd, name, script_text, script_hash, tool_call_id,
        args_json, resumed_from, caps_max_concurrency,
        spent_tokens, status, failure_json, time_created, time_updated
      from dwf_run
      where parent_session_id = ?
      order by time_updated desc, id desc
      limit ?
      "#,
        &sql_params![parent_session_id, limit.max(0)],
    )?;
    rows.iter()
        .map(|row| decode_run_session_list_item(&DwfRunMetadataRow::from_row(row)?))
        .collect()
}

/// The run's world-read / world-run nodes with sizes computed in SQL (the body never leaves
/// the database).
pub fn list_world_nodes(db: &SqliteDb, run_id: &str) -> Result<Vec<DwfWorldNodeRow>, StorageError> {
    let rows = db.all(
        r#"
      select
        run_id, site_id, ordinal, kind, actor_site_id, actor_ordinal, actor_seq, input_hash,
        status, error_json, stats_json, message_boundary, artifact_id, input_json,
        length(cast(result_json as blob)) as result_bytes,
        case when json_type(result_json) = 'array' then json_array_length(result_json) end
          as result_count,
        case when json_type(result_json) = 'object' then json_extract(result_json, '$.exitCode') end
          as exit_code,
        case when json_type(result_json) = 'object'
          then length(cast(json_extract(result_json, '$.stdout') as blob)) end as stdout_bytes,
        case when json_type(result_json) = 'object'
          then length(cast(json_extract(result_json, '$.stderr') as blob)) end as stderr_bytes,
        time_created, time_updated
      from dwf_node
      where run_id = ? and kind in ('world-read', 'world-run')
      order by id
      "#,
        &sql_params![run_id],
    )?;
    rows.iter()
        .map(|row| {
            let node = decode_node(&DwfNodeRow::from_row(row)?)?;
            Ok(DwfWorldNodeRow {
                node,
                time_created: row.int("time_created")?,
                time_updated: row.int("time_updated")?,
                result_bytes: row.opt_int("result_bytes")?,
                result_count: row.opt_int("result_count")?,
                // `typeof exit_code === "number"`: an integer-valued number; text and objects
                // are absent.
                exit_code: match row.get("exit_code") {
                    Some(SqlValue::Integer(code)) => Some(*code),
                    Some(SqlValue::Real(code)) if code.fract() == 0.0 => {
                        row.opt_int("exit_code")?
                    }
                    _ => None,
                },
                stdout_bytes: row.opt_int("stdout_bytes")?,
                stderr_bytes: row.opt_int("stderr_bytes")?,
            })
        })
        .collect()
}
