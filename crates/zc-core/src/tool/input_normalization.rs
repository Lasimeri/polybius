//! Port of `apps/zcode-cli/packages/core/src/tool/input-normalization.ts`: a tool input that
//! arrives as a JSON string is parsed, then the tool's runtime input schema parses it (defaults,
//! preprocessing, constraints); a failed parse keeps the input and hands on the schema's issues.
//!
//! Differences from the original:
//! - `SafeParseSchema` / `SafeParseResult` (the duck-typed `safeParse` of a zod schema) are the
//!   entry's `runtime_input_schema` parsed with `zc_schema::zod3::parse`: the runtime input
//!   schemas of the original are the contracts package's schemas, which validate with zod 3, so
//!   the issues carry zod 3's keys, key order and texts.
//! - `RuntimeInputValidationIssue` (`Readonly<Record<string, unknown>>`) is a JSON object: an
//!   issue's `to_json()` (every zod issue is an object, so the original's filter keeps all).
//! - `prepareInitialToolExecutionInput` takes the options without `source`
//!   ([`PrepareInitialToolExecutionInputOptions`], the original's `Omit<..., "source">`).
//! - The input is a JSON value; the original's `undefined` input has no form here.
//!
//! Every expected value in the tests is pinned by `lanes/t8/step3_probe.ts`.

use serde::Serialize;
use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};
use zc_schema::zod3::SchemaError;

use crate::tool::types::ToolEntry;

/// `NormalizeToolExecutionInputOptions["source"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormalizeToolExecutionInputSource {
    /// `"initial"`
    Initial,
    /// `"hook"`
    Hook,
    /// `"permission"`
    Permission,
}

impl NormalizeToolExecutionInputSource {
    /// The source's string.
    pub fn as_str(self) -> &'static str {
        match self {
            NormalizeToolExecutionInputSource::Initial => "initial",
            NormalizeToolExecutionInputSource::Hook => "hook",
            NormalizeToolExecutionInputSource::Permission => "permission",
        }
    }
}

/// `NormalizeToolExecutionInputOptions`.
pub struct NormalizeToolExecutionInputOptions<'a> {
    /// `entry`
    pub entry: &'a ToolEntry,
    /// `input`
    pub input: Value,
    /// `logger`
    pub logger: Option<&'a dyn Logger>,
    /// `source`
    pub source: NormalizeToolExecutionInputSource,
}

/// `Omit<NormalizeToolExecutionInputOptions, "source">`, the options of
/// [`prepare_initial_tool_execution_input`].
pub struct PrepareInitialToolExecutionInputOptions<'a> {
    /// `entry`
    pub entry: &'a ToolEntry,
    /// `input`
    pub input: Value,
    /// `logger`
    pub logger: Option<&'a dyn Logger>,
}

/// `RuntimeInputValidationIssue`.
pub type RuntimeInputValidationIssue = Map<String, Value>;

/// `PreparedInitialToolExecutionInput`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedInitialToolExecutionInput {
    /// `input`
    pub input: Value,
    /// `runtimeValidationIssues`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_validation_issues: Option<Vec<RuntimeInputValidationIssue>>,
}

// Some model adapters and the hook and broker paths can hand over a tool input as a JSON
// string instead of an object. It is normalized safely here, so that bad input becomes a
// recoverable validation error instead of failing the executor before it can return a
// structured tool failure.

/// `normalizeToolExecutionInput(options)`.
pub fn normalize_tool_execution_input(options: NormalizeToolExecutionInputOptions<'_>) -> Value {
    prepare_tool_execution_input(options).input
}

/// `prepareInitialToolExecutionInput(options)`.
pub fn prepare_initial_tool_execution_input(
    options: PrepareInitialToolExecutionInputOptions<'_>,
) -> PreparedInitialToolExecutionInput {
    prepare_tool_execution_input(NormalizeToolExecutionInputOptions {
        entry: options.entry,
        input: options.input,
        logger: options.logger,
        source: NormalizeToolExecutionInputSource::Initial,
    })
}

/// `prepareToolExecutionInput(options)`.
fn prepare_tool_execution_input(
    options: NormalizeToolExecutionInputOptions<'_>,
) -> PreparedInitialToolExecutionInput {
    let NormalizeToolExecutionInputOptions {
        entry,
        input,
        logger,
        source,
    } = options;
    let json_normalized = normalize_top_level_json_string(input, entry, logger, source);
    let Some(runtime_schema) = &entry.runtime_input_schema else {
        return PreparedInitialToolExecutionInput {
            input: json_normalized,
            runtime_validation_issues: None,
        };
    };

    match zc_schema::zod3::parse(runtime_schema, &json_normalized) {
        Ok(data) => PreparedInitialToolExecutionInput {
            input: data,
            runtime_validation_issues: None,
        },
        Err(error) => {
            // The runtime schema already applied defaults, preprocessing and constraints;
            // handing on only the raw input would let the JSON Schema derive a second,
            // incomplete set of errors in another order.
            let runtime_validation_issues = read_runtime_validation_issues(&error);
            PreparedInitialToolExecutionInput {
                input: json_normalized,
                runtime_validation_issues: (!runtime_validation_issues.is_empty())
                    .then_some(runtime_validation_issues),
            }
        }
    }
}

/// `normalizeTopLevelJsonString(input, options)`: a string input parsed as JSON; one that
/// does not parse stays as it is, with a warning.
fn normalize_top_level_json_string(
    input: Value,
    entry: &ToolEntry,
    logger: Option<&dyn Logger>,
    source: NormalizeToolExecutionInputSource,
) -> Value {
    let Value::String(text) = &input else {
        return input;
    };

    match serde_json::from_str::<Value>(text) {
        Ok(parsed) => parsed,
        Err(_) => {
            if let Some(logger) = logger {
                let mut extra = Map::new();
                extra.insert(
                    "inputLength".to_string(),
                    Value::from(zc_json::utf16::len(text)),
                );
                extra.insert("source".to_string(), Value::from(source.as_str()));
                extra.insert(
                    "toolName".to_string(),
                    Value::from(entry.metadata.name.clone()),
                );
                logger.warn(
                    "Tool execution input JSON normalization failed",
                    Some(&LogContext {
                        event: Some("tool.input.normalize_failed".to_string()),
                        module: Some("core.tool.input-normalization".to_string()),
                        status: Some(LogStatus::Failed),
                        extra,
                        ..LogContext::default()
                    }),
                );
            }
            input
        }
    }
}

/// `readRuntimeValidationIssues(error)`: the schema error's issues as JSON objects.
fn read_runtime_validation_issues(error: &SchemaError) -> Vec<RuntimeInputValidationIssue> {
    error
        .issues
        .iter()
        .filter_map(|issue| match issue.to_json() {
            Value::Object(record) => Some(record),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;
    use crate::tool::handlers::glob::glob_tool_entry;

    #[derive(Default)]
    struct Recorder {
        warnings: Mutex<Vec<(String, LogContext)>>,
    }

    impl Logger for Recorder {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.warnings
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((message.to_string(), context.cloned().unwrap_or_default()));
        }
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Recorder::default())
        }
    }

    /// lanes/t8/step3_probe.ts `prepare.*`, `normalize.*` on the Glob entry.
    #[test]
    fn inputs_are_prepared_as_the_original_prepares_them() {
        let entry = glob_tool_entry();
        let logger = Recorder::default();
        let cases = [
            (
                "object",
                json!({ "pattern": "*.rs" }),
                r#"{"input":{"pattern":"*.rs"}}"#,
                r#"{"pattern":"*.rs"}"#,
            ),
            (
                "json_string",
                json!(r#"{"pattern":"*.rs","path":"src"}"#),
                r#"{"input":{"pattern":"*.rs","path":"src"}}"#,
                r#"{"pattern":"*.rs","path":"src"}"#,
            ),
            (
                "bad_string",
                json!("not json {"),
                r#"{"input":"not json {","runtimeValidationIssues":[{"code":"invalid_type","expected":"object","received":"string","path":[],"message":"Expected object, received string"}]}"#,
                r#""not json {""#,
            ),
            (
                "missing",
                json!({}),
                r#"{"input":{},"runtimeValidationIssues":[{"code":"invalid_type","expected":"string","received":"undefined","path":["pattern"],"message":"Required"}]}"#,
                "{}",
            ),
            (
                "wrong_type",
                json!({ "pattern": 5 }),
                r#"{"input":{"pattern":5},"runtimeValidationIssues":[{"code":"invalid_type","expected":"string","received":"number","path":["pattern"],"message":"Expected string, received number"}]}"#,
                r#"{"pattern":5}"#,
            ),
            (
                "extra_key",
                json!({ "pattern": "x", "extra": 1 }),
                r#"{"input":{"pattern":"x"}}"#,
                r#"{"pattern":"x"}"#,
            ),
            (
                "json_number",
                json!("42"),
                r#"{"input":42,"runtimeValidationIssues":[{"code":"invalid_type","expected":"object","received":"number","path":[],"message":"Expected object, received number"}]}"#,
                "42",
            ),
        ];
        for (name, input, prepared, normalized) in cases {
            let result =
                prepare_initial_tool_execution_input(PrepareInitialToolExecutionInputOptions {
                    entry: &entry,
                    input: input.clone(),
                    logger: Some(&logger),
                });
            assert_eq!(
                serde_json::to_string(&result).expect("serializes"),
                prepared,
                "{name}"
            );
            let result = normalize_tool_execution_input(NormalizeToolExecutionInputOptions {
                entry: &entry,
                input,
                logger: Some(&logger),
                source: NormalizeToolExecutionInputSource::Hook,
            });
            assert_eq!(
                serde_json::to_string(&result).expect("serializes"),
                normalized,
                "{name}"
            );
        }

        // `warnings`: one per call on the unparseable string, initial then hook.
        let warnings = logger
            .warnings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(warnings.len(), 2);
        for ((message, context), source) in warnings.iter().zip(["initial", "hook"]) {
            assert_eq!(message, "Tool execution input JSON normalization failed");
            assert_eq!(
                context.event.as_deref(),
                Some("tool.input.normalize_failed")
            );
            assert_eq!(
                context.module.as_deref(),
                Some("core.tool.input-normalization")
            );
            assert_eq!(context.status, Some(LogStatus::Failed));
            assert_eq!(
                serde_json::to_string(&context.extra).expect("serializes"),
                format!(r#"{{"inputLength":10,"source":"{source}","toolName":"Glob"}}"#)
            );
        }
    }

    /// lanes/t8/step3_probe.ts `no_schema`: without a runtime schema only the JSON string
    /// is parsed.
    #[test]
    fn without_a_runtime_schema_only_the_json_string_is_parsed() {
        let mut entry = glob_tool_entry();
        entry.runtime_input_schema = None;
        let result =
            prepare_initial_tool_execution_input(PrepareInitialToolExecutionInputOptions {
                entry: &entry,
                input: json!(r#"{"a":1}"#),
                logger: None,
            });
        assert_eq!(
            serde_json::to_string(&result).expect("serializes"),
            r#"{"input":{"a":1}}"#
        );
    }
}
