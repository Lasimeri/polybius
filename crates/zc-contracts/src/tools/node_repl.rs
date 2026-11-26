//! Port of `apps/zcode-cli/packages/contracts/src/tools/node-repl.ts`: the `js` tool, which runs
//! JavaScript in a persistent REPL session.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the shared field
//! shape `JsInputBaseShape` is the private [`js_input_base_shape`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{Schema, array, number, object, record, string, unknown};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

fn js_input_base_shape() -> Vec<(&'static str, Schema)> {
    vec![
        // One model schema serves the persistent core REPL and the fresh-kernel Browser Use MCP;
        // the field text must not promise cross-call state for either execution boundary, each
        // tool description explains its lifecycle.
        (
            "code",
            string().describe("JavaScript code to execute in the Node REPL session"),
        ),
        // `optional` alone does not tell the model when to override the default, and long waits
        // easily time out after their side effects completed.
        (
            "timeout_ms",
            number().int().positive().max(120_000).optional().describe(
                "Per-call timeout in milliseconds. You MUST provide this when the code is expected to run longer than 30000 ms, including all awaited operations. Set it to at least the estimated total runtime plus 15000 ms. If that exceeds the 120000 ms maximum, split the work into multiple calls.",
            ),
        ),
    ]
}

fn js_user_title_schema() -> Schema {
    string().min(1).max(120).describe(
        "Required short user-facing title in the user's language that describes the intended action without implementation terms such as js, JavaScript, or node_repl",
    )
}

/// js: runs a piece of JS code in the persistent REPL.
pub fn js_input_schema() -> Schema {
    let mut shape = js_input_base_shape();
    shape.push(("title", js_user_title_schema()));
    object(shape).strict()
}

/// The type inferred from [`js_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsInput {
    /// The code.
    pub code: String,
    /// The per-call timeout in ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    /// The user-facing title.
    pub title: String,
}

/// New calls must give a user-readable title, but old sessions and history calls of third-party
/// providers may lack the field.
pub fn js_runtime_input_schema() -> Schema {
    let mut shape = js_input_base_shape();
    shape.push(("title", js_user_title_schema().optional()));
    object(shape).strict()
}

/// The type inferred from [`js_runtime_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsRuntimeInput {
    /// The code.
    pub code: String,
    /// The per-call timeout in ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    /// The user-facing title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The output of js.
pub fn js_output_schema() -> Schema {
    object([
        ("result", string().optional()),
        ("logs", string()),
        (
            "error",
            object([
                ("name", string()),
                ("message", string()),
                ("stack", string().optional()),
            ])
            .optional(),
        ),
        // Images collected by nodeRepl.emitImage (such as tab.screenshot); formatModelContent
        // turns them into image content blocks for the model.
        (
            "images",
            array(object([("base64", string()), ("mimeType", string())]).strict()).optional(),
        ),
        // The absolute session artifact paths of the raw PNGs of explicit tab.screenshot()
        // calls.
        ("browserScreenshotPaths", array(string()).optional()),
        ("responseMeta", record(string(), unknown()).optional()),
    ])
    .strict()
}

/// The error of a js run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsOutputError {
    /// The error class.
    pub name: String,
    /// The message.
    pub message: String,
    /// The stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

/// One image of a js run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsOutputImage {
    /// The image bytes, base64.
    pub base64: String,
    /// The media type.
    pub mime_type: String,
}

/// The type inferred from [`js_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsOutput {
    /// The value of the last expression.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The console output.
    pub logs: String,
    /// The thrown error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsOutputError>,
    /// The collected images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<JsOutputImage>>,
    /// The paths of explicit screenshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_screenshot_paths: Option<Vec<String>>,
    /// Extra metadata of the response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_meta: Option<Map<String, Value>>,
}

/// `JsInputJsonSchema`.
pub fn js_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&js_input_schema())
}

/// `JsOutputJsonSchema`.
pub fn js_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&js_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_js_input`).
        assert_eq!(
            serde_json::to_string(&js_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"code":{"type":"string","description":"JavaScript code to execute in the Node REPL session"},"timeout_ms":{"type":"integer","exclusiveMinimum":0,"maximum":120000,"description":"Per-call timeout in milliseconds. You MUST provide this when the code is expected to run longer than 30000 ms, including all awaited operations. Set it to at least the estimated total runtime plus 15000 ms. If that exceeds the 120000 ms maximum, split the work into multiple calls."},"title":{"type":"string","minLength":1,"maxLength":120,"description":"Required short user-facing title in the user's language that describes the intended action without implementation terms such as js, JavaScript, or node_repl"}},"required":["code","title"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
