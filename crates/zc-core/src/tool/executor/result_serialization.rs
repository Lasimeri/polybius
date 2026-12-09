//! Port of `apps/zcode-cli/packages/core/src/tool/executor/result-serialization.ts` (389 lines):
//! `serializeOutput`, what the model reads of a successful result under the tool's result
//! budget, and the `serialization` record the call runner keeps beside it (the saved part's
//! `metadata.serialization`, the usage rows' byte count and truncation).
//!
//! Differences (pinned by lanes/t3/result_fields_probe.ts part C):
//! - No artifact store: the port's executor has none, which the original handles as an artifact
//!   write that produced nothing: an over-budget result takes the truncation path with the
//!   `[Tool output truncated by resultBudget: ...]` suffix (also for the `artifact` strategy),
//!   and a result over a character budget keeps its whole text. So `tryWriteToolArtifact`,
//!   `formatPersistedOutputContent` and the `<persisted-output>` preview are not reached.
//! - Not ported (see result_content_projection.rs): the `tool_reference` projection and the
//!   official CUA frame protection (no ported tool produces either), `appendHookAdditionalContexts`
//!   (no hooks run in the port).
//! - `output` is a JSON value: the original's `undefined` output (an empty text) has no form here.

use serde_json::{Map, Value};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{ToolResultBudgetStrategy, ToolResultPreviewDirection};

use crate::tool::executor::result_content_projection::{
    fit_content_with_suffix, is_empty_model_content, stringify_model_content_for_serialization,
    stringify_output_for_model,
};
use crate::tool::types::ToolEntry;

/// `ToolResultSerialization`.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolResultSerialization {
    /// The text the model reads.
    pub content: String,
    /// The content the model reads (`modelContent`).
    pub model_content: ModelMessageContent,
    /// UTF-8 bytes of the whole text.
    pub original_bytes: usize,
    /// UTF-8 bytes of what the model reads.
    pub returned_bytes: usize,
    /// The model reads less than the whole text.
    pub truncated: bool,
    /// The budget's strategy.
    pub budget_strategy: ToolResultBudgetStrategy,
    /// The output's own file of the whole text (`persistedOutputPath`, `rawOutputPath`,
    /// `artifactPath` or `outputPath`).
    pub artifact_path: Option<String>,
}

impl ToolResultSerialization {
    /// The record the call runner hands on (`serialization`), without the two content copies:
    /// `truncated, originalBytes, returnedBytes, budgetStrategy, artifactPath?` (the keys the
    /// saved part keeps, tool-part-metadata.ts).
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("truncated".to_string(), Value::from(self.truncated));
        out.insert(
            "originalBytes".to_string(),
            Value::from(self.original_bytes),
        );
        out.insert(
            "returnedBytes".to_string(),
            Value::from(self.returned_bytes),
        );
        out.insert(
            "budgetStrategy".to_string(),
            Value::from(strategy_name(self.budget_strategy)),
        );
        if let Some(path) = &self.artifact_path {
            out.insert("artifactPath".to_string(), Value::from(path.clone()));
        }
        Value::Object(out)
    }
}

/// `serializeOutput` without an artifact store.
pub fn serialize_output(output: &Value, entry: &ToolEntry) -> ToolResultSerialization {
    let budget = &entry.declaration.result_budget;
    let model_content = stringify_output_for_model(output, entry);
    let content = stringify_model_content_for_serialization(&model_content);
    if is_empty_model_content(&model_content) {
        // An empty result still answers the call, so that a silent success is not read as a
        // missing tool result.
        let empty = format!("({} completed with no output)", entry.metadata.name);
        return ToolResultSerialization {
            original_bytes: content.len(),
            returned_bytes: empty.len(),
            model_content: ModelMessageContent::Text(empty.clone()),
            content: empty,
            truncated: false,
            budget_strategy: budget.strategy,
            artifact_path: None,
        };
    }
    let original_bytes = content.len();
    let exceeds_character_budget = entry
        .max_model_chars
        .is_some_and(|max| content.encode_utf16().count() > max);
    let max_model_bytes = budget.max_model_bytes.min(budget.max_inline_bytes).max(0) as usize;
    let artifact_path = find_artifact_path(output);
    let should_persist_artifact = (original_bytes > max_model_bytes || exceeds_character_budget)
        && budget.artifact.is_some_and(|artifact| artifact.enabled)
        && budget.strategy == ToolResultBudgetStrategy::Artifact;
    // No artifact store: the write produces nothing (`artifact === undefined`).
    if (original_bytes <= max_model_bytes && !exceeds_character_budget)
        || (exceeds_character_budget && should_persist_artifact)
    {
        return ToolResultSerialization {
            content,
            model_content,
            original_bytes,
            returned_bytes: original_bytes,
            truncated: false,
            budget_strategy: budget.strategy,
            artifact_path,
        };
    }
    let artifact_hint = artifact_path
        .as_ref()
        .map_or_else(String::new, |path| format!("artifactPath={path}, "));
    let suffix = format!(
        "\n\n[Tool output truncated by resultBudget: {artifact_hint}originalBytes={original_bytes}, maxModelBytes={max_model_bytes}, strategy={}]",
        strategy_name(budget.strategy)
    );
    let direction = budget
        .preview
        .and_then(|preview| preview.direction)
        .unwrap_or(ToolResultPreviewDirection::Head);
    let truncated = fit_content_with_suffix(&content, max_model_bytes, &suffix, direction);
    ToolResultSerialization {
        original_bytes,
        returned_bytes: truncated.len(),
        model_content: ModelMessageContent::Text(truncated.clone()),
        content: truncated,
        truncated: true,
        budget_strategy: budget.strategy,
        artifact_path,
    }
}

/// The strategy as the budget writes it.
fn strategy_name(strategy: ToolResultBudgetStrategy) -> &'static str {
    match strategy {
        ToolResultBudgetStrategy::Inline => "inline",
        ToolResultBudgetStrategy::Truncate => "truncate",
        ToolResultBudgetStrategy::Artifact => "artifact",
    }
}

/// `findArtifactPath`: the first non-empty string of `persistedOutputPath`, `rawOutputPath`,
/// `artifactPath`, `outputPath`.
fn find_artifact_path(output: &Value) -> Option<String> {
    let record = output.as_object()?;
    [
        "persistedOutputPath",
        "rawOutputPath",
        "artifactPath",
        "outputPath",
    ]
    .iter()
    .find_map(|key| {
        record
            .get(*key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::tools::contract::{
        ToolResultBudget, ToolResultBudgetArtifact, ToolResultBudgetPreview,
    };

    /// An entry named `name` without a formatter, with the artifact budget of `max` bytes
    /// previewed from `direction` (Grep: 20,000 head; Bash: 30,000 tail; probe C0).
    fn entry(name: &str, max: i64, direction: ToolResultPreviewDirection) -> ToolEntry {
        let mut entry = crate::tool::handlers::read::read_tool_entry();
        entry.metadata.name = name.to_string();
        entry.format_model_content = None;
        entry.declaration.result_budget = ToolResultBudget {
            max_inline_bytes: max,
            max_model_bytes: max,
            strategy: ToolResultBudgetStrategy::Artifact,
            preview: Some(ToolResultBudgetPreview {
                max_bytes: Some(max),
                max_lines: None,
                direction: Some(direction),
            }),
            artifact: Some(ToolResultBudgetArtifact {
                enabled: true,
                retention: None,
            }),
        };
        entry
    }

    /// lanes/t3/result_fields_probe.ts part C (`serializeOutput({}, ...)`, no artifact store).
    #[test]
    fn serialization_is_the_originals() {
        let grep = entry("Grep", 20_000, ToolResultPreviewDirection::Head);
        let bash = entry("Bash", 30_000, ToolResultPreviewDirection::Tail);
        let row = |s: &ToolResultSerialization| {
            (
                s.original_bytes,
                s.returned_bytes,
                s.truncated,
                s.artifact_path.clone(),
            )
        };
        // C1, C2: empty and blank.
        for (output, original) in [(json!(""), 0), (json!(" \n\t "), 4)] {
            let s = serialize_output(&output, &grep);
            assert_eq!(s.content, "(Grep completed with no output)");
            assert_eq!(row(&s), (original, 31, false, None));
            assert_eq!(
                zc_json::stringify::to_string(&s.to_value()),
                format!(
                    r#"{{"truncated":false,"originalBytes":{original},"returnedBytes":31,"budgetStrategy":"artifact"}}"#
                )
            );
        }
        // C3: a small object as its JSON text.
        let s = serialize_output(&json!({ "a": 1, "b": "x" }), &grep);
        assert_eq!(
            (s.content.as_str(), row(&s)),
            (r#"{"a":1,"b":"x"}"#, (15, 15, false, None))
        );
        // C4: over the budget, head.
        let s = serialize_output(&json!("line\n".repeat(30_000)), &grep);
        assert_eq!(row(&s), (150_000, 20_000, true, None));
        assert!(s.content.starts_with("line\nline\n"));
        assert!(s.content.ends_with("line\nli\n\n[Tool output truncated by resultBudget: originalBytes=150000, maxModelBytes=20000, strategy=artifact]"));
        // C5: over the budget, tail.
        let s = serialize_output(&json!(format!("{}END", "0123456789".repeat(4_000))), &bash);
        assert_eq!(row(&s), (40_003, 30_000, true, None));
        assert!(
            s.content
                .starts_with("5678901234567890123456789012345678901234")
        );
        assert!(s.content.ends_with("56789END\n\n[Tool output truncated by resultBudget: originalBytes=40003, maxModelBytes=30000, strategy=artifact]"));
        // C6: two-byte characters are never cut.
        let s = serialize_output(&json!("\u{e9}".repeat(60_000)), &grep);
        assert_eq!(row(&s), (120_000, 19_999, true, None));
        assert_eq!(s.content.encode_utf16().count(), 10_051);
        // C7: the output's own path.
        let s = serialize_output(
            &json!({ "rawOutputPath": "/x/raw.log", "text": "yyyyyyyyyy" }),
            &grep,
        );
        assert_eq!(row(&s), (50, 50, false, Some("/x/raw.log".to_string())));
        assert_eq!(
            zc_json::stringify::to_string(&s.to_value()),
            r#"{"truncated":false,"originalBytes":50,"returnedBytes":50,"budgetStrategy":"artifact","artifactPath":"/x/raw.log"}"#
        );
    }
}

/// The executor's forms of result-serialization.ts (lane t7): `serializeOutput(deps, output,
/// entry, traceContext, toolCallId, signal)` returning the shared
/// `crate::tool::types::ToolResultSerialization`, and `appendHookAdditionalContexts`.
///
/// `serialize_output` reaches the screen's [`super::serialize_output`] (the differences listed at
/// the top of this file hold: no artifact write, no tool_reference or official CUA projection);
/// `deps`, the trace context, the call id and the signal are the artifact write's inputs and go
/// unused. `append_hook_additional_contexts` ports the string path, the structured-block path
/// of `projectHookAugmentedModelContent` and the CUA credential filter; the official CUA image
/// branch (`appendHookWithoutReorderingStructuredContent`) and the tool_reference projection
/// are not ported for the same reason as above (no ported tool produces them), and an artifact
/// preview cannot occur because no artifact is written.
pub mod on_executor {
    use std::error::Error;

    use zc_contracts::model::index::{
        ModelMessageContent, ModelMessageContentBlock, ModelTextContentBlock,
    };
    use zc_contracts::tools::contract::ToolResultPreviewDirection;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_cua::frame_contract::{
        OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION,
        contains_official_cua_image_ref_credential_text,
    };
    use zc_rt::CancelToken;

    use crate::tool::executor::hook_flow::format_hook_additional_contexts;
    use crate::tool::executor::result_content_projection::fit_content_with_suffix;
    use crate::tool::executor::types::ToolExecutorDeps;
    use crate::tool::types::{ToolEntry, ToolResultSerialization};

    /// `serializeOutput(deps, output, entry, traceContext, toolCallId, signal)`.
    pub fn serialize_output(
        deps: &ToolExecutorDeps,
        output: &serde_json::Value,
        entry: &ToolEntry,
        trace_context: &TraceContext,
        tool_call_id: &str,
        signal: &CancelToken,
    ) -> Result<ToolResultSerialization, Box<dyn Error + Send + Sync>> {
        let _ = (deps, trace_context, tool_call_id, signal);
        let serialization = super::serialize_output(output, entry);
        Ok(ToolResultSerialization {
            content: serialization.content,
            model_content: Some(serialization.model_content),
            original_bytes: serialization.original_bytes,
            returned_bytes: serialization.returned_bytes,
            truncated: serialization.truncated,
            budget_strategy: serialization.budget_strategy,
            artifact_path: serialization.artifact_path,
        })
    }

    fn max_model_bytes(entry: &ToolEntry) -> usize {
        let budget = &entry.declaration.result_budget;
        budget.max_model_bytes.min(budget.max_inline_bytes).max(0) as usize
    }

    fn should_preserve_structured_block(block: &ModelMessageContentBlock) -> bool {
        match block {
            ModelMessageContentBlock::Text(_) => false,
            ModelMessageContentBlock::File(file) => {
                !file.text.as_deref().is_some_and(|text| !text.is_empty())
            }
            _ => true,
        }
    }

    fn budgeted_text_from_structured_content(content: &[ModelMessageContentBlock]) -> String {
        content
            .iter()
            .filter_map(|block| match block {
                ModelMessageContentBlock::Text(text) => Some(text.text.as_str()),
                ModelMessageContentBlock::File(file) => file.text.as_deref(),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    fn text_block(text: String) -> ModelMessageContentBlock {
        ModelMessageContentBlock::Text(ModelTextContentBlock { text })
    }

    /// `appendHookAdditionalContexts(serialization, additionalContexts, entry)`.
    pub fn append_hook_additional_contexts(
        serialization: ToolResultSerialization,
        additional_contexts: &[String],
        entry: &ToolEntry,
    ) -> ToolResultSerialization {
        if additional_contexts.is_empty() {
            return serialization;
        }
        let protected = entry.model_content_protection.as_deref()
            == Some(OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION);
        let filtered: Vec<String> = additional_contexts
            .iter()
            .filter(|context| {
                !protected || !contains_official_cua_image_ref_credential_text(context)
            })
            .cloned()
            .collect();
        let omitted_frame_credential = filtered.len() != additional_contexts.len();
        if filtered.is_empty() {
            return ToolResultSerialization {
                truncated: serialization.truncated || omitted_frame_credential,
                ..serialization
            };
        }
        let hook_context = format_hook_additional_contexts(&filtered);
        let suffix = format!("\n\n{hook_context}");
        let max_model_bytes = max_model_bytes(entry);
        let preview_direction = entry
            .declaration
            .result_budget
            .preview
            .as_ref()
            .and_then(|preview| preview.direction)
            .unwrap_or(ToolResultPreviewDirection::Head);
        // appendHookToStringContent
        let augmented = format!("{}{suffix}", serialization.content);
        let (content, content_truncated) = if augmented.len() <= max_model_bytes {
            (augmented, false)
        } else {
            (
                fit_content_with_suffix(
                    &serialization.content,
                    max_model_bytes,
                    &suffix,
                    preview_direction,
                ),
                true,
            )
        };
        let model_content = serialization
            .model_content
            .clone()
            .unwrap_or_else(|| ModelMessageContent::Text(serialization.content.clone()));
        // projectHookAugmentedModelContent
        let model_content = if !content_truncated {
            match model_content {
                ModelMessageContent::Text(text) => {
                    ModelMessageContent::Text(format!("{text}\n\n{hook_context}"))
                }
                ModelMessageContent::Blocks(mut blocks) => {
                    blocks.push(text_block(hook_context.clone()));
                    ModelMessageContent::Blocks(blocks)
                }
            }
        } else {
            match model_content {
                ModelMessageContent::Blocks(blocks)
                    if blocks.iter().any(should_preserve_structured_block) =>
                {
                    let budgeted_text = fit_content_with_suffix(
                        &budgeted_text_from_structured_content(&blocks),
                        max_model_bytes,
                        &suffix,
                        preview_direction,
                    );
                    let mut kept: Vec<ModelMessageContentBlock> = blocks
                        .into_iter()
                        .filter(should_preserve_structured_block)
                        .collect();
                    if !budgeted_text.is_empty() {
                        kept.push(text_block(budgeted_text));
                    }
                    ModelMessageContent::Blocks(kept)
                }
                _ => ModelMessageContent::Text(content.clone()),
            }
        };
        ToolResultSerialization {
            returned_bytes: content.len(),
            truncated: serialization.truncated || content_truncated || omitted_frame_credential,
            content,
            model_content: Some(model_content),
            ..serialization
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::{Value, json};
        use zc_contracts::tools::contract::ToolResultBudgetStrategy;

        fn entry(max: i64) -> ToolEntry {
            let mut entry = crate::tool::handlers::deferred_tool_call::deferred_tool_call_entry();
            entry.metadata.name = "T".to_string();
            let budget = &mut entry.declaration.result_budget;
            budget.max_inline_bytes = max;
            budget.max_model_bytes = max;
            if let Some(preview) = budget.preview.as_mut() {
                preview.max_bytes = None;
            }
            entry
        }

        fn base(model_content: Value) -> ToolResultSerialization {
            ToolResultSerialization {
                content: "hello world".to_string(),
                model_content: Some(serde_json::from_value(model_content).unwrap()),
                original_bytes: 11,
                returned_bytes: 11,
                truncated: false,
                budget_strategy: ToolResultBudgetStrategy::Truncate,
                artifact_path: None,
            }
        }

        fn run(model_content: Value, contexts: &[&str], max: i64) -> Value {
            let contexts: Vec<String> = contexts.iter().map(|c| c.to_string()).collect();
            serde_json::to_value(append_hook_additional_contexts(
                base(model_content),
                &contexts,
                &entry(max),
            ))
            .unwrap()
        }

        /// lanes/t7/hook_append_probe.ts: none, fits, cut, blocks, blockscut.
        #[test]
        fn hook_contexts_are_appended_as_the_original_does() {
            let text = json!("hello world");
            let blocks = json!([{"type":"text","text":"hello world"},{"type":"image","dataUrl":"data:image/png;base64,QQ==","mediaType":"image/png"}]);
            let image = json!({"type":"image","dataUrl":"data:image/png;base64,QQ==","mediaType":"image/png"});
            let row = |content: &str, model: Value, returned: usize, truncated: bool| json!({"content":content,"modelContent":model,"originalBytes":11,"returnedBytes":returned,"truncated":truncated,"budgetStrategy":"truncate"});
            assert_eq!(
                run(text.clone(), &[], 1000),
                row("hello world", text.clone(), 11, false)
            );
            let fits = "hello world\n\n[Hook additional context]\n#1\nctx one";
            assert_eq!(
                run(text.clone(), &["ctx one"], 1000),
                row(fits, json!(fits), 49, false)
            );
            let cut = "he\n\n[Hook additional context]\n#1\nctx one";
            assert_eq!(run(text, &["ctx one"], 40), row(cut, json!(cut), 40, true));
            assert_eq!(
                run(blocks.clone(), &["ctx"], 1000),
                row(
                    "hello world\n\n[Hook additional context]\n#1\nctx",
                    json!([{"type":"text","text":"hello world"},image,{"type":"text","text":"[Hook additional context]\n#1\nctx"}]),
                    45,
                    false
                )
            );
            let blocks_cut = "hell\n\n[Hook additional context]\n#1\nctx";
            assert_eq!(
                run(blocks, &["ctx"], 38),
                row(
                    blocks_cut,
                    json!([image, {"type":"text","text":blocks_cut}]),
                    38,
                    true
                )
            );
        }
    }
}
