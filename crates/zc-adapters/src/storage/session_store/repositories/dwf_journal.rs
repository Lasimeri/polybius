//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal.ts`:
//! the SQLite journal store of the dynamic workflow engine (`dwf_*` tables, migration
//! `0019_dwf_journal`).
//!
//! The store shares the session store's connection ([`SharedDb`]) and takes it for each method,
//! as the TypeScript shares one `DatabaseSync`. `Date.now()` is the store's clock. The read
//! surfaces of the run introspection live in dwf-journal-introspection; this file only delegates.

use std::sync::Arc;

use zc_dwf::{
    ActorRecord, Caps, GetNodeOptions, JournalStoreError, JournalStorePort, ListActorsOptions,
    ListEventsOptions, ListNodesOptions, NodeKind, NodeRecord, RunEvent, RunRecord,
    RunSettlementRecord, RunStatus, StoredEvent,
};
use zc_rt::Clock;

use super::super::errors::StorageError;
use super::super::json::encode_json_of;
use super::super::rows::{SharedDb, SqliteDb, sql_params};
pub use super::dwf_journal_artifacts::{DwfArtifactItem, DwfArtifactItemsQuery};
use super::dwf_journal_artifacts::{count_tagged_reports, list_artifact_items, list_artifact_rows};
use super::dwf_journal_codecs::{
    DwfActorRow, DwfRunDetailRow, DwfRunListItem, DwfRunRow, DwfRunSessionListItem,
    DwfWorldNodeRow, decode_actor, decode_run, encode_result_json, encode_run_settlement,
};
pub use super::dwf_journal_introspection::{
    DwfListRunsQuery, DwfNodeStatusCounts, DwfRunIntrospectionQueries, DwfRunLifeSpan,
};
use super::dwf_journal_introspection::{
    count_nodes_by_status, get_run_row, list_recent_log_events, list_run_life_spans, list_runs,
    list_runs_by_parent_session, list_world_nodes,
};
use super::dwf_journal_pages::{DwfEventPageQuery, list_event_page};
use super::dwf_journal_reads::{
    count_node_rows, get_node_row, list_actor_rows, list_event_rows, list_node_rows,
    sum_result_bytes,
};

/// The journal store over a session database.
pub struct SqliteDwfJournalStore {
    db: Arc<SharedDb>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for SqliteDwfJournalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteDwfJournalStore")
            .finish_non_exhaustive()
    }
}

impl SqliteDwfJournalStore {
    fn with_db<T>(
        &self,
        body: impl FnOnce(&SqliteDb) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        let guard = self.db.lock()?;
        body(&guard)
    }

    fn create_run_inner(&self, record: &RunRecord) -> Result<(), StorageError> {
        let now = self.clock.wall_ms();
        // Logical -> physical (the zero-migration terminal encoding, see dwf-journal-codecs).
        let (status, failure_json) = encode_run_settlement(
            record.status,
            Some(&RunSettlementRecord {
                stop_reason: record.stop_reason,
                superseded_by: record.superseded_by.clone(),
                failure: record.failure.clone(),
                result: None,
            }),
        )?;
        self.with_db(|db| {
            let inserted = db.run(
                r#"
          insert into dwf_run (
            id, parent_session_id, cwd, name, script_text, script_hash, tool_call_id,
            args_json, resumed_from, caps_max_concurrency,
            spent_tokens, status, failure_json, result_json, time_created, time_updated
          ) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          "#,
                &sql_params![
                    &record.run_id,
                    record.parent_session_id.as_deref(),
                    record.cwd.as_deref(),
                    // name, scriptText, cwd, args and lineage are written once, at run creation;
                    // no later writer touches them.
                    record.name.as_deref(),
                    record.script_text.as_deref(),
                    record.script_hash.as_deref(),
                    record.tool_call_id.as_deref(),
                    encode_json_of(record.args.as_ref())?,
                    record.resumed_from.as_deref(),
                    // caps is not write-once metadata: updateRunCaps is its second writer.
                    record.caps.max_concurrency,
                    record.spent_tokens,
                    status.as_str(),
                    failure_json,
                    encode_result_json(record.result.as_ref()),
                    now,
                    now,
                ],
            );
            if let Err(error) = inserted {
                // A duplicate run is the caller's contract error and deserves a readable message;
                // every other failure (FK, disk, constraint) propagates as is.
                if get_run(db, &record.run_id)?.is_some() {
                    return Err(StorageError::error(format!(
                        "dwf journal: run already exists: {}",
                        record.run_id
                    )));
                }
                return Err(error.into());
            }
            Ok(())
        })
    }

    fn update_run_status_inner(
        &self,
        run_id: &str,
        status: RunStatus,
        settlement: Option<&RunSettlementRecord>,
    ) -> Result<(), StorageError> {
        let now = self.clock.wall_ms();
        // Non-terminal = no settlement: when resume turns a run back to running, the previous
        // life's failure_json / result_json must be cleared (a contradictory settlement is
        // cleared the same way).
        if matches!(status, RunStatus::Pending | RunStatus::Running) {
            let changes = self.with_db(|db| {
                Ok(db
                    .run(
                        r#"
          update dwf_run set
            status = ?,
            failure_json = null,
            result_json = null,
            time_updated = ?
          where id = ?
          "#,
                        &sql_params![status.as_str(), now, run_id],
                    )?
                    .changes)
            })?;
            return assert_run_touched(changes, run_id);
        }
        // The terminal state and the result in one write: two UPDATEs would open a crash window
        // that leaves a completed run without result_json. failure_json is rewritten whole (no
        // coalesce: the settlement is the whole truth of that moment); result_json keeps its
        // coalesce (absent = leave alone).
        let (physical, failure_json) = encode_run_settlement(status, settlement)?;
        let result_json = encode_result_json(settlement.and_then(|s| s.result.as_ref()));
        let changes = self.with_db(|db| {
            Ok(db
                .run(
                    r#"
        update dwf_run set
          status = ?,
          failure_json = ?,
          result_json = coalesce(?, result_json),
          time_updated = ?
        where id = ?
        "#,
                    &sql_params![physical.as_str(), failure_json, result_json, now, run_id],
                )?
                .changes)
        })?;
        assert_run_touched(changes, run_id)
    }

    fn narrow_update(
        &self,
        sql: &str,
        params: &[super::super::rows::SqlValue],
        run_id: &str,
    ) -> Result<(), StorageError> {
        let changes = self.with_db(|db| Ok(db.run(sql, params)?.changes))?;
        assert_run_touched(changes, run_id)
    }

    /// Every non-terminal run of a parent session. Deliberately not on the journal port: only
    /// the host's orphan convergence uses it. The terminal set here is an index-friendly
    /// pre-filter; `parent_session_id` must be part of the condition (a sweep without it would
    /// mark sibling sessions' live runs dead).
    pub fn list_non_terminal_runs(
        &self,
        parent_session_id: &str,
    ) -> Result<Vec<RunRecord>, StorageError> {
        self.with_db(|db| {
            // The physical terminal set (failed / cancelled store logical errored / stopped).
            let rows = db.all(
                r#"
        select * from dwf_run
        where parent_session_id = ?
          and status not in ('completed', 'failed', 'cancelled')
        order by id
        "#,
                &sql_params![parent_session_id],
            )?;
            rows.iter()
                .map(|row| decode_run(&DwfRunRow::from_row(row)?))
                .collect()
        })
    }

    /// The runs of a parent session (see dwf-journal-introspection).
    pub fn list_runs_by_parent_session(
        &self,
        parent_session_id: &str,
        limit: i64,
    ) -> Result<Vec<DwfRunSessionListItem>, StorageError> {
        self.with_db(|db| list_runs_by_parent_session(db, parent_session_id, limit))
    }

    fn append_event_inner(
        &self,
        run_id: &str,
        event: &RunEvent,
    ) -> Result<StoredEvent, StorageError> {
        // The time written into time_created goes back to the caller as is, so the append path
        // and a later read report the same moment.
        let time_created = self.clock.wall_ms();
        // Sequence allocation and the insert are one statement: a separate MAX(sequence)+1 read
        // would race between processes sharing the database in WAL mode.
        let row = self.with_db(|db| {
            Ok(db.get(
                r#"
        insert into dwf_event (run_id, sequence, type, payload_json, time_created)
        values (
          ?,
          coalesce((select max(sequence) + 1 from dwf_event where run_id = ?), 0),
          ?, ?, ?
        )
        returning sequence
        "#,
                &sql_params![
                    run_id,
                    run_id,
                    event.type_(),
                    zc_json::stringify::to_string(&event.to_value()),
                    time_created,
                ],
            )?)
        })?;
        let Some(row) = row else {
            return Err(StorageError::error(format!(
                "dwf journal: event insert returned no sequence for run: {run_id}"
            )));
        };
        Ok(StoredEvent {
            sequence: row.int("sequence")?,
            event: event.clone(),
            time_created: Some(time_created),
        })
    }
}

fn get_run(db: &SqliteDb, run_id: &str) -> Result<Option<RunRecord>, StorageError> {
    let row = db.get("select * from dwf_run where id = ?", &sql_params![run_id])?;
    row.map(|row| decode_run(&DwfRunRow::from_row(&row)?))
        .transpose()
}

/// An UPDATE that changed no row is an unknown run; SQLite does not report it, so it fails
/// loudly here.
fn assert_run_touched(changes: i64, run_id: &str) -> Result<(), StorageError> {
    if changes == 0 {
        return Err(StorageError::error(format!(
            "dwf journal: unknown run: {run_id}"
        )));
    }
    Ok(())
}

impl JournalStorePort for SqliteDwfJournalStore {
    fn create_run(&self, record: &RunRecord) -> Result<(), JournalStoreError> {
        Ok(self.create_run_inner(record)?)
    }

    fn get_run(&self, run_id: &str) -> Result<Option<RunRecord>, JournalStoreError> {
        Ok(self.with_db(|db| get_run(db, run_id))?)
    }

    fn update_run_status(
        &self,
        run_id: &str,
        status: RunStatus,
        settlement: Option<&RunSettlementRecord>,
    ) -> Result<(), JournalStoreError> {
        Ok(self.update_run_status_inner(run_id, status, settlement)?)
    }

    fn update_run_usage(&self, run_id: &str, spent_tokens: i64) -> Result<(), JournalStoreError> {
        let now = self.clock.wall_ms();
        Ok(self.narrow_update(
            "update dwf_run set spent_tokens = ?, time_updated = ? where id = ?",
            &sql_params![spent_tokens, now, run_id],
            run_id,
        )?)
    }

    /// The in-place update of this run's concurrency bound: a narrow write of
    /// `caps_max_concurrency` only (status, usage and settlement have their own write paths).
    fn update_run_caps(&self, run_id: &str, caps: Caps) -> Result<(), JournalStoreError> {
        let now = self.clock.wall_ms();
        Ok(self.narrow_update(
            "update dwf_run set caps_max_concurrency = ?, time_updated = ? where id = ?",
            &sql_params![caps.max_concurrency, now, run_id],
            run_id,
        )?)
    }

    /// Writes the effective script back: both columns in one UPDATE (two writes would open a
    /// "new text, old hash" crash window that a resume would hit as ScriptHashMismatch).
    fn update_run_script(
        &self,
        run_id: &str,
        script_text: &str,
        script_hash: &str,
    ) -> Result<(), JournalStoreError> {
        let now = self.clock.wall_ms();
        Ok(self.narrow_update(
            "update dwf_run set script_text = ?, script_hash = ?, time_updated = ? where id = ?",
            &sql_params![script_text, script_hash, now, run_id],
            run_id,
        )?)
    }

    fn put_actor(&self, record: &ActorRecord) -> Result<(), JournalStoreError> {
        let now = self.clock.wall_ms();
        let persona = encode_json_of(record.persona.as_ref())?;
        Ok(self.with_db(|db| {
            db.run(
                r#"
        insert into dwf_actor (
          run_id, site_id, ordinal, name, persona_json, session_id, resolved_model,
          time_created, time_updated
        ) values (?, ?, ?, ?, ?, ?, ?, ?, ?)
        on conflict(run_id, site_id, ordinal) do update set
          name = excluded.name,
          persona_json = excluded.persona_json,
          session_id = excluded.session_id,
          resolved_model = excluded.resolved_model,
          time_updated = excluded.time_updated
        "#,
                &sql_params![
                    &record.run_id,
                    &record.site_id,
                    record.ordinal,
                    record.name.as_deref(),
                    persona,
                    record.session_id.as_deref(),
                    record.resolved_model.as_deref(),
                    now,
                    now,
                ],
            )?;
            Ok(())
        })?)
    }

    fn get_actor(
        &self,
        run_id: &str,
        site_id: &str,
        ordinal: i64,
    ) -> Result<Option<ActorRecord>, JournalStoreError> {
        Ok(self.with_db(|db| {
            let row = db.get(
                "select * from dwf_actor where run_id = ? and site_id = ? and ordinal = ?",
                &sql_params![run_id, site_id, ordinal],
            )?;
            row.map(|row| decode_actor(&DwfActorRow::from_row(&row)?))
                .transpose()
        })?)
    }

    fn list_actors(
        &self,
        run_id: &str,
        opts: &ListActorsOptions,
    ) -> Result<Vec<ActorRecord>, JournalStoreError> {
        Ok(self.with_db(|db| list_actor_rows(db, run_id, opts))?)
    }

    fn put_node(&self, record: &NodeRecord) -> Result<(), JournalStoreError> {
        // Admission (running) -> settlement -> stats backfill share one upsert keyed by (run_id,
        // site_id, ordinal); the upsert replaces the whole row, so writers that backfill a
        // driver-owned column read the node first and write it back whole.
        let now = self.clock.wall_ms();
        let error = encode_json_of(record.error.as_ref())?;
        let stats = encode_json_of(record.stats.as_ref())?;
        let input = encode_json_of(record.input.as_ref())?;
        Ok(self.with_db(|db| {
            db.run(
                r#"
        insert into dwf_node (
          run_id, site_id, ordinal, kind, actor_site_id, actor_ordinal, actor_seq,
          input_hash, status, result_json, error_json, stats_json, message_boundary,
          artifact_id, input_json, time_created, time_updated
        ) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        on conflict(run_id, site_id, ordinal) do update set
          kind = excluded.kind,
          actor_site_id = excluded.actor_site_id,
          actor_ordinal = excluded.actor_ordinal,
          actor_seq = excluded.actor_seq,
          input_hash = excluded.input_hash,
          status = excluded.status,
          result_json = excluded.result_json,
          error_json = excluded.error_json,
          stats_json = excluded.stats_json,
          message_boundary = excluded.message_boundary,
          artifact_id = excluded.artifact_id,
          input_json = excluded.input_json,
          time_updated = excluded.time_updated
        "#,
                &sql_params![
                    &record.run_id,
                    &record.site_id,
                    record.ordinal,
                    record.kind.as_str(),
                    record.actor_site_id.as_deref(),
                    record.actor_ordinal,
                    record.actor_seq,
                    &record.input_hash,
                    record.status.as_str(),
                    encode_result_json(record.result.as_ref()),
                    error,
                    stats,
                    record.message_boundary,
                    record.artifact_id.as_deref(),
                    input,
                    now,
                    now,
                ],
            )?;
            Ok(())
        })?)
    }

    fn get_node(
        &self,
        run_id: &str,
        site_id: &str,
        ordinal: i64,
        opts: Option<&GetNodeOptions>,
    ) -> Result<Option<NodeRecord>, JournalStoreError> {
        Ok(self.with_db(|db| get_node_row(db, run_id, site_id, ordinal, opts))?)
    }

    fn list_nodes(
        &self,
        run_id: &str,
        opts: &ListNodesOptions,
    ) -> Result<Vec<NodeRecord>, JournalStoreError> {
        Ok(self.with_db(|db| list_node_rows(db, run_id, opts))?)
    }

    fn count_nodes(&self, run_id: &str, kind: NodeKind) -> Result<i64, JournalStoreError> {
        Ok(self.with_db(|db| count_node_rows(db, run_id, kind))?)
    }

    fn sum_result_bytes(&self, run_id: &str, kind: NodeKind) -> Result<i64, JournalStoreError> {
        Ok(self.with_db(|db| sum_result_bytes(db, run_id, kind))?)
    }

    fn append_event(
        &self,
        run_id: &str,
        event: &RunEvent,
    ) -> Result<StoredEvent, JournalStoreError> {
        Ok(self.append_event_inner(run_id, event)?)
    }

    fn list_events(
        &self,
        run_id: &str,
        opts: &ListEventsOptions,
    ) -> Result<Vec<StoredEvent>, JournalStoreError> {
        Ok(self.with_db(|db| list_event_rows(db, run_id, opts))?)
    }
}

impl DwfRunIntrospectionQueries for SqliteDwfJournalStore {
    fn count_nodes_by_status(&self, run_id: &str) -> Result<DwfNodeStatusCounts, StorageError> {
        self.with_db(|db| count_nodes_by_status(db, run_id))
    }

    fn get_run_row(&self, run_id: &str) -> Result<Option<DwfRunDetailRow>, StorageError> {
        self.with_db(|db| get_run_row(db, run_id))
    }

    fn list_artifact_items(
        &self,
        run_id: &str,
        artifact_id: &str,
        query: &DwfArtifactItemsQuery,
    ) -> Result<(Vec<DwfArtifactItem>, bool), StorageError> {
        self.with_db(|db| list_artifact_items(db, run_id, artifact_id, query))
    }

    fn list_event_page(
        &self,
        run_id: &str,
        query: &DwfEventPageQuery,
    ) -> Result<(Vec<StoredEvent>, bool), StorageError> {
        self.with_db(|db| list_event_page(db, run_id, query))
    }

    fn list_artifact_rows(&self, run_id: &str) -> Result<Vec<NodeRecord>, StorageError> {
        self.with_db(|db| list_artifact_rows(db, run_id))
    }

    fn count_tagged_reports(&self, run_id: &str) -> Result<Vec<(String, i64)>, StorageError> {
        self.with_db(|db| count_tagged_reports(db, run_id))
    }

    fn list_recent_log_events(
        &self,
        run_id: &str,
        limit: i64,
    ) -> Result<Vec<StoredEvent>, StorageError> {
        self.with_db(|db| list_recent_log_events(db, run_id, limit))
    }

    fn list_runs(&self, query: &DwfListRunsQuery) -> Result<Vec<DwfRunListItem>, StorageError> {
        self.with_db(|db| list_runs(db, query))
    }

    fn list_run_life_spans(&self, run_id: &str) -> Result<Vec<DwfRunLifeSpan>, StorageError> {
        self.with_db(|db| list_run_life_spans(db, run_id))
    }

    fn list_world_nodes(&self, run_id: &str) -> Result<Vec<DwfWorldNodeRow>, StorageError> {
        self.with_db(|db| list_world_nodes(db, run_id))
    }
}

/// Opens a dwf journal view on an existing session database (the tables come from migration
/// `0019_dwf_journal`).
pub fn create_dwf_journal_store(
    db: Arc<SharedDb>,
    clock: Arc<dyn Clock>,
) -> Arc<SqliteDwfJournalStore> {
    Arc::new(SqliteDwfJournalStore { db, clock })
}
