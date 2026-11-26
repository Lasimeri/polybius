//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-fields.ts`:
//! board reads that take only fields (docs/execution-engine.md "Reading the journal"): SQLite
//! extracts the values at the spec's field paths from each tagged report item, and the renderer
//! receives only those values, never the whole item.
//!
//! The path rule is the one of `readWorkflowArtifactField` (packages/shared, a protocol
//! contract): split at `.`; on an array the segment is an index (`Number(segment)`), on an object
//! a key; anything else is "absent". An SQLite JSON path has to say at every step whether it is
//! an index or a key (`[n]` only matches arrays, `."key"` only objects), while the JavaScript
//! rule only knows at run time, so an integer-like segment expands to both spellings and a path
//! has 2^k candidates (k = integer-like segments), combined with `coalesce`. Every step's
//! container is either an array or an object, so at most one candidate matches. `->` returns JSON
//! text: a JSON null is the text `null` (present), a dead end is SQL NULL (absent).
//!
//! Value bound: a value whose serialization exceeds `maxValueBytes` comes back as a clipped
//! string, the first 1,000 characters of a string's text or of an object's / array's JSON text,
//! followed by an ellipsis. The clipping happens in SQLite, so a 1 MiB value never reaches the
//! host whole.

use serde_json::{Map, Value};

use super::super::errors::StorageError;
use super::super::json::parse_json;
use super::super::rows::{IntoSql, SqlValue, SqliteDb};

/// Paths with more integer-like segments are not read (2^6 = 64 candidates is far beyond any
/// board spec).
const MAX_INDEX_LIKE_SEGMENTS: usize = 6;
/// The characters kept when clipping: even 4-byte characters fit in 4 KiB.
const CLIPPED_CHARS: i64 = 1000;
/// The estimated per-row overhead besides the field values (sequence, site coordinates),
/// counted into the page bytes.
const ROW_OVERHEAD_BYTES: i64 = 64;

/// Every SQLite JSON path candidate of a field path; empty beyond the expansion limit (the field
/// is then always absent).
pub fn field_path_candidates(path: &str) -> Vec<String> {
    let segments: Vec<&str> = path.split('.').collect();
    let index_like = segments
        .iter()
        .filter(|segment| array_index_of(segment).is_some())
        .count();
    if index_like > MAX_INDEX_LIKE_SEGMENTS {
        return Vec::new();
    }
    let mut candidates = vec!["$.item".to_string()];
    for segment in segments {
        // JSON.stringify gives the quoted, escaped key: SQLite path labels accept the same
        // escapes.
        let as_key = format!(".{}", zc_json::stringify::quote(segment));
        let index = array_index_of(segment);
        candidates = candidates
            .into_iter()
            .flat_map(|prefix| match &index {
                None => vec![format!("{prefix}{as_key}")],
                Some(index) => vec![format!("{prefix}{as_key}"), format!("{prefix}[{index}]")],
            })
            .collect();
    }
    candidates
}

/// The index rule of `readWorkflowArtifactField` on arrays: `Number(segment)` is a non-negative
/// integer (returned as JavaScript prints it).
fn array_index_of(segment: &str) -> Option<String> {
    let index = zc_json::number::parse_js_number(segment);
    (zc_json::number::is_integer(index) && index >= 0.0)
        .then(|| zc_json::number::to_js_string(index))
}

/// The SQL expression of one field (extraction + clipping) and its parameters in order. The
/// value is computed once, in a correlated subquery whose result column the outer `case` reads.
fn field_expression(path: &str, max_value_bytes: i64) -> (String, Vec<String>) {
    let candidates = field_path_candidates(path);
    if candidates.is_empty() {
        return ("null".to_string(), Vec::new());
    }
    let value = format!(
        "coalesce({}, null)",
        candidates
            .iter()
            .map(|_| "e.payload_json -> ?")
            .collect::<Vec<_>>()
            .join(", ")
    );
    let sql = format!(
        "(select case\n      when v is null then null\n      when octet_length(v) <= {max_value_bytes} then v\n      when json_type(v) = 'text' then json_quote(substr(v ->> '$', 1, {CLIPPED_CHARS}) || '\u{2026}')\n      else json_quote(substr(v, 1, {CLIPPED_CHARS}) || '\u{2026}')\n    end from (select {value} as v))"
    );
    (sql, candidates)
}

/// A page request of field-only items (cursor, bounds and `hasMore` as in dwf-journal-pages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwfArtifactFieldPageQuery {
    pub after_sequence: Option<i64>,
    pub fields: Vec<String>,
    pub limit: i64,
    pub max_bytes: i64,
    pub max_value_bytes: i64,
}

/// One field-only item.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DwfArtifactFieldItem {
    pub sequence: i64,
    pub site_id: String,
    pub ordinal: f64,
    pub fields: Map<String, Value>,
}

/// One page of field-only board items: the same window as the whole-item page, applied to the
/// clipped field values (each at most `maxValueBytes`), so no whole item reaches the temporary
/// table.
pub fn list_artifact_field_items(
    db: &SqliteDb,
    run_id: &str,
    artifact_id: &str,
    query: &DwfArtifactFieldPageQuery,
) -> Result<(Vec<DwfArtifactFieldItem>, bool), StorageError> {
    if query.limit <= 0 {
        return Ok((Vec::new(), false));
    }
    let fields: Vec<(String, Vec<String>)> = query
        .fields
        .iter()
        .map(|path| field_expression(path, query.max_value_bytes))
        .collect();
    let columns = fields
        .iter()
        .enumerate()
        .map(|(index, (sql, _))| format!("{sql} as f{index}"))
        .collect::<Vec<_>>()
        .join(",\n");
    let bytes = (0..fields.len())
        .map(|index| format!("coalesce(octet_length(f{index}), 0)"))
        .collect::<Vec<_>>()
        .join(" + ");
    let cursor = if query.after_sequence.is_none() {
        ""
    } else {
        " and e.sequence > ?"
    };
    let column_list = if columns.is_empty() {
        String::new()
    } else {
        format!(",\n{columns}")
    };
    let byte_sum = if bytes.is_empty() {
        String::new()
    } else {
        format!(" + {bytes}")
    };
    let mut params: Vec<SqlValue> = fields
        .iter()
        .flat_map(|(_, params)| params.iter().map(|param| param.into_sql()))
        .collect();
    params.push(run_id.into_sql());
    params.push(artifact_id.into_sql());
    if let Some(after) = query.after_sequence {
        params.push(SqlValue::Integer(after));
    }
    params.push(SqlValue::Integer(query.limit + 1));
    let rows = db.all(
        &format!(
            r#"
      with page as (
        select e.sequence,
               json_extract(e.payload_json, '$.instance.siteId') as site_id,
               json_extract(e.payload_json, '$.instance.ordinal') as ordinal{column_list}
        from dwf_event e
        where e.run_id = ?
          and e.type = 'report'
          and json_extract(e.payload_json, '$.artifactId') = ?{cursor}
        order by e.sequence
        limit ?
      ),
      ranked as (
        select *,
               row_number() over (order by sequence) as rn,
               sum({ROW_OVERHEAD_BYTES}{byte_sum})
                 over (order by sequence rows unbounded preceding) as through
        from page
      )
      select * from ranked order by sequence
      "#
        ),
        &params,
    )?;
    let max_bytes = query.max_bytes.max(0);
    let mut end = None;
    for (position, row) in rows.iter().enumerate() {
        let rn = row.int("rn")?;
        if rn != 1 && (rn > query.limit || row.int("through")? > max_bytes) {
            end = Some(position);
            break;
        }
    }
    let in_page = match end {
        Some(end) => &rows[..end],
        None => &rows[..],
    };
    let mut items = Vec::with_capacity(in_page.len());
    for row in in_page {
        let mut values = Map::new();
        for (index, path) in query.fields.iter().enumerate() {
            if let Some(SqlValue::Text(text)) = row.get(&format!("f{index}")) {
                values.insert(path.clone(), parse_json(text)?);
            }
        }
        items.push(DwfArtifactFieldItem {
            sequence: row.int("sequence")?,
            site_id: js_string(row.get("site_id")),
            ordinal: row.opt_num("ordinal").ok().flatten().unwrap_or(f64::NAN),
            fields: values,
        });
    }
    Ok((items, end.is_some()))
}

/// `String(value)` of a column value.
fn js_string(value: Option<&SqlValue>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(SqlValue::Null) => "null".to_string(),
        Some(SqlValue::Integer(value)) => value.to_string(),
        Some(SqlValue::Real(value)) => zc_json::number::to_js_string(*value),
        Some(SqlValue::Text(text)) => text.clone(),
        Some(SqlValue::Blob(bytes)) => bytes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(","),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_like_segments_expand_to_key_and_index() {
        assert_eq!(
            field_path_candidates("a"),
            vec![r#"$.item."a""#.to_string()]
        );
        assert_eq!(
            field_path_candidates("rows.0.v"),
            vec![
                r#"$.item."rows"."0"."v""#.to_string(),
                r#"$.item."rows"[0]."v""#.to_string(),
            ]
        );
        // `Number("")` is 0 in JavaScript.
        assert_eq!(field_path_candidates("").len(), 2);
        assert_eq!(field_path_candidates("1.2.3.4.5.6.7"), Vec::<String>::new());
        assert_eq!(array_index_of("1e2").as_deref(), Some("100"));
        assert_eq!(array_index_of("-1"), None);
        assert_eq!(array_index_of("x"), None);
    }
}
