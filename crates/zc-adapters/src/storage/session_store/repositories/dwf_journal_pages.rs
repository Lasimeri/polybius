//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-pages.ts`:
//! paging over `dwf_event` with two bounds, a row count and a byte count
//! (docs/execution-engine.md "Reading the journal"). The event log page ([`list_event_page`])
//! and the board item page (`listArtifactItems` of dwf-journal-artifacts) share this query.
//!
//! Page rule: rows ascend by sequence; the page ends when it reaches `limit` rows or when one
//! more row would push the page's payload bytes over `maxBytes`; the first row is always taken
//! (a payload larger than `maxBytes` is a page of its own, otherwise paging would stall).
//! `hasMore` is exact: whether a row follows where the page ended.
//!
//! Why one windowed query instead of summing rows in code: the window only reads
//! `octet_length(payload_json)`, which SQLite takes from the row header without touching the
//! payload (measured upstream: summing 1.5 GB of report rows takes 0.7 ms, `length()` 541 ms).
//! So which rows enter the page is decided without reading any payload; the outer lazy `case`
//! reads payloads only for rows in the page, and the extra row whose existence is `hasMore` is
//! never read.

use zc_dwf::StoredEvent;

use super::super::errors::StorageError;
use super::super::rows::{IntoSql, SqlValue, SqliteDb};
use super::dwf_journal_codecs::decode_event;

/// A page request: the cursor is strictly greater, both bounds apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DwfEventPageQuery {
    pub after_sequence: Option<i64>,
    pub limit: i64,
    pub max_bytes: i64,
}

/// One row in the page (the payload text; decoding belongs to the caller).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwfEventPageRow {
    pub payload_json: String,
    pub sequence: i64,
    pub time_created: i64,
    pub type_: String,
}

/// A filter added to `run_id = ?` (such as the board's `type = 'report' and json_extract(...) =
/// ?`). `sql` starts with ` and `; parameters bind in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DwfEventPageFilter {
    pub params: Vec<SqlValue>,
    pub sql: String,
}

/// The rows of one page and whether more follow.
pub fn page_event_rows(
    db: &SqliteDb,
    run_id: &str,
    query: &DwfEventPageQuery,
    filter: Option<&DwfEventPageFilter>,
) -> Result<(Vec<DwfEventPageRow>, bool), StorageError> {
    // limit <= 0 is an empty page: paging surfaces are always bounded, there is no "-1 = all".
    if query.limit <= 0 {
        return Ok((Vec::new(), false));
    }
    let no_filter = DwfEventPageFilter::default();
    let filter = filter.unwrap_or(&no_filter);
    let cursor = if query.after_sequence.is_none() {
        ""
    } else {
        " and sequence > ?"
    };
    let mut params: Vec<SqlValue> = vec![run_id.into_sql()];
    params.extend(filter.params.iter().cloned());
    if let Some(after) = query.after_sequence {
        params.push(SqlValue::Integer(after));
    }
    // One extra row: it never enters the page, its existence is hasMore.
    params.push(SqlValue::Integer(query.limit + 1));
    params.push(SqlValue::Integer(query.limit));
    params.push(SqlValue::Integer(query.max_bytes.max(0)));
    params.push(run_id.into_sql());
    let found = db.all(
        &format!(
            r#"
      with sized as (
        select sequence, octet_length(payload_json) as bytes
        from dwf_event
        where run_id = ?{}{cursor}
        order by sequence
        limit ?
      ),
      ranked as (
        select sequence,
               row_number() over (order by sequence) as rn,
               sum(bytes) over (order by sequence rows unbounded preceding) as through
        from sized
      )
      select r.sequence, e.type, e.time_created,
             case when r.rn = 1 or (r.rn <= ? and r.through <= ?) then e.payload_json end
               as payload_json
      from ranked r
      join dwf_event e on e.run_id = ? and e.sequence = r.sequence
      order by r.sequence
      "#,
            filter.sql
        ),
        &params,
    )?;
    // `through` never decreases, so the rows in the page are a prefix: the first row without a
    // payload is the end of the page.
    let mut rows = Vec::new();
    let mut has_more = false;
    for row in &found {
        let Some(payload_json) = row.opt_text("payload_json")? else {
            has_more = true;
            break;
        };
        rows.push(DwfEventPageRow {
            payload_json,
            sequence: row.int("sequence")?,
            time_created: row.int("time_created")?,
            type_: row.text("type")?,
        });
    }
    Ok((rows, has_more))
}

/// One page of the event log (the audit surface of the detail page, `workflowRunEvents`): every
/// type, items as stored, bounds given by the gateway. It lives outside the engine port (the
/// host probes for it): the engine never pages its own event log for people.
pub fn list_event_page(
    db: &SqliteDb,
    run_id: &str,
    query: &DwfEventPageQuery,
) -> Result<(Vec<StoredEvent>, bool), StorageError> {
    let (rows, has_more) = page_event_rows(db, run_id, query, None)?;
    let events = rows
        .iter()
        .map(|row| decode_event(&row.payload_json, row.sequence, row.time_created))
        .collect::<Result<_, _>>()?;
    Ok((events, has_more))
}
