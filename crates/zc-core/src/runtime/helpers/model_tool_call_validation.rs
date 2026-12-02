//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/model-tool-call-validation.ts`: tool
//! names of model tool calls are trimmed, and an empty name fails the turn with a model error.
//!
//! Differences: a tool call's name is a `String` in Rust, so the original's checks for a name of
//! another type (`undefined`, `null`, a number) have no Rust input. `Pick<Model, "providerId" |
//! "modelId">` is [`ModelToolCallValidationModel`]; `Pick<ModelToolCall | ToolCall, "id" |
//! "name">` is the two strings. The thrown model error is returned as `Err(CoreError)`; its
//! `context` is the log context with the keys in the original's order.

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::model::ModelToolCall;
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_json::number::is_js_whitespace;

/// `Pick<Model, "providerId" | "modelId">`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelToolCallValidationModel<'a> {
    /// The provider.
    pub provider_id: &'a str,
    /// The model.
    pub model_id: &'a str,
}

/// `ModelToolCallValidationContext`.
#[derive(Clone, Copy)]
pub struct ModelToolCallValidationContext<'a> {
    /// The logger.
    pub logger: Option<&'a dyn Logger>,
    /// The model that returned the calls.
    pub model: ModelToolCallValidationModel<'a>,
    /// Where the calls come from.
    pub source: &'a str,
    /// The trace.
    pub trace_context: &'a TraceContext,
}

/// `ModelToolCallValidationContext & { providerExecuted?, toolCallId?, toolCallIndex? }`.
struct RuntimeToolNameContext<'a> {
    base: &'a ModelToolCallValidationContext<'a>,
    provider_executed: Option<bool>,
    tool_call_id: Option<&'a str>,
    tool_call_index: Option<usize>,
}

/// `normalizeModelToolCallsForRuntime`: the calls with trimmed names; `None` when there are
/// none.
pub fn normalize_model_tool_calls_for_runtime(
    tool_calls: Option<&[ModelToolCall]>,
    context: &ModelToolCallValidationContext<'_>,
) -> Result<Option<Vec<ModelToolCall>>, Box<CoreError>> {
    let Some(tool_calls) = tool_calls.filter(|tool_calls| !tool_calls.is_empty()) else {
        return Ok(None);
    };

    let mut normalized = Vec::with_capacity(tool_calls.len());
    for (index, tool_call) in tool_calls.iter().enumerate() {
        let name = normalize_runtime_model_tool_name(
            &tool_call.name,
            &RuntimeToolNameContext {
                base: context,
                provider_executed: tool_call.provider_executed,
                tool_call_id: Some(&tool_call.id),
                tool_call_index: Some(index),
            },
        )?;
        normalized.push(ModelToolCall {
            name,
            ..tool_call.clone()
        });
    }
    Ok(Some(normalized))
}

/// `requireRuntimeToolCallName`: the trimmed name of a call that is about to execute; an empty
/// name is an error.
pub fn require_runtime_tool_call_name(
    tool_call_id: &str,
    tool_call_name: &str,
    context: &ModelToolCallValidationContext<'_>,
) -> Result<String, Box<CoreError>> {
    require_runtime_tool_name(
        tool_call_name,
        &RuntimeToolNameContext {
            base: context,
            provider_executed: None,
            tool_call_id: Some(tool_call_id),
            tool_call_index: None,
        },
    )
}

/// `requireRuntimeToolName`.
fn require_runtime_tool_name(
    value: &str,
    context: &RuntimeToolNameContext<'_>,
) -> Result<String, Box<CoreError>> {
    let tool_name = value.trim_matches(is_js_whitespace);
    if !tool_name.is_empty() {
        return Ok(tool_name.to_string());
    }

    Err(throw_invalid_runtime_tool_name(context))
}

/// `normalizeRuntimeModelToolName`: the trimmed name; a blank name of a client-executed call
/// with an id is kept as it is.
fn normalize_runtime_model_tool_name(
    value: &str,
    context: &RuntimeToolNameContext<'_>,
) -> Result<String, Box<CoreError>> {
    let tool_name = value.trim_matches(is_js_whitespace);
    if !tool_name.is_empty() {
        return Ok(tool_name.to_string());
    }
    if context.provider_executed != Some(true)
        && context
            .tool_call_id
            .is_some_and(|id| !id.trim_matches(is_js_whitespace).is_empty())
    {
        // A custom Model implementation may still sit behind the adapter: runtime admission
        // must keep a client-executed blank name that can be closed, like the adapter does,
        // instead of cutting the turn short again.
        return Ok(value.to_string());
    }

    Err(throw_invalid_runtime_tool_name(context))
}

/// `throwInvalidRuntimeToolName`: logs the invalid call and returns the model error the
/// original throws.
fn throw_invalid_runtime_tool_name(context: &RuntimeToolNameContext<'_>) -> Box<CoreError> {
    let base = context.base;
    let mut log_context =
        match serde_json::to_value(trace_context_to_log_context(base.trace_context)) {
            Ok(Value::Object(record)) => record,
            _ => Map::new(),
        };
    log_context.insert("event".to_string(), json!("model.invalid_tool_call"));
    log_context.insert("module".to_string(), json!("core.runtime"));
    log_context.insert(
        "model".to_string(),
        json!(format!(
            "{}/{}",
            base.model.provider_id, base.model.model_id
        )),
    );
    log_context.insert("modelId".to_string(), json!(base.model.model_id));
    log_context.insert("providerId".to_string(), json!(base.model.provider_id));
    log_context.insert("source".to_string(), json!(base.source));
    log_context.insert("status".to_string(), json!("failed"));
    if let Some(tool_call_id) = context.tool_call_id {
        log_context.insert("toolCallId".to_string(), json!(tool_call_id));
    }
    if let Some(tool_call_index) = context.tool_call_index {
        log_context.insert("toolCallIndex".to_string(), json!(tool_call_index));
    }
    if let Some(logger) = base.logger {
        let typed: LogContext =
            serde_json::from_value(Value::Object(log_context.clone())).unwrap_or_default();
        logger.warn("Model returned invalid tool call", Some(&typed));
    }

    Box::new(create_core_error(
        CoreErrorType::ModelError,
        "Model returned an invalid tool call: tool name is empty.",
        Some(CreateCoreErrorOptions {
            context: Some(log_context),
            recoverable: Some(true),
            retryable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::{Arc, Mutex};

    use super::*;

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
                .unwrap_or_else(|poison| poison.into_inner())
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

    fn call(id: &str, name: &str, provider_executed: Option<bool>) -> ModelToolCall {
        ModelToolCall {
            id: id.to_string(),
            name: name.to_string(),
            input: json!({}),
            provider_executed,
        }
    }

    fn context<'a>(
        logger: Option<&'a dyn Logger>,
        trace: &'a TraceContext,
    ) -> ModelToolCallValidationContext<'a> {
        ModelToolCallValidationContext {
            logger,
            model: ModelToolCallValidationModel {
                provider_id: "test-provider",
                model_id: "test-model",
            },
            source: "test",
            trace_context: trace,
        }
    }

    // Ported from tests/model-tool-call-validation.test.ts.

    #[test]
    fn trims_model_tool_names() {
        let trace = TraceContext::new("trace");
        let calls = [call("call_read", "  Read  ", None)];
        let normalized =
            normalize_model_tool_calls_for_runtime(Some(&calls), &context(None, &trace))
                .unwrap()
                .unwrap();
        assert_eq!(normalized, [call("call_read", "Read", None)]);
    }

    #[test]
    fn preserves_recoverable_blank_names() {
        for name in ["", "   "] {
            let trace = TraceContext::new("trace");
            let recorder = Recorder::default();
            let calls = [call("call_empty", name, None)];
            let normalized = normalize_model_tool_calls_for_runtime(
                Some(&calls),
                &context(Some(&recorder), &trace),
            )
            .unwrap()
            .unwrap();
            assert_eq!(normalized, [call("call_empty", name, None)]);
            assert!(recorder.warnings.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn rejects_non_recoverable_identities() {
        let rows = [("call_provider_empty", Some(true)), ("", Some(false))];
        for (id, provider_executed) in rows {
            let trace = TraceContext::new("trace");
            let recorder = Recorder::default();
            let calls = [call(id, "", provider_executed)];
            let error = normalize_model_tool_calls_for_runtime(
                Some(&calls),
                &context(Some(&recorder), &trace),
            )
            .expect_err("the call is rejected");
            assert!(
                error
                    .message
                    .contains("Model returned an invalid tool call: tool name is empty.")
            );
            let warnings = recorder.warnings.lock().unwrap();
            assert_eq!(warnings.len(), 1);
            let (message, log) = &warnings[0];
            assert_eq!(message, "Model returned invalid tool call");
            assert_eq!(log.event.as_deref(), Some("model.invalid_tool_call"));
            assert_eq!(
                log.extra.get("model"),
                Some(&json!("test-provider/test-model"))
            );
            assert_eq!(log.extra.get("source"), Some(&json!("test")));
            assert_eq!(
                log.status,
                Some(zc_contracts::logging::logger::LogStatus::Failed)
            );
            assert_eq!(log.tool_call_id.as_deref(), Some(id));
            assert_eq!(log.extra.get("toolCallIndex"), Some(&json!(0)));
        }
    }

    #[test]
    fn the_execution_guard_is_strict_for_an_empty_name() {
        let trace = TraceContext::new("trace");
        let error = require_runtime_tool_call_name(
            "call_empty_execution_guard",
            "",
            &context(None, &trace),
        )
        .expect_err("an empty name is rejected");
        assert!(
            error
                .message
                .contains("Model returned an invalid tool call: tool name is empty.")
        );
    }
}
