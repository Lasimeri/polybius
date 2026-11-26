//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-artifacts.ts`:
//! the read side of user-facing artifacts (artifact rows, tagged report counts, board items).
//! It needs only a database handle and shares no state with the run / actor / node / event
//! writes.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_dwf::NodeRecord;

use super::super::errors::StorageError;
use super::super::json::parse_json;
use super::super::rows::{IntoSql, SqliteDb, sql_params};
use super::dwf_journal_codecs::{DwfNodeRow, decode_node};
use super::dwf_journal_fields::{DwfArtifactFieldPageQuery, list_artifact_field_items};
use super::dwf_journal_pages::{DwfEventPageFilter, DwfEventPageQuery, page_event_rows};

/// The field selection of a board page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwfArtifactItemsFields {
    pub paths: Vec<String>,
    pub max_value_bytes: i64,
}

/// The paging request of [`list_artifact_items`] (cursor = journal sequence). Both bounds are
/// required and honoured exactly; defaults and clamping belong to the gateway. `hasMore` is
/// decided here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwfArtifactItemsQuery {
    /// Only items whose sequence is strictly greater (the last sequence read, not an offset;
    /// the same semantics as `listEvents`).
    pub after_sequence: Option<i64>,
    pub limit: i64,
    pub max_bytes: i64,
    /// Only these field paths, each value at most `maxValueBytes`; items then carry `fields`
    /// instead of `item`, and `maxBytes` counts the extracted values. Absent = the whole item.
    pub fields: Option<DwfArtifactItemsFields>,
}

/// One `report` item that fed a preset artifact, located by journal sequence (the UI's
/// incremental cursor); the site coordinates come along as a stable key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DwfArtifactItem {
    /// The reported item as is (any JSON); absent when only fields are read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Value>,
    /// Field reads: path -> value; paths that lead nowhere are not in the map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Map<String, Value>>,
    pub ordinal: f64,
    pub sequence: i64,
    pub site_id: String,
}

/// This run's artifact rows (`kind = 'artifact'`) in insertion order. One row is one version;
/// failed publications are included.
pub fn list_artifact_rows(db: &SqliteDb, run_id: &str) -> Result<Vec<NodeRecord>, StorageError> {
    let rows = db.all(
        "select * from dwf_node where run_id = ? and kind = 'artifact' order by id",
        &sql_params![run_id],
    )?;
    rows.iter()
        .map(|row| decode_node(&DwfNodeRow::from_row(row)?))
        .collect()
}

/// How many tagged reports each preset artifact has (`itemCount`), grouped in SQLite over
/// `dwf_node_artifact_idx` without reading a row. Keys in row order.
pub fn count_tagged_reports(
    db: &SqliteDb,
    run_id: &str,
) -> Result<Vec<(String, i64)>, StorageError> {
    let rows = db.all(
        r#"
      select artifact_id, count(*) as total from dwf_node
      where run_id = ? and kind = 'report' and artifact_id is not null
      group by artifact_id
      "#,
        &sql_params![run_id],
    )?;
    rows.iter()
        .map(|row| Ok((row.text("artifact_id")?, row.int("total")?)))
        .collect()
}

/// The `report` items that fed a preset artifact, paged by ascending journal sequence (the
/// board's data source). The source is dwf_event, not dwf_node: the UI's cursor is the event
/// log's sequence. `type = 'report'` is part of the filter; untagged reports have no
/// `artifactId` and never match.
pub fn list_artifact_items(
    db: &SqliteDb,
    run_id: &str,
    artifact_id: &str,
    query: &DwfArtifactItemsQuery,
) -> Result<(Vec<DwfArtifactItem>, bool), StorageError> {
    if let Some(fields) = &query.fields {
        let (items, has_more) = list_artifact_field_items(
            db,
            run_id,
            artifact_id,
            &DwfArtifactFieldPageQuery {
                after_sequence: query.after_sequence,
                fields: fields.paths.clone(),
                limit: query.limit,
                max_bytes: query.max_bytes,
                max_value_bytes: fields.max_value_bytes,
            },
        )?;
        let items = items
            .into_iter()
            .map(|item| DwfArtifactItem {
                item: None,
                fields: Some(item.fields),
                ordinal: item.ordinal,
                sequence: item.sequence,
                site_id: item.site_id,
            })
            .collect();
        return Ok((items, has_more));
    }
    let (rows, has_more) = page_event_rows(
        db,
        run_id,
        &DwfEventPageQuery {
            after_sequence: query.after_sequence,
            limit: query.limit,
            max_bytes: query.max_bytes,
        },
        Some(&DwfEventPageFilter {
            sql: " and type = 'report' and json_extract(payload_json, '$.artifactId') = ?"
                .to_string(),
            params: vec![artifact_id.into_sql()],
        }),
    )?;
    let items = rows
        .iter()
        .map(|row| {
            // The payload is the `RunEvent` appendEvent stringified as is, so this narrow shape
            // is the `report` event's.
            let payload = parse_json(&row.payload_json)?;
            let instance = payload.get("instance");
            Ok(DwfArtifactItem {
                sequence: row.sequence,
                site_id: instance
                    .and_then(|instance| instance.get("siteId"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                ordinal: instance
                    .and_then(|instance| instance.get("ordinal"))
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::NAN),
                item: payload.get("item").cloned(),
                fields: None,
            })
        })
        .collect::<Result<_, StorageError>>()?;
    Ok((items, has_more))
}
