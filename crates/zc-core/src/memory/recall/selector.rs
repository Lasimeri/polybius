//! Port of `apps/zcode-cli/packages/core/src/memory/recall/selector.ts` (191 lines): the query a
//! recall answers, the selector request to the auxiliary model, its sticky conversation, and the
//! filter of the selected memory files.
//!
//! Differences from the original:
//! - The input objects are [`BuildMemorySelectorRequestInput`], [`FilterMemorySelectionsInput`]
//!   and `RunMemorySelectorInput`; `abortSignal?` is a `cancel` token, and the model invocation
//!   context the original reads from its `AsyncLocalStorage` is the input's `invocation`.
//! - `JSON.parse` is `serde_json::from_str` (a failure is the original's caught throw);
//!   `isRecord` is `Value::as_object`.
//! - `findLatestReadFileState` takes the platform; it is the POSIX default.
//! - `trimStart`, `trim` and `\s` use the JavaScript whitespace set.
//!
//! Every expected value in the tests is pinned by `lanes/t8/step6_probe.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde_json::Value;
use serde_json::json;
use zc_contracts::model::index::{
    JsonSchema, ModelCacheControl, ModelCacheControlType, ModelInputMessage, ModelMessageContent,
    ModelMessageRole, model_message_content_to_text,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::ModelRequest;
use zc_contracts::model::model::{Model, ModelOptions};
use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;

use super::manifest::format_memory_manifest;
use super::types::MemorySelectorResult;
use super::types::{MemoryManifestEntry, MemoryRecallState};
use crate::agent::message_history::{
    RuntimeMessageEntry, RuntimeMessageSource, RuntimeOwnMessageSource,
};
use crate::model::auxiliary_model_options::auxiliary_model_options;
use crate::tool::path_normalization::ToolPathPlatform;
use crate::tool::read_file_state::find_latest_read_file_state;
use crate::tool::types::ReadFileStateMap;

const MEMORY_SELECTOR_SYSTEM_PROMPT: &str = "You are selecting memories that will be useful to the coding agent as it processes a user's query. The first message lists the available memory files with their filenames and descriptions; subsequent messages each contain one user query.

Return a list of filenames for the memories that will clearly be useful to the coding agent as it processes the user's query (up to 5). Only include memories that you are certain will be helpful based on their name and description.
- If you are unsure if a memory will be useful in processing the user's query, then do not include it in your list. Be selective and discerning.
- If there are no memories in the list that would clearly be useful, feel free to return an empty list.
- Be especially conservative with user-profile and project-overview memories ([user], [project]). These describe the user's ongoing focus, not what every question is about. A profile saying \"works on DB performance\" is NOT relevant to a question that merely contains the word \"performance\" unless the question is actually about that DB work. Match on what the question IS ABOUT, not on surface keyword overlap with who the user is.
- Do not re-select memories you already returned for an earlier query in this conversation.
";

static MEMORY_SELECTOR_RESPONSE_SCHEMA: LazyLock<JsonSchema> = LazyLock::new(|| {
    json!({
        "type": "object",
        "properties": {
            "selected_memories": {
                "type": "array",
                "items": { "type": "string" },
            },
            "selected_knowledge_ids": {
                "type": "array",
                "items": { "type": "string" },
            },
        },
        "required": ["selected_memories"],
        "additionalProperties": false,
    })
    .as_object()
    .cloned()
    .expect("the selector response schema is an object literal")
});

const EMPTY_SELECTOR_RESULT: MemorySelectorResult = MemorySelectorResult {
    selected_knowledge_ids: Vec::new(),
    selected_memories: Vec::new(),
};

/// `findLatestMemoryRecallQuery`: the text of the newest real user message.
pub fn find_latest_memory_recall_query(entries: &[RuntimeMessageEntry]) -> Option<String> {
    for entry in entries.iter().rev() {
        let RuntimeMessageEntry::Message(entry) = entry else {
            continue;
        };
        if entry.message.role != ModelMessageRole::User {
            continue;
        }
        let is_set =
            |value: &Option<String>| value.as_deref().is_some_and(|value| !value.is_empty());
        if is_set(&entry.message.tool_call_id) || is_set(&entry.message.tool_name) {
            continue;
        }
        let text = model_message_content_to_text(&entry.message.content);
        // An explicit real_user is already the non-meta source of truth; the text prefix only
        // serves old histories without metadata.
        if let Some(metadata) = &entry.metadata {
            if metadata.source != RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::RealUser) {
                continue;
            }
        } else if text
            .trim_start_matches(is_js_whitespace)
            .starts_with("<system-reminder>")
        {
            continue;
        }
        return Some(text);
    }
    None
}

/// `isMemoryRecallQueryEligible`: a query of at least two words.
pub fn is_memory_recall_query_eligible(query: Option<&str>) -> bool {
    let Some(query) = query.filter(|query| !query.is_empty()) else {
        return false;
    };
    query
        .trim_matches(is_js_whitespace)
        .chars()
        .any(is_js_whitespace)
}

/// The input of [`build_memory_selector_request`].
#[derive(Clone, Copy)]
pub struct BuildMemorySelectorRequestInput<'a> {
    /// `query`
    pub query: &'a str,
    /// `state`
    pub state: &'a MemoryRecallState,
}

/// `buildMemorySelectorRequest`.
pub fn build_memory_selector_request(input: BuildMemorySelectorRequestInput<'_>) -> ModelRequest {
    let conversation = selector_conversation(input.state);
    let mut messages = vec![input_message(
        ModelMessageRole::System,
        MEMORY_SELECTOR_SYSTEM_PROMPT.to_string(),
        true,
    )];
    messages.extend(conversation);
    messages.push(input_message(
        ModelMessageRole::User,
        format!("Select memories relevant to:\n{}", input.query),
        true,
    ));
    ModelRequest {
        messages,
        response_json_schema: Some(MEMORY_SELECTOR_RESPONSE_SCHEMA.clone()),
        ..ModelRequest::default()
    }
}

/// The input of `run_memory_selector`.
pub struct RunMemorySelectorInput<'a> {
    /// `model`
    pub model: &'a dyn Model,
    /// `query`
    pub query: &'a str,
    /// `state`
    pub state: &'a mut MemoryRecallState,
    /// `abortSignal`
    pub cancel: &'a CancelToken,
    /// The model invocation context of the calling turn.
    pub invocation: &'a ModelInvocationContext,
}

/// `runMemorySelector`: asks the model which memories fit the query; a failure, an abort or an
/// unusable answer selects nothing.
pub fn run_memory_selector(input: RunMemorySelectorInput<'_>) -> MemorySelectorResult {
    let Some(manifest) = input
        .state
        .manifest
        .as_ref()
        .filter(|manifest| !manifest.is_empty())
    else {
        return empty_selector_result();
    };
    if manifest
        .iter()
        .all(|entry| input.state.recalled_paths.contains(&entry.file_path))
    {
        return empty_selector_result();
    }

    let mut request = build_memory_selector_request(BuildMemorySelectorRequestInput {
        query: input.query,
        state: input.state,
    });
    request.cancel = Some(input.cancel.clone());
    let auxiliary = auxiliary_model_options(input.model);
    let options = request.options.take().unwrap_or_default();
    request.options = Some(ModelOptions {
        reasoning_level: auxiliary.reasoning_level.or(options.reasoning_level),
        max_output_tokens: auxiliary.max_output_tokens.or(options.max_output_tokens),
    });
    let Ok(response) = input.model.generate_text(&request, input.invocation) else {
        return empty_selector_result();
    };
    // A provider may ignore the abort and answer late; a cancelled selector must not pollute
    // the sticky conversation.
    if input.cancel.is_cancelled() {
        return empty_selector_result();
    }
    let parsed = match parse_selector_response(&response.text) {
        Ok(Some(parsed)) => parsed,
        Ok(None) | Err(_) => return empty_selector_result(),
    };

    let mut conversation = selector_conversation(input.state);
    conversation.push(input_message(
        ModelMessageRole::User,
        format!("Select memories relevant to:\n{}", input.query),
        false,
    ));
    conversation.push(input_message(
        ModelMessageRole::Assistant,
        response.text,
        false,
    ));
    input.state.selector_messages = Some(conversation);
    parsed
}

/// The input of [`filter_memory_selections`].
#[derive(Clone, Copy)]
pub struct FilterMemorySelectionsInput<'a> {
    /// `manifest`
    pub manifest: &'a [MemoryManifestEntry],
    /// `readFileState?`
    pub read_file_state: Option<&'a ReadFileStateMap>,
    /// `recalledPaths`
    pub recalled_paths: &'a HashSet<String>,
    /// `selectedFilenames`
    pub selected_filenames: &'a [String],
}

/// `filterMemorySelections`: the selected manifest entries that were neither read nor recalled
/// yet, at most five.
pub fn filter_memory_selections(
    input: FilterMemorySelectionsInput<'_>,
) -> Vec<MemoryManifestEntry> {
    let by_filename: HashMap<&str, &MemoryManifestEntry> = input
        .manifest
        .iter()
        .map(|entry| (entry.filename.as_str(), entry))
        .collect();
    input
        .selected_filenames
        .iter()
        .filter_map(|filename| by_filename.get(filename.as_str()).copied())
        .filter(|entry| {
            find_latest_read_file_state(
                input.read_file_state,
                &entry.file_path,
                ToolPathPlatform::default(),
            )
            .is_none()
        })
        .filter(|entry| !input.recalled_paths.contains(&entry.file_path))
        .take(5)
        .cloned()
        .collect()
}

fn selector_conversation(state: &MemoryRecallState) -> Vec<ModelInputMessage> {
    if let Some(selector_messages) = &state.selector_messages {
        return selector_messages.clone();
    }
    let manifest = state.manifest.as_deref().unwrap_or_default();
    vec![input_message(
        ModelMessageRole::User,
        format!("Available memories:\n{}", format_memory_manifest(manifest)),
        true,
    )]
}

fn parse_selector_response(text: &str) -> Result<Option<MemorySelectorResult>, serde_json::Error> {
    let parsed: Value = serde_json::from_str(text)?;
    let Some(parsed) = parsed.as_object() else {
        return Ok(None);
    };
    if parsed
        .keys()
        .any(|key| key != "selected_memories" && key != "selected_knowledge_ids")
    {
        return Ok(None);
    }
    let Some(selected_memories) = parsed
        .get("selected_memories")
        .filter(|value| is_string_array(value))
    else {
        return Ok(None);
    };
    let selected_knowledge_ids = parsed.get("selected_knowledge_ids");
    if selected_knowledge_ids.is_some_and(|value| !is_string_array(value)) {
        return Ok(None);
    }
    let strings = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    Ok(Some(MemorySelectorResult {
        selected_memories: strings(selected_memories),
        selected_knowledge_ids: selected_knowledge_ids.map(strings).unwrap_or_default(),
    }))
}

fn is_string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|items| items.iter().all(Value::is_string))
}

fn empty_selector_result() -> MemorySelectorResult {
    MemorySelectorResult {
        selected_knowledge_ids: EMPTY_SELECTOR_RESULT.selected_knowledge_ids.clone(),
        selected_memories: EMPTY_SELECTOR_RESULT.selected_memories.clone(),
    }
}

/// An input message with the role, the text and, when `cached`, ephemeral cache control.
fn input_message(role: ModelMessageRole, content: String, cached: bool) -> ModelInputMessage {
    ModelInputMessage {
        role,
        content: ModelMessageContent::Text(content),
        cache_control: cached.then_some(ModelCacheControl {
            type_: ModelCacheControlType::Ephemeral,
            ttl: None,
            scope: None,
        }),
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn entries(value: Value) -> Vec<RuntimeMessageEntry> {
        serde_json::from_value(value).expect("the probe's entries parse")
    }

    fn user(content: Value) -> Value {
        json!({ "kind": "message", "message": { "role": "user", "content": content } })
    }

    fn with(mut entry: Value, key: &str, field: Value) -> Value {
        entry["message"][key] = field;
        entry
    }

    fn with_metadata(mut entry: Value, source: &str) -> Value {
        entry["metadata"] = json!({ "source": source });
        entry
    }

    fn assistant() -> Value {
        json!({ "kind": "message", "message": { "role": "assistant", "content": "a" } })
    }

    // The probe's `query ...` rows.
    #[test]
    fn the_latest_query_equals_the_original() {
        let cases = [
            (
                json!([
                    user(json!("first question here")),
                    assistant(),
                    user(json!("second question here"))
                ]),
                Some("second question here"),
            ),
            (
                json!([
                    user(json!("q one")),
                    { "kind": "attachment", "content": "att", "metadata": { "source": "real_user" } },
                ]),
                Some("q one"),
            ),
            (
                json!([
                    user(json!("q one")),
                    with(user(json!("tool result")), "toolCallId", json!("c1")),
                    with(user(json!("named")), "toolName", json!("Read")),
                ]),
                Some("q one"),
            ),
            (
                json!([
                    user(json!("q one")),
                    with(user(json!("q two")), "toolCallId", json!(""))
                ]),
                Some("q two"),
            ),
            (
                json!([
                    user(json!("q one")),
                    with_metadata(user(json!("  <system-reminder> real")), "real_user"),
                ]),
                Some("  <system-reminder> real"),
            ),
            (
                json!([
                    user(json!("q one")),
                    with_metadata(user(json!("q two")), "legacy_synthetic")
                ]),
                Some("q one"),
            ),
            (
                json!([
                    user(json!("q one")),
                    user(json!("\n\t <system-reminder>x</system-reminder>"))
                ]),
                Some("q one"),
            ),
            (
                json!([user(json!([
                    { "type": "text", "text": "block one" },
                    { "type": "text", "text": "" },
                    { "type": "text", "text": "block two" },
                ]))]),
                Some("block one\n\nblock two"),
            ),
            (json!([assistant()]), None),
        ];
        for (index, (list, expected)) in cases.into_iter().enumerate() {
            assert_eq!(
                find_latest_memory_recall_query(&entries(list)).as_deref(),
                expected,
                "case {index}"
            );
        }
    }

    // The probe's `eligible ...` rows.
    #[test]
    fn query_eligibility_equals_the_original() {
        let cases = [
            (None, false),
            (Some(""), false),
            (Some("single"), false),
            (Some("  padded  "), false),
            (Some("two words"), true),
            (Some("a\u{a0}b"), true),
            (Some("tab\tsep"), true),
            (Some("x\u{2028}y"), true),
        ];
        for (query, expected) in cases {
            assert_eq!(
                is_memory_recall_query_eligible(query),
                expected,
                "{query:?}"
            );
        }
    }

    fn entry(file_path: &str, filename: &str, mtime_ms: f64) -> MemoryManifestEntry {
        MemoryManifestEntry {
            description: None,
            file_path: file_path.to_string(),
            filename: filename.to_string(),
            mtime_ms,
            type_: None,
        }
    }

    fn printed_messages(request: &ModelRequest) -> String {
        zc_json::stringify::stringify(&request.messages).expect("messages serialize")
    }

    // The probe's `request_tail`, `request_with_manifest` and `request_with_messages`.
    #[test]
    fn selector_requests_equal_the_original() {
        let system = json!({
            "role": "system",
            "content": MEMORY_SELECTOR_SYSTEM_PROMPT,
            "cacheControl": { "type": "ephemeral" },
        });
        let mut state = MemoryRecallState::default();
        let request = build_memory_selector_request(BuildMemorySelectorRequestInput {
            query: "find x",
            state: &state,
        });
        assert_eq!(
            printed_messages(&request),
            zc_json::stringify::to_string(&json!([
                system,
                { "role": "user", "content": "Available memories:\n", "cacheControl": { "type": "ephemeral" } },
                { "role": "user", "content": "Select memories relevant to:\nfind x", "cacheControl": { "type": "ephemeral" } },
            ]))
        );
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(
                request
                    .response_json_schema
                    .clone()
                    .expect("the request carries the schema")
            )),
            r#"{"type":"object","properties":{"selected_memories":{"type":"array","items":{"type":"string"}},"selected_knowledge_ids":{"type":"array","items":{"type":"string"}}},"required":["selected_memories"],"additionalProperties":false}"#
        );

        state.manifest = Some(vec![
            MemoryManifestEntry {
                type_: Some(super::super::types::MemoryRecallType::Project),
                ..entry("/r/sub/b.md", "sub/b.md", 1_700_000_000_000.0)
            },
            entry("/r/sub/c.md", "sub/c.md", 1_650_000_000_000.0),
        ]);
        let request = build_memory_selector_request(BuildMemorySelectorRequestInput {
            query: "find y",
            state: &state,
        });
        assert_eq!(
            printed_messages(&request),
            zc_json::stringify::to_string(&json!([
                system,
                {
                    "role": "user",
                    "content": "Available memories:\n- [project] sub/b.md (2023-11-14T22:13:20.000Z)\n- sub/c.md (2022-04-15T05:20:00.000Z)",
                    "cacheControl": { "type": "ephemeral" },
                },
                { "role": "user", "content": "Select memories relevant to:\nfind y", "cacheControl": { "type": "ephemeral" } },
            ]))
        );

        state.selector_messages = Some(vec![input_message(
            ModelMessageRole::User,
            "kept".to_string(),
            false,
        )]);
        let request = build_memory_selector_request(BuildMemorySelectorRequestInput {
            query: "find z",
            state: &state,
        });
        assert_eq!(
            printed_messages(&request),
            zc_json::stringify::to_string(&json!([
                system,
                { "role": "user", "content": "kept" },
                { "role": "user", "content": "Select memories relevant to:\nfind z", "cacheControl": { "type": "ephemeral" } },
            ]))
        );
    }

    // The probe's `filter`.
    #[test]
    fn the_selection_filter_equals_the_original() {
        let mut manifest = vec![
            entry("/r/a.md", "a.md", 1.0),
            entry("/r/b.md", "b.md", 2.0),
            entry("/r/b2.md", "b.md", 3.0),
        ];
        manifest.extend(
            (0..8).map(|index| entry(&format!("/r/n{index}.md"), &format!("n{index}.md"), 4.0)),
        );
        let recalled_paths: HashSet<String> = ["/r/n0.md".to_string()].into();
        let selected: Vec<String> = [
            "missing.md",
            "b.md",
            "a.md",
            "n0.md",
            "n1.md",
            "n2.md",
            "n3.md",
            "n4.md",
            "n5.md",
        ]
        .iter()
        .map(|name| name.to_string())
        .collect();
        let filtered = filter_memory_selections(FilterMemorySelectionsInput {
            manifest: &manifest,
            read_file_state: None,
            recalled_paths: &recalled_paths,
            selected_filenames: &selected,
        });
        let paths: Vec<&str> = filtered
            .iter()
            .map(|entry| entry.file_path.as_str())
            .collect();
        assert_eq!(
            paths,
            ["/r/b2.md", "/r/a.md", "/r/n1.md", "/r/n2.md", "/r/n3.md"]
        );
    }
}
