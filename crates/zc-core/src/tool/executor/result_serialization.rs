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
