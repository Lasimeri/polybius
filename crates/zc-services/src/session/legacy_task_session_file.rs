//! Port of `packages/services/src/session/legacyTaskSessionFile.ts` (22 lines).
//!
//! The session file of a task as older versions wrote it: `meta.mode` may be absent.
//!
//! Differences:
//! - [`LegacyTaskSessionFile`] is the validated JSON and no struct of its own: `ZCodeTaskMeta` of
//!   the port demands the `mode` that this file makes optional (line 12 of the original).
//! - Both functions answer a `Result`; `safeParse` of the original never throws, `parse` does.
//!
//! No Debug: [`LegacyTaskSessionFile`], it holds the messages of a conversation. An error names the
//! path and the rule, never the value.
//!
//! Proven by the 24 `file` rows of lanes/t26/session_files_probe.out, written by the original.

use std::sync::LazyLock;

use serde_json::Value;
use zc_schema::{Schema, SchemaError};
use zc_shared::validation::{zcode_session_file_schema, zcode_task_meta_schema};
use zc_shared::zcode_task_mode_schema::zcode_task_mode_schema;

/// A session file that passed the schema: unknown members are gone, old provider names are
/// replaced, `meta.mode` stands only when the file had one.
#[derive(Clone, PartialEq)]
pub struct LegacyTaskSessionFile(pub Value);

static LEGACY_TASK_SESSION_FILE_SCHEMA: LazyLock<Schema> = LazyLock::new(|| {
    let meta = zcode_task_meta_schema().extend([("mode", zcode_task_mode_schema().optional())]);
    zcode_session_file_schema().extend([("meta", meta)])
});

/// Reads a session file, or answers every rule that it breaks.
pub fn parse_legacy_task_session_file(input: &Value) -> Result<LegacyTaskSessionFile, SchemaError> {
    LEGACY_TASK_SESSION_FILE_SCHEMA
        .parse(input)
        .map(LegacyTaskSessionFile)
}

/// The same check for a caller that goes on without the file when it is refused.
pub fn safe_parse_legacy_task_session_file(
    input: &Value,
) -> Result<LegacyTaskSessionFile, SchemaError> {
    parse_legacy_task_session_file(input)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/session_files_probe.out");

    #[test]
    fn a_file_is_read_or_refused_as_by_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "file" {
                continue;
            }
            count += 1;
            // The original threw the same error, or gave the same value, from both functions.
            assert_eq!(row["same"], true, "file row {count}");
            for read in [
                parse_legacy_task_session_file,
                safe_parse_legacy_task_session_file,
            ] {
                match read(&row["input"]) {
                    Ok(file) => {
                        assert_eq!(row["success"], true, "file row {count}");
                        // The text of a conversation is compared and not printed.
                        let text = zc_json::stringify::to_string(&file.0);
                        assert!(
                            Some(text.as_str()) == row["text"].as_str(),
                            "file row {count}"
                        );
                    }
                    Err(error) => {
                        assert_eq!(row["success"], false, "file row {count}");
                        let issues: Vec<Value> = error
                            .issues_json()
                            .as_array()
                            .expect("a list")
                            .iter()
                            .map(
                                |issue| json!({"path": issue["path"], "message": issue["message"]}),
                            )
                            .collect();
                        assert_eq!(Value::from(issues), row["issues"], "file row {count}");
                    }
                }
            }
        }
        assert_eq!(count, 24);
    }
}
