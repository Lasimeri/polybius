//! Port of `apps/zcode-cli/packages/contracts/src/tools/bash.ts`: the Bash tool, shell execution
//! (reference: shell tool input / output shape).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `BashErrorCode` (an
//! `as const` object of strings) is an enum that crosses JSON as the string; `Date` fields are
//! epoch milliseconds; the tool call and result interfaces are plain structs (`name` is always
//! `"Bash"`). [`BashOutput`] also carries the optional `perf` that `BashOutputSchema` accepts.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::{is_js_whitespace, parse_js_number};
use zc_schema::{Schema, array, boolean, enum_, number, object, preprocess, string, unknown};

use super::json_schema::to_tool_json_schema;
use super::performance::{ToolExecutionTelemetry, tool_execution_telemetry_schema};
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

const MAX_BASH_TIMEOUT_MS: i64 = 600_000;
const TRUE_BOOLEAN_STRINGS: [&str; 5] = ["true", "1", "yes", "y", "on"];
const FALSE_BOOLEAN_STRINGS: [&str; 5] = ["false", "0", "no", "n", "off"];
const BASH_DESCRIPTION_FIELD_PROMPT: &str = "Clear, concise description of what this command does in active voice. Never use words like \"complex\" or \"risk\" in the description - just describe what it does.\n\nFor simple commands (git, npm, standard CLI tools), keep it brief (5-10 words):\n- ls \u{2192} \"List files in current directory\"\n- git status \u{2192} \"Show working tree status\"\n- npm install \u{2192} \"Install package dependencies\"\n\nFor commands that are harder to parse at a glance (piped commands, obscure flags, etc.), add enough context to clarify what it does:\n- find . -name \"*.tmp\" -exec rm {} \\; \u{2192} \"Find and delete all .tmp files recursively\"\n- git reset --hard origin/main \u{2192} \"Discard all local changes and match remote main\"\n- curl -s url | jq '.data[]' \u{2192} \"Fetch JSON from URL and extract data array elements\"";

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

/// The input of Bash.
pub fn bash_input_schema() -> Schema {
    object([
        ("command", string().describe("The command to execute")),
        // Optional timeout in milliseconds (max 600000).
        (
            "timeout",
            semantic_number(number())
                .optional()
                .describe(&format!("Optional timeout in milliseconds (max {MAX_BASH_TIMEOUT_MS})")),
        ),
        // Clear, concise description of what this command does in active voice (see the
        // prompt text for the rules and examples).
        (
            "description",
            string().optional().describe(BASH_DESCRIPTION_FIELD_PROMPT),
        ),
        // Set to true to run this command in the background. Use Read to read the output later.
        (
            "run_in_background",
            semantic_boolean()
                .optional()
                .describe("Set to true to run this command in the background."),
        ),
        // Set this to true to dangerously override sandbox mode and run commands without
        // sandboxing.
        (
            "dangerouslyDisableSandbox",
            semantic_boolean().optional().describe(
                "Set this to true to dangerously override sandbox mode and run commands without sandboxing.",
            ),
        ),
    ])
    .strict()
}

/// The type inferred from [`bash_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BashInput {
    /// The command.
    pub command: String,
    /// The timeout in ms.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub timeout: Option<f64>,
    /// What the command does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Run in the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_in_background: Option<bool>,
    /// Run without the sandbox.
    #[serde(
        rename = "dangerouslyDisableSandbox",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub dangerously_disable_sandbox: Option<bool>,
}

/// `BashInputJsonSchema`.
pub fn bash_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&bash_input_schema())
}

fn semantic_number(schema: Schema) -> Schema {
    preprocess(
        |value| {
            let Value::String(text) = value else {
                return value.clone();
            };
            let trimmed = text.trim_matches(is_js_whitespace);
            if trimmed.is_empty() {
                return value.clone();
            }
            let parsed = parse_js_number(trimmed);
            match zc_json::number::canonical(parsed) {
                Some(number) if parsed.is_finite() => Value::Number(number),
                _ => value.clone(),
            }
        },
        schema,
    )
}

fn semantic_boolean() -> Schema {
    preprocess(
        |value| match value {
            Value::Bool(_) => value.clone(),
            Value::Number(number) => match number.as_f64() {
                Some(1.0) => Value::Bool(true),
                Some(0.0) => Value::Bool(false),
                _ => value.clone(),
            },
            Value::String(text) => {
                let normalized = text.trim_matches(is_js_whitespace).to_lowercase();
                if TRUE_BOOLEAN_STRINGS.contains(&normalized.as_str()) {
                    Value::Bool(true)
                } else if FALSE_BOOLEAN_STRINGS.contains(&normalized.as_str()) {
                    Value::Bool(false)
                } else {
                    value.clone()
                }
            }
            _ => value.clone(),
        },
        boolean(),
    )
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// The structured execution status of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BashOutputStatus {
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

/// The result of a command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BashOutput {
    /// The standard output of the command.
    pub stdout: String,
    /// The standard error output of the command.
    pub stderr: String,
    /// Structured execution status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<BashOutputStatus>,
    /// Process exit code. Non-zero exits are represented here instead of thrown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    /// Process exit signal, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    /// Whether timeout policy stopped the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timed_out: Option<bool>,
    /// Whether cancellation stopped the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    /// Whether stdout was truncated for inline return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_truncated: Option<bool>,
    /// Whether stderr was truncated for inline return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_truncated: Option<bool>,
    /// Total stdout bytes observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<i64>,
    /// Total stderr bytes observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<i64>,
    /// Path to raw output file for large MCP tool outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output_path: Option<String>,
    /// Whether the command was interrupted.
    pub interrupted: bool,
    /// Flag to indicate if stdout contains image data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_image: Option<bool>,
    /// ID of the background task if command is running in background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_task_id: Option<String>,
    /// True if the user manually backgrounded the command with Ctrl+B.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backgrounded_by_user: Option<bool>,
    /// True if assistant-mode auto-backgrounded a long-running blocking command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_auto_backgrounded: Option<bool>,
    /// Flag to indicate if sandbox mode was overridden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dangerously_disable_sandbox: Option<bool>,
    /// Semantic interpretation for non-error exit codes with special meaning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_code_interpretation: Option<String>,
    /// Whether the command is expected to produce no output on success.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_output_expected: Option<bool>,
    /// Structured content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Vec<Value>>,
    /// Path to the persisted full output in tool-results dir (set when output is too large for
    /// inline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persisted_output_path: Option<String>,
    /// Path to the persisted stdout stream, when stdout was written to an execution artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_persisted_output_path: Option<String>,
    /// Path to the persisted stderr stream, when stderr was written to an execution artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_persisted_output_path: Option<String>,
    /// Total size of the output in bytes (set when output is too large for inline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persisted_output_size: Option<i64>,
    /// Persisted stdout artifact bytes, when stdout was written to an execution artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_persisted_output_size: Option<i64>,
    /// Persisted stderr artifact bytes, when stderr was written to an execution artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_persisted_output_size: Option<i64>,
    /// Model-facing note listing readFileState entries whose mtime bumped during this command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_read_file_state_hint: Option<String>,
    /// The system-reminder appended for the model when a gh command hits the GitHub API rate
    /// limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gh_rate_limit_hint: Option<String>,
    /// Execution telemetry (accepted by `BashOutputSchema`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<ToolExecutionTelemetry>,
}

/// `BashOutputSchema`.
pub fn bash_output_schema() -> Schema {
    object([
        ("stdout", string()),
        ("stderr", string()),
        (
            "status",
            enum_(&[
                "completed",
                "failed",
                "timed_out",
                "cancelled",
                "spawn_error",
                "backgrounded",
            ])
            .optional(),
        ),
        ("exitCode", number().int().optional()),
        ("signal", string().optional()),
        ("timedOut", boolean().optional()),
        ("cancelled", boolean().optional()),
        ("stdoutTruncated", boolean().optional()),
        ("stderrTruncated", boolean().optional()),
        ("stdoutBytes", number().int().nonnegative().optional()),
        ("stderrBytes", number().int().nonnegative().optional()),
        ("rawOutputPath", string().optional()),
        ("interrupted", boolean()),
        ("isImage", boolean().optional()),
        ("backgroundTaskId", string().optional()),
        ("backgroundedByUser", boolean().optional()),
        ("assistantAutoBackgrounded", boolean().optional()),
        ("dangerouslyDisableSandbox", boolean().optional()),
        ("returnCodeInterpretation", string().optional()),
        ("noOutputExpected", boolean().optional()),
        ("structuredContent", array(unknown()).optional()),
        ("persistedOutputPath", string().optional()),
        ("stdoutPersistedOutputPath", string().optional()),
        ("stderrPersistedOutputPath", string().optional()),
        (
            "persistedOutputSize",
            number().int().nonnegative().optional(),
        ),
        (
            "stdoutPersistedOutputSize",
            number().int().nonnegative().optional(),
        ),
        (
            "stderrPersistedOutputSize",
            number().int().nonnegative().optional(),
        ),
        ("staleReadFileStateHint", string().optional()),
        ("ghRateLimitHint", string().optional()),
        ("perf", tool_execution_telemetry_schema().optional()),
    ])
    .strict()
}

/// `BashOutputJsonSchema`.
pub fn bash_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&bash_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// A Bash call (`BashToolCall`; `name` is always `"Bash"`).
#[derive(Debug, Clone, PartialEq)]
pub struct BashToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: BashInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A Bash result (`BashToolResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct BashToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: BashOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

// -----------------------------------------------
// Background Task
// -----------------------------------------------

/// The state of a background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BashBackgroundTaskStatus {
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
}

/// A background shell task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTask {
    /// The task.
    pub id: String,
    /// The command.
    pub command: String,
    /// What the command does.
    pub description: Option<String>,
    /// When it started (epoch ms).
    pub started_at: i64,
    /// Its state.
    pub status: BashBackgroundTaskStatus,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The output file.
    pub output_path: Option<String>,
    /// The persisted stderr stream.
    pub stderr_persisted_output_path: Option<String>,
    /// The persisted stdout stream.
    pub stdout_persisted_output_path: Option<String>,
    /// When it completed (epoch ms).
    pub completed_at: Option<i64>,
}

// -----------------------------------------------
// Bash Errors
// -----------------------------------------------

/// The error codes of Bash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BashErrorCode {
    /// `COMMAND_NOT_PARSABLE`
    #[serde(rename = "bash_command_not_parsable")]
    CommandNotParsable,
    /// `COMMAND_TOO_COMPLEX`
    #[serde(rename = "bash_command_too_complex")]
    CommandTooComplex,
    /// `COMMAND_INJECTION_RISK`
    #[serde(rename = "bash_command_injection_risk")]
    CommandInjectionRisk,
    /// `READONLY_CHECK_FAILED`
    #[serde(rename = "bash_readonly_check_failed")]
    ReadonlyCheckFailed,
    /// `UNC_PATH_BLOCKED`
    #[serde(rename = "bash_unc_path_blocked")]
    UncPathBlocked,
    /// `HIGH_RISK_COMBINATION`
    #[serde(rename = "bash_high_risk_combination")]
    HighRiskCombination,
    /// `SANDBOX_VIOLATION`
    #[serde(rename = "bash_sandbox_violation")]
    SandboxViolation,
    /// `TIMEOUT`
    #[serde(rename = "bash_timeout")]
    Timeout,
    /// `USER_INTERRUPTED`
    #[serde(rename = "bash_user_interrupted")]
    UserInterrupted,
    /// `PROCESS_START_FAILED`
    #[serde(rename = "bash_process_start_failed")]
    ProcessStartFailed,
    /// `NON_ZERO_EXIT`
    #[serde(rename = "bash_non_zero_exit")]
    NonZeroExit,
    /// `OUTPUT_TOO_LARGE`
    #[serde(rename = "bash_output_too_large")]
    OutputTooLarge,
    /// `PERMISSION_DENIED`
    #[serde(rename = "bash_permission_denied")]
    PermissionDenied,
}

impl BashErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            BashErrorCode::CommandNotParsable => "bash_command_not_parsable",
            BashErrorCode::CommandTooComplex => "bash_command_too_complex",
            BashErrorCode::CommandInjectionRisk => "bash_command_injection_risk",
            BashErrorCode::ReadonlyCheckFailed => "bash_readonly_check_failed",
            BashErrorCode::UncPathBlocked => "bash_unc_path_blocked",
            BashErrorCode::HighRiskCombination => "bash_high_risk_combination",
            BashErrorCode::SandboxViolation => "bash_sandbox_violation",
            BashErrorCode::Timeout => "bash_timeout",
            BashErrorCode::UserInterrupted => "bash_user_interrupted",
            BashErrorCode::ProcessStartFailed => "bash_process_start_failed",
            BashErrorCode::NonZeroExit => "bash_non_zero_exit",
            BashErrorCode::OutputTooLarge => "bash_output_too_large",
            BashErrorCode::PermissionDenied => "bash_permission_denied",
        }
    }
}

// -----------------------------------------------
// Shell Permission Types
// -----------------------------------------------

/// Allow or deny.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShellPermissionRuleType {
    /// `"allow"`
    #[serde(rename = "allow")]
    Allow,
    /// `"deny"`
    #[serde(rename = "deny")]
    Deny,
}

/// One shell permission rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellPermissionRule {
    /// Allow or deny.
    #[serde(rename = "type")]
    pub type_: ShellPermissionRuleType,
    /// The command pattern.
    pub pattern: String,
    /// What the rule is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The shell permission policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellPermissionPolicy {
    /// The rules.
    pub rules: Vec<ShellPermissionRule>,
    /// Read-only commands are allowed.
    pub allow_readonly: bool,
    /// The sandbox is on.
    pub sandbox_enabled: bool,
    /// Disabling the sandbox is allowed.
    pub dangerous_disable_sandbox_allowed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_bash_input`).
        assert_eq!(
            serde_json::to_string(&bash_input_json_schema()).expect("schema encodes"),
            "{\"type\":\"object\",\"properties\":{\"command\":{\"type\":\"string\",\"description\":\"The command to execute\"},\"timeout\":{\"type\":\"number\",\"description\":\"Optional timeout in milliseconds (max 600000)\"},\"description\":{\"type\":\"string\",\"description\":\"Clear, concise description of what this command does in active voice. Never use words like \\\"complex\\\" or \\\"risk\\\" in the description - just describe what it does.\\n\\nFor simple commands (git, npm, standard CLI tools), keep it brief (5-10 words):\\n- ls \u{2192} \\\"List files in current directory\\\"\\n- git status \u{2192} \\\"Show working tree status\\\"\\n- npm install \u{2192} \\\"Install package dependencies\\\"\\n\\nFor commands that are harder to parse at a glance (piped commands, obscure flags, etc.), add enough context to clarify what it does:\\n- find . -name \\\"*.tmp\\\" -exec rm {} \\\\; \u{2192} \\\"Find and delete all .tmp files recursively\\\"\\n- git reset --hard origin/main \u{2192} \\\"Discard all local changes and match remote main\\\"\\n- curl -s url | jq '.data[]' \u{2192} \\\"Fetch JSON from URL and extract data array elements\\\"\"},\"run_in_background\":{\"type\":\"boolean\",\"description\":\"Set to true to run this command in the background.\"},\"dangerouslyDisableSandbox\":{\"type\":\"boolean\",\"description\":\"Set this to true to dangerously override sandbox mode and run commands without sandboxing.\"}},\"required\":[\"command\"],\"additionalProperties\":false,\"$schema\":\"https://json-schema.org/draft/2020-12/schema\"}"
        );
    }

    #[test]
    fn semantic_inputs_are_coerced() {
        let parsed = zc_schema::zod3::parse(
            &bash_input_schema(),
            &json!({"command": "ls", "timeout": " 1500 ", "run_in_background": "Yes", "dangerouslyDisableSandbox": 0}),
        )
        .expect("the input parses");
        assert_eq!(
            parsed,
            json!({"command": "ls", "timeout": 1500, "run_in_background": true, "dangerouslyDisableSandbox": false})
        );
    }
}
