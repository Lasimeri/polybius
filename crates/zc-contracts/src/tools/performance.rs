//! Port of `apps/zcode-cli/packages/contracts/src/tools/performance.ts`: the execution telemetry
//! a tool result carries (command, file system and patch details).

use serde::{Deserialize, Serialize};
use zc_regex::js_regex::JsRegex;
use zc_schema::{Schema, boolean, discriminated_union, enum_, literal, number, object, string};

/// How a tool's command ended.
pub fn tool_command_status_schema() -> Schema {
    enum_(&[
        "completed",
        "failed",
        "timed_out",
        "cancelled",
        "spawn_error",
        "backgrounded",
    ])
}

/// The type inferred from [`tool_command_status_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCommandStatus {
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"timed_out"`
    #[serde(rename = "timed_out")]
    TimedOut,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"spawn_error"`
    #[serde(rename = "spawn_error")]
    SpawnError,
    /// `"backgrounded"`
    #[serde(rename = "backgrounded")]
    Backgrounded,
}

fn nonnegative_int() -> Schema {
    number().int().nonnegative().optional()
}

/// Telemetry of one command execution.
pub fn command_execution_telemetry_schema() -> Schema {
    object([
        ("runMs", nonnegative_int()),
        ("firstOutputMs", nonnegative_int()),
        ("noOutputMs", nonnegative_int()),
        ("exitCode", number().int().optional()),
        ("timedOut", boolean().optional()),
        ("outputBytes", nonnegative_int()),
        ("category", string().max(64).optional()),
        // Only an executable name from the public registry or a fixed low-cardinality bucket is
        // allowed; the raw command or its arguments must never go here.
        ("name", string().max(128).optional()),
        ("count", nonnegative_int()),
        ("status", tool_command_status_schema()),
        // A local diagnostic field; the remote trace exporter must ignore it explicitly, so it
        // never becomes a high-cardinality remote dimension.
        (
            "hash",
            string()
                .regex(JsRegex::new("^[a-f0-9]{16}$", "u").expect("the hash regex is valid"))
                .optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`command_execution_telemetry_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandExecutionTelemetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_output_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_output_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Only an executable name from the public registry or a fixed low-cardinality bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    pub status: ToolCommandStatus,
    /// Local diagnostics only; the remote trace exporter ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// Telemetry of the file system work of a tool.
pub fn file_system_execution_telemetry_schema() -> Schema {
    object([
        ("readMs", nonnegative_int()),
        ("writeMs", nonnegative_int()),
        ("fileCount", nonnegative_int()),
        ("totalBytes", nonnegative_int()),
        ("maxFileBytes", nonnegative_int()),
        (
            "workspaceKind",
            enum_(&["local", "remote", "unknown"]).optional(),
        ),
    ])
    .strict()
}

/// `"local" | "remote" | "unknown"`: the `workspaceKind` of [`FileSystemExecutionTelemetry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystemWorkspaceKind {
    /// `"local"`
    #[serde(rename = "local")]
    Local,
    /// `"remote"`
    #[serde(rename = "remote")]
    Remote,
    /// `"unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// The type inferred from [`file_system_execution_telemetry_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileSystemExecutionTelemetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_file_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_kind: Option<FileSystemWorkspaceKind>,
}

/// Telemetry of applying a patch.
pub fn patch_execution_telemetry_schema() -> Schema {
    object([
        ("matchMs", nonnegative_int()),
        ("hunkCount", nonnegative_int()),
        ("matchAttempts", nonnegative_int()),
    ])
    .strict()
}

/// The type inferred from [`patch_execution_telemetry_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchExecutionTelemetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunk_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_attempts: Option<i64>,
}

/// The tool-specific detail of [`tool_execution_telemetry_schema`], discriminated by `kind`.
pub fn tool_execution_telemetry_detail_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("command")),
                ("command", command_execution_telemetry_schema()),
            ])
            .strict(),
            object([
                ("kind", literal("filesystem")),
                ("filesystem", file_system_execution_telemetry_schema()),
            ])
            .strict(),
            object([
                ("kind", literal("patch")),
                ("filesystem", file_system_execution_telemetry_schema()),
                ("patch", patch_execution_telemetry_schema()),
            ])
            .strict(),
        ],
    )
}

/// The type inferred from [`tool_execution_telemetry_detail_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ToolExecutionTelemetryDetail {
    /// `{ kind: "command", command }`
    #[serde(rename = "command")]
    Command { command: CommandExecutionTelemetry },
    /// `{ kind: "filesystem", filesystem }`
    #[serde(rename = "filesystem")]
    Filesystem {
        filesystem: FileSystemExecutionTelemetry,
    },
    /// `{ kind: "patch", filesystem, patch }`
    #[serde(rename = "patch")]
    Patch {
        filesystem: FileSystemExecutionTelemetry,
        patch: PatchExecutionTelemetry,
    },
}

/// Summary of a tool execution, stored locally with the ToolCallResult event. Command-only
/// fields may only go into the discriminated detail, so a tool that is not a command cannot
/// forge facts that do not apply to it, such as an exitCode.
pub fn tool_execution_telemetry_schema() -> Schema {
    object([
        ("totalMs", nonnegative_int()),
        ("permissionWaitMs", nonnegative_int()),
        (
            "detail",
            tool_execution_telemetry_detail_schema().optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`tool_execution_telemetry_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolExecutionTelemetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_wait_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<ToolExecutionTelemetryDetail>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn accepts(schema: &Schema, value: &Value) -> bool {
        zc_schema::zod3::safe_parse(schema, value).success
    }

    #[test]
    fn telemetry_round_trips_through_schema_and_type() {
        let value = json!({
            "totalMs": 12,
            "permissionWaitMs": 0,
            "detail": {
                "kind": "patch",
                "filesystem": { "readMs": 1, "fileCount": 2, "workspaceKind": "local" },
                "patch": { "hunkCount": 3 }
            }
        });
        let parsed =
            zc_schema::zod3::parse(&tool_execution_telemetry_schema(), &value).expect("accepted");
        let typed: ToolExecutionTelemetry =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(
            typed.detail,
            Some(ToolExecutionTelemetryDetail::Patch {
                filesystem: FileSystemExecutionTelemetry {
                    read_ms: Some(1),
                    file_count: Some(2),
                    workspace_kind: Some(FileSystemWorkspaceKind::Local),
                    ..FileSystemExecutionTelemetry::default()
                },
                patch: PatchExecutionTelemetry {
                    hunk_count: Some(3),
                    ..PatchExecutionTelemetry::default()
                },
            })
        );
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }

    #[test]
    fn command_fields_stay_in_the_command_detail() {
        let schema = tool_execution_telemetry_schema();
        assert!(!accepts(&schema, &json!({ "exitCode": 1 })));
        assert!(!accepts(
            &schema,
            &json!({ "detail": { "kind": "filesystem", "filesystem": {}, "command": {} } })
        ));
        assert!(accepts(
            &schema,
            &json!({ "detail": { "kind": "command", "command": { "status": "completed", "exitCode": -1 } } })
        ));
    }

    #[test]
    fn command_hash_is_sixteen_lowercase_hex_digits() {
        let schema = command_execution_telemetry_schema();
        let with_hash = |hash: &str| json!({ "status": "failed", "hash": hash });
        assert!(accepts(&schema, &with_hash("0123456789abcdef")));
        assert!(!accepts(&schema, &with_hash("0123456789ABCDEF")));
        assert!(!accepts(&schema, &with_hash("0123456789abcde")));
        assert!(!accepts(
            &schema,
            &json!({ "status": "failed", "runMs": -1 })
        ));
        assert!(!accepts(
            &schema,
            &json!({ "status": "failed", "runMs": 1.5 })
        ));
        assert!(!accepts(&schema, &json!({ "runMs": 1 })));
    }
}
