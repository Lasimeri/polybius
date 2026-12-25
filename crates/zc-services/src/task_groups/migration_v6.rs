//! Port of `packages/services/src/task-groups/migration-v6.ts` (10 lines): the table that says how
//! a task came into its group.
//!
//! The text is frozen, blanks included: the original's migrations.ts makes a checksum of it, sha256
//! over the JSON of a list with this one text, and a base that has run the step holds that
//! checksum. A later change of the table is a migration of its own.
//!
//! No type of its own.
//!
//! Proven by the row `admissions` of lanes/t26/group_m_probe.out (node:sqlite of node 26.15.0;
//! 24.14.0, which the original pins, is not measured).

/// The step 0006: it only adds.
pub const TASK_GROUP_ADMISSIONS_SQL: &str = "
CREATE TABLE IF NOT EXISTS task_group_admissions (
  workspace_key TEXT NOT NULL,
  task_id TEXT NOT NULL,
  system_kind TEXT,
  user_organized INTEGER NOT NULL DEFAULT 0,
  creation_id TEXT,
  PRIMARY KEY (workspace_key, task_id)
);";

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_m_probe.out");

    #[test]
    fn the_step_is_that_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["kind"] == "admissions")
            .expect("the row");
        assert_eq!(TASK_GROUP_ADMISSIONS_SQL, row["sql"]);
        let input = zc_json::stringify::to_string(&json!([TASK_GROUP_ADMISSIONS_SQL]));
        let checksum: String = ring::digest::digest(&ring::digest::SHA256, input.as_bytes())
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(checksum, row["checksum"]);
        let db = rusqlite::Connection::open_in_memory().expect("a base in memory");
        for run in ["once", "twice"] {
            db.execute_batch(TASK_GROUP_ADMISSIONS_SQL)
                .expect("the step runs");
            let tables: Vec<String> = db
                .prepare("SELECT sql FROM sqlite_master WHERE type = 'table'")
                .expect("the list of the base")
                .query_map([], |row| row.get(0))
                .expect("the rows of the list")
                .collect::<Result<_, _>>()
                .expect("a row of the list");
            assert_eq!(json!(tables), row["tables"], "{run}");
        }
    }
}
