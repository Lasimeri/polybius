//! Port of `apps/zcode-cli/packages/core/src/memory/memory-agent-loop.ts` (298 lines): the tool
//! loop of the memory extraction and dream agents, and the policy that narrows their tools.
//!
//! Deviations from one to one:
//! - `input.request` (`{ messages, tools, toolSearchEnabled }`) is a `ModelRequest` (what
//!   `prepareProjectMemoryAgentRequest` returns); the loop reads those three fields of it.
//! - `executeTool` is a synchronous `FnMut`; the original's `Promise.all` over one model
//!   step's tool calls runs them one after the other in the calls' order (the result order is
//!   the same). The model call takes a default `ModelInvocationContext` (the original passes
//!   none).
//! - `input.model` is an `Arc<dyn Model>`; `abortSignal?.throwIfAborted()` returns the
//!   runtime's abort error (`RuntimeError::Cancelled`, named `AbortError`).
//! - `isAbsolute` is the POSIX test (`path_normalization::posix_is_absolute`), as in
//!   `memory_file_path.rs`.

use std::sync::{Arc, OnceLock};

use serde_json::Value;
use zc_contracts::model::index::{
    ModelInputMessage, ModelMessageContent, ModelMessageContentBlock, ModelMessageRole,
    ModelProtocolError, ModelReasoningContentBlock, ModelTextContentBlock, ModelToolCall,
    ModelToolContract, ModelToolSideEffectScope,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelRequest};
use zc_regex::JsRegex;
use zc_rt::CancelToken;

use crate::memory::memory_file_path::{
    ResolveContainedMemoryFilePathInput, resolve_contained_memory_file_path,
    resolve_safe_memory_file_path,
};
use crate::model::auxiliary_model_options::auxiliary_model_options;
use crate::runtime::helpers::media_budget::project_messages_for_model_media_policy;
use crate::runtime::helpers::tool_result::{
    is_error_for_tool_result, model_content_for_tool_result,
};
use crate::runtime::types::RuntimeError;
use crate::tool::handlers::bash_command_parser::{
    analyze_bash_command, is_bash_command_permission_safe,
};
use crate::tool::handlers::bash_git_runtime_safety::BashReadonlyRuntimeContext;
use crate::tool::handlers::bash_semantics::is_runtime_read_only_bash_command;
use crate::tool::path_normalization::posix_is_absolute;
use crate::tool::types::{ExecutableToolCall, ToolExecutionResult};

/// `MemoryAgentModelRequest`.
pub type MemoryAgentModelRequest = ModelRequest;

/// `MemoryAgentLoopResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryAgentLoopResult {
    /// `messages`.
    pub messages: Vec<ModelInputMessage>,
    /// `turns`.
    pub turns: i64,
}

/// `MemoryAgentToolPolicyInput`.
#[derive(Debug, Clone, Copy)]
pub struct MemoryAgentToolPolicyInput<'a> {
    /// `rootDir`.
    pub root_dir: &'a str,
    /// `toolCall`.
    pub tool_call: &'a ModelToolCall,
    /// `tools`.
    pub tools: &'a [ModelToolContract],
    /// `workingDirectory`.
    pub working_directory: &'a str,
    /// `workspaceRoot`.
    pub workspace_root: &'a str,
}

/// `MemoryAgentToolPolicyDecision`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryAgentToolPolicyDecision {
    /// `{ allowed: true }`.
    Allowed,
    /// `{ allowed: false, reason }`.
    Denied {
        /// `reason`.
        reason: String,
    },
}

/// `MEMORY_AGENT_READ_ONLY_TOOLS`.
const MEMORY_AGENT_READ_ONLY_TOOLS: [&str; 3] = ["Read", "Grep", "Glob"];

/// The `options` of `executeTool`.
#[derive(Debug, Clone, Default)]
pub struct MemoryAgentExecuteToolOptions {
    /// `abortSignal`.
    pub cancel: Option<CancelToken>,
}

/// `executeTool(toolCall, options)`.
pub type MemoryAgentExecuteTool<'a> =
    &'a mut dyn FnMut(
        &ExecutableToolCall,
        MemoryAgentExecuteToolOptions,
    ) -> Result<ToolExecutionResult, RuntimeError>;

/// The `input` of `runMemoryAgentLoop`.
pub struct RunMemoryAgentLoopInput<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `executeTool`.
    pub execute_tool: MemoryAgentExecuteTool<'a>,
    /// `maxTurns`.
    pub max_turns: i64,
    /// `request` (`messages`, `tools`, `toolSearchEnabled`).
    pub request: ModelRequest,
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `rootDir`.
    pub root_dir: &'a str,
    /// `workingDirectory`.
    pub working_directory: &'a str,
    /// `workspaceRoot`.
    pub workspace_root: &'a str,
}

/// `abortSignal?.throwIfAborted()`.
fn throw_if_aborted(signal: Option<&CancelToken>) -> Result<(), RuntimeError> {
    match signal.and_then(CancelToken::reason) {
        Some(reason) => Err(RuntimeError::Cancelled(reason)),
        None => Ok(()),
    }
}

/// A rejected `model.generateText`: the original rethrows the `ModelProtocolError` (its name
/// and code kept).
fn model_protocol_error(error: ModelProtocolError) -> RuntimeError {
    let mut thrown = RuntimeError::named("ModelProtocolError", error.message);
    if let RuntimeError::Thrown(inner) = &mut thrown {
        inner.code = Some(error.code.as_str().to_string());
    }
    thrown
}

/// `runMemoryAgentLoop(input)`.
pub fn run_memory_agent_loop(
    input: RunMemoryAgentLoopInput<'_>,
) -> Result<MemoryAgentLoopResult, RuntimeError> {
    let mut messages: Vec<ModelInputMessage> = input
        .request
        .messages
        .iter()
        .map(clone_model_message)
        .collect();
    let tools: Vec<ModelToolContract> = input.request.tools.clone().unwrap_or_default();
    let mut turns: i64 = 0;

    while turns < input.max_turns {
        throw_if_aborted(input.abort_signal.as_ref())?;
        // A projection of the initial Memory snapshot alone would miss media produced later by
        // tools such as Read; every provider request applies the same capability and budget
        // policy on a request-local copy.
        let media_projection = project_messages_for_model_media_policy(
            messages.iter().map(clone_model_message).collect(),
            &input.model.properties().input_format,
            None,
        )
        .map_err(|error| RuntimeError::from(*error))?;
        let request = ModelRequest {
            cancel: input.abort_signal.clone(),
            messages: media_projection.messages,
            options: Some(auxiliary_model_options(input.model.as_ref())),
            // The Memory agent's provider request keeps Main's real tool catalog; execution
            // rights are narrowed only at the tool-use boundary.
            tools: Some(tools.clone()),
            tool_search_enabled: input.request.tool_search_enabled,
            ..ModelRequest::default()
        };
        let response = input
            .model
            .generate_text(&request, &ModelInvocationContext::default())
            .map_err(model_protocol_error)?;
        throw_if_aborted(input.abort_signal.as_ref())?;

        let tool_calls = response.tool_calls.clone().unwrap_or_default();
        messages.push(create_assistant_message(
            &response.text,
            response.reasoning.as_deref(),
            &tool_calls,
        ));
        if tool_calls.is_empty() {
            turns += 1;
            break;
        }

        let mut tool_messages: Vec<ModelInputMessage> = Vec::with_capacity(tool_calls.len());
        for tool_call in &tool_calls {
            let decision = evaluate_memory_agent_tool_policy(MemoryAgentToolPolicyInput {
                root_dir: input.root_dir,
                tool_call,
                tools: &tools,
                working_directory: input.working_directory,
                workspace_root: input.workspace_root,
            });
            if let MemoryAgentToolPolicyDecision::Denied { reason } = decision {
                tool_messages.push(tool_message(
                    tool_call,
                    ModelMessageContent::Text(reason),
                    true,
                ));
                continue;
            }

            let result = (input.execute_tool)(
                &ExecutableToolCall {
                    model_call_wrapper: None,
                    id: tool_call.id.clone(),
                    input: tool_call.input.clone(),
                    name: tool_call.name.clone(),
                },
                MemoryAgentExecuteToolOptions {
                    cancel: input.abort_signal.clone(),
                },
            )?;
            tool_messages.push(tool_message(
                tool_call,
                model_content_for_tool_result(&result),
                is_error_for_tool_result(&result),
            ));
        }
        messages.extend(tool_messages);
        turns += 1;
    }

    Ok(MemoryAgentLoopResult { messages, turns })
}

/// The tool message `{ content, isError, role: "tool", toolCallId, toolName }`.
fn tool_message(
    tool_call: &ModelToolCall,
    content: ModelMessageContent,
    is_error: bool,
) -> ModelInputMessage {
    ModelInputMessage {
        role: ModelMessageRole::Tool,
        content,
        cache_control: None,
        tool_calls: None,
        tool_call_id: Some(tool_call.id.clone()),
        tool_name: Some(tool_call.name.clone()),
        is_error: Some(is_error),
        provider_id: None,
        model_id: None,
    }
}

/// `evaluateMemoryAgentToolPolicy(input)`.
pub fn evaluate_memory_agent_tool_policy(
    input: MemoryAgentToolPolicyInput<'_>,
) -> MemoryAgentToolPolicyDecision {
    let contract = input
        .tools
        .iter()
        .find(|tool| tool.name == input.tool_call.name);
    // Folding a catalog miss into the Memory permission denial would keep an unregistered tool
    // from the "No such tool" error handling. This branch only closes the call id; it does not
    // reach the tool execution surface.
    let Some(contract) = contract else {
        return deny_unavailable_memory_agent_tool(&input.tool_call.name);
    };

    let name = input.tool_call.name.as_str();
    if name == "Agent"
        || name.starts_with("mcp__")
        || contract.side_effect_scope == Some(ModelToolSideEffectScope::Network)
    {
        return deny_memory_agent_tool(input.root_dir);
    }

    if name == "Write" || name == "Edit" {
        return if is_contained_markdown_mutation(&input) {
            MemoryAgentToolPolicyDecision::Allowed
        } else {
            deny_memory_agent_tool(input.root_dir)
        };
    }

    if name == "Bash" {
        let command = string_property(&input.tool_call.input, "command");
        // The Memory agent reuses the existing read-only classifier as is, so that safe env,
        // redirects and background runs are not narrowed a second time here.
        if let Some(command) = command.filter(|command| !command.is_empty())
            && (is_runtime_read_only_bash_command(
                command,
                Some(&BashReadonlyRuntimeContext {
                    working_directory: Some(input.working_directory.to_string()),
                    workspace_root: Some(input.workspace_root.to_string()),
                }),
            ) || is_contained_markdown_bash_removal(command, &input))
        {
            return MemoryAgentToolPolicyDecision::Allowed;
        }
        return deny_memory_agent_bash(input.root_dir);
    }

    if MEMORY_AGENT_READ_ONLY_TOOLS.contains(&name) {
        return MemoryAgentToolPolicyDecision::Allowed;
    }

    deny_memory_agent_tool(input.root_dir)
}

fn is_contained_markdown_mutation(input: &MemoryAgentToolPolicyInput<'_>) -> bool {
    let Some(file_path) = string_property(&input.tool_call.input, "file_path") else {
        return false;
    };
    if !file_path.ends_with(".md") {
        return false;
    }
    matches!(
        resolve_safe_memory_file_path(ResolveContainedMemoryFilePathInput {
            file_path,
            root_dir: input.root_dir,
            working_directory: input.working_directory,
            workspace_root: input.workspace_root,
        }),
        Ok(Some(_))
    )
}

/// A pattern of the original compiled once.
fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
    slot.get_or_init(|| {
        JsRegex::new(pattern, flags).expect("the original's pattern is a valid regular expression")
    })
}

fn is_contained_markdown_bash_removal(
    command: &str,
    input: &MemoryAgentToolPolicyInput<'_>,
) -> bool {
    static RECURSIVE_FLAG: OnceLock<JsRegex> = OnceLock::new();
    static GLOB_CHARACTER: OnceLock<JsRegex> = OnceLock::new();
    let analysis = analyze_bash_command(command);
    if !is_bash_command_permission_safe(&analysis) || analysis.commands.len() != 1 {
        return false;
    }
    let Some(invocation) = analysis.commands.first() else {
        return false;
    };
    if invocation.argv.first().map(String::as_str) != Some("rm") {
        return false;
    }
    if !invocation.redirects.is_empty() || !invocation.env_assignments.is_empty() {
        return false;
    }

    let mut after_options = false;
    let mut path_count = 0;
    for argument in invocation.argv.iter().skip(1) {
        if !after_options {
            if argument == "--" {
                after_options = true;
                continue;
            }
            if argument.starts_with('-') {
                if argument == "--recursive"
                    || regex(&RECURSIVE_FLAG, "^-[a-zA-Z]*[rR]", "u").is_match(argument)
                {
                    return false;
                }
                continue;
            }
        }
        if regex(&GLOB_CHARACTER, "[*?[]", "u").is_match(argument) {
            return false;
        }
        if !posix_is_absolute(argument) || !argument.ends_with(".md") {
            return false;
        }
        if resolve_contained_path(argument, input).is_none() {
            return false;
        }
        path_count += 1;
    }
    path_count > 0
}

fn resolve_contained_path(
    file_path: &str,
    input: &MemoryAgentToolPolicyInput<'_>,
) -> Option<String> {
    resolve_contained_memory_file_path(ResolveContainedMemoryFilePathInput {
        file_path,
        root_dir: input.root_dir,
        working_directory: input.working_directory,
        workspace_root: input.workspace_root,
    })
    .ok()
    .flatten()
}

fn create_assistant_message(
    text: &str,
    reasoning: Option<&[ModelReasoningContentBlock]>,
    tool_calls: &[ModelToolCall],
) -> ModelInputMessage {
    ModelInputMessage {
        role: ModelMessageRole::Assistant,
        content: assistant_content(text, reasoning),
        cache_control: None,
        tool_calls: Some(tool_calls.to_vec()),
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

fn assistant_content(
    text: &str,
    reasoning: Option<&[ModelReasoningContentBlock]>,
) -> ModelMessageContent {
    let Some(reasoning) = reasoning.filter(|reasoning| !reasoning.is_empty()) else {
        return ModelMessageContent::Text(text.to_string());
    };
    let mut blocks: Vec<ModelMessageContentBlock> = reasoning
        .iter()
        .cloned()
        .map(ModelMessageContentBlock::Reasoning)
        .collect();
    if !text.is_empty() {
        blocks.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: text.to_string(),
        }));
    }
    ModelMessageContent::Blocks(blocks)
}

fn clone_model_message(message: &ModelInputMessage) -> ModelInputMessage {
    message.clone()
}

fn string_property<'v>(value: &'v Value, property: &str) -> Option<&'v str> {
    value.as_object()?.get(property)?.as_str()
}

// A denial goes into the next provider request; the baseline has a fixed text for Bash and
// another for the other tools.
fn deny_memory_agent_bash(root_dir: &str) -> MemoryAgentToolPolicyDecision {
    MemoryAgentToolPolicyDecision::Denied {
        reason: format!(
            "Only read-only shell commands and rm with all paths inside {root_dir} are permitted in this context (ls, find, grep, cat, stat, wc, head, tail, and similar)"
        ),
    }
}

fn deny_memory_agent_tool(root_dir: &str) -> MemoryAgentToolPolicyDecision {
    MemoryAgentToolPolicyDecision::Denied {
        reason: format!(
            "only Read, Grep, Glob, read-only Bash, and Edit/Write within {root_dir} are allowed"
        ),
    }
}

fn deny_unavailable_memory_agent_tool(tool_name: &str) -> MemoryAgentToolPolicyDecision {
    MemoryAgentToolPolicyDecision::Denied {
        reason: format!(
            "<tool_use_error>Error: No such tool available: {tool_name}</tool_use_error>"
        ),
    }
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by `lanes/t8/step22_probe.ts` against the original.
    use super::*;
    use serde_json::json;

    const WS: &str = "/t8-absent/ws";
    const ROOT: &str = "/t8-absent/ws/mem";

    fn tools() -> Vec<ModelToolContract> {
        [
            "Read",
            "Grep",
            "Glob",
            "Bash",
            "Write",
            "Edit",
            "Agent",
            "mcp__s__t",
            "Fetch",
            "Other",
        ]
        .into_iter()
        .map(|name| {
            let mut value = json!({"inputSchema": {"type": "object"}, "name": name});
            if name == "Fetch" {
                value["sideEffectScope"] = json!("network");
            }
            serde_json::from_value(value).expect("tool contract")
        })
        .collect()
    }

    #[test]
    fn tool_policy_matches_the_original() {
        // 'A' allowed, 'T' the tool denial, 'B' the Bash denial, 'M' the missing tool.
        let cases: [(&str, &str, Value, char); 31] = [
            ("missing", "Nope", json!({}), 'M'),
            ("agent", "Agent", json!({}), 'T'),
            ("mcp", "mcp__s__t", json!({}), 'T'),
            ("network", "Fetch", json!({}), 'T'),
            ("read", "Read", json!({"file_path": "/x"}), 'A'),
            ("grep", "Grep", json!({}), 'A'),
            ("other", "Other", json!({}), 'T'),
            ("write_in", "Write", json!({"file_path": "ROOT/a.md"}), 'A'),
            ("write_rel", "Edit", json!({"file_path": "mem/b.md"}), 'A'),
            (
                "write_txt",
                "Write",
                json!({"file_path": "ROOT/a.txt"}),
                'T',
            ),
            ("write_out", "Write", json!({"file_path": "WS/a.md"}), 'T'),
            ("write_nopath", "Write", json!({}), 'T'),
            ("bash_ls", "Bash", json!({"command": "ls -la"}), 'A'),
            ("bash_cat", "Bash", json!({"command": "cat ROOT/a.md"}), 'A'),
            (
                "bash_touch",
                "Bash",
                json!({"command": "touch ROOT/a.md"}),
                'B',
            ),
            ("bash_empty", "Bash", json!({"command": ""}), 'B'),
            ("bash_none", "Bash", json!({}), 'B'),
            ("rm_one", "Bash", json!({"command": "rm ROOT/a.md"}), 'A'),
            (
                "rm_f",
                "Bash",
                json!({"command": "rm -f ROOT/a.md ROOT/b.md"}),
                'A',
            ),
            ("rm_r", "Bash", json!({"command": "rm -fr ROOT/a.md"}), 'B'),
            ("rm_R", "Bash", json!({"command": "rm -R ROOT/a.md"}), 'B'),
            (
                "rm_recursive",
                "Bash",
                json!({"command": "rm --recursive ROOT/a.md"}),
                'B',
            ),
            (
                "rm_dashdash",
                "Bash",
                json!({"command": "rm -- ROOT/-r.md"}),
                'A',
            ),
            ("rm_glob", "Bash", json!({"command": "rm ROOT/*.md"}), 'B'),
            ("rm_rel", "Bash", json!({"command": "rm mem/a.md"}), 'B'),
            ("rm_txt", "Bash", json!({"command": "rm ROOT/a.txt"}), 'B'),
            ("rm_out", "Bash", json!({"command": "rm WS/a.md"}), 'B'),
            ("rm_bare", "Bash", json!({"command": "rm -f"}), 'B'),
            (
                "rm_two",
                "Bash",
                json!({"command": "rm ROOT/a.md && rm ROOT/b.md"}),
                'B',
            ),
            (
                "rm_env",
                "Bash",
                json!({"command": "X=1 rm ROOT/a.md"}),
                'B',
            ),
            (
                "rm_redirect",
                "Bash",
                json!({"command": "rm ROOT/a.md > ROOT/log.md"}),
                'B',
            ),
        ];
        let tools = tools();
        for (label, name, input, expected) in cases {
            let text = input.to_string().replace("ROOT", ROOT).replace("WS", WS);
            let tool_call = ModelToolCall {
                id: "c1".into(),
                name: name.into(),
                input: serde_json::from_str(&text).expect("input"),
                provider_executed: None,
            };
            let got = evaluate_memory_agent_tool_policy(MemoryAgentToolPolicyInput {
                root_dir: ROOT,
                tool_call: &tool_call,
                tools: &tools,
                working_directory: WS,
                workspace_root: WS,
            });
            let want = match expected {
                'A' => MemoryAgentToolPolicyDecision::Allowed,
                'T' => deny_memory_agent_tool(ROOT),
                'B' => deny_memory_agent_bash(ROOT),
                _ => deny_unavailable_memory_agent_tool(name),
            };
            assert_eq!(got, want, "{label}");
        }
        assert_eq!(
            deny_memory_agent_tool("R"),
            MemoryAgentToolPolicyDecision::Denied {
                reason:
                    "only Read, Grep, Glob, read-only Bash, and Edit/Write within R are allowed"
                        .into()
            }
        );
    }
}
