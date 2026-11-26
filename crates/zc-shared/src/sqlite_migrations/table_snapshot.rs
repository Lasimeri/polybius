//! Port of `packages/shared/src/sqlite-migrations/table-snapshot.ts`: whole-table snapshots and
//! their content hash.

use serde_json::{Value, json};

use super::contract::{MigrationBackupTable, SqlValue, SqliteConnection, row_value};
use crate::errors::SharedError;

/// A table snapshot: the backup metadata plus the values (`SQLInputValue[][]`).
#[derive(Debug, Clone, PartialEq)]
pub struct TableSnapshot {
    /// The table name.
    pub name: String,
    /// The columns.
    pub columns: Vec<String>,
    /// The row count.
    pub rows: u64,
    /// The content hash.
    pub hash: String,
    /// The values, one vector per row in column order.
    pub values: Vec<Vec<SqlValue>>,
}

impl TableSnapshot {
    /// The metadata part (`{ values, ...table }` without the values).
    pub fn metadata(&self) -> MigrationBackupTable {
        MigrationBackupTable {
            name: self.name.clone(),
            columns: self.columns.clone(),
            rows: self.rows,
            hash: self.hash.clone(),
        }
    }
}

/// A quoted SQL identifier; rejects anything but `[A-Za-z_][A-Za-z0-9_]*`.
pub fn identifier(value: &str) -> Result<String, SharedError> {
    let mut chars = value.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(SharedError::message(format!(
            "Invalid SQL identifier: {value}"
        )));
    }
    Ok(format!("\"{value}\""))
}

/// The JSON form of a value in the hash input (`bigint` as `{ integer }`, bytes as `{ blob }`).
fn hash_value(value: &SqlValue) -> Value {
    match value {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(integer) => json!({ "integer": integer.to_string() }),
        SqlValue::Real(real) => zc_json::number::canonical(*real)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        SqlValue::Text(text) => Value::String(text.clone()),
        SqlValue::Blob(bytes) => json!({ "blob": zc_libs::codec::hex_encode(bytes) }),
    }
}

/// The order-independent SHA-256 of rows: each row as JSON, sorted (by UTF-16 code units, as
/// `Array.prototype.sort` compares strings), the sorted list as JSON.
pub fn content_hash(rows: &[Vec<SqlValue>]) -> String {
    let mut encoded: Vec<String> = rows
        .iter()
        .map(|row| {
            zc_json::stringify::to_string(&Value::Array(row.iter().map(hash_value).collect()))
        })
        .collect();
    encoded.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let text = zc_json::stringify::to_string(&Value::Array(
        encoded.into_iter().map(Value::String).collect(),
    ));
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    zc_libs::codec::hex_encode(digest.as_ref())
}

/// Snapshots a table: the given columns, or all columns of `pragma table_info`.
pub fn snapshot_table(
    db: &dyn SqliteConnection,
    name: &str,
    selected_columns: Option<&[String]>,
) -> Result<TableSnapshot, SharedError> {
    let columns: Vec<String> = match selected_columns {
        Some(columns) => columns.to_vec(),
        None => db
            .all(&format!("pragma table_info({})", identifier(name)?), &[])?
            .iter()
            .filter_map(|row| row_value(row, "name").and_then(SqlValue::as_text))
            .map(str::to_owned)
            .collect(),
    };
    let mut values: Vec<Vec<SqlValue>> = Vec::new();
    if !columns.is_empty() {
        let quoted = columns
            .iter()
            .map(|column| identifier(column))
            .collect::<Result<Vec<_>, _>>()?;
        let rows = db.all(
            &format!("select {} from {}", quoted.join(","), identifier(name)?),
            &[],
        )?;
        for row in rows {
            values.push(
                columns
                    .iter()
                    .map(|column| row_value(&row, column).cloned().unwrap_or(SqlValue::Null))
                    .collect(),
            );
        }
    }
    let hash = content_hash(&values);
    Ok(TableSnapshot {
        name: name.to_owned(),
        columns,
        rows: u64::try_from(values.len()).unwrap_or(u64::MAX),
        hash,
        values,
    })
}

/// Inserts every row of a snapshot into the table of the same name.
pub fn insert_snapshot(
    db: &dyn SqliteConnection,
    table: &TableSnapshot,
) -> Result<(), SharedError> {
    if table.columns.is_empty() {
        return Ok(());
    }
    let quoted = table
        .columns
        .iter()
        .map(|column| identifier(column))
        .collect::<Result<Vec<_>, _>>()?;
    let sql = format!(
        "insert into {} ({}) values ({})",
        identifier(&table.name)?,
        quoted.join(","),
        vec!["?"; table.columns.len()].join(",")
    );
    for values in &table.values {
        db.run(&sql, values)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Printed by `./x js lanes/q1/pin_sqlite.ts`.
    #[test]
    fn content_hash_matches_bun() {
        let rows = vec![
            vec![
                SqlValue::from("s"),
                SqlValue::from("original"),
                SqlValue::Integer(1),
                SqlValue::Null,
                SqlValue::Real(1.5),
                SqlValue::Blob(vec![0, 1, 255]),
            ],
            vec![
                SqlValue::from("\u{1F600}"),
                SqlValue::from("b"),
                SqlValue::Integer(2),
                SqlValue::Null,
                SqlValue::Real(2.0),
                SqlValue::Blob(Vec::new()),
            ],
            vec![
                SqlValue::from("\u{FFFD}"),
                SqlValue::from("a"),
                SqlValue::Integer(-3),
                SqlValue::Null,
                SqlValue::Real(0.1),
                SqlValue::Blob(vec![16]),
            ],
        ];
        assert_eq!(
            content_hash(&rows),
            "1ba9ec149ceba48b2340970cc334fb53cdccbe6870a84973f759a962524d2490"
        );
        assert_eq!(
            content_hash(&[]),
            "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945"
        );
    }

    #[test]
    fn identifiers_are_validated() {
        assert_eq!(identifier("session").expect("valid"), "\"session\"");
        for bad in ["", "bad;table", "1x", "a-b"] {
            assert_eq!(
                identifier(bad).expect_err("invalid").to_string(),
                format!("Invalid SQL identifier: {bad}")
            );
        }
    }
}
