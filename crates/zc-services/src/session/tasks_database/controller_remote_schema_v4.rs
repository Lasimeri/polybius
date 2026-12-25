//! Port of `packages/services/src/session/tasksDatabase/controller-remote-schema-v4.ts` (17
//! lines): the table in which the controller writes down its changes of a workspace's identity.
//!
//! The text is frozen, blanks included: the original's migrations.ts (lines 142 and 168) makes a
//! checksum of it, sha256 over the JSON of a list with this one text, and a base that has run the
//! step holds that checksum. The step makes the table alone; moving a workspace's data keeps its
//! own books in a transaction of its own.
//!
//! No type of its own.
//!
//! Proven by the row `controller-schema` of lanes/t26/group_k_probe.out (node:sqlite of node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

pub const CONTROLLER_REMOTE_SCHEMA_SQL: &str = "
    CREATE TABLE IF NOT EXISTS controller_remote_identity_migrations (
      migration_id TEXT PRIMARY KEY,
      old_workspace_key TEXT NOT NULL,
      new_workspace_key TEXT NOT NULL,
      status TEXT NOT NULL CHECK(status IN ('running', 'completed', 'failed')),
      before_json TEXT NOT NULL,
      after_json TEXT NOT NULL,
      error TEXT,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );
    SELECT migration_id, old_workspace_key, new_workspace_key, status,
      before_json, after_json, error, created_at, updated_at
      FROM controller_remote_identity_migrations WHERE 0;
  ";

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_k_probe.out");

    fn master(db: &rusqlite::Connection) -> Value {
        let mut statement = db
            .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid")
            .expect("the list of the base");
        let rows = statement.query_map([], |row| {
            Ok(json!([
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ]))
        });
        rows.expect("the rows of the list")
            .collect::<Result<_, _>>()
            .expect("a row of the list")
    }

    #[test]
    fn the_step_is_that_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["kind"] == "controller-schema")
            .expect("the row");
        let db = rusqlite::Connection::open_in_memory().expect("a base in memory");
        for run in ["once", "twice"] {
            db.execute_batch(CONTROLLER_REMOTE_SCHEMA_SQL)
                .expect("the step runs");
            assert_eq!(master(&db), row[run], "{run}");
        }
        assert_eq!(CONTROLLER_REMOTE_SCHEMA_SQL, row["sql"]);
        let input = zc_json::stringify::to_string(&json!([CONTROLLER_REMOTE_SCHEMA_SQL]));
        let checksum: String = ring::digest::digest(&ring::digest::SHA256, input.as_bytes())
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(checksum, row["checksum"]);
    }
}
