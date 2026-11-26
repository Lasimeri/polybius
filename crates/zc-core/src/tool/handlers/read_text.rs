//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/read-text.ts`: reading a text file for
//! the model (range read through the file-system port, token budget, partial view) and the
//! `cat -n` style result text.
//!
//! Lengths and slices are JavaScript ones (UTF-16 units).

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemOperationOptions, FileSystemPort, FileSystemPortError,
    FileSystemReadTextRangeRequest, FileSystemReadTextRangeResult,
};
use zc_contracts::tools::read::{
    READ_DEFAULT_MAX_LINES, READ_MAX_FILE_SIZE_BYTES, READ_MAX_OUTPUT_TOKENS, ReadTextOutput,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::utf16;
use zc_regex::JsRegex;
use zc_rt::CancelToken;

use crate::context::utils::estimate_tokens;
use crate::tool::types::ToolError;

const READ_TOKEN_BUDGET_PARTIAL_TARGET: usize = READ_MAX_OUTPUT_TOKENS * 85 / 100;

/// The inputs of [`read_text_file_for_model`].
pub struct ReadTextFileForModelOptions<'a> {
    /// Stops the read.
    pub cancel: &'a CancelToken,
    /// Allows the token-cap partial view (default: only for a first whole-file read).
    pub allow_partial_fallback: Option<bool>,
    /// The file.
    pub file_path: &'a str,
    /// The port that reads it.
    pub file_system_port: &'a dyn FileSystemPort,
    /// The number of lines.
    pub limit: Option<i64>,
    /// Receives the raw range result.
    pub on_read: Option<&'a mut dyn FnMut(&FileSystemReadTextRangeResult)>,
    /// The first line (1-based).
    pub offset: Option<i64>,
    /// The trace.
    pub trace: Option<TraceContext>,
}

/// Why a text read failed: the port failed, or the content is over the token budget.
#[derive(Debug, Clone)]
pub enum ReadTextError {
    /// The file-system port failed.
    Port(FileSystemPortError),
    /// A tool error for the model.
    Core(ToolError),
}

/// Reads `file_path` (a range when `offset` or `limit` is given; a whole read is capped at
/// `READ_MAX_FILE_SIZE_BYTES`) and turns it into the text output.
pub fn read_text_file_for_model(
    options: ReadTextFileForModelOptions<'_>,
) -> Result<ReadTextOutput, ReadTextError> {
    let limit_provided = options.limit.is_some();
    let read = options
        .file_system_port
        .read_text_file_range(
            &FileSystemReadTextRangeRequest {
                path: options.file_path.to_string(),
                encoding: None,
                offset_line: Some(to_range_offset_line(options.offset)),
                limit_lines: options.limit,
                max_bytes: if limit_provided {
                    None
                } else {
                    Some(READ_MAX_FILE_SIZE_BYTES as i64)
                },
                trace: options.trace.clone(),
            },
            &FileSystemOperationOptions::default(),
            options.cancel,
        )
        .map_err(ReadTextError::Port)?;
    if let Some(on_read) = options.on_read {
        on_read(&read);
    }
    read_text_range_result_to_output(
        options
            .allow_partial_fallback
            .unwrap_or_else(|| is_initial_whole_file_read(options.offset, options.limit)),
        options.file_path,
        options.offset,
        &read,
    )
    .map_err(ReadTextError::Core)
}

/// The model text of a text output: the conditional reminders and the numbered lines.
pub fn format_read_text_output(output: &ReadTextOutput) -> String {
    let partial_view_prefix = match &output.partial_view_notice {
        Some(notice) if !notice.is_empty() => {
            format!("{}\n\n", format_read_tool_result_warning(notice))
        }
        _ => String::new(),
    };
    if output.content.is_empty() {
        let warning = if output.total_lines == 0 {
            format_read_tool_result_warning("Warning: the file exists but the contents are empty.")
        } else {
            format_read_tool_result_warning(&format!(
                "Warning: the file exists but is shorter than the provided offset ({}). The file has {} lines.",
                output.start_line, output.total_lines
            ))
        };
        return format!("{partial_view_prefix}{warning}");
    }
    // The model-visible contract of a successful text result holds only the conditional
    // reminders and the numbered text.
    format!(
        "{partial_view_prefix}{}",
        add_read_line_numbers(&output.content, output.start_line)
    )
}

/// `cat -n` style numbering: every line (split on `\n` or `\r\n`) prefixed with its number and a
/// tab.
pub fn add_read_line_numbers(content: &str, start_line: i64) -> String {
    let newline = JsRegex::new(r"\r?\n", "").expect("the line break pattern is valid");
    newline
        .split(content)
        .into_iter()
        .enumerate()
        .map(|(index, line)| format!("{}\t{line}", index as i64 + start_line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_read_tool_result_warning(body: &str) -> String {
    format!("<system-reminder>{body}</system-reminder>")
}

fn to_range_offset_line(offset: Option<i64>) -> i64 {
    match offset {
        Some(offset) if offset > 1 => offset - 1,
        _ => 0,
    }
}

fn is_initial_whole_file_read(offset: Option<i64>, limit: Option<i64>) -> bool {
    offset.is_none_or(|offset| offset <= 1) && limit.is_none()
}

fn read_text_range_result_to_output(
    allow_partial_fallback: bool,
    file_path: &str,
    offset: Option<i64>,
    read: &FileSystemReadTextRangeResult,
) -> Result<ReadTextOutput, ToolError> {
    let token_count = estimate_tokens(&read.content);
    if token_count > READ_MAX_OUTPUT_TOKENS as u64 {
        if !allow_partial_fallback {
            return Err(read_output_token_budget_error(token_count, file_path));
        }
        return match create_token_cap_partial_view(file_path, read, token_count) {
            Some(output) => Ok(output),
            None => Err(read_output_token_budget_error(token_count, file_path)),
        };
    }
    Ok(normalize_read_text_output(ReadTextOutput {
        file_path: file_path.to_string(),
        content: read.content.clone(),
        num_lines: read.line_count,
        start_line: if offset == Some(0) {
            0
        } else {
            read.start_line
        },
        total_lines: read.total_lines,
        size_bytes: Some(read.size_bytes),
        bytes_read: Some(read.bytes_read),
        truncated: Some(read.truncated),
        truncated_by_token_cap: None,
        partial_view_notice: None,
    }))
}

fn normalize_read_text_output(mut output: ReadTextOutput) -> ReadTextOutput {
    if output.content.is_empty()
        && output.num_lines == 0
        && output.start_line == 1
        && output.total_lines == 0
    {
        output.num_lines = 1;
        output.total_lines = 1;
    }
    output
}

fn create_token_cap_partial_view(
    file_path: &str,
    read: &FileSystemReadTextRangeResult,
    token_count: u64,
) -> Option<ReadTextOutput> {
    let newline = JsRegex::new(r"\r?\n", "").expect("the line break pattern is valid");
    let lines: Vec<String> = newline.split(&read.content);
    if lines.is_empty() {
        return None;
    }
    let line_count = find_largest_prefix_within_token_budget(&lines);
    if line_count > 0 {
        let content = lines[..line_count].join("\n");
        let start_line = read.start_line;
        let end_line = start_line + line_count as i64 - 1;
        let next_offset = end_line + 1;
        return Some(ReadTextOutput {
            file_path: file_path.to_string(),
            content,
            num_lines: line_count as i64,
            start_line,
            total_lines: read.total_lines,
            size_bytes: Some(read.size_bytes),
            bytes_read: Some(read.bytes_read),
            truncated: Some(true),
            truncated_by_token_cap: Some(true),
            partial_view_notice: Some(
                [
                    format!("The file is too large to display in full ({token_count} estimated tokens, limit {READ_MAX_OUTPUT_TOKENS})."),
                    format!("Showing a partial view of lines {start_line}-{end_line} of {}.", read.total_lines),
                    format!("Use Read with offset {next_offset} and limit {READ_DEFAULT_MAX_LINES} to continue, or use a search tool to find a specific section."),
                ]
                .join(" "),
            ),
        });
    }
    let char_count = find_largest_prefix_chars_within_token_budget(&read.content);
    if char_count == 0 {
        return None;
    }
    Some(ReadTextOutput {
        file_path: file_path.to_string(),
        content: utf16::slice(&read.content, 0, char_count as i64),
        num_lines: 1,
        start_line: read.start_line,
        total_lines: read.total_lines,
        size_bytes: Some(read.size_bytes),
        bytes_read: Some(read.bytes_read),
        truncated: Some(true),
        truncated_by_token_cap: Some(true),
        partial_view_notice: Some(
            [
                format!("The file is too large to display in full ({token_count} estimated tokens, limit {READ_MAX_OUTPUT_TOKENS})."),
                "Showing a partial view of the first line because the first line alone exceeds the token budget.".to_string(),
                "Use Read with a smaller range or use a search tool to find a specific section.".to_string(),
            ]
            .join(" "),
        ),
    })
}

fn find_largest_prefix_within_token_budget(lines: &[String]) -> usize {
    let (mut low, mut high) = (0usize, lines.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        if estimate_tokens(&lines[..mid].join("\n")) <= READ_TOKEN_BUDGET_PARTIAL_TARGET as u64 {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

fn find_largest_prefix_chars_within_token_budget(content: &str) -> usize {
    let (mut low, mut high) = (0usize, utf16::len(content));
    while low < high {
        let mid = (low + high).div_ceil(2);
        if estimate_tokens(&utf16::slice(content, 0, mid as i64))
            <= READ_TOKEN_BUDGET_PARTIAL_TARGET as u64
        {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

fn read_output_token_budget_error(token_count: u64, file_path: &str) -> ToolError {
    let mut context = Map::new();
    context.insert(
        "code".to_string(),
        Value::from("read_output_too_many_tokens"),
    );
    context.insert("filePath".to_string(), Value::from(file_path));
    context.insert("maxTokens".to_string(), Value::from(READ_MAX_OUTPUT_TOKENS));
    context.insert("tokenCount".to_string(), Value::from(token_count));
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &format!(
            "File content ({token_count} tokens) exceeds maximum allowed tokens ({READ_MAX_OUTPUT_TOKENS}). Use offset and limit parameters to read specific portions of the file, or search for specific content instead of reading the whole file."
        ),
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(content: &str, start_line: i64, total_lines: i64) -> ReadTextOutput {
        ReadTextOutput {
            file_path: "/a".to_string(),
            content: content.to_string(),
            num_lines: 1,
            start_line,
            total_lines,
            size_bytes: None,
            bytes_read: None,
            truncated: None,
            truncated_by_token_cap: None,
            partial_view_notice: None,
        }
    }

    #[test]
    fn lines_are_numbered_like_cat_n() {
        assert_eq!(add_read_line_numbers("a\r\nb\n", 1), "1\ta\n2\tb\n3\t");
        assert_eq!(format_read_text_output(&text("x\ny", 7, 9)), "7\tx\n8\ty");
    }

    #[test]
    fn empty_and_short_files_get_a_reminder() {
        assert_eq!(
            format_read_text_output(&text("", 1, 0)),
            "<system-reminder>Warning: the file exists but the contents are empty.</system-reminder>"
        );
        assert_eq!(
            format_read_text_output(&text("", 50, 3)),
            "<system-reminder>Warning: the file exists but is shorter than the provided offset (50). The file has 3 lines.</system-reminder>"
        );
        let mut partial = text("a", 1, 9);
        partial.partial_view_notice = Some("Partial.".to_string());
        assert_eq!(
            format_read_text_output(&partial),
            "<system-reminder>Partial.</system-reminder>\n\n1\ta"
        );
    }

    #[test]
    fn a_whole_read_over_the_budget_becomes_a_partial_view() {
        let line = "x".repeat(300);
        let content = vec![line.as_str(); 400].join("\n");
        let read = FileSystemReadTextRangeResult {
            path: "/a".to_string(),
            content,
            encoding: zc_contracts::interfaces::file_system_port::FileSystemTextEncoding::Utf8,
            line_endings: None,
            bytes_read: 120_399,
            size_bytes: 120_399,
            truncated: false,
            start_line: 1,
            line_count: 400,
            total_lines: 400,
            revision: None,
        };
        let output = read_text_range_result_to_output(true, "/a", None, &read).unwrap();
        // 21,250 tokens = 63,750 characters: 211 lines of 300 characters and 210 newlines fit.
        assert_eq!(output.num_lines, 211);
        assert_eq!(output.truncated_by_token_cap, Some(true));
        assert_eq!(
            output.partial_view_notice.as_deref(),
            Some(
                "The file is too large to display in full (40133 estimated tokens, limit 25000). Showing a partial view of lines 1-211 of 400. Use Read with offset 212 and limit 2000 to continue, or use a search tool to find a specific section."
            )
        );
        let error = read_text_range_result_to_output(false, "/a", Some(5), &read).unwrap_err();
        assert!(
            error
                .message
                .starts_with("File content (40133 tokens) exceeds maximum allowed tokens (25000).")
        );
    }
}
