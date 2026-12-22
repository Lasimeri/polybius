//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/node-repl-model-content.ts` (41
//! lines): `formatJsModelContent`, the model-facing content of a js result.
//!
//! The original casts the output (`output as JsOutput`) without validating it; the port reads
//! the same fields from the JSON value, and a field of another type counts as absent.

use serde_json::Value;
use zc_contracts::model::index::{
    ModelImageContentBlock, ModelMessageContent, ModelMessageContentBlock, ModelTextContentBlock,
};

/// `formatJsModelContent(output)`: the error header and its stack frames, the logs, the result
/// (`=> ...`), the saved screenshot paths; emitted images become image blocks before the text.
pub fn format_js_model_content(output: &Value) -> ModelMessageContent {
    let text_of = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
    let mut parts: Vec<String> = Vec::new();
    if let Some(error) = output.get("error").filter(|error| error.is_object()) {
        let name = text_of(error.get("name")).unwrap_or_else(|| "undefined".to_string());
        let message = text_of(error.get("message")).unwrap_or_else(|| "undefined".to_string());
        let error_header = format!("{name}: {message}");
        parts.push(error_header.clone());
        // The first stack line repeats name and message; the message may span several lines,
        // so the whole header is stripped, not only the first line.
        let stack_frames = text_of(error.get("stack"))
            .filter(|stack| !stack.is_empty())
            .map(|stack| {
                let prefix = format!("{error_header}\n");
                if let Some(rest) = stack.strip_prefix(&prefix) {
                    rest.trim_end().to_string()
                } else {
                    stack
                        .split('\n')
                        .skip(1)
                        .collect::<Vec<_>>()
                        .join("\n")
                        .trim_end()
                        .to_string()
                }
            });
        if let Some(frames) = stack_frames.filter(|frames| !frames.trim().is_empty()) {
            parts.push(frames);
        }
    }
    if let Some(logs) = text_of(output.get("logs")).filter(|logs| !logs.is_empty()) {
        parts.push(logs);
    }
    if let Some(result) = text_of(output.get("result")) {
        parts.push(format!("=> {result}"));
    }
    let paths: Vec<String> = output
        .get("browserScreenshotPaths")
        .and_then(Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .filter_map(|path| text_of(Some(path)))
                .collect()
        })
        .unwrap_or_default();
    if !paths.is_empty() {
        parts.push(
            paths
                .iter()
                .map(|path| format!("Browser screenshot saved to: {path}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    let text = if parts.is_empty() {
        "(no output)".to_string()
    } else {
        parts.join("\n")
    };
    // Images collected by nodeRepl.emitImage become image blocks (data URLs), before the text.
    let images = output
        .get("images")
        .and_then(Value::as_array)
        .filter(|images| !images.is_empty());
    if let Some(images) = images {
        let mut blocks: Vec<ModelMessageContentBlock> = images
            .iter()
            .map(|image| {
                let mime_type =
                    text_of(image.get("mimeType")).unwrap_or_else(|| "undefined".to_string());
                let base64 =
                    text_of(image.get("base64")).unwrap_or_else(|| "undefined".to_string());
                ModelMessageContentBlock::Image(ModelImageContentBlock {
                    data_url: format!("data:{mime_type};base64,{base64}"),
                    media_type: mime_type,
                    detail: None,
                    source: None,
                })
            })
            .collect();
        blocks.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
            text,
        }));
        return ModelMessageContent::Blocks(blocks);
    }
    ModelMessageContent::Text(text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn shown(output: Value) -> Value {
        serde_json::to_value(format_js_model_content(&output)).unwrap()
    }

    /// lanes/t7/node_repl_probe.ts, lines `empty` to `images`.
    #[test]
    fn the_model_content_matches_the_original() {
        assert_eq!(shown(json!({ "logs": "" })), json!("(no output)"));
        assert_eq!(
            shown(json!({ "logs": "a\nb", "result": "42" })),
            json!("a\nb\n=> 42")
        );
        assert_eq!(
            shown(
                json!({ "logs": "", "error": { "name": "TypeError", "message": "x is\nnot", "stack": "TypeError: x is\nnot\n    at a\n    at b  \n" } })
            ),
            json!("TypeError: x is\nnot\n    at a\n    at b")
        );
        assert_eq!(
            shown(
                json!({ "logs": "", "error": { "name": "E", "message": "m", "stack": "other first\n  at c\n" } })
            ),
            json!("E: m\n  at c")
        );
        assert_eq!(
            shown(json!({ "logs": "", "error": { "name": "E", "message": "m" } })),
            json!("E: m")
        );
        assert_eq!(
            shown(
                json!({ "logs": "", "error": { "name": "E", "message": "m", "stack": "E: m\n   " } })
            ),
            json!("E: m")
        );
        assert_eq!(
            shown(json!({ "logs": "", "browserScreenshotPaths": ["/a.png", "/b.png"] })),
            json!("Browser screenshot saved to: /a.png\nBrowser screenshot saved to: /b.png")
        );
        assert_eq!(
            shown(
                json!({ "logs": "l", "images": [{ "base64": "QUJD", "mimeType": "image/png" }] })
            ),
            json!([{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,QUJD"},{"type":"text","text":"l"}])
        );
    }
}
