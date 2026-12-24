//! Port of `packages/shared/src/sqlite-migrations/restore.ts`: restoring the tables of a
//! migration backup.

use serde_json::Value;
use zc_schema::Schema;
use zc_schema::schema::{array, enum_, literal, number, object, string};

use super::backup::BACKUP_DATABASE_FILE;
use super::contract::{MigrationBackup, SqlValue, SqliteConnection, row_value};
use super::table_snapshot::{identifier, insert_snapshot, snapshot_table};
use crate::errors::SharedError;

fn backup_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("database", string()),
        (
            "journalTable",
            enum_(&["schema_migration", "tasks_schema_migration"]).optional(),
        ),
        ("migrations", array(string())),
        (
            "tables",
            array(object([
                ("name", string()),
                ("columns", array(string())),
                ("rows", number().int().nonnegative()),
                ("hash", string()),
            ])),
        ),
        ("skipped", literal("insufficient-space").optional()),
    ])
}

/// `path.join(directory, name)` for POSIX paths: an empty part is skipped, `.` and `..` are folded,
/// a trailing separator stays, `.` when nothing is left.
fn join(directory: &str, name: &str) -> String {
    let joined = match (directory, name) {
        ("", only) | (only, "") => only.to_owned(),
        _ => format!("{directory}/{name}"),
    };
    let absolute = joined.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            ".." if absolute => {}
            other => kept.push(other),
        }
    }
    let folded = kept.join("/");
    let trailing = if joined.ends_with('/') { "/" } else { "" };
    match (absolute, folded.is_empty()) {
        (true, true) => "/".to_owned(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

fn read_metadata(backup_path: &str) -> Result<MigrationBackup, SharedError> {
    let text = std::fs::read_to_string(join(backup_path, "backup.json"))
        .map_err(|error| SharedError::message(error.to_string()))?;
    let value: Value = serde_json::from_str(&text).map_err(|error| SharedError::Error {
        name: "SyntaxError".to_owned(),
        message: error.to_string(),
    })?;
    let parsed = backup_schema().parse(&value)?;
    Ok(zc_schema::typed::from_value(parsed)?)
}

/// Restores the tables of the backup at `backup_path` and removes the journal records of its
/// migrations.
pub fn restore(db: &dyn SqliteConnection, backup_path: &str) -> Result<(), SharedError> {
    if db.is_transaction() {
        return Err(SharedError::message(
            "Restore requires an idle database connection",
        ));
    }
    let metadata = read_metadata(backup_path)?;
    if metadata.skipped.is_some() {
        return Err(SharedError::message("Cannot restore a skipped backup"));
    }
    let backup = db.open(&join(backup_path, BACKUP_DATABASE_FILE), true)?;
    let foreign_keys = db
        .get("pragma foreign_keys", &[])?
        .is_some_and(|row| row_value(&row, "foreign_keys") == Some(&SqlValue::Integer(1)));
    let outcome = restore_tables(db, backup.as_ref(), &metadata);
    let outcome = match outcome {
        Ok(()) => Ok(()),
        Err(error) => {
            if db.is_transaction() {
                match db.exec("rollback") {
                    Ok(()) => Err(error),
                    Err(rollback_error) => Err(rollback_error),
                }
            } else {
                Err(error)
            }
        }
    };
    let reset = db.exec(&format!(
        "pragma foreign_keys={}",
        if foreign_keys { "on" } else { "off" }
    ));
    drop(backup);
    outcome.and(reset)
}

fn restore_tables(
    db: &dyn SqliteConnection,
    backup: &dyn SqliteConnection,
    metadata: &MigrationBackup,
) -> Result<(), SharedError> {
    let tables = metadata
        .tables
        .iter()
        .map(|table| {
            let snapshot = snapshot_table(backup, &table.name, Some(&table.columns))?;
            if snapshot.rows != table.rows || snapshot.hash != table.hash {
                return Err(SharedError::message(format!(
                    "Backup row count/hash mismatch: {}",
                    table.name
                )));
            }
            Ok(snapshot)
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Root cause of a bug: message / part reference session with cascades. A restore must not
    // delete the parent table first while foreign_keys=ON.
    db.exec("pragma foreign_keys=off; begin immediate")?;
    for table in &tables {
        let exists = db
            .get(
                "select 1 from sqlite_master where type='table' and name=?",
                &[SqlValue::from(table.name.as_str())],
            )?
            .is_some();
        if exists {
            db.exec(&format!("delete from {}", identifier(&table.name)?))?;
        }
    }
    for table in &tables {
        insert_snapshot(db, table)?;
    }
    if !db.all("pragma foreign_key_check", &[])?.is_empty() {
        return Err(SharedError::message("Restore foreign key check failed"));
    }
    for table in &tables {
        let restored = snapshot_table(db, &table.name, Some(&table.columns))?;
        if restored.rows != table.rows || restored.hash != table.hash {
            return Err(SharedError::message(format!(
                "Restored row count/hash mismatch: {}",
                table.name
            )));
        }
    }
    let journal = identifier(
        metadata
            .journal_table
            .map_or("schema_migration", |table| table.as_str()),
    )?;
    for id in &metadata.migrations {
        db.run(
            &format!("delete from {journal} where id=?"),
            &[SqlValue::from(id.as_str())],
        )?;
    }
    db.exec("commit")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Node's answers for `join` of two parts (lanes/t23/path_join_probe.out).
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in include_str!("../../../../lanes/t23/path_join_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.len() != 2 {
                continue;
            }
            rows += 1;
            let part = |index: usize| args[index].as_str().expect("a text");
            let answer = join(part(0), part(1));
            if row["out"] != answer.as_str() {
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!(rows, 1225);
        assert!(wrong.is_empty(), "{} wrong: {}", wrong.len(), wrong[0]);
    }

    #[test]
    fn backup_schema_accepts_written_metadata() {
        let metadata = json!({"version": 1, "database": "cli", "migrations": ["0020"],
            "tables": [{"name": "session", "columns": ["id", "title"], "rows": 1, "hash": "h"}]});
        assert!(backup_schema().safe_parse(&metadata).success);
        let mut bad = metadata;
        bad["tables"][0]["rows"] = json!(-1);
        assert!(!backup_schema().safe_parse(&bad).success);
    }
}
