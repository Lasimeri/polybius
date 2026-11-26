//! Port of `apps/zcode-cli/packages/contracts/src/tools/read.ts`: the Read tool, file reading
//! (reference: file read input / output shape).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `ReadOutput` (a
//! union of interfaces with a `type` literal) is an enum tagged by `type`; `startedAt: Date` is
//! epoch milliseconds; the tool call and result interfaces are plain structs (`name` is always
//! `"Read"`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, enum_, literal, number,
    object, record, string, union, unknown,
};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

pub use super::read_pdf::*;
pub use super::read_state::*;

/// The largest text file read whole.
pub const READ_MAX_FILE_SIZE_BYTES: usize = 256 * 1024;
/// The token cap of one read.
pub const READ_MAX_OUTPUT_TOKENS: usize = 25_000;
/// The default number of lines.
pub const READ_DEFAULT_MAX_LINES: usize = 2_000;
/// The largest base64 image.
pub const READ_IMAGE_MAX_BASE64_BYTES: usize = 5 * 1024 * 1024;
/// The byte size an image is compressed to.
pub const READ_IMAGE_TARGET_BYTES: usize = (READ_IMAGE_MAX_BASE64_BYTES * 3) / 4;
/// The largest image edge.
pub const READ_IMAGE_MAX_DIMENSION: u32 = 2000;
/// The largest image input.
pub const READ_IMAGE_MAX_INPUT_BYTES: usize = 20 * 1024 * 1024;
/// Tokens per base64 character of an image.
pub const READ_IMAGE_TOKEN_TO_BASE64_CHAR_RATIO: f64 = 0.125;
/// The largest video input.
pub const READ_VIDEO_MAX_INPUT_BYTES: usize = zc_shared::zcode_media_policy::VIDEO_INPUT_MAX_BYTES;

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

const UNSUPPORTED_BINARY_EXTENSIONS: [&str; 19] = [
    ".7z", ".a", ".bin", ".bz2", ".class", ".dll", ".dmg", ".dylib", ".exe", ".gz", ".jar", ".o",
    ".pyc", ".rar", ".so", ".tar", ".tgz", ".wasm", ".zip",
];
const BLOCKING_DEVICE_PATHS: [&str; 12] = [
    "/dev/console",
    "/dev/fd/0",
    "/dev/fd/1",
    "/dev/fd/2",
    "/dev/full",
    "/dev/random",
    "/dev/stderr",
    "/dev/stdin",
    "/dev/stdout",
    "/dev/tty",
    "/dev/urandom",
    "/dev/zero",
];

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

fn read_provider_input_base_shape() -> Vec<(&'static str, Schema)> {
    vec![
        // The absolute path to the file to read.
        (
            "file_path",
            string().describe("The absolute path to the file to read"),
        ),
        // The line number to start reading from. Only provide if the file is too large to read
        // at once.
        (
            "offset",
            number()
                .int()
                .nonnegative()
                .max(MAX_SAFE_INTEGER)
                .optional()
                .describe("The line number to start reading from. Only provide if the file is too large to read at once"),
        ),
        // The number of lines to read. Only provide if the file is too large to read at once.
        (
            "limit",
            number()
                .int()
                .positive()
                .max(MAX_SAFE_INTEGER)
                .optional()
                .describe("The number of lines to read. Only provide if the file is too large to read at once."),
        ),
    ]
}

fn read_provider_pdf_input_shape() -> Vec<(&'static str, Schema)> {
    let mut shape = read_provider_input_base_shape();
    shape.push((
        "pages",
        string().optional().describe(READ_PDF_PAGES_DESCRIPTION),
    ));
    shape
}

/// The runtime input of Read (with the path and page checks).
pub fn read_input_schema() -> Schema {
    object(read_provider_pdf_input_shape()).super_refine(validate_read_input_semantics)
}

/// `ReadInputJsonSchema`: the provider schema without `pages`.
pub fn read_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&object(read_provider_input_base_shape()))
}

/// `ReadPdfInputJsonSchema`: the provider schema with `pages`.
pub fn read_pdf_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&object(read_provider_pdf_input_shape()))
}

fn custom_issue(path: &str, message: String) -> IssueSpec {
    IssueSpec::new(IssueCode::Custom)
        .path(vec![PathSegment::Key(path.to_string())])
        .message(message)
}

fn validate_read_input_semantics(input: &Value, context: &mut RefineCtx) {
    let Some(file_path) = input.get("file_path").and_then(Value::as_str) else {
        return;
    };
    let lower_path = file_path.to_lowercase();
    let pages_failure = input
        .get("pages")
        .and_then(Value::as_str)
        .and_then(|pages| get_read_pdf_pages_validation_failure(file_path, Some(pages)));
    if let Some(failure) = pages_failure {
        context.add_issue(custom_issue("pages", failure.message));
        return;
    }
    validate_read_path_semantics(file_path, &lower_path, context);
}

fn validate_read_path_semantics(file_path: &str, lower_path: &str, context: &mut RefineCtx) {
    if BLOCKING_DEVICE_PATHS.contains(&lower_path) {
        context.add_issue(custom_issue(
            "file_path",
            format!("Cannot read '{file_path}': this device file would block or produce infinite output."),
        ));
        return;
    }
    let Some(extension) = read_file_extension(lower_path) else {
        return;
    };
    if !UNSUPPORTED_BINARY_EXTENSIONS.contains(&extension) {
        return;
    }
    context.add_issue(custom_issue(
        "file_path",
        format!(
            "This tool cannot read binary files. The file appears to be a binary {extension} file. Please use appropriate tools for binary file analysis."
        ),
    ));
}

/// The type inferred from [`read_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadInput {
    /// The absolute path.
    pub file_path: String,
    /// The first line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    /// How many lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    /// The PDF page range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<String>,
}

fn read_file_extension(path: &str) -> Option<&str> {
    let basename = match path.rfind(['/', '\\']) {
        Some(last_slash) => &path[last_slash + 1..],
        None => path,
    };
    match basename.rfind('.') {
        Some(dot_index) if dot_index > 0 => Some(&basename[dot_index..]),
        _ => None,
    }
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// A text file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadTextOutput {
    /// The file.
    pub file_path: String,
    /// The lines read.
    pub content: String,
    /// How many lines were read.
    pub num_lines: i64,
    /// The first line.
    pub start_line: i64,
    /// How many lines the file has.
    pub total_lines: i64,
    /// The file size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    /// The bytes read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_read: Option<i64>,
    /// Whether the read was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Whether the token cap cut it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated_by_token_cap: Option<bool>,
    /// The note of a partial view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_view_notice: Option<String>,
}

/// The media type of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadImageMimeType {
    /// `"image/jpeg"`
    #[serde(rename = "image/jpeg")]
    Jpeg,
    /// `"image/png"`
    #[serde(rename = "image/png")]
    Png,
    /// `"image/gif"`
    #[serde(rename = "image/gif")]
    Gif,
    /// `"image/webp"`
    #[serde(rename = "image/webp")]
    Webp,
}

/// The dimensions of an image.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadImageDimensions {
    /// The original width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_width: Option<i64>,
    /// The original height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_height: Option<i64>,
    /// The width shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_width: Option<i64>,
    /// The height shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_height: Option<i64>,
}

/// An image file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadImageOutput {
    /// The image bytes, base64.
    pub base64: String,
    /// The media type.
    pub mime_type: ReadImageMimeType,
    /// The original size.
    pub original_size: i64,
    /// The size after transformation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transformed_size: Option<i64>,
    /// Whether it was resized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resized: Option<bool>,
    /// Whether it was compressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compressed: Option<bool>,
    /// How it was compressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression_strategy: Option<String>,
    /// The dimensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<ReadImageDimensions>,
}

/// The media type of a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadVideoMimeType {
    /// `"video/mp4"`
    #[serde(rename = "video/mp4")]
    Mp4,
    /// `"video/quicktime"`
    #[serde(rename = "video/quicktime")]
    Quicktime,
    /// `"video/webm"`
    #[serde(rename = "video/webm")]
    Webm,
    /// `"video/x-matroska"`
    #[serde(rename = "video/x-matroska")]
    Matroska,
    /// `"video/x-m4v"`
    #[serde(rename = "video/x-m4v")]
    M4v,
    /// `"video/x-msvideo"`
    #[serde(rename = "video/x-msvideo")]
    Msvideo,
}

/// A video file: no transcoding or compression, only base64 and a size check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadVideoOutput {
    /// The video bytes, base64.
    pub base64: String,
    /// The media type.
    pub mime_type: ReadVideoMimeType,
    /// The original size.
    pub original_size: i64,
}

/// A notebook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadNotebookOutput {
    /// The notebook.
    pub notebook_path: String,
    /// Its cells.
    pub cells: Vec<NotebookCell>,
}

/// The kind of a notebook cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NotebookCellType {
    /// `"code"`
    #[serde(rename = "code")]
    Code,
    /// `"markdown"`
    #[serde(rename = "markdown")]
    Markdown,
}

/// One notebook cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookCell {
    /// The kind of cell.
    pub cell_type: NotebookCellType,
    /// The source.
    pub source: String,
    /// The outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Vec<CellOutput>>,
}

/// The kind of a cell output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CellOutputType {
    /// `"stream"`
    #[serde(rename = "stream")]
    Stream,
    /// `"execute_result"`
    #[serde(rename = "execute_result")]
    ExecuteResult,
    /// `"error"`
    #[serde(rename = "error")]
    Error,
    /// `"display_data"`
    #[serde(rename = "display_data")]
    DisplayData,
}

/// One cell output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellOutput {
    /// The kind of output.
    #[serde(rename = "type")]
    pub type_: CellOutputType,
    /// The text.
    pub text: String,
    /// Extra metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

/// A PDF sent natively.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPdfOutput {
    /// The file.
    pub file_path: String,
    /// The PDF bytes, base64.
    pub base64: String,
    /// The original size.
    pub original_size: i64,
    /// The page range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<String>,
}

/// The literal `"image"` of a rendered page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ReadPartPageType {
    /// `"image"`
    #[default]
    #[serde(rename = "image")]
    Image,
}

/// One rendered page of a document (`ReadImageOutput & { pageNumber }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPartPage {
    /// Always `"image"`.
    #[serde(rename = "type")]
    pub type_: ReadPartPageType,
    /// The rendered image.
    #[serde(flatten)]
    pub image: ReadImageOutput,
    /// The page number.
    pub page_number: i64,
}

/// A document rendered as page images.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPartsOutput {
    /// The file.
    pub file_path: String,
    /// How many parts.
    pub num_parts: i64,
    /// The original size.
    pub original_size: i64,
    /// The rendered pages.
    pub pages: Vec<ReadPartPage>,
}

/// A file that did not change since the last read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadUnchangedOutput {
    /// The file.
    pub file_path: String,
}

/// The result of a read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ReadOutput {
    /// `type: "text"`.
    #[serde(rename = "text")]
    Text(ReadTextOutput),
    /// `type: "image"`.
    #[serde(rename = "image")]
    Image(ReadImageOutput),
    /// `type: "video"`.
    #[serde(rename = "video")]
    Video(ReadVideoOutput),
    /// `type: "notebook"`.
    #[serde(rename = "notebook")]
    Notebook(ReadNotebookOutput),
    /// `type: "pdf"`.
    #[serde(rename = "pdf")]
    Pdf(ReadPdfOutput),
    /// `type: "parts"`.
    #[serde(rename = "parts")]
    Parts(ReadPartsOutput),
    /// `type: "file_unchanged"`.
    #[serde(rename = "file_unchanged")]
    FileUnchanged(ReadUnchangedOutput),
}

/// `ReadTextOutputSchema`.
pub fn read_text_output_schema() -> Schema {
    object([
        ("type", literal("text")),
        ("filePath", string()),
        ("content", string()),
        ("numLines", number().int().nonnegative()),
        ("startLine", number().int().nonnegative()),
        ("totalLines", number().int().nonnegative()),
        ("sizeBytes", number().int().nonnegative().optional()),
        ("bytesRead", number().int().nonnegative().optional()),
        ("truncated", boolean().optional()),
        ("truncatedByTokenCap", boolean().optional()),
        ("partialViewNotice", string().optional()),
    ])
    .strict()
}

/// `ReadImageDimensionsSchema`.
pub fn read_image_dimensions_schema() -> Schema {
    object([
        ("originalWidth", number().int().nonnegative().optional()),
        ("originalHeight", number().int().nonnegative().optional()),
        ("displayWidth", number().int().nonnegative().optional()),
        ("displayHeight", number().int().nonnegative().optional()),
    ])
    .strict()
}

/// `ReadImageOutputSchema`.
pub fn read_image_output_schema() -> Schema {
    object([
        ("type", literal("image")),
        ("base64", string()),
        (
            "mimeType",
            enum_(&["image/jpeg", "image/png", "image/gif", "image/webp"]),
        ),
        ("originalSize", number().int().nonnegative()),
        ("transformedSize", number().int().nonnegative().optional()),
        ("resized", boolean().optional()),
        ("compressed", boolean().optional()),
        ("compressionStrategy", string().optional()),
        ("dimensions", read_image_dimensions_schema().optional()),
    ])
    .strict()
}

/// `ReadVideoOutputSchema`.
pub fn read_video_output_schema() -> Schema {
    object([
        ("type", literal("video")),
        ("base64", string()),
        (
            "mimeType",
            enum_(&[
                "video/mp4",
                "video/quicktime",
                "video/webm",
                "video/x-matroska",
                "video/x-m4v",
                "video/x-msvideo",
            ]),
        ),
        ("originalSize", number().int().nonnegative()),
    ])
    .strict()
}

/// `ReadCellOutputSchema`.
pub fn read_cell_output_schema() -> Schema {
    object([
        (
            "type",
            enum_(&["stream", "execute_result", "error", "display_data"]),
        ),
        ("text", string()),
        ("metadata", record(string(), unknown()).optional()),
    ])
    .strict()
}

/// `ReadNotebookCellSchema`.
pub fn read_notebook_cell_schema() -> Schema {
    object([
        ("cellType", enum_(&["code", "markdown"])),
        ("source", string()),
        ("outputs", array(read_cell_output_schema()).optional()),
    ])
    .strict()
}

/// `ReadNotebookOutputSchema`.
pub fn read_notebook_output_schema() -> Schema {
    object([
        ("type", literal("notebook")),
        ("notebookPath", string()),
        ("cells", array(read_notebook_cell_schema())),
    ])
    .strict()
}

/// `ReadPdfOutputSchema`.
pub fn read_pdf_output_schema() -> Schema {
    object([
        ("type", literal("pdf")),
        ("filePath", string()),
        ("base64", string()),
        ("originalSize", number().int().nonnegative()),
        ("pages", string().optional()),
    ])
    .strict()
}

/// `ReadPartsOutputSchema`.
pub fn read_parts_output_schema() -> Schema {
    object([
        ("type", literal("parts")),
        ("filePath", string()),
        ("numParts", number().int().nonnegative()),
        ("originalSize", number().int().nonnegative()),
        (
            "pages",
            array(read_image_output_schema().extend([("pageNumber", number().int().positive())])),
        ),
    ])
    .strict()
}

/// `ReadUnchangedOutputSchema`.
pub fn read_unchanged_output_schema() -> Schema {
    object([("type", literal("file_unchanged")), ("filePath", string())]).strict()
}

/// `ReadOutputSchema`.
pub fn read_output_schema() -> Schema {
    union(vec![
        read_text_output_schema(),
        read_image_output_schema(),
        read_video_output_schema(),
        read_notebook_output_schema(),
        read_pdf_output_schema(),
        read_parts_output_schema(),
        read_unchanged_output_schema(),
    ])
}

/// `ReadOutputJsonSchema`.
pub fn read_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&read_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// A Read call (`ReadToolCall`; `name` is always `"Read"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: ReadInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A Read result (`ReadToolResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReadToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: ReadOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schemas_are_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_read_input`, `tool_read_pdf_input`).
        assert_eq!(
            serde_json::to_string(&read_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to read"},"offset":{"type":"integer","minimum":0,"maximum":9007199254740991,"description":"The line number to start reading from. Only provide if the file is too large to read at once"},"limit":{"type":"integer","exclusiveMinimum":0,"maximum":9007199254740991,"description":"The number of lines to read. Only provide if the file is too large to read at once."}},"required":["file_path"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
        assert_eq!(
            serde_json::to_string(&read_pdf_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to read"},"offset":{"type":"integer","minimum":0,"maximum":9007199254740991,"description":"The line number to start reading from. Only provide if the file is too large to read at once"},"limit":{"type":"integer","exclusiveMinimum":0,"maximum":9007199254740991,"description":"The number of lines to read. Only provide if the file is too large to read at once."},"pages":{"type":"string","description":"Page range for PDF files (e.g., \"1-5\", \"3\", \"10-20\"). Only applicable to PDF files. Maximum 20 pages per request."}},"required":["file_path"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    fn messages(input: Value) -> Vec<String> {
        match zc_schema::zod3::parse(&read_input_schema(), &input) {
            Ok(_) => Vec::new(),
            Err(error) => error
                .issues
                .iter()
                .map(|issue| issue.message.clone())
                .collect(),
        }
    }

    #[test]
    fn devices_binaries_and_bad_pages_are_refused() {
        assert_eq!(
            messages(json!({"file_path": "/dev/ZERO"})),
            ["Cannot read '/dev/ZERO': this device file would block or produce infinite output."]
        );
        assert_eq!(
            messages(json!({"file_path": "/x/a.Tar"})),
            [
                "This tool cannot read binary files. The file appears to be a binary .tar file. Please use appropriate tools for binary file analysis."
            ]
        );
        assert!(messages(json!({"file_path": "/x/.zip"})).is_empty());
        assert_eq!(
            messages(json!({"file_path": "/x/doc.pdf", "pages": "0"})),
            [
                "Invalid pages parameter: \"0\". Use formats like \"1-5\", \"3\", or \"10-20\". Pages are 1-indexed."
            ]
        );
    }

    #[test]
    fn outputs_are_tagged_by_type() {
        let output: ReadOutput =
            serde_json::from_value(json!({"type": "file_unchanged", "filePath": "/a"}))
                .expect("decodes");
        assert_eq!(
            output,
            ReadOutput::FileUnchanged(ReadUnchangedOutput {
                file_path: "/a".to_string()
            })
        );
    }
}
