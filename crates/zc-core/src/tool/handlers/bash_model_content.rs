//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-model-content.ts`: the text (or
//! image) the model reads for a Bash output.
//!
//! Differences from the TypeScript: the output is an untyped JSON value (`unknown`); a value
//! that is not a Bash output falls back to its JSON text (`undefined` has no JSON value here, so
//! its `"undefined"` text cannot occur). `structuredContent` is returned as content blocks when
//! its items are content blocks; items that are not (the original casts without a check) leave
//! the output to the text formatter.

use serde_json::Value;
use zc_contracts::model::image_media::{ParseImageDataUrlOptions, parse_image_data_url};
use zc_contracts::model::index::{
    ModelImageContentBlock, ModelMessageContent, ModelMessageContentBlock,
};
use zc_contracts::tools::bash::{BashOutput, BashOutputStatus, bash_output_schema};
use zc_json::number::{is_js_whitespace, to_fixed, to_js_string};

use super::bash_semantics::is_bash_provider_error_status;
use crate::tool::result_persistence_format::{
    PersistedOutputEnvelopeInput, format_persisted_output_envelope,
};

const MODEL_RESULT_PREVIEW_CHARS: usize = 2_000;
const ASSISTANT_BLOCKING_BUDGET_MS: f64 = 15_000.0;
const READ_TOOL_NAME: &str = "Read";

/// What the model reads for a Bash output.
pub fn format_bash_model_content(output: &Value) -> ModelMessageContent {
    let Some(result) = parse_bash_output(output) else {
        return ModelMessageContent::Text(stringify_fallback(output));
    };
    if let Some(blocks) = structured_content_blocks(&result) {
        return ModelMessageContent::Blocks(blocks);
    }

    // A Bash failure is returned as a result object; the model reads the error as plain text.
    if is_bash_output_provider_error(output) {
        return ModelMessageContent::Text(format_provider_error_content(&result));
    }

    if let Some(image) = maybe_image_content(&result) {
        return image;
    }

    ModelMessageContent::Text(format_text_content_for_model(&result))
}

/// What a persisted Bash result is replaced with: the envelope over the provider-visible content
/// the serializer already wrote to the artifact (never the stderr again).
pub fn format_persisted_bash_model_content(
    content: &str,
    output: &Value,
    persisted_path: &str,
    original_bytes: f64,
) -> Option<ModelMessageContent> {
    parse_bash_output(output)?;
    Some(ModelMessageContent::Text(
        format_bash_persisted_output_content(content, original_bytes, persisted_path),
    ))
}

/// The output is a record whose status reads as a provider error.
pub fn is_bash_output_provider_error(output: &Value) -> bool {
    output.is_object() && is_bash_provider_error_status(output)
}

fn parse_bash_output(output: &Value) -> Option<BashOutput> {
    let parsed = zc_schema::zod3::parse(&bash_output_schema(), output).ok()?;
    serde_json::from_value(parsed).ok()
}

fn structured_content_blocks(result: &BashOutput) -> Option<Vec<ModelMessageContentBlock>> {
    let items = result
        .structured_content
        .as_ref()
        .filter(|items| !items.is_empty())?;
    serde_json::from_value(Value::Array(items.clone())).ok()
}

fn format_provider_error_content(result: &BashOutput) -> String {
    let exit_code = result
        .exit_code
        .map_or_else(|| "undefined".to_string(), |code| code.to_string());
    join_present(&[
        format!("Exit code {exit_code}"),
        format_stdout_content_for_model(result),
        format_stderr_for_model(result),
        format_background_info_for_model(result),
        trimmed(result.stale_read_file_state_hint.as_deref()),
        trimmed(result.gh_rate_limit_hint.as_deref()),
    ])
}

fn format_text_content_for_model(result: &BashOutput) -> String {
    join_present(&[
        format_stdout_content_for_model(result),
        format_stderr_for_model(result),
        format_background_info_for_model(result),
        trimmed(result.stale_read_file_state_hint.as_deref()),
        trimmed(result.gh_rate_limit_hint.as_deref()),
    ])
}

fn join_present(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

fn trimmed(value: Option<&str>) -> String {
    value.map_or_else(String::new, |value| {
        value.trim_matches(is_js_whitespace).to_string()
    })
}

fn format_stdout_content_for_model(result: &BashOutput) -> String {
    let mut processed_stdout = format_stdout_for_model(&result.stdout);
    let persisted_output_path = if result.status == Some(BashOutputStatus::Backgrounded) {
        None
    } else {
        result
            .persisted_output_path
            .as_deref()
            .or(result.raw_output_path.as_deref())
    };
    if let Some(path) = persisted_output_path.filter(|path| !path.is_empty()) {
        processed_stdout = format_bash_persisted_output_content(
            &processed_stdout,
            observed_output_bytes(result),
            path,
        );
    }
    processed_stdout
}

fn stringify_fallback(output: &Value) -> String {
    match output {
        Value::String(text) => text.clone(),
        other => zc_json::stringify::to_string(other),
    }
}

/// Drops the leading blank lines (`/^(\s*\n)+/`) and the trailing whitespace.
fn format_stdout_for_model(stdout: &str) -> String {
    if stdout.is_empty() {
        return String::new();
    }
    // The longest prefix of whitespace that ends in a line feed.
    let mut start = 0;
    for (index, character) in stdout.char_indices() {
        if character == '\n' {
            start = index + 1;
        } else if !is_js_whitespace(character) {
            break;
        }
    }
    stdout[start..]
        .trim_end_matches(is_js_whitespace)
        .to_string()
}

fn format_stderr_for_model(result: &BashOutput) -> String {
    let mut message = result.stderr.trim_matches(is_js_whitespace).to_string();
    if result.interrupted {
        if !message.is_empty() {
            message.push('\n');
        }
        message.push_str("<error>Command was aborted before completion</error>");
    }
    message
}

fn format_background_info_for_model(result: &BashOutput) -> String {
    let Some(task_id) = result
        .background_task_id
        .as_deref()
        .filter(|id| !id.is_empty())
    else {
        return String::new();
    };
    let output_text = format_background_output_paths(result);
    if result.assistant_auto_backgrounded == Some(true) {
        return format!(
            "Command exceeded the assistant-mode blocking budget ({}s) and was moved to the background with ID: {task_id}. It is still running \u{2014} you will be notified when it completes.{output_text} In assistant mode, delegate long-running work to a subagent or use run_in_background to keep this conversation responsive.",
            to_js_string(ASSISTANT_BLOCKING_BUDGET_MS / 1000.0)
        );
    }
    if result.backgrounded_by_user == Some(true) {
        return format!(
            "Command was manually backgrounded by user with ID: {task_id}.{}",
            strip_trailing_period(&output_text)
        );
    }
    let read_hint = if output_text.is_empty() {
        String::new()
    } else {
        format!(" To check interim output, use {READ_TOOL_NAME} on that file path.")
    };
    format!(
        "Command running in background with ID: {task_id}.{output_text} You will be notified when it completes.{read_hint}"
    )
}

fn format_background_output_paths(result: &BashOutput) -> String {
    // The stdout and stderr of a Bash command go to one output file; listing the legacy stdout
    // and stderr paths too would show the model paths that disagree with it.
    let output_path = [
        &result.raw_output_path,
        &result.persisted_output_path,
        &result.stdout_persisted_output_path,
        &result.stderr_persisted_output_path,
    ]
    .into_iter()
    .find_map(|path| path.as_deref());
    match output_path.filter(|path| !path.is_empty()) {
        Some(path) => format!(" Output is being written to: {path}."),
        None => String::new(),
    }
}

fn strip_trailing_period(value: &str) -> &str {
    value.strip_suffix('.').unwrap_or(value)
}

fn observed_output_bytes(result: &BashOutput) -> f64 {
    if let Some(size) = result.persisted_output_size {
        return size as f64;
    }
    if result.stdout_persisted_output_size.is_some()
        || result.stderr_persisted_output_size.is_some()
    {
        return (result.stdout_persisted_output_size.unwrap_or(0)
            + result.stderr_persisted_output_size.unwrap_or(0)) as f64;
    }
    (result.stdout_bytes.unwrap_or(result.stdout.len() as i64)
        + result.stderr_bytes.unwrap_or(result.stderr.len() as i64)) as f64
}

fn format_bash_persisted_output_content(
    content: &str,
    original_bytes: f64,
    persisted_path: &str,
) -> String {
    format_persisted_output_envelope(PersistedOutputEnvelopeInput {
        content,
        format_bytes: &format_bash_output_byte_size,
        original_bytes,
        persisted_path,
        preview_chars: MODEL_RESULT_PREVIEW_CHARS,
    })
}

fn format_bash_output_byte_size(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0.0 {
        return "0 bytes".to_string();
    }
    let kb = bytes / 1024.0;
    if kb < 1.0 {
        return format!("{} bytes", to_js_string(bytes));
    }
    if kb < 1024.0 {
        return format!("{}KB", trim_unit(kb));
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{}MB", trim_unit(mb));
    }
    format!("{}GB", trim_unit(mb / 1024.0))
}

fn trim_unit(value: f64) -> String {
    let fixed = to_fixed(value, 1);
    fixed
        .strip_suffix(".0")
        .map_or(fixed.clone(), str::to_string)
}

fn maybe_image_content(result: &BashOutput) -> Option<ModelMessageContent> {
    if result.is_image != Some(true) {
        return None;
    }
    let parsed = parse_image_data_url(
        &result.stdout,
        ParseImageDataUrlOptions {
            allow_whitespace: Some(true),
        },
    )?;
    Some(ModelMessageContent::Blocks(vec![
        ModelMessageContentBlock::Image(ModelImageContentBlock {
            media_type: parsed.media_type,
            data_url: parsed.data_url,
            detail: None,
            source: None,
        }),
    ]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Expected values printed by the original: ./x js lanes/coord/bash_core_probe.ts
    // (`# formatBashModelContent`, `model <label>` rows).

    fn text(output: Value) -> String {
        match format_bash_model_content(&output) {
            ModelMessageContent::Text(text) => text,
            ModelMessageContent::Blocks(blocks) => panic!("blocks: {blocks:?}"),
        }
    }

    #[test]
    fn the_texts_equal_the_original() {
        let cases = [
            (json!({ "x": 1 }), "{\"x\":1}"),
            (json!("raw"), "raw"),
            (
                json!({ "stdout": "\n  \n\nreal\nline  \n\n", "stderr": "", "interrupted": false }),
                "real\nline",
            ),
            (
                json!({ "stdout": "", "stderr": "  warn \n", "interrupted": false }),
                "warn",
            ),
            (
                json!({ "stdout": "out", "stderr": "err", "interrupted": false }),
                "out\nerr",
            ),
            (
                json!({ "stdout": "out", "stderr": "", "interrupted": true }),
                "out\n<error>Command was aborted before completion</error>",
            ),
            (
                json!({ "stdout": "", "stderr": "e", "interrupted": true }),
                "e\n<error>Command was aborted before completion</error>",
            ),
            (
                json!({ "stdout": "o", "stderr": "e", "interrupted": false, "status": "failed", "exitCode": 3 }),
                "Exit code 3\no\ne",
            ),
            (
                json!({ "stdout": "", "stderr": "", "interrupted": false, "status": "failed", "exitCode": 1, "returnCodeInterpretation": "No matches found" }),
                "",
            ),
            (
                json!({ "stdout": "", "stderr": "", "interrupted": false, "status": "backgrounded", "backgroundTaskId": "bg1", "rawOutputPath": "/o/bg1.out" }),
                "Command running in background with ID: bg1. Output is being written to: /o/bg1.out. You will be notified when it completes. To check interim output, use Read on that file path.",
            ),
            (
                json!({ "stdout": "", "stderr": "", "interrupted": false, "status": "backgrounded", "backgroundTaskId": "bg1" }),
                "Command running in background with ID: bg1. You will be notified when it completes.",
            ),
            (
                json!({ "stdout": "", "stderr": "", "interrupted": false, "backgroundTaskId": "bg1", "backgroundedByUser": true, "persistedOutputPath": "/o/x." }),
                "<persisted-output>\nOutput too large (0 bytes). Full output saved to: /o/x.\n\nPreview (first 2KB):\n\n</persisted-output>\nCommand was manually backgrounded by user with ID: bg1. Output is being written to: /o/x.",
            ),
            (
                json!({ "stdout": "o", "stderr": "", "interrupted": false, "staleReadFileStateHint": " stale ", "ghRateLimitHint": " gh " }),
                "o\nstale\ngh",
            ),
            (
                json!({ "stdout": "abc", "stderr": "", "interrupted": false, "persistedOutputPath": "/p/o", "persistedOutputSize": 512 }),
                "<persisted-output>\nOutput too large (512 bytes). Full output saved to: /p/o\n\nPreview (first 2KB):\nabc\n</persisted-output>",
            ),
            (
                json!({ "stdout": "abc", "stderr": "", "interrupted": false, "rawOutputPath": "/p/o", "stdoutPersistedOutputSize": 1536, "stderrPersistedOutputSize": 512 }),
                "<persisted-output>\nOutput too large (2KB). Full output saved to: /p/o\n\nPreview (first 2KB):\nabc\n</persisted-output>",
            ),
            (
                json!({ "stdout": "abc", "stderr": "e", "interrupted": false, "persistedOutputPath": "/p/o", "stdoutBytes": 5242880, "stderrBytes": 0 }),
                "<persisted-output>\nOutput too large (5MB). Full output saved to: /p/o\n\nPreview (first 2KB):\nabc\n</persisted-output>\ne",
            ),
            (
                json!({ "stdout": "abc", "stderr": "", "interrupted": false, "persistedOutputPath": "/p/o", "persistedOutputSize": 3221225472_i64 }),
                "<persisted-output>\nOutput too large (3GB). Full output saved to: /p/o\n\nPreview (first 2KB):\nabc\n</persisted-output>",
            ),
            (
                json!({ "stdout": "", "stderr": "", "interrupted": false, "persistedOutputPath": "/p/o", "persistedOutputSize": 0 }),
                "<persisted-output>\nOutput too large (0 bytes). Full output saved to: /p/o\n\nPreview (first 2KB):\n\n</persisted-output>",
            ),
            (
                json!({ "stdout": "h\u{e9}", "stderr": "", "interrupted": false, "persistedOutputPath": "/p/o" }),
                "<persisted-output>\nOutput too large (3 bytes). Full output saved to: /p/o\n\nPreview (first 2KB):\nh\u{e9}\n</persisted-output>",
            ),
            (
                json!({ "stdout": "o", "stderr": "", "interrupted": false, "structuredContent": [] }),
                "o",
            ),
            (
                json!({ "stdout": "not an image", "stderr": "", "interrupted": false, "isImage": true }),
                "not an image",
            ),
            (
                json!({ "stdout": "", "stderr": "", "interrupted": false }),
                "",
            ),
        ];
        for (output, expected) in cases {
            assert_eq!(text(output.clone()), expected, "{output}");
        }
    }

    #[test]
    fn the_assistant_auto_background_text_keeps_its_dash() {
        let expected = "Command exceeded the assistant-mode blocking budget (15s) and was moved to the background with ID: bg1. It is still running \u{2014} you will be notified when it completes. In assistant mode, delegate long-running work to a subagent or use run_in_background to keep this conversation responsive.";
        assert_eq!(
            text(
                json!({ "stdout": "", "stderr": "", "interrupted": false, "backgroundTaskId": "bg1", "assistantAutoBackgrounded": true })
            ),
            expected
        );
    }

    #[test]
    fn structured_content_and_images_are_blocks() {
        let structured = format_bash_model_content(&json!({
            "stdout": "o", "stderr": "", "interrupted": false,
            "structuredContent": [{ "type": "text", "text": "T" }]
        }));
        assert_eq!(
            serde_json::to_value(&structured).unwrap(),
            json!([{ "type": "text", "text": "T" }])
        );
        let image = format_bash_model_content(&json!({
            "stdout": "data:image/png;base64,iVBORw0KGgo=", "stderr": "", "interrupted": false,
            "isImage": true
        }));
        assert_eq!(
            serde_json::to_value(&image).unwrap(),
            json!([{ "type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,iVBORw0KGgo=" }])
        );
        assert!(is_bash_output_provider_error(
            &json!({ "status": "failed", "exitCode": 2 })
        ));
        assert!(!is_bash_output_provider_error(&json!([1])));
        assert_eq!(
            format_persisted_bash_model_content("abc", &json!({ "x": 1 }), "/p", 9.0),
            None
        );
    }
}
