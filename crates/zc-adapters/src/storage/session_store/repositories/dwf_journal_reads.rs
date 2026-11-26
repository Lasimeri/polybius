//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-reads.ts`:
//! the bounded reads of the journal port (nodes, actors, events), with every filter, count and
//! limit pushed into SQLite.

use zc_dwf::{
    ActorRecord, GetNodeOptions, ListActorsOptions, ListEventsOptions, ListFilter,
    ListNodesOptions, NodeKind, NodeRecord, ReportItems, StoredEvent,
};

use super::super::errors::StorageError;
use super::super::rows::{IntoSql, SqlValue, SqliteDb, sql_params};
use super::dwf_journal_codecs::{DwfActorRow, DwfNodeRow, decode_actor, decode_event, decode_node};

/// SQLite's "unbounded" limit: the default and an explicit limit share one statement shape.
const UNBOUNDED: i64 = -1;

const NODE_COLUMNS_BEFORE_RESULT: &str = "id, run_id, site_id, ordinal, kind, actor_site_id, actor_ordinal, actor_seq, input_hash, input_json, status";
const NODE_COLUMNS_AFTER_RESULT: &str =
    "error_json, stats_json, message_boundary, artifact_id, time_created, time_updated";

fn node_columns(with_result: bool) -> String {
    let result = if with_result {
        "result_json"
    } else {
        "null as result_json"
    };
    format!("{NODE_COLUMNS_BEFORE_RESULT}, {result}, {NODE_COLUMNS_AFTER_RESULT}")
}

fn placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

fn limit_param(limit: Option<i64>) -> i64 {
    limit.map_or(UNBOUNDED, |limit| limit.max(0))
}

/// One node (the whole row unless `withResult: false`).
pub fn get_node_row(
    db: &SqliteDb,
    run_id: &str,
    site_id: &str,
    ordinal: i64,
    opts: Option<&GetNodeOptions>,
) -> Result<Option<NodeRecord>, StorageError> {
    let row = db.get(
        &format!(
            "select {} from dwf_node\n       where run_id = ? and site_id = ? and ordinal = ?",
            node_columns(opts.is_none_or(|opts| opts.with_result))
        ),
        &sql_params![run_id, site_id, ordinal],
    )?;
    row.map(|row| decode_node(&DwfNodeRow::from_row(&row)?))
        .transpose()
}

/// Nodes in insertion order, filtered by kind, bounded by `limit` and `maxResultBytes`.
pub fn list_node_rows(
    db: &SqliteDb,
    run_id: &str,
    opts: &ListNodesOptions,
) -> Result<Vec<NodeRecord>, StorageError> {
    let kinds: Vec<&'static str> = match &opts.kinds {
        ListFilter::All => Vec::new(),
        ListFilter::Only(kinds) if kinds.is_empty() => return Ok(Vec::new()),
        ListFilter::Only(kinds) => kinds.iter().map(|kind| kind.as_str()).collect(),
    };
    let kind_filter = match &opts.kinds {
        ListFilter::All => String::new(),
        ListFilter::Only(_) => format!(" and kind in ({})", placeholders(kinds.len())),
    };
    if let Some(max_result_bytes) = opts.max_result_bytes {
        return list_node_rows_within_bytes(
            db,
            run_id,
            opts,
            &kind_filter,
            &kinds,
            max_result_bytes,
        );
    }
    let mut params: Vec<SqlValue> = vec![run_id.into_sql()];
    params.extend(kinds.iter().map(|kind| kind.into_sql()));
    params.push(SqlValue::Integer(limit_param(opts.limit)));
    let rows = db.all(
        &format!(
            "select {} from dwf_node\n       where run_id = ?{kind_filter}\n       order by id limit ?",
            node_columns(opts.with_result)
        ),
        &params,
    )?;
    rows.iter()
        .map(|row| decode_node(&DwfNodeRow::from_row(row)?))
        .collect()
}

/// The `maxResultBytes` read: a window over `octet_length(result_json)` decides which rows
/// enter the page, then only those rows are read whole; rows outside the page (a 1 MiB report
/// included) are never read.
fn list_node_rows_within_bytes(
    db: &SqliteDb,
    run_id: &str,
    opts: &ListNodesOptions,
    kind_filter: &str,
    kinds: &[&str],
    max_result_bytes: i64,
) -> Result<Vec<NodeRecord>, StorageError> {
    let columns = node_columns(opts.with_result)
        .split(", ")
        .map(|column| {
            if column.starts_with("null as ") {
                column.to_string()
            } else {
                format!("n.{column}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut params: Vec<SqlValue> = vec![run_id.into_sql()];
    params.extend(kinds.iter().map(|kind| kind.into_sql()));
    params.push(SqlValue::Integer(limit_param(opts.limit)));
    params.push(SqlValue::Integer(max_result_bytes.max(0)));
    let rows = db.all(
        &format!(
            r#"with sized as (
         select id, coalesce(octet_length(result_json), 0) as bytes from dwf_node
         where run_id = ?{kind_filter}
         order by id limit ?
       ),
       ranked as (
         select id,
                row_number() over (order by id) as rn,
                sum(bytes) over (order by id rows unbounded preceding) as through
         from sized
       )
       select {columns} from ranked r join dwf_node n on n.id = r.id
       where r.rn = 1 or r.through <= ?
       order by r.id"#
        ),
        &params,
    )?;
    rows.iter()
        .map(|row| decode_node(&DwfNodeRow::from_row(row)?))
        .collect()
}

/// `count(*)` of a kind.
pub fn count_node_rows(db: &SqliteDb, run_id: &str, kind: NodeKind) -> Result<i64, StorageError> {
    let row = db.get(
        "select count(*) as total from dwf_node where run_id = ? and kind = ?",
        &sql_params![run_id, kind.as_str()],
    )?;
    row.map_or(Ok(0), |row| row.int("total"))
}

/// The sum of the kind's `result_json` byte lengths (`octet_length` reads only the row header;
/// measured upstream: 0.7 ms for 1.5 GB, `length()` 541 ms).
pub fn sum_result_bytes(db: &SqliteDb, run_id: &str, kind: NodeKind) -> Result<i64, StorageError> {
    let row = db.get(
        "select coalesce(sum(octet_length(result_json)), 0) as total from dwf_node where run_id = ? and kind = ?",
        &sql_params![run_id, kind.as_str()],
    )?;
    row.map_or(Ok(0), |row| row.int("total"))
}

/// Actors in insertion order, optionally of one name.
pub fn list_actor_rows(
    db: &SqliteDb,
    run_id: &str,
    opts: &ListActorsOptions,
) -> Result<Vec<ActorRecord>, StorageError> {
    let persona = if opts.with_persona {
        "persona_json"
    } else {
        "null as persona_json"
    };
    let name_filter = if opts.name.is_none() {
        ""
    } else {
        " and name = ?"
    };
    let mut params: Vec<SqlValue> = vec![run_id.into_sql()];
    if let Some(name) = &opts.name {
        params.push(name.into_sql());
    }
    let rows = db.all(
        &format!(
            "select id, run_id, site_id, ordinal, name, {persona}, resolved_model, session_id,\n              time_created, time_updated\n       from dwf_actor where run_id = ?{name_filter} order by id"
        ),
        &params,
    )?;
    rows.iter()
        .map(|row| decode_actor(&DwfActorRow::from_row(row)?))
        .collect()
}

/// Event reads. `types` / cursor / `limit` become WHERE and LIMIT; `reportItems: {limit: N}`
/// first finds the sequence of the run's N-th report event (a query over the unique (run_id,
/// sequence) index reading at most N rows), and the main query hands the report payloads after
/// it to `json_remove(payload_json, '$.item')`. Two queries instead of a `row_number()` window:
/// a window would materialise the payloads into a temporary table first.
pub fn list_event_rows(
    db: &SqliteDb,
    run_id: &str,
    opts: &ListEventsOptions,
) -> Result<Vec<StoredEvent>, StorageError> {
    if matches!(&opts.types, ListFilter::Only(types) if types.is_empty()) {
        return Ok(Vec::new());
    }
    let cutoff = report_cutoff(db, run_id, opts)?;
    let payload = if cutoff.is_none() {
        "payload_json"
    } else {
        "case when type = 'report' and sequence > ? then json_remove(payload_json, '$.item') else payload_json end as payload_json"
    };
    let type_filter = match &opts.types {
        ListFilter::All => String::new(),
        ListFilter::Only(types) => format!(" and type in ({})", placeholders(types.len())),
    };
    let cursor_filter = if opts.after_sequence.is_none() {
        ""
    } else {
        " and sequence > ?"
    };
    let mut params: Vec<SqlValue> = Vec::new();
    if let Some(cutoff) = cutoff {
        params.push(SqlValue::Integer(cutoff));
    }
    params.push(run_id.into_sql());
    if let ListFilter::Only(types) = &opts.types {
        params.extend(types.iter().map(|type_| type_.into_sql()));
    }
    if let Some(after) = opts.after_sequence {
        params.push(SqlValue::Integer(after));
    }
    params.push(SqlValue::Integer(limit_param(opts.limit)));
    let rows = db.all(
        &format!(
            "select sequence, type, time_created, {payload} from dwf_event\n       where run_id = ?{type_filter}{cursor_filter}\n       order by sequence limit ?"
        ),
        &params,
    )?;
    rows.iter()
        .map(|row| {
            decode_event(
                &row.text("payload_json")?,
                row.int("sequence")?,
                row.int("time_created")?,
            )
        })
        .collect()
}

/// The report item cutoff: report events with a greater sequence lose their item. `None` = no
/// stripping (`"all"`, or fewer than N report events). N = 0 gives -1: none kept. The rank
/// counts the whole run, independent of types / cursor / limit (port contract).
fn report_cutoff(
    db: &SqliteDb,
    run_id: &str,
    opts: &ListEventsOptions,
) -> Result<Option<i64>, StorageError> {
    let ReportItems::Limit(limit) = opts.report_items else {
        return Ok(None);
    };
    // A read without report events cannot use a cutoff; skip the query.
    if let ListFilter::Only(types) = &opts.types
        && !types.iter().any(|type_| type_ == "report")
    {
        return Ok(None);
    }
    let keep = limit.max(0);
    if keep == 0 {
        return Ok(Some(-1));
    }
    let row = db.get(
        "select sequence from dwf_event where run_id = ? and type = 'report'\n       order by sequence limit 1 offset ?",
        &sql_params![run_id, keep - 1],
    )?;
    row.map(|row| row.int("sequence")).transpose()
}
