//! Port of `packages/shared/src/background-bash-output.ts`: one file snapshot of a background
//! Bash job's output.
//!
//! The union `backgroundBashOutputResultSchema` has an unnamed second member; it is
//! [`BackgroundBashOutputUnavailable`] here.

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::{boolean, enum_, literal, strict_object, string, union};

use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// The largest output snapshot, in bytes.
pub const BACKGROUND_BASH_OUTPUT_MAX_BYTES: usize = 8192;

/// One file snapshot of the background details; it never enters the conversation snapshot or
/// persisted events.
pub fn background_bash_output_schema() -> Schema {
    strict_object([
        ("kind", literal("output")),
        ("workId", string().min(1)),
        (
            "status",
            enum_(&[
                "running",
                "completed",
                "failed",
                "timed_out",
                "cancelled",
                "spawn_error",
            ]),
        ),
        ("output", string().max(BACKGROUND_BASH_OUTPUT_MAX_BYTES)),
        ("truncated", boolean()),
        ("outputPath", string().min(1)),
    ])
}

/// The schema of [`BackgroundBashOutputResult`].
pub fn background_bash_output_result_schema() -> Schema {
    union(vec![
        background_bash_output_schema(),
        strict_object([
            (
                "kind",
                enum_(&["unavailable", "unsupported", "read_failed"]),
            ),
            ("workId", string().min(1)),
            ("code", string().optional()),
        ]),
    ])
}

literal_tag!(
    /// The tag of [`BackgroundBashOutput`].
    BackgroundBashOutputKind => "output"
);

/// The state of the job when the snapshot was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundBashOutputStatus {
    /// `"running"`
    Running,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"timed_out"`
    TimedOut,
    /// `"cancelled"`
    Cancelled,
    /// `"spawn_error"`
    SpawnError,
}

/// The type of [`background_bash_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackgroundBashOutput {
    /// Always `"output"`.
    pub kind: BackgroundBashOutputKind,
    /// The background work id.
    pub work_id: String,
    /// The job state.
    pub status: BackgroundBashOutputStatus,
    /// The output, at most [`BACKGROUND_BASH_OUTPUT_MAX_BYTES`].
    pub output: String,
    /// Whether the output was cut.
    pub truncated: bool,
    /// The file the output lives in.
    pub output_path: String,
}

/// Why no output could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundBashOutputUnavailableKind {
    /// `"unavailable"`
    Unavailable,
    /// `"unsupported"`
    Unsupported,
    /// `"read_failed"`
    ReadFailed,
}

/// The second member of [`BackgroundBashOutputResult`]: missing or unreadable output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackgroundBashOutputUnavailable {
    /// Why there is no output.
    pub kind: BackgroundBashOutputUnavailableKind,
    /// The background work id.
    pub work_id: String,
    /// An error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

tagged_union!(
    /// The type of [`background_bash_output_result_schema`].
    pub enum BackgroundBashOutputResult("kind") {
        /// A snapshot (possibly empty).
        Output(BackgroundBashOutput) = "output",
    }
    else
    /// No output to show.
    Unavailable(BackgroundBashOutputUnavailable)
);

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn output() -> Value {
        json!({
            "kind": "output", "workId": "work", "status": "running", "output": "",
            "truncated": false, "outputPath": "/output"
        })
    }

    // From test/backgroundBashOutput.test.ts (the params half belongs to zcode_protocol_v4).
    #[test]
    fn separates_empty_output_from_missing_output() {
        let schema = background_bash_output_result_schema();
        assert_eq!(schema.parse(&output()).expect("accepted"), output());
        let extras = [
            json!({"command": "build"}),
            json!({"startedAt": 1}),
            json!({"completedAt": 2}),
            json!({"exitCode": 0}),
            json!({"totalBytes": 0}),
        ];
        for extra in extras {
            let mut value = output();
            for (key, field) in extra.as_object().expect("object") {
                value[key] = field.clone();
            }
            assert!(!schema.safe_parse(&value).success);
        }
        let mut long = output();
        long["output"] = json!("x".repeat(8193));
        assert!(!schema.safe_parse(&long).success);
        for kind in ["unavailable", "unsupported", "read_failed"] {
            let parsed = schema
                .parse(&json!({"kind": kind, "workId": "work"}))
                .expect("accepted");
            assert_eq!(parsed["kind"], json!(kind));
        }
    }

    #[test]
    fn typed_round_trip() {
        let typed: BackgroundBashOutputResult =
            serde_json::from_value(output()).expect("deserializes");
        assert!(matches!(typed, BackgroundBashOutputResult::Output(_)));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), output());
        let missing = json!({"kind": "read_failed", "workId": "w", "code": "EACCES"});
        let typed: BackgroundBashOutputResult =
            serde_json::from_value(missing.clone()).expect("deserializes");
        assert!(matches!(
            typed,
            BackgroundBashOutputResult::Unavailable(BackgroundBashOutputUnavailable {
                kind: BackgroundBashOutputUnavailableKind::ReadFailed,
                ..
            })
        ));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), missing);
    }
}
