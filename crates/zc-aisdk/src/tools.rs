//! Tools of `ai` 6.0.193 as ZCodium uses them: `tool()` and `jsonSchema()` (a tool set of JSON
//! Schema inputs), `prepareToolsAndToolChoice` (tool set to provider tools), `parseToolCall`
//! (`NoSuchToolError`, `InvalidToolInputError`, invalid dynamic calls), `isApprovalNeeded` and
//! `executeToolCall` for tools with an `execute` function.
//!
//! Not ported: `experimental_repairToolCall`, `toModelOutput`, preliminary (streamed) tool
//! results, `onInputStart` / `onInputDelta` / `onInputAvailable` hooks and provider-defined tool
//! factories (the Anthropic lane adds `anthropic.tools.*`). `jsonSchema()` carries no validator
//! in ZCodium, so a tool input is only parsed as JSON; a [`ToolDefinition::validate`] schema can
//! be set by Rust callers that want validation.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;
use zc_schema::schema::Schema;

use crate::error::AiError;
use crate::http::{ParseResult, safe_parse_json, validate_types};
use crate::prompt::ModelMessage;
use crate::types::{ProviderMetadata, ProviderOptions, Tool, ToolCall, ToolChoice};

/// What an `execute` function receives besides the input (`ToolExecutionOptions`).
#[derive(Debug, Clone)]
pub struct ToolExecutionOptions {
    /// The id of the call.
    pub tool_call_id: String,
    /// The messages of the step.
    pub messages: Vec<ModelMessage>,
    /// The abort signal of the call.
    pub cancel: CancelToken,
}

/// A tool's `execute`: returns the output, or an error that becomes a `tool-error`.
pub type ExecuteFn =
    Arc<dyn Fn(Value, &ToolExecutionOptions) -> Result<Value, AiError> + Send + Sync>;

/// The kind of a tool (`type`).
#[derive(Debug, Clone, PartialEq)]
pub enum ToolKind {
    /// A function tool (`type` undefined or `"function"`).
    Function,
    /// A dynamic tool.
    Dynamic,
    /// A provider-defined tool.
    Provider {
        /// The provider tool id.
        id: String,
        /// Its arguments.
        args: Map<String, Value>,
    },
}

/// One tool of a [`ToolSet`] (the object `tool({...})` returns).
#[derive(Clone)]
pub struct ToolDefinition {
    /// The kind.
    pub kind: ToolKind,
    /// The description.
    pub description: Option<String>,
    /// The JSON Schema of the input (`jsonSchema(schema).jsonSchema`).
    pub input_schema: Value,
    /// An optional validator of the input (the `validate` of `jsonSchema`).
    pub validate: Option<Schema>,
    /// Example inputs.
    pub input_examples: Option<Vec<Value>>,
    /// Strict mode.
    pub strict: Option<bool>,
    /// Whether a call needs user approval.
    pub needs_approval: Option<bool>,
    /// A display title.
    pub title: Option<String>,
    /// Provider options of the tool.
    pub provider_options: Option<ProviderOptions>,
    /// The function that runs the tool.
    pub execute: Option<ExecuteFn>,
}

impl std::fmt::Debug for ToolDefinition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolDefinition")
            .field("kind", &self.kind)
            .field("description", &self.description)
            .field("input_schema", &self.input_schema)
            .field("strict", &self.strict)
            .field("needs_approval", &self.needs_approval)
            .field("execute", &self.execute.is_some())
            .finish_non_exhaustive()
    }
}

/// `tool({ description, inputSchema: jsonSchema(schema) })`.
pub fn tool(description: Option<&str>, input_schema: Value) -> ToolDefinition {
    ToolDefinition {
        kind: ToolKind::Function,
        description: description.map(str::to_string),
        input_schema,
        validate: None,
        input_examples: None,
        strict: None,
        needs_approval: None,
        title: None,
        provider_options: None,
        execute: None,
    }
}

/// `jsonSchema(schema)`: the JSON Schema itself (no validator).
pub fn json_schema(schema: Value) -> Value {
    schema
}

/// A tool set: names to tools, in insertion order (`ToolSet`).
pub type ToolSet = Vec<(String, ToolDefinition)>;

/// The tool of a tool set by name.
pub fn find_tool<'a>(tools: Option<&'a ToolSet>, name: &str) -> Option<&'a ToolDefinition> {
    tools?.iter().find(|(n, _)| n == name).map(|(_, t)| t)
}

/// `prepareToolsAndToolChoice`: provider tools for the active tools, the tool choice defaulting
/// to `auto`. No tools: neither.
pub fn prepare_tools_and_tool_choice(
    tools: Option<&ToolSet>,
    tool_choice: Option<&ToolChoice>,
    active_tools: Option<&[String]>,
) -> (Option<Vec<Tool>>, Option<ToolChoice>) {
    let Some(tools) = tools.filter(|t| !t.is_empty()) else {
        return (None, None);
    };
    let mut out = Vec::new();
    for (name, tool) in tools {
        if active_tools.is_some_and(|active| !active.contains(name)) {
            continue;
        }
        out.push(match &tool.kind {
            ToolKind::Function | ToolKind::Dynamic => Tool::Function {
                name: name.clone(),
                description: tool.description.clone(),
                input_schema: tool.input_schema.clone(),
                input_examples: tool.input_examples.clone(),
                provider_options: tool.provider_options.clone(),
                strict: tool.strict,
            },
            ToolKind::Provider { id, args } => Tool::Provider {
                name: name.clone(),
                id: id.clone(),
                args: args.clone(),
            },
        });
    }
    (
        Some(out),
        Some(tool_choice.cloned().unwrap_or(ToolChoice::Auto)),
    )
}

/// A parsed tool call (`TypedToolCall`), as it appears in `tool-call` parts and `toolCalls`.
#[derive(Debug, Clone)]
pub struct TypedToolCall {
    /// The id.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The parsed input (the raw text when it was not JSON).
    pub input: Value,
    /// Whether the provider executed it.
    pub provider_executed: Option<bool>,
    /// Provider metadata.
    pub provider_metadata: Option<ProviderMetadata>,
    /// The tool's title.
    pub title: Option<String>,
    /// Dynamic (unknown or dynamic tool).
    pub dynamic: Option<bool>,
    /// The call could not be parsed.
    pub invalid: Option<bool>,
    /// Why it could not be parsed.
    pub error: Option<AiError>,
}

impl TypedToolCall {
    /// The JSON of the part object.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("type".into(), "tool-call".into());
        out.insert(
            "toolCallId".into(),
            Value::String(self.tool_call_id.clone()),
        );
        out.insert("toolName".into(), Value::String(self.tool_name.clone()));
        out.insert("input".into(), self.input.clone());
        if let Some(flag) = self.provider_executed {
            out.insert("providerExecuted".into(), flag.into());
        }
        if let Some(meta) = &self.provider_metadata {
            out.insert("providerMetadata".into(), Value::Object(meta.clone()));
        }
        if let Some(title) = &self.title {
            out.insert("title".into(), Value::String(title.clone()));
        }
        if let Some(flag) = self.dynamic {
            out.insert("dynamic".into(), flag.into());
        }
        if let Some(flag) = self.invalid {
            out.insert("invalid".into(), flag.into());
        }
        if let Some(error) = &self.error {
            out.insert("error".into(), error.to_json());
        }
        Value::Object(out)
    }
}

/// A tool output (`tool-result` or `tool-error` part).
#[derive(Debug, Clone)]
pub struct TypedToolOutput {
    /// `true` for `tool-error`.
    pub is_error: bool,
    /// The id of the call.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The input of the call.
    pub input: Value,
    /// The output (for `tool-result`).
    pub output: Option<Value>,
    /// The error (for `tool-error`).
    pub error: Option<AiError>,
    /// Whether the provider executed the tool.
    pub provider_executed: Option<bool>,
    /// Dynamic tool.
    pub dynamic: Option<bool>,
    /// Provider metadata.
    pub provider_metadata: Option<ProviderMetadata>,
}

impl TypedToolOutput {
    /// The JSON of the part object.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert(
            "type".into(),
            if self.is_error {
                "tool-error"
            } else {
                "tool-result"
            }
            .into(),
        );
        out.insert(
            "toolCallId".into(),
            Value::String(self.tool_call_id.clone()),
        );
        out.insert("toolName".into(), Value::String(self.tool_name.clone()));
        out.insert("input".into(), self.input.clone());
        if let Some(output) = &self.output {
            out.insert("output".into(), output.clone());
        }
        if let Some(error) = &self.error {
            out.insert("error".into(), error.to_json());
        }
        if let Some(flag) = self.provider_executed {
            out.insert("providerExecuted".into(), flag.into());
        }
        if let Some(flag) = self.dynamic {
            out.insert("dynamic".into(), flag.into());
        }
        if let Some(meta) = &self.provider_metadata {
            out.insert("providerMetadata".into(), Value::Object(meta.clone()));
        }
        Value::Object(out)
    }
}

fn parse_input(tool_name: &str, text: &str, validate: Option<&Schema>) -> Result<Value, AiError> {
    let result = if text.trim().is_empty() {
        match validate {
            Some(schema) => validate_types(&json!({}), schema)
                .map(|value| ParseResult::Success {
                    value,
                    raw_value: json!({}),
                })
                .unwrap_or_else(|error| ParseResult::Failure {
                    error,
                    raw_value: None,
                }),
            None => ParseResult::Success {
                value: json!({}),
                raw_value: json!({}),
            },
        }
    } else {
        safe_parse_json(text, validate)
    };
    match result {
        ParseResult::Success { value, .. } => Ok(value),
        ParseResult::Failure { error, .. } => Err(AiError::InvalidToolInput {
            tool_name: tool_name.to_string(),
            tool_input: text.to_string(),
            cause: Box::new(error),
        }),
    }
}

/// `parseToolCall` without repair: a known tool's input parsed (and validated); an unknown tool
/// or bad input yields an invalid dynamic call carrying the error.
pub fn parse_tool_call(call: &ToolCall, tools: Option<&ToolSet>) -> TypedToolCall {
    let parsed = (|| {
        let Some(tools) = tools else {
            if call.provider_executed == Some(true) && call.dynamic == Some(true) {
                return parse_input(&call.tool_name, &call.input, None)
                    .map(|input| (input, None, true));
            }
            return Err(AiError::NoSuchTool {
                tool_name: call.tool_name.clone(),
                available_tools: None,
            });
        };
        let Some(tool) = find_tool(Some(tools), &call.tool_name) else {
            if call.provider_executed == Some(true) && call.dynamic == Some(true) {
                return parse_input(&call.tool_name, &call.input, None)
                    .map(|input| (input, None, true));
            }
            return Err(AiError::NoSuchTool {
                tool_name: call.tool_name.clone(),
                available_tools: Some(tools.iter().map(|(n, _)| n.clone()).collect()),
            });
        };
        let input = parse_input(&call.tool_name, &call.input, tool.validate.as_ref())?;
        Ok((input, tool.title.clone(), tool.kind == ToolKind::Dynamic))
    })();
    match parsed {
        Ok((input, title, dynamic)) => TypedToolCall {
            tool_call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            input,
            provider_executed: call.provider_executed,
            provider_metadata: call.provider_metadata.clone(),
            title,
            dynamic: dynamic.then_some(true),
            invalid: None,
            error: None,
        },
        Err(error) => {
            let input = match safe_parse_json(&call.input, None) {
                ParseResult::Success { value, .. } => value,
                ParseResult::Failure { .. } => Value::String(call.input.clone()),
            };
            TypedToolCall {
                tool_call_id: call.tool_call_id.clone(),
                tool_name: call.tool_name.clone(),
                input,
                provider_executed: call.provider_executed,
                provider_metadata: call.provider_metadata.clone(),
                title: find_tool(tools, &call.tool_name).and_then(|t| t.title.clone()),
                dynamic: Some(true),
                invalid: Some(true),
                error: Some(error),
            }
        }
    }
}

/// `isApprovalNeeded` for a boolean `needsApproval`.
pub fn is_approval_needed(tool: &ToolDefinition) -> bool {
    tool.needs_approval.unwrap_or(false)
}

/// `executeToolCall`: runs the tool's `execute`; `None` when the tool has none.
pub fn execute_tool_call(
    call: &TypedToolCall,
    tools: Option<&ToolSet>,
    messages: &[ModelMessage],
    cancel: &CancelToken,
) -> Option<TypedToolOutput> {
    let tool = find_tool(tools, &call.tool_name)?;
    let execute = tool.execute.as_ref()?;
    let options = ToolExecutionOptions {
        tool_call_id: call.tool_call_id.clone(),
        messages: messages.to_vec(),
        cancel: cancel.clone(),
    };
    let dynamic = Some(tool.kind == ToolKind::Dynamic);
    Some(match execute(call.input.clone(), &options) {
        Ok(output) => TypedToolOutput {
            is_error: false,
            tool_call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            input: call.input.clone(),
            output: Some(output),
            error: None,
            provider_executed: None,
            dynamic,
            provider_metadata: call.provider_metadata.clone(),
        },
        Err(error) => TypedToolOutput {
            is_error: true,
            tool_call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            input: call.input.clone(),
            output: None,
            error: Some(error),
            provider_executed: None,
            dynamic,
            provider_metadata: call.provider_metadata.clone(),
        },
    })
}

/// The `tool-error` of an invalid call (`dynamic: true`, the error message as a string).
pub fn invalid_tool_call_error(call: &TypedToolCall) -> TypedToolOutput {
    TypedToolOutput {
        is_error: true,
        tool_call_id: call.tool_call_id.clone(),
        tool_name: call.tool_name.clone(),
        input: call.input.clone(),
        output: None,
        error: Some(AiError::Value(Value::String(
            call.error
                .as_ref()
                .map(AiError::message)
                .unwrap_or_default(),
        ))),
        provider_executed: None,
        dynamic: Some(true),
        provider_metadata: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> ToolSet {
        vec![("read".into(), tool(Some("Read"), json!({"type": "object"})))]
    }

    fn call(name: &str, input: &str) -> ToolCall {
        ToolCall {
            tool_call_id: "c".into(),
            tool_name: name.into(),
            input: input.into(),
            provider_executed: None,
            dynamic: None,
            provider_metadata: None,
        }
    }

    #[test]
    fn known_tool_parses_its_input() {
        let parsed = parse_tool_call(&call("read", "{\"path\":\"a\"}"), Some(&set()));
        assert_eq!(parsed.input, json!({"path": "a"}));
        assert_eq!(parsed.invalid, None);
        let empty = parse_tool_call(&call("read", "  "), Some(&set()));
        assert_eq!(empty.input, json!({}));
    }

    #[test]
    fn unknown_tool_and_bad_json_are_invalid_dynamic_calls() {
        let unknown = parse_tool_call(&call("nope", "{\"a\":1}"), Some(&set()));
        assert_eq!(unknown.invalid, Some(true));
        assert_eq!(unknown.input, json!({"a": 1}));
        assert_eq!(
            unknown.error.map(|e| e.message()).as_deref(),
            Some("Model tried to call unavailable tool 'nope'. Available tools: read.")
        );
        let bad = parse_tool_call(&call("read", "{bad"), Some(&set()));
        assert_eq!(bad.input, json!("{bad"));
        assert!(matches!(bad.error, Some(AiError::InvalidToolInput { .. })));
    }

    #[test]
    fn prepare_defaults_the_choice_to_auto() {
        let (tools, choice) = prepare_tools_and_tool_choice(Some(&set()), None, None);
        assert_eq!(tools.map(|t| t.len()), Some(1));
        assert_eq!(choice, Some(ToolChoice::Auto));
        assert_eq!(
            prepare_tools_and_tool_choice(Some(&Vec::new()), None, None),
            (None, None)
        );
    }
}
