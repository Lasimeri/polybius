//! Port of `apps/zcode-cli/packages/core/src/tool/executor/bash-result-display.ts` (26 lines):
//! the display payload of a Bash result whose output was truncated or persisted.
//!
//! Differences: `BashOutputSchema.safeParse` is the contracts' zod 3 schema followed by the typed
//! [`BashOutput`]; `new TextDecoder().decode(bytes.subarray(0, 150_000), { stream: true })` keeps
//! the whole UTF-8 characters of the first 150,000 bytes and drops a trailing incomplete one
//! (what the streaming decoder holds back), which is the longest char-boundary prefix.

use serde_json::Value;
use zc_contracts::tools::bash::{BashOutput, BashOutputStatus, bash_output_schema};
use zc_contracts::tools::tool_result_metadata::{
    BashOutputDisplayPayload, ToolResultDisplayPayload,
};

const DISPLAY_BUDGET_BYTES: usize = 150_000;

/// `createBashResultDisplay`: the `bash_output` display of a Bash result that was truncated or
/// persisted to a file, or `None`.
pub fn create_bash_result_display(output: &Value) -> Option<ToolResultDisplayPayload> {
    let parsed = zc_schema::zod3::parse(&bash_output_schema(), output).ok()?;
    let result: BashOutput = serde_json::from_value(parsed).ok()?;
    if result.status == Some(BashOutputStatus::Backgrounded)
        || result.is_image == Some(true)
        || result
            .structured_content
            .as_ref()
            .is_some_and(|content| !content.is_empty())
    {
        return None;
    }
    let output_path = result
        .persisted_output_path
        .clone()
        .or_else(|| result.raw_output_path.clone());
    let truncated = result.stdout_truncated == Some(true) || result.stderr_truncated == Some(true);
    let has_output_path = output_path.as_deref().is_some_and(|path| !path.is_empty());
    if !truncated && !has_output_path {
        return None;
    }

    // Why: the model envelope shortens the text again and hides Bash's truncation; the Desktop
    // must show an independent bounded head, and must neither parse the model's wording nor
    // treat the file path as a protocol ref to read on demand.
    let text = [result.stdout.as_str(), result.stderr.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let exceeds_display_budget = text.len() > DISPLAY_BUDGET_BYTES;
    let bounded = if exceeds_display_budget {
        let mut end = DISPLAY_BUDGET_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text[..end].to_string()
    } else {
        text
    };
    Some(ToolResultDisplayPayload::BashOutput(
        BashOutputDisplayPayload {
            output: bounded,
            truncated: truncated || exceeds_display_budget,
            output_path: output_path.filter(|path| !path.is_empty()),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Ported from tests/bash-output-display.test.ts (through createToolResultDisplay, whose Bash
    // branch is this function); the extra cases were printed by lanes/t7/batch1_probe.ts.

    fn base() -> Value {
        json!({
            "stdout": "head",
            "stderr": "",
            "interrupted": false,
            "isImage": false,
            "status": "completed"
        })
    }

    fn with(fields: Value) -> Value {
        let mut value = base();
        if let (Some(target), Some(source)) = (value.as_object_mut(), fields.as_object()) {
            for (key, field) in source {
                target.insert(key.clone(), field.clone());
            }
        }
        value
    }

    fn bash(output: &str, truncated: bool, output_path: Option<&str>) -> ToolResultDisplayPayload {
        ToolResultDisplayPayload::BashOutput(BashOutputDisplayPayload {
            output: output.to_string(),
            truncated,
            output_path: output_path.map(str::to_string),
        })
    }

    #[test]
    fn preserves_the_bounded_head_actual_truncation_and_canonical_file_path() {
        let path = "/\u{4e2d}\u{6587} \u{7a7a}\u{683c}/output.log";
        let display = create_bash_result_display(&with(json!({
            "stdout": "x".repeat(30000),
            "stdoutTruncated": true,
            "persistedOutputPath": path
        })));
        assert_eq!(display, Some(bash(&"x".repeat(30000), true, Some(path))));
    }

    #[test]
    fn retains_small_output_and_background_image_rendering_without_a_display() {
        let cases = [
            base(),
            with(json!({"stdout": "x".repeat(30000), "stdoutTruncated": false})),
            with(json!({"status": "backgrounded", "persistedOutputPath": "/file"})),
            with(json!({"isImage": true, "persistedOutputPath": "/file"})),
            json!({"stdout": 1}),
            with(json!({"stdoutTruncated": true, "structuredContent": [{}]})),
        ];
        for output in cases {
            assert_eq!(create_bash_result_display(&output), None, "{output}");
        }
    }

    #[test]
    fn shows_truncation_without_promising_a_file_after_output_limit_cleanup() {
        assert_eq!(
            create_bash_result_display(&with(json!({"stdoutTruncated": true, "stderr": "killed"}))),
            Some(bash("head\nkilled", true, None))
        );
        assert_eq!(
            create_bash_result_display(&with(json!({"rawOutputPath": "/raw", "stderr": "e"}))),
            Some(bash("head\ne", false, Some("/raw")))
        );
    }

    #[test]
    fn bounds_display_independently_of_an_oversized_or_multibyte_result() {
        let display = create_bash_result_display(&with(json!({
            "stdout": format!("a{}", "\u{4e2d}".repeat(60000)),
            "persistedOutputPath": "/file"
        })));
        let Some(ToolResultDisplayPayload::BashOutput(display)) = display else {
            panic!("a bash display");
        };
        assert_eq!(
            (
                display.output.chars().count(),
                display.output.len(),
                display.truncated,
                display.output_path.as_deref()
            ),
            (50000, 149998, true, Some("/file"))
        );
    }
}
