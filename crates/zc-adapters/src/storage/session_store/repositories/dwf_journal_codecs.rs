//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-codecs.ts`:
//! rows of the `dwf_*` journal tables to the engine's records, and the physical / logical run
//! status mapping.
//!
//! The physical vocabulary of `dwf_run.status` is the CHECK set of migration 0019 (not
//! migrated). The logical vocabulary is the engine's `RunStatus` (`errored` / `stopped`); the
//! mapping between the two lives only in this file:
//!
//! | logical                   | physical status | failure_json                                          |
//! | ------------------------- | --------------- | ----------------------------------------------------- |
//! | stopped{reason, error?}   | cancelled       | `{"stopReason": ..., "error"?: WorkflowErrorJson}` envelope |
//! | errored{error}            | failed          | WorkflowErrorJson as is                               |
//! | completed/pending/running | same name       | unchanged                                             |
//!
//! Decoding (historical rows are not backfilled): `cancelled` -> stopped, reason = the
//! envelope's stopReason, absent (old rows) => `user`; `failed` + code `Interrupted` ->
//! stopped(interrupted) (old orphan-convergence rows); every other `failed` -> errored. Accepted
//! imprecision: historical cancelled rows without a reason all decode as user (including those a
//! TaskStop stopped).
//!
//! Differences from the TypeScript: the list and detail items are a [`RunRecord`] (flattened)
//! plus timestamps, so their JSON keys follow the record's declaration order rather than the
//! order the TypeScript decoder assigns them; failure / result are left out of list items by
//! leaving those fields `None`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_dwf::{
    ActorRecord, AskStats, Caps, NodeKind, NodeRecord, NodeRecordStatus, PersonaSpec, RunEvent,
    RunRecord, RunSettlementRecord, RunStatus, RunStopReason, StoredEvent, WorkflowErrorJson,
    WorldReadInput,
};

use super::super::errors::StorageError;
use super::super::json::{decode_json, parse_json};
use super::super::rows::Row;

/// The physical vocabulary of `dwf_run.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DwfRunPhysicalStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl DwfRunPhysicalStatus {
    /// The column text.
    pub fn as_str(self) -> &'static str {
        match self {
            DwfRunPhysicalStatus::Pending => "pending",
            DwfRunPhysicalStatus::Running => "running",
            DwfRunPhysicalStatus::Completed => "completed",
            DwfRunPhysicalStatus::Failed => "failed",
            DwfRunPhysicalStatus::Cancelled => "cancelled",
        }
    }

    /// Parses the column text.
    pub fn parse(text: &str) -> Result<DwfRunPhysicalStatus, StorageError> {
        Ok(match text {
            "pending" => DwfRunPhysicalStatus::Pending,
            "running" => DwfRunPhysicalStatus::Running,
            "completed" => DwfRunPhysicalStatus::Completed,
            "failed" => DwfRunPhysicalStatus::Failed,
            "cancelled" => DwfRunPhysicalStatus::Cancelled,
            other => {
                return Err(StorageError::Error {
                    name: "TypeError".to_string(),
                    message: format!("unknown dwf_run.status {other:?}"),
                });
            }
        })
    }
}

/// The logical terminal triple: status + stop reason (+ successor) + structured failure.
struct DwfRunSettlementFields {
    status: RunStatus,
    stop_reason: Option<RunStopReason>,
    superseded_by: Option<String>,
    failure: Option<WorkflowErrorJson>,
}

const INTERRUPTED_CODE: &str = "Interrupted";

/// The physical column values of a logical status (+ settlement): the only write entry
/// (createRun / updateRunStatus).
pub fn encode_run_settlement(
    status: RunStatus,
    settlement: Option<&RunSettlementRecord>,
) -> Result<(DwfRunPhysicalStatus, Option<String>), StorageError> {
    let encode = |failure: Option<&WorkflowErrorJson>| -> Result<Option<String>, StorageError> {
        failure
            .map(|failure| {
                zc_json::stringify::stringify(failure).map_err(|error| StorageError::json(&error))
            })
            .transpose()
    };
    Ok(match status {
        RunStatus::Stopped => {
            // The envelope `{ stopReason, supersededBy?, error? }`, in that key order.
            let mut envelope = Map::new();
            let reason = settlement
                .and_then(|s| s.stop_reason)
                .unwrap_or(RunStopReason::User);
            envelope.insert("stopReason".to_string(), Value::from(reason.as_str()));
            if let Some(superseded_by) = settlement.and_then(|s| s.superseded_by.as_ref()) {
                envelope.insert(
                    "supersededBy".to_string(),
                    Value::from(superseded_by.clone()),
                );
            }
            if let Some(failure) = settlement.and_then(|s| s.failure.as_ref()) {
                envelope.insert(
                    "error".to_string(),
                    serde_json::to_value(failure).map_err(|error| StorageError::json(&error))?,
                );
            }
            (
                DwfRunPhysicalStatus::Cancelled,
                Some(zc_json::stringify::to_string(&Value::Object(envelope))),
            )
        }
        RunStatus::Errored => (
            DwfRunPhysicalStatus::Failed,
            encode(settlement.and_then(|s| s.failure.as_ref()))?,
        ),
        RunStatus::Completed => (
            DwfRunPhysicalStatus::Completed,
            encode(settlement.and_then(|s| s.failure.as_ref()))?,
        ),
        RunStatus::Pending => (DwfRunPhysicalStatus::Pending, None),
        RunStatus::Running => (DwfRunPhysicalStatus::Running, None),
    })
}

/// The logical triple of the physical column values: the only read entry (full records and
/// list rows alike).
fn decode_run_settlement(
    status: DwfRunPhysicalStatus,
    failure_json: Option<&str>,
) -> Result<DwfRunSettlementFields, StorageError> {
    let raw = decode_json::<Value>(failure_json)?;
    let as_failure =
        |value: &Value| serde_json::from_value::<WorkflowErrorJson>(value.clone()).ok();
    Ok(match status {
        DwfRunPhysicalStatus::Cancelled => {
            let mut fields = DwfRunSettlementFields {
                status: RunStatus::Stopped,
                stop_reason: Some(RunStopReason::User),
                superseded_by: None,
                failure: None,
            };
            if let Some(Value::Object(raw)) = &raw
                && let Some(reason) = raw
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .and_then(RunStopReason::parse)
            {
                fields.stop_reason = Some(reason);
                if let Some(superseded_by) = raw
                    .get("supersededBy")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                {
                    fields.superseded_by = Some(superseded_by.to_string());
                }
                if let Some(error) = raw.get("error") {
                    fields.failure = as_failure(error);
                }
            }
            fields
        }
        DwfRunPhysicalStatus::Failed => {
            let failure = raw.as_ref().and_then(as_failure);
            if failure
                .as_ref()
                .is_some_and(|failure| failure.code.as_str() == INTERRUPTED_CODE)
            {
                DwfRunSettlementFields {
                    status: RunStatus::Stopped,
                    stop_reason: Some(RunStopReason::Interrupted),
                    superseded_by: None,
                    failure,
                }
            } else {
                DwfRunSettlementFields {
                    status: RunStatus::Errored,
                    stop_reason: None,
                    superseded_by: None,
                    failure,
                }
            }
        }
        DwfRunPhysicalStatus::Completed => DwfRunSettlementFields {
            status: RunStatus::Completed,
            stop_reason: None,
            superseded_by: None,
            failure: raw.as_ref().and_then(as_failure),
        },
        DwfRunPhysicalStatus::Pending => DwfRunSettlementFields {
            status: RunStatus::Pending,
            stop_reason: None,
            superseded_by: None,
            failure: None,
        },
        DwfRunPhysicalStatus::Running => DwfRunSettlementFields {
            status: RunStatus::Running,
            stop_reason: None,
            superseded_by: None,
            failure: None,
        },
    })
}

/// A logical status filter as an SQL predicate (the pushdown of `listRuns`' statuses).
/// `stopped` / `errored` share the physical `failed` value and are told apart by the code in
/// `failure_json`, in SQL (filtering a page afterwards would distort limit and truncation
/// detection).
pub fn encode_run_status_predicate(statuses: &[RunStatus]) -> (String, Vec<String>) {
    let mut clauses: Vec<&str> = Vec::new();
    let mut params: Vec<String> = Vec::new();
    for status in statuses {
        match status {
            RunStatus::Stopped => {
                clauses.push(
                    "(status = 'cancelled' or (status = 'failed' and json_extract(failure_json, '$.code') = ?))",
                );
                params.push(INTERRUPTED_CODE.to_string());
            }
            RunStatus::Errored => {
                clauses.push(
                    "(status = 'failed' and coalesce(json_extract(failure_json, '$.code'), '') <> ?)",
                );
                params.push(INTERRUPTED_CODE.to_string());
            }
            other => {
                clauses.push("status = ?");
                params.push(other.as_str().to_string());
            }
        }
    }
    let sql = if clauses.is_empty() {
        "0".to_string()
    } else {
        format!("({})", clauses.join(" or "))
    };
    (sql, params)
}

/// The metadata columns of `dwf_run` (everything but the possibly large `result_json`). List
/// queries select only these. `resumed_from` belongs here: the "absent = not an amendment" rule
/// needs the column really selected.
#[derive(Debug, Clone, PartialEq)]
pub struct DwfRunMetadataRow {
    pub args_json: Option<String>,
    pub caps_max_concurrency: i64,
    pub cwd: Option<String>,
    pub failure_json: Option<String>,
    pub id: String,
    pub name: Option<String>,
    pub parent_session_id: Option<String>,
    /// The amend-resume lineage pointer.
    pub resumed_from: Option<String>,
    pub script_hash: Option<String>,
    pub script_text: Option<String>,
    /// Run-level token usage (formerly budget_spent).
    pub spent_tokens: i64,
    /// The physical vocabulary (see the file header).
    pub status: DwfRunPhysicalStatus,
    pub time_created: i64,
    pub time_updated: i64,
    pub tool_call_id: Option<String>,
}

impl DwfRunMetadataRow {
    /// Reads the metadata columns of a row.
    pub fn from_row(row: &Row) -> Result<DwfRunMetadataRow, StorageError> {
        Ok(DwfRunMetadataRow {
            args_json: row.opt_text("args_json")?,
            caps_max_concurrency: row.int("caps_max_concurrency")?,
            cwd: row.opt_text("cwd")?,
            failure_json: row.opt_text("failure_json")?,
            id: row.text("id")?,
            name: row.opt_text("name")?,
            parent_session_id: row.opt_text("parent_session_id")?,
            resumed_from: row.opt_text("resumed_from")?,
            script_hash: row.opt_text("script_hash")?,
            script_text: row.opt_text("script_text")?,
            spent_tokens: row.int("spent_tokens")?,
            status: DwfRunPhysicalStatus::parse(&row.text("status")?)?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            tool_call_id: row.opt_text("tool_call_id")?,
        })
    }
}

/// A whole `dwf_run` row.
#[derive(Debug, Clone, PartialEq)]
pub struct DwfRunRow {
    pub metadata: DwfRunMetadataRow,
    pub result_json: Option<String>,
}

impl DwfRunRow {
    /// Reads a `select *` row.
    pub fn from_row(row: &Row) -> Result<DwfRunRow, StorageError> {
        Ok(DwfRunRow {
            metadata: DwfRunMetadataRow::from_row(row)?,
            result_json: row.opt_text("result_json")?,
        })
    }
}

/// The journal timestamps of a run row (`RunRecord` deliberately has no times, the read
/// surfaces report created / updated).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DwfRunTimestamps {
    pub time_created: i64,
    pub time_updated: i64,
}

/// The session list row is the metadata row.
pub type DwfRunSessionRow = DwfRunMetadataRow;

/// A run record with its journal timestamps (`RunRecord` deliberately has no times; the read
/// surfaces report created/updated). As a list item `failure` and `result` are absent, as a
/// session list item only `result` is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DwfRunListItem {
    #[serde(flatten)]
    pub run: RunRecord,
    pub time_created: i64,
    pub time_updated: i64,
}

/// A detail row: the whole `RunRecord` plus timestamps.
pub type DwfRunDetailRow = DwfRunListItem;

/// A session list row: list item plus `failure`, still without `result`.
pub type DwfRunSessionListItem = DwfRunListItem;

/// A `dwf_actor` row.
#[derive(Debug, Clone, PartialEq)]
pub struct DwfActorRow {
    pub id: i64,
    pub name: Option<String>,
    pub ordinal: i64,
    pub persona_json: Option<String>,
    pub resolved_model: Option<String>,
    pub run_id: String,
    pub session_id: Option<String>,
    pub site_id: String,
    pub time_created: i64,
    pub time_updated: i64,
}

impl DwfActorRow {
    /// Reads a row; `persona_json` may be left out of the selection (then `None`).
    pub fn from_row(row: &Row) -> Result<DwfActorRow, StorageError> {
        Ok(DwfActorRow {
            id: row.int("id")?,
            name: row.opt_text("name")?,
            ordinal: row.int("ordinal")?,
            persona_json: if row.get("persona_json").is_some() {
                row.opt_text("persona_json")?
            } else {
                None
            },
            resolved_model: row.opt_text("resolved_model")?,
            run_id: row.text("run_id")?,
            session_id: row.opt_text("session_id")?,
            site_id: row.text("site_id")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

/// A `dwf_node` row.
#[derive(Debug, Clone, PartialEq)]
pub struct DwfNodeRow {
    pub actor_ordinal: Option<i64>,
    pub actor_seq: Option<i64>,
    pub actor_site_id: Option<String>,
    /// The id of a user-facing artifact (`kind = 'artifact'` rows and tagged report rows).
    pub artifact_id: Option<String>,
    pub error_json: Option<String>,
    pub id: i64,
    pub input_hash: String,
    /// The bounded `{op, args}` of world-read / world-run rows.
    pub input_json: Option<String>,
    pub kind: NodeKind,
    /// The actor session's message log length after the ask.
    pub message_boundary: Option<i64>,
    pub ordinal: i64,
    pub result_json: Option<String>,
    pub run_id: String,
    pub site_id: String,
    pub stats_json: Option<String>,
    pub status: NodeRecordStatus,
    pub time_created: i64,
    pub time_updated: i64,
}

fn node_kind(text: &str) -> Result<NodeKind, StorageError> {
    NodeKind::parse(text).ok_or_else(|| StorageError::Error {
        name: "TypeError".to_string(),
        message: format!("unknown dwf_node.kind {text:?}"),
    })
}

impl DwfNodeRow {
    /// Reads a row; `id` and `result_json` may be left out of the selection (then 0 and `None`,
    /// as the workspace read builds the row).
    pub fn from_row(row: &Row) -> Result<DwfNodeRow, StorageError> {
        let status = row.text("status")?;
        Ok(DwfNodeRow {
            actor_ordinal: row.opt_int("actor_ordinal")?,
            actor_seq: row.opt_int("actor_seq")?,
            actor_site_id: row.opt_text("actor_site_id")?,
            artifact_id: row.opt_text("artifact_id")?,
            error_json: row.opt_text("error_json")?,
            id: if row.get("id").is_some() {
                row.int("id")?
            } else {
                0
            },
            input_hash: row.text("input_hash")?,
            input_json: row.opt_text("input_json")?,
            kind: node_kind(&row.text("kind")?)?,
            message_boundary: row.opt_int("message_boundary")?,
            ordinal: row.int("ordinal")?,
            result_json: if row.get("result_json").is_some() {
                row.opt_text("result_json")?
            } else {
                None
            },
            run_id: row.text("run_id")?,
            site_id: row.text("site_id")?,
            stats_json: row.opt_text("stats_json")?,
            status: NodeRecordStatus::parse(&status).ok_or_else(|| StorageError::Error {
                name: "TypeError".to_string(),
                message: format!("unknown dwf_node.status {status:?}"),
            })?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

/// A row of the workspace read surface: a world-read / world-run `NodeRecord` without `result`
/// plus journal timestamps and sizes computed in SQL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DwfWorldNodeRow {
    #[serde(flatten)]
    pub node: NodeRecord,
    pub time_created: i64,
    pub time_updated: i64,
    /// The UTF-8 byte length of `result_json`; absent while unsettled or failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_bytes: Option<i64>,
    /// The element count when the body is a JSON array.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_count: Option<i64>,
    /// The `exitCode` of a settled `world.run` body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    /// The UTF-8 byte lengths of a settled `world.run`'s `stdout` / `stderr`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<i64>,
}

/// A `dwf_event` row.
#[derive(Debug, Clone, PartialEq)]
pub struct DwfEventRow {
    pub id: i64,
    pub payload_json: String,
    pub run_id: String,
    pub sequence: i64,
    pub time_created: i64,
    pub type_: String,
}

/// `encodeResultJson`: the `result` column codec. `null` is a legitimate ask result, so only
/// `undefined` (`None`) maps to SQL NULL.
pub fn encode_result_json(value: Option<&Value>) -> Option<String> {
    value.map(zc_json::stringify::to_string)
}

/// The metadata part of a run record; full records and list rows both start here.
fn decode_run_metadata(row: &DwfRunMetadataRow) -> Result<RunRecord, StorageError> {
    let settlement = decode_run_settlement(row.status, row.failure_json.as_deref())?;
    // Rows written before a column existed are NULL there and decode as absent keys.
    let args = match &row.args_json {
        Some(text) => match parse_json(text)? {
            Value::Object(args) => Some(args),
            _ => Some(Map::new()),
        },
        None => None,
    };
    Ok(RunRecord {
        run_id: row.id.clone(),
        parent_session_id: row.parent_session_id.clone(),
        cwd: row.cwd.clone(),
        name: row.name.clone(),
        tool_call_id: row.tool_call_id.clone(),
        script_text: row.script_text.clone(),
        script_hash: row.script_hash.clone(),
        args,
        resumed_from: row.resumed_from.clone(),
        caps: Caps {
            max_concurrency: row.caps_max_concurrency,
        },
        spent_tokens: row.spent_tokens,
        status: settlement.status,
        stop_reason: settlement.stop_reason,
        superseded_by: settlement.superseded_by,
        failure: None,
        result: None,
    })
}

/// A whole run row as a [`RunRecord`].
pub fn decode_run(row: &DwfRunRow) -> Result<RunRecord, StorageError> {
    let mut record = decode_run_metadata(&row.metadata)?;
    record.failure =
        decode_run_settlement(row.metadata.status, row.metadata.failure_json.as_deref())?.failure;
    // Older rows have no value (NULL): an absent key, never undefined or an error. `null` takes
    // the same JSON.parse path, so a legitimate null result stays present.
    if let Some(result_json) = &row.result_json {
        record.result = Some(parse_json(result_json)?);
    }
    Ok(record)
}

/// A list row: metadata + timestamps.
pub fn decode_run_list_item(row: &DwfRunMetadataRow) -> Result<DwfRunListItem, StorageError> {
    Ok(DwfRunListItem {
        run: decode_run_metadata(row)?,
        time_created: row.time_created,
        time_updated: row.time_updated,
    })
}

/// A detail row: the whole record + timestamps.
pub fn decode_run_detail_row(row: &DwfRunRow) -> Result<DwfRunDetailRow, StorageError> {
    Ok(DwfRunListItem {
        run: decode_run(row)?,
        time_created: row.metadata.time_created,
        time_updated: row.metadata.time_updated,
    })
}

/// A session list row: metadata + timestamps + failure (result_json is not selected).
pub fn decode_run_session_list_item(
    row: &DwfRunSessionRow,
) -> Result<DwfRunSessionListItem, StorageError> {
    let mut item = decode_run_list_item(row)?;
    item.run.failure = decode_run_settlement(row.status, row.failure_json.as_deref())?.failure;
    Ok(item)
}

/// An actor row as an [`ActorRecord`].
pub fn decode_actor(row: &DwfActorRow) -> Result<ActorRecord, StorageError> {
    Ok(ActorRecord {
        run_id: row.run_id.clone(),
        site_id: row.site_id.clone(),
        ordinal: row.ordinal,
        name: row.name.clone(),
        persona: decode_json::<PersonaSpec>(row.persona_json.as_deref())?,
        session_id: row.session_id.clone(),
        resolved_model: row.resolved_model.clone(),
    })
}

/// A node row as a [`NodeRecord`].
pub fn decode_node(row: &DwfNodeRow) -> Result<NodeRecord, StorageError> {
    Ok(NodeRecord {
        run_id: row.run_id.clone(),
        site_id: row.site_id.clone(),
        ordinal: row.ordinal,
        kind: row.kind,
        actor_site_id: row.actor_site_id.clone(),
        actor_ordinal: row.actor_ordinal,
        actor_seq: row.actor_seq,
        input_hash: row.input_hash.clone(),
        status: row.status,
        result: row.result_json.as_deref().map(parse_json).transpose()?,
        error: decode_json::<WorkflowErrorJson>(row.error_json.as_deref())?,
        stats: decode_json::<AskStats>(row.stats_json.as_deref())?,
        // `0` is a legitimate boundary (zero messages copied).
        artifact_id: row.artifact_id.clone(),
        input: decode_json::<WorldReadInput>(row.input_json.as_deref())?,
        message_boundary: row.message_boundary,
    })
}

/// An event row (payload, sequence, time) as a [`StoredEvent`]. The time is always written:
/// the column has had a value since 0019.
pub fn decode_event(
    payload_json: &str,
    sequence: i64,
    time_created: i64,
) -> Result<StoredEvent, StorageError> {
    let event = RunEvent::from_value(parse_json(payload_json)?)
        .map_err(|error| StorageError::json(&error))?;
    Ok(StoredEvent {
        sequence,
        event,
        time_created: Some(time_created),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_dwf::WorkflowErrorCode;

    #[test]
    fn stopped_runs_write_the_envelope_and_read_it_back() {
        let settlement = RunSettlementRecord {
            stop_reason: Some(RunStopReason::Superseded),
            superseded_by: Some("run_2".into()),
            failure: None,
            result: None,
        };
        let (status, failure_json) =
            encode_run_settlement(RunStatus::Stopped, Some(&settlement)).expect("encodes");
        assert_eq!(status, DwfRunPhysicalStatus::Cancelled);
        assert_eq!(
            failure_json.as_deref(),
            Some(r#"{"stopReason":"superseded","supersededBy":"run_2"}"#)
        );
        let decoded = decode_run_settlement(status, failure_json.as_deref()).expect("decodes");
        assert_eq!(decoded.status, RunStatus::Stopped);
        assert_eq!(decoded.stop_reason, Some(RunStopReason::Superseded));
        assert_eq!(decoded.superseded_by.as_deref(), Some("run_2"));
    }

    #[test]
    fn interrupted_failures_decode_as_stopped() {
        let decoded = decode_run_settlement(
            DwfRunPhysicalStatus::Failed,
            Some(r#"{"code":"Interrupted","message":"gone"}"#),
        )
        .expect("decodes");
        assert_eq!(decoded.status, RunStatus::Stopped);
        assert_eq!(decoded.stop_reason, Some(RunStopReason::Interrupted));
        let errored = decode_run_settlement(
            DwfRunPhysicalStatus::Failed,
            Some(r#"{"code":"DriverError","message":"x"}"#),
        )
        .expect("decodes");
        assert_eq!(errored.status, RunStatus::Errored);
        assert_eq!(
            errored.failure.map(|f| f.code),
            Some(WorkflowErrorCode::DriverError)
        );
        let legacy = decode_run_settlement(DwfRunPhysicalStatus::Cancelled, None).expect("decodes");
        assert_eq!(legacy.stop_reason, Some(RunStopReason::User));
    }

    #[test]
    fn status_predicate_matches_the_typescript_text() {
        let (sql, params) = encode_run_status_predicate(&[RunStatus::Stopped, RunStatus::Running]);
        assert_eq!(
            sql,
            "((status = 'cancelled' or (status = 'failed' and json_extract(failure_json, '$.code') = ?)) or status = ?)"
        );
        assert_eq!(
            params,
            vec!["Interrupted".to_string(), "running".to_string()]
        );
        assert_eq!(encode_run_status_predicate(&[]).0, "0");
    }

    #[test]
    fn result_json_keeps_null_apart_from_undefined() {
        assert_eq!(encode_result_json(None), None);
        assert_eq!(
            encode_result_json(Some(&Value::Null)).as_deref(),
            Some("null")
        );
    }
}
