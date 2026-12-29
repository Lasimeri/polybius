//! Port of `packages/services/src/bots/replyFormatter.ts` (429 lines): what a bot answers into a
//! chat: the model's text, the tool calls, a request for a permission, the changed files. It opens
//! nothing and reads no clock, no environment and no file. NOTHING CALLS IT YET.
//!
//! RECORDED DEVIATION: THE REDACTION. The original redacts nothing. Here each text of a tool, of a
//! request and of the model passes [`redact_chat_text`] once, whole, before any cut:
//! - a tool call's title, its input and its error;
//! - a request's title or description, its command and its paths;
//! - the paths of a change summary, and the model's own text.
//!
//! TWO EXCEPTIONS to "before everything else":
//! - A PATH THAT THE ORIGINAL MAKES RELATIVE (an edit's, a request's) is made relative first and
//!   redacted then: the part that goes is the workspace's own path, and an id in it would else take
//!   every path below it. A key that runs across that border keeps its tail. A path in a title and
//!   in a change summary is made relative nowhere: such an id turns it into the mark.
//! - THE PATHS OF A REQUEST have their blanks joined by the preview before they are redacted: the
//!   preview drops equal paths and stops at six, so redacting first would change which are shown.
//!
//! A LIST OF ARGUMENTS: the preview joins it to its command by blanks, and the second word of a value
//! would pass. A member that holds a blank or a quote is put in quotes before that, behind the `=`
//! of a name: in single ones with nothing escaped, in double ones where it holds a single one. The
//! message shows those quotes. The rows cannot prove it, for their words show as keys by their own
//! shape: nine lists in the test do, with words that only their option announces.
//!
//! WHAT STILL GOES OUT: what the header of status_formatting.rs names; a key that stands half in one
//! block and half in the next, for the original sends blocks apart; and in
//! [`extract_bot_assistant_response_messages`] a value whose name went out before it: the border
//! between what goes out and `rest` lies wherever the caller forces, so anywhere in a text. `rest`
//! itself is NOT redacted; it goes back into the caller's buffer.
//!
//! BOUND: one text of a tool or of a request beyond 65,536 UTF-16 units is neither redacted nor cut; a
//! fixed text with its length stands in its place. THE MODEL'S OWN TEXT HAS NO BOUND, and the time
//! of its redaction grows with its length.
//!
//! Other recorded deviations:
//! - The three pictograms of the original (lines 46, 47 and 55) are left out.
//! - The language is handed in as a closed value. The original asks bots/messages.ts, a closed file
//!   that is neither read nor ported; it would choose the language.
//! - A cut inside a pair of UTF-16 units leaves U+FFFD at 96 and at 160 units; at 3,500 the message
//!   ends one unit earlier and the pair goes whole into the next.
//! - The text `moreToolCalls` (lines 63 and 79) is used by nothing in the original and has no port.
//!
//! NO DEBUG, because they hold a tool's payload, a user's path or the model's text:
//! [`BotReplyToolCallState`], [`BotReplyFormatOptions`], [`BotAssistantReplyBlock`],
//! [`BotAssistantResponseMessages`].
//!
//! Proven by the 1,116 rows of lanes/t26/reply_formatter_probe.out (the original's TypeScript under
//! bun). TAKEN TWICE: the first record, 1,095 rows, held the choice of the closed file and is void;
//! in this one a stand-in takes that file's place.

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_json::utf16;
use zc_shared::feedback_privacy::redact_chat_text;
use zc_shared::permission_request_preview::PermissionRequestPreviewInput;
use zc_shared::tool_call_summary::{ToolCallSummarySource, get_compact_tool_call_summary};
use zc_shared::zcode_task_types_core::{
    TaskStreamMirrorableEvent, ZCodeStreamEvent, ZCodeTaskChangeSummary, ZCodeToolCallUpdateStatus,
};

/// What a bot knows of one tool call. A payload that is not there is `Value::Null`.
#[derive(Clone, PartialEq, Default)]
pub struct BotReplyToolCallState {
    /// The id of the tool call.
    pub tool_id: String,
    /// The tool call that started this one.
    pub parent_tool_use_id: Option<String>,
    /// The readable title.
    pub title: Option<String>,
    /// The kind of the tool.
    pub kind: Option<String>,
    /// The tool's input.
    pub input: Value,
    /// The tool's output.
    pub output: Value,
    /// The status; none reads as pending.
    pub status: Option<ZCodeToolCallUpdateStatus>,
    /// The error's text.
    pub error: Option<String>,
    /// The raw payload.
    pub raw: Value,
}

/// The language of a bot's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotReplyLanguage {
    /// Simplified Chinese.
    Chinese,
    /// English.
    English,
}

/// How a reply is written.
#[derive(Clone, PartialEq, Eq)]
pub struct BotReplyFormatOptions {
    /// The workspace that paths are shown relative to.
    pub workspace_path: Option<String>,
    /// The language.
    pub language: BotReplyLanguage,
}

/// One block of an assistant's reply.
#[derive(Clone, PartialEq)]
pub enum BotAssistantReplyBlock {
    /// The model's own text.
    Content(String),
    /// A tool call.
    ToolCall(Box<BotReplyToolCallState>),
    /// The files that a task changed.
    ChangeSummary(ZCodeTaskChangeSummary),
}

/// The messages that go out now, and the text that waits for more.
#[derive(Clone, PartialEq, Eq)]
pub struct BotAssistantResponseMessages {
    /// The messages, redacted.
    pub messages: Vec<String>,
    /// What stays in the caller's buffer, NOT redacted.
    pub rest: String,
}

/// The most UTF-16 units of an error or of a list of paths.
const MAX_FIELD_LENGTH: usize = 160;
/// The most UTF-16 units of a command or of a tool's input, and what stays of a longer one.
const MAX_COMMAND_FIELD_LENGTH: usize = 96;
const COMMAND_HEAD_LENGTH: usize = 60;
const COMMAND_TAIL_LENGTH: usize = 31;
/// The most UTF-16 units of one text of a tool or of a request that is redacted and shown.
const MAX_REDACTED_LENGTH: usize = 65_536;

/// The members of a tool's input that can stand in its line.
const INPUT_TEXT_MEMBERS: [&str; 5] = ["command", "path", "file_path", "filePath", "prompt"];
const INPUT_PATH_MEMBERS: [&str; 3] = ["path", "file_path", "filePath"];

/// A text in Chinese and in English.
type Text = (&'static str, &'static str);

const COMPLETED: Text = ("\u{5b8c}\u{6210}", "Completed");
const FAILED: Text = ("\u{5931}\u{8d25}", "Failed");
const DENIED: Text = ("\u{5df2}\u{62d2}\u{7edd}", "Denied");
const IN_PROGRESS: Text = ("\u{8fd0}\u{884c}\u{4e2d}", "Running");
const PENDING: Text = ("\u{7b49}\u{5f85}\u{4e2d}", "Pending");
/// The port's own text for a text beyond the bound.
const TOO_LONG: Text = (
    "[\u{6587}\u{672c}\u{8fc7}\u{957f}\u{ff0c}\u{672a}\u{663e}\u{793a}\u{ff1a}{count} \u{4e2a}\u{5b57}\u{7b26}]",
    "[text too long to show: {count} characters]",
);

impl BotReplyLanguage {
    fn text(self, (chinese, english): Text) -> &'static str {
        match self {
            BotReplyLanguage::Chinese => chinese,
            BotReplyLanguage::English => english,
        }
    }
}

/// A text of a tool or of a request as it may go out: redacted whole, or named by its length.
fn outgoing(text: &str, language: BotReplyLanguage) -> String {
    let length = utf16::len(text);
    if length > MAX_REDACTED_LENGTH {
        return language
            .text(TOO_LONG)
            .replace("{count}", &length.to_string());
    }
    redact_chat_text(text)
}

fn normalize_inline_text(value: &str) -> String {
    let words: Vec<&str> = value
        .split(is_js_whitespace)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// The head of a text that is redacted already.
fn truncate_text(value: &str) -> String {
    let units: Vec<u16> = utf16::code_units(value).collect();
    if units.len() <= MAX_FIELD_LENGTH {
        return value.to_string();
    }
    format!(
        "{}...",
        utf16::from_code_units(&units[..MAX_FIELD_LENGTH - 3])
    )
}

/// The head and the tail of a text that is redacted already.
fn truncate_middle_text(value: &str) -> String {
    let units: Vec<u16> = utf16::code_units(value).collect();
    if units.len() <= MAX_COMMAND_FIELD_LENGTH {
        return value.to_string();
    }
    let head = utf16::from_code_units(&units[..COMMAND_HEAD_LENGTH]);
    let tail = utf16::from_code_units(&units[units.len() - COMMAND_TAIL_LENGTH..]);
    format!("{head} ... {tail}")
}

/// Inline code of Telegram's Markdown needs its backslashes and backticks escaped; else a path or a
/// command that holds one is shown as plain text.
fn format_markdown_inline_code(value: &str) -> String {
    format!("`{}`", value.replace('\\', "\\\\").replace('`', "\\`"))
}

/// The trimmed path with `/` between its parts and none at its end, but for one sign alone.
fn normalize_path(value: &str) -> String {
    let path = value.trim_matches(is_js_whitespace).replace('\\', "/");
    if utf16::len(&path) > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path
    }
}

/// The path as it is shown, NOT redacted yet: relative where it lies in the workspace.
fn to_workspace_relative_path(path: &str, workspace_path: Option<&str>) -> String {
    let path = normalize_path(path);
    let Some(workspace) = workspace_path
        .filter(|workspace| !workspace.trim_matches(is_js_whitespace).is_empty())
        .map(normalize_path)
    else {
        return path;
    };
    match path.to_lowercase().strip_prefix(&workspace.to_lowercase()) {
        Some("") => ".".to_string(),
        Some(behind) if behind.starts_with('/') => {
            let units: Vec<u16> = utf16::code_units(&path).collect();
            let start = utf16::len(&workspace) + 1;
            utf16::from_code_units(units.get(start..).unwrap_or_default())
        }
        _ => path,
    }
}

/// A path as it goes out: made relative first and redacted then, so that an id in the workspace's own
/// path does not take every path below it.
fn outgoing_path(path: &str, options: &BotReplyFormatOptions) -> String {
    let path = to_workspace_relative_path(path, options.workspace_path.as_deref());
    outgoing(&path, options.language)
}

/// The tool's input with each text that can stand in the line as it goes out. The rest stays: the
/// texts before and after an edit are counted, not shown.
fn outgoing_input(tool_call: &BotReplyToolCallState, options: &BotReplyFormatOptions) -> Value {
    let is_edit = tool_call.kind.as_deref() == Some("edit");
    match &tool_call.input {
        Value::String(text) => Value::String(outgoing(text, options.language)),
        Value::Object(input) => {
            let mut input = input.clone();
            for name in INPUT_TEXT_MEMBERS {
                if let Some(Value::String(text)) = input.get_mut(name) {
                    *text = if is_edit && INPUT_PATH_MEMBERS.contains(&name) {
                        outgoing_path(text, options)
                    } else {
                        outgoing(text, options.language)
                    };
                }
            }
            Value::Object(input)
        }
        input => input.clone(),
    }
}

/// The lines that were added and removed. The original puts a pictogram in front of each.
fn format_bot_diff_count(added: u64, removed: u64) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format_markdown_inline_code(&format!("+{added}")));
    }
    if removed > 0 {
        parts.push(format_markdown_inline_code(&format!("-{removed}")));
    }
    parts.join(" ")
}

fn format_tool_status(tool_call: &BotReplyToolCallState, language: BotReplyLanguage) -> String {
    let status = match tool_call.status {
        Some(ZCodeToolCallUpdateStatus::Completed) => COMPLETED,
        Some(ZCodeToolCallUpdateStatus::Failed) => {
            let failed = language.text(FAILED);
            return match tool_call.error.as_deref() {
                None | Some("") => failed.to_string(),
                Some(error) => {
                    let error = normalize_inline_text(&outgoing(error, language));
                    format!("{failed}: {}", truncate_text(&error))
                }
            };
        }
        Some(ZCodeToolCallUpdateStatus::Denied) => DENIED,
        Some(ZCodeToolCallUpdateStatus::InProgress) => IN_PROGRESS,
        // The original tells a stopped call as a pending one.
        Some(ZCodeToolCallUpdateStatus::Pending | ZCodeToolCallUpdateStatus::Stopped) | None => {
            PENDING
        }
    };
    language.text(status).to_string()
}

/// The line of one tool call.
pub fn format_bot_tool_call_summary_line(
    tool_call: &BotReplyToolCallState,
    options: &BotReplyFormatOptions,
) -> String {
    let language = options.language;
    let summary = get_compact_tool_call_summary(&ToolCallSummarySource {
        title: tool_call
            .title
            .as_deref()
            .map(|title| outgoing(title, language)),
        kind: tool_call.kind.as_deref().unwrap_or("tool").to_string(),
        input: outgoing_input(tool_call, options),
        output: Some(tool_call.output.clone()),
        raw: Some(tool_call.raw.clone()),
    });
    let mut parts = vec![
        format_tool_status(tool_call, language),
        summary.primary_text,
    ];
    if let Some(text) = summary.secondary_text {
        parts.push(format_markdown_inline_code(&truncate_middle_text(&text)));
    }
    if let Some(stat) = summary.change_stat {
        parts.push(format_bot_diff_count(stat.added, stat.removed));
    }
    format!("- {}", parts.join(" \u{b7} "))
}

/// The most UTF-16 units of one message.
const MAX_REPLY_MESSAGE_LENGTH: usize = 3500;

const TOOL_CALLS: Text = ("\u{5de5}\u{5177}\u{8c03}\u{7528}\u{ff1a}", "Tool calls:");

fn trim_units(units: &[u16]) -> &[u16] {
    let is_blank = |unit: &u16| char::from_u32(u32::from(*unit)).is_some_and(is_js_whitespace);
    let start = units.iter().take_while(|unit| is_blank(unit)).count();
    let units = &units[start..];
    let end = units.iter().rev().take_while(|unit| is_blank(unit)).count();
    &units[..units.len() - end]
}

/// The messages of a text that is redacted already: each ends at the last line break or blank that
/// fits, else at the bound, but never inside a pair of UTF-16 units.
fn split_long_reply_text(text: &str) -> Vec<String> {
    let units: Vec<u16> = utf16::code_units(text).collect();
    let mut remaining = trim_units(&units);
    let mut chunks = Vec::new();
    while remaining.len() > MAX_REPLY_MESSAGE_LENGTH {
        let breakpoint = remaining[..=MAX_REPLY_MESSAGE_LENGTH]
            .iter()
            .rposition(|unit| *unit == u16::from(b'\n') || *unit == u16::from(b' '));
        let end = match breakpoint {
            Some(at) if at > 0 => at,
            _ if (0xdc00..=0xdfff).contains(&remaining[MAX_REPLY_MESSAGE_LENGTH]) => {
                MAX_REPLY_MESSAGE_LENGTH - 1
            }
            _ => MAX_REPLY_MESSAGE_LENGTH,
        };
        let (chunk, behind) = remaining.split_at(end);
        chunks.push(utf16::from_code_units(trim_units(chunk)));
        remaining = trim_units(behind);
    }
    if !remaining.is_empty() {
        chunks.push(utf16::from_code_units(remaining));
    }
    chunks
}

/// The messages of the model's own text, which has no bound.
fn content_messages(content: &str) -> Vec<String> {
    split_long_reply_text(&redact_chat_text(content).replace("\r\n", "\n"))
}

/// The messages of the buffered text of the model: all of it with `force`, none without.
///
/// A provider's pieces often end inside a word, so the text stays in the caller's buffer until a
/// tool call or the end of a task forces it out.
pub fn extract_bot_assistant_response_messages(
    buffer: &str,
    force: bool,
) -> BotAssistantResponseMessages {
    if force {
        BotAssistantResponseMessages {
            messages: content_messages(buffer),
            rest: String::new(),
        }
    } else {
        BotAssistantResponseMessages {
            messages: Vec::new(),
            rest: buffer.replace("\r\n", "\n"),
        }
    }
}

/// The message of one tool call.
pub fn format_bot_tool_call_reply(
    tool_call: &BotReplyToolCallState,
    options: &BotReplyFormatOptions,
) -> String {
    let line = format_bot_tool_call_summary_line(tool_call, options);
    format!("{}\n{line}", options.language.text(TOOL_CALLS))
}

const PERMISSION_REQUIRED: Text = (
    "\u{9700}\u{8981}\u{6743}\u{9650}\u{ff1a}",
    "Permission required:",
);
const EDIT_WRITING: Text = ("\u{5199}\u{5165}\u{4e2d}", "Writing");
const EDIT_UPDATING: Text = ("\u{66f4}\u{65b0}\u{4e2d}", "Updating");
const EDIT_DELETING: Text = ("\u{5220}\u{9664}\u{4e2d}", "Deleting");
const EDIT_EDITING: Text = ("\u{7f16}\u{8f91}\u{4e2d}", "Editing");

const DELETING_WORDS: [&str; 8] = [
    "delete", "deleted", "remove", "removed", "erase", "erased", "unlink", "rm",
];
const WRITING_WORDS: [&str; 9] = [
    "write", "wrote", "create", "created", "add", "added", "save", "saved", "new",
];
const UPDATING_WORDS: [&str; 3] = ["update", "updating", "updated"];

/// The members in which the preview looks for the arguments of a command.
const ARGUMENT_MEMBERS: [&str; 3] = ["args", "argv", "arguments"];
/// The most paths that a request shows.
const MAX_PERMISSION_PATHS: usize = 3;

fn needs_quotes(text: &str) -> bool {
    text.contains(|sign| is_js_whitespace(sign) || matches!(sign, '"' | '\''))
}

/// An argument as the preview joins it to its command: in quotes where it holds a blank or a quote,
/// so that the redaction sees where it ends. They stand as a user of a shell writes them: behind the
/// `=` of a name, and single ones with nothing escaped, for a script with double quotes of its own
/// is read as it is.
fn quoted_argument(argument: &str) -> String {
    let argument = argument.trim_matches(is_js_whitespace);
    if !needs_quotes(argument) {
        return argument.to_string();
    }
    let (name, value) = match argument.split_once('=') {
        Some((name, value)) if !needs_quotes(name) => (format!("{name}="), value),
        _ => (String::new(), argument),
    };
    if value.contains('\'') {
        let value = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{name}\"{value}\"")
    } else {
        format!("{name}'{value}'")
    }
}

/// The payload of a request with the members of its lists of arguments quoted.
fn with_quoted_arguments(payload: &Value) -> Value {
    match payload {
        Value::Array(items) => items.iter().map(with_quoted_arguments).collect(),
        Value::Object(record) => {
            let members = record.iter().map(|(name, member)| {
                let member = match member {
                    Value::Array(items)
                        if ARGUMENT_MEMBERS.contains(&name.to_lowercase().as_str()) =>
                    {
                        let quoted = |item: &Value| match item {
                            Value::String(text) => Value::String(quoted_argument(text)),
                            item => with_quoted_arguments(item),
                        };
                        items.iter().map(quoted).collect()
                    }
                    member => with_quoted_arguments(member),
                };
                (name.clone(), member)
            });
            Value::Object(members.collect())
        }
        payload => payload.clone(),
    }
}

/// What stands behind the word "edit" at the beginning of a title; None where the title does not
/// begin with that word. The pattern of the original, `/^edit\b[:\uff1a]?\s*/iu`, counts U+017F and
/// U+212A among the letters of a word.
fn without_edit(title: &str) -> Option<&str> {
    let (word, behind) = title.split_at_checked(4)?;
    let goes_on = behind.starts_with(|sign: char| {
        sign.is_ascii_alphanumeric() || matches!(sign, '_' | '\u{17f}' | '\u{212a}')
    });
    if !word.eq_ignore_ascii_case("edit") || goes_on {
        return None;
    }
    let behind = behind.strip_prefix([':', '\u{ff1a}']).unwrap_or(behind);
    Some(behind.trim_matches(is_js_whitespace))
}

/// What an edit does, by the words of the request and by its one file change. These texts choose a
/// word and go out nowhere.
fn edit_permission_kind_label(
    request: &PermissionRequestPreviewInput<'_>,
    adds_a_file: bool,
) -> Text {
    let raw = |name: &str| request.raw.as_object()?.get(name)?.as_str();
    let texts = [
        request.title,
        Some(request.description),
        raw("kind"),
        raw("title"),
    ];
    let texts: Vec<&str> = texts.into_iter().flatten().collect();
    let text = texts.join(" ").to_lowercase();
    let holds = |words: &[&str]| {
        text.split(|sign: char| !sign.is_ascii_alphanumeric() && sign != '_')
            .any(|word| words.contains(&word))
    };
    if holds(&DELETING_WORDS) {
        EDIT_DELETING
    } else if adds_a_file || holds(&WRITING_WORDS) {
        EDIT_WRITING
    } else if holds(&UPDATING_WORDS) {
        EDIT_UPDATING
    } else {
        // The agent's "Edit <path>" would not tell writing, updating and deleting apart, as the
        // graphical interface does; where nothing tells more, the label at least names an edit.
        EDIT_EDITING
    }
}

/// The message that asks for a permission.
pub fn format_bot_permission_request_summary(
    request: PermissionRequestPreviewInput<'_>,
    options: &BotReplyFormatOptions,
) -> String {
    use zc_shared::permission_request_preview::{
        PermissionRequestFileChangeType, PermissionRequestScope, get_permission_request_preview,
    };

    let language = options.language;
    let title = outgoing(request.title.unwrap_or(request.description), language);
    let preview = get_permission_request_preview(PermissionRequestPreviewInput {
        title: Some(&title),
        raw: &with_quoted_arguments(request.raw),
        ..request
    });
    let changed_paths = preview.file_changes.iter().map(|change| &change.path);
    let paths: Vec<&String> = if preview.file_paths.is_empty() {
        changed_paths.collect()
    } else {
        preview.file_paths.iter().collect()
    };
    let paths_shown: Vec<String> = paths
        .iter()
        .take(MAX_PERMISSION_PATHS)
        .map(|path| outgoing_path(path, options))
        .collect();

    let names_a_file =
        preview.scope == PermissionRequestScope::File || !preview.file_changes.is_empty();
    let title = if request.kind == "edit" && names_a_file {
        let adds_a_file = preview
            .file_change
            .as_ref()
            .is_some_and(|change| change.change_type == PermissionRequestFileChangeType::Add);
        let label = language.text(edit_permission_kind_label(&request, adds_a_file));
        let target = match without_edit(&preview.title) {
            Some(target) if !target.is_empty() => target,
            _ if preview.file_paths.len() == 1 || preview.file_changes.len() == 1 => {
                paths_shown.first().map_or("", String::as_str)
            }
            _ => "",
        };
        if target.is_empty() {
            label.to_string()
        } else {
            format!("{label} {target}")
        }
    } else {
        preview.title
    };
    let header = format!("{}\n{title}", language.text(PERMISSION_REQUIRED));

    if let Some(command) = preview.command {
        let command = truncate_middle_text(&outgoing(&command, language));
        return format!("{header}\n{}", format_markdown_inline_code(&command));
    }
    if paths_shown.is_empty() {
        return header;
    }
    let paths: Vec<String> = paths_shown
        .iter()
        .map(|path| format_markdown_inline_code(path))
        .collect();
    format!("{header}\n{}", truncate_text(&paths.join(", ")))
}

/// Whether a tool call with this status has ended.
pub fn is_bot_tool_call_reply_terminal(status: Option<ZCodeToolCallUpdateStatus>) -> bool {
    matches!(
        status,
        Some(
            ZCodeToolCallUpdateStatus::Completed
                | ZCodeToolCallUpdateStatus::Failed
                | ZCodeToolCallUpdateStatus::Denied
                | ZCodeToolCallUpdateStatus::Stopped
        )
    )
}

/// The most files that a change summary lists.
const MAX_CHANGED_FILES: usize = 10;

const CHANGE_SUMMARY: Text = (
    "\u{53d8}\u{66f4}\u{6458}\u{8981}\u{ff1a}{count} \u{4e2a}\u{6587}\u{4ef6}\u{ff0c}",
    "Change summary: {count} files, ",
);
const MORE_FILES: Text = (
    "\u{8fd8}\u{6709} {count} \u{4e2a}\u{6587}\u{4ef6}",
    "{count} more files",
);

/// The message of a task's changed files; None where there are none.
fn format_bot_change_summary(
    summary: &ZCodeTaskChangeSummary,
    language: BotReplyLanguage,
) -> Option<String> {
    if summary.file_count == 0 || summary.files.is_empty() {
        return None;
    }
    let counted = |text: Text, count: &str| language.text(text).replace("{count}", count);
    let mut lines = vec![format!(
        "{}{}",
        counted(CHANGE_SUMMARY, &summary.file_count.to_string()),
        format_bot_diff_count(summary.added, summary.removed)
    )];
    for file in summary.files.iter().take(MAX_CHANGED_FILES) {
        lines.push(format!(
            "- {} ({})",
            format_markdown_inline_code(&outgoing(&file.path, language)),
            format_bot_diff_count(file.added, file.removed)
        ));
    }
    if summary.files.len() > MAX_CHANGED_FILES {
        let more = summary.files.len() - MAX_CHANGED_FILES;
        lines.push(format!("- {}", counted(MORE_FILES, &more.to_string())));
    }
    Some(lines.join("\n"))
}

/// The new payload, or the old one where the event holds none.
fn payload_or(new: Option<&Value>, old: Value) -> Value {
    match new {
        None | Some(Value::Null) => old,
        Some(new) => new.clone(),
    }
}

/// Takes an event into the states of the tool calls, which stand in the order of their first event.
/// An event that is no tool call changes nothing.
pub fn update_bot_reply_tool_calls(
    tool_calls: &mut Vec<BotReplyToolCallState>,
    event: &ZCodeStreamEvent,
) {
    let (at, state) = match event {
        ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::ToolCall(call)) => {
            let at = tool_calls
                .iter()
                .position(|state| state.tool_id == call.tool_id);
            let state = BotReplyToolCallState {
                tool_id: call.tool_id.clone(),
                parent_tool_use_id: call.parent_tool_use_id.value_ref().cloned(),
                title: Some(call.title.clone()),
                kind: Some(call.kind.clone()),
                input: call.input.clone(),
                output: Value::Null,
                status: Some(ZCodeToolCallUpdateStatus::Pending),
                error: None,
                raw: call.raw.clone(),
            };
            (at, state)
        }
        ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::ToolCallUpdate(update)) => {
            let at = tool_calls
                .iter()
                .position(|state| state.tool_id == update.tool_id);
            let old = at.map_or_else(BotReplyToolCallState::default, |at| tool_calls[at].clone());
            let parent = update.parent_tool_use_id.value_ref().cloned();
            let state = BotReplyToolCallState {
                tool_id: update.tool_id.clone(),
                parent_tool_use_id: parent.or(old.parent_tool_use_id),
                title: update.title.clone().or(old.title),
                kind: update.kind.clone().or(old.kind),
                input: payload_or(update.input.as_ref(), old.input),
                output: payload_or(update.content.as_ref(), old.output),
                status: Some(update.status),
                error: update.error.clone().or(old.error),
                raw: payload_or(Some(&update.raw), old.raw),
            };
            (at, state)
        }
        _ => return,
    };
    match at {
        Some(at) => tool_calls[at] = state,
        None => tool_calls.push(state),
    }
}

/// The messages of an assistant's reply. Each block has messages of its own.
pub fn format_bot_assistant_reply_blocks(
    blocks: &[BotAssistantReplyBlock],
    options: &BotReplyFormatOptions,
) -> Vec<String> {
    let messages = |block: &BotAssistantReplyBlock| match block {
        BotAssistantReplyBlock::Content(content) => content_messages(content),
        BotAssistantReplyBlock::ToolCall(tool_call) => {
            split_long_reply_text(&format_bot_tool_call_reply(tool_call, options))
        }
        BotAssistantReplyBlock::ChangeSummary(summary) => {
            format_bot_change_summary(summary, options.language)
                .map_or_else(Vec::new, |text| split_long_reply_text(&text))
        }
    };
    blocks.iter().flat_map(messages).collect()
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_json::number::is_js_whitespace;
    use zc_json::utf16;
    use zc_shared::feedback_privacy::redact_chat_text;

    use super::*;
    use crate::bots::status_formatting::normalize_status_progress_text as joined;

    const RECORD: &str = include_str!("../../../../lanes/t26/reply_formatter_probe.out");
    /// The invented key of the rows with a `form`.
    const KEY: &str = "Invented1234567890abcdefKEY";
    const PAIR: &str = "\u{1d11e}";

    /// A line of the record with the runs behind a mark written out: the mark, a count, `@`.
    fn written_out(line: &str, mark: &str, unit: &str) -> String {
        let mut text = String::new();
        let mut rest = line;
        while let Some((before, behind)) = rest.split_once(mark) {
            let (count, behind) = behind.split_once('@').expect("a run ends");
            text.push_str(before);
            text.push_str(&unit.repeat(count.parse().expect("a run has a count")));
            rest = behind;
        }
        text + rest
    }

    /// A row of the record: `@AB:n@` is n times "ab ", `@DOT:n@` is n dots.
    fn read(line: &str) -> Value {
        let line = written_out(&written_out(line, "@AB:", "ab "), "@DOT:", ".");
        serde_json::from_str(&line).expect("a row is JSON")
    }

    /// The rows of a kind with their lines in the record.
    fn rows(kind: &str, count: usize) -> Vec<(usize, Value)> {
        let rows: Vec<(usize, Value)> = RECORD
            .lines()
            .enumerate()
            .map(|(line, text)| (line + 1, read(text)))
            .filter(|(_, row)| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    fn typed<T: DeserializeOwned>(value: &Value) -> T {
        match serde_json::from_value(value.clone()) {
            Ok(value) => value,
            Err(_) => panic!("the port's type does not read a row"),
        }
    }

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(str::to_string)
    }

    fn options(row: &Value) -> BotReplyFormatOptions {
        BotReplyFormatOptions {
            workspace_path: text(&row["options"]["workspacePath"]),
            language: match row["options"]["locale"].as_str() {
                Some("en-US") => BotReplyLanguage::English,
                _ => BotReplyLanguage::Chinese,
            },
        }
    }

    fn english() -> BotReplyFormatOptions {
        BotReplyFormatOptions {
            workspace_path: None,
            language: BotReplyLanguage::English,
        }
    }

    fn state(value: &Value) -> BotReplyToolCallState {
        BotReplyToolCallState {
            tool_id: text(&value["toolId"]).expect("a tool call has an id"),
            parent_tool_use_id: text(&value["parentToolUseId"]),
            title: text(&value["title"]),
            kind: text(&value["kind"]),
            input: value["input"].clone(),
            output: value["output"].clone(),
            status: match &value["status"] {
                Value::Null => None,
                status => Some(typed(status)),
            },
            error: text(&value["error"]),
            raw: value["raw"].clone(),
        }
    }

    fn blocks(value: &Value) -> Vec<BotAssistantReplyBlock> {
        let blocks = value.as_array().expect("a list of blocks");
        blocks
            .iter()
            .map(|block| match block["type"].as_str() {
                Some("content") => {
                    BotAssistantReplyBlock::Content(text(&block["content"]).expect("a text"))
                }
                Some("tool-call") => {
                    BotAssistantReplyBlock::ToolCall(Box::new(state(&block["toolCall"])))
                }
                _ => {
                    // The formatter reads neither member, so the rows do not hold them.
                    let mut summary = block["changeSummary"].clone();
                    for file in summary["files"].as_array_mut().expect("a list of files") {
                        file["writeCount"] = json!(1);
                        file["lastTurnIndex"] = json!(1);
                    }
                    BotAssistantReplyBlock::ChangeSummary(typed(&summary))
                }
            })
            .collect()
    }

    fn permission(request: &Value, options: &BotReplyFormatOptions) -> String {
        let request = PermissionRequestPreviewInput {
            title: request["title"].as_str(),
            description: request["description"].as_str().expect("a description"),
            kind: request["kind"].as_str().expect("a kind"),
            raw: &request["raw"],
        };
        format_bot_permission_request_summary(request, options)
    }

    /// The port's answer to a row, in the form of the row's own.
    fn answer(row: &Value) -> Value {
        let options = options(row);
        match row["kind"].as_str() {
            Some("tool") => {
                let call = state(&row["toolCall"]);
                json!([
                    format_bot_tool_call_summary_line(&call, &options),
                    format_bot_tool_call_reply(&call, &options),
                ])
            }
            Some("permission") => json!(permission(&row["request"], &options)),
            Some("blocks") => json!(format_bot_assistant_reply_blocks(
                &blocks(&row["blocks"]),
                &options
            )),
            _ => {
                let buffer = row["buffer"].as_str().expect("a buffer");
                let force = row["force"].as_bool().unwrap_or(false);
                let answer = extract_bot_assistant_response_messages(buffer, force);
                json!({ "messages": answer.messages, "rest": answer.rest })
            }
        }
    }

    /// The original's answer as the port gives it: no pictogram, U+FFFD for half a pair, and a pair
    /// whole in the later of two messages.
    fn expected(value: &Value) -> Value {
        match value {
            Value::String(text) => {
                json!(text.replace("@MARK@ ", "").replace("@HALF@", "\u{fffd}"))
            }
            Value::Array(parts) => {
                let mut parts: Vec<Value> = parts.clone();
                for at in 1..parts.len() {
                    let halves = (
                        parts[at - 1]
                            .as_str()
                            .and_then(|text| text.strip_suffix("@HALF@")),
                        parts[at]
                            .as_str()
                            .and_then(|text| text.strip_prefix("@HALF@")),
                    );
                    if let (Some(before), Some(behind)) = halves {
                        let (before, behind) = (json!(before), json!(format!("{PAIR}{behind}")));
                        parts[at - 1] = before;
                        parts[at] = behind;
                    }
                }
                parts.iter().map(expected).collect()
            }
            Value::Object(members) => members
                .iter()
                .map(|(name, member)| (name.clone(), expected(member)))
                .collect(),
            _ => value.clone(),
        }
    }

    fn original(row: &Value) -> Value {
        if row["kind"] == "tool" {
            json!([expected(&row["value"]), expected(&row["reply"])])
        } else {
            expected(&row["value"])
        }
    }

    /// Every row of a kind without a key and without a note answers as the original.
    fn check(kind: &str, count: usize, plain: usize) {
        let rows = rows(kind, count);
        let rows: Vec<_> = rows
            .iter()
            .filter(|(_, row)| row.get("form").is_none() && row.get("note").is_none())
            .collect();
        assert_eq!(rows.len(), plain, "plain rows of {kind}");
        let wrong: Vec<usize> = rows
            .iter()
            .filter(|(_, row)| answer(row) != original(row))
            .map(|(line, _)| *line)
            .collect();
        assert!(wrong.is_empty(), "{kind}: lines {wrong:?} of the record");
    }

    #[test]
    fn a_tool_call_is_told_as_the_original_tells_it() {
        check("tool", 368, 178);
    }

    #[test]
    fn a_permission_request_is_told_as_the_original_tells_it() {
        check("permission", 565, 358);
    }

    #[test]
    fn blocks_become_the_originals_messages() {
        check("blocks", 101, 35);
    }

    #[test]
    fn a_buffer_becomes_the_originals_messages() {
        check("extract", 49, 28);
    }

    #[test]
    fn a_status_ends_a_tool_call_where_the_originals_does() {
        let mut wrong = Vec::new();
        for (line, row) in rows("terminal", 7) {
            let status = match &row["status"] {
                Value::Null => None,
                status => Some(typed(status)),
            };
            if Some(is_bot_tool_call_reply_terminal(status)) != row["value"].as_bool() {
                wrong.push(line);
            }
        }
        assert!(wrong.is_empty(), "lines {wrong:?} of the record");
    }

    #[test]
    fn events_change_the_states_as_the_originals_do() {
        let mut wrong = Vec::new();
        for (line, row) in rows("update", 12) {
            let mut states = Vec::new();
            for event in row["events"].as_array().expect("a list of events") {
                update_bot_reply_tool_calls(&mut states, &typed(event));
            }
            let value = row["value"].as_array().expect("a list of states");
            if states != value.iter().map(state).collect::<Vec<_>>() {
                wrong.push(line);
            }
        }
        assert!(wrong.is_empty(), "lines {wrong:?} of the record");
    }

    /// A text in the marks of inline code.
    fn code(text: &str) -> String {
        format!("`{}`", text.replace('\\', "\\\\").replace('`', "\\`"))
    }

    fn middle(text: &str) -> String {
        let length = i64::try_from(utf16::len(text)).expect("a length");
        if length <= 96 {
            return text.to_string();
        }
        let (head, tail) = (
            utf16::slice(text, 0, 60),
            utf16::slice_from(text, length - 31),
        );
        format!("{head} ... {tail}")
    }

    fn head(text: &str) -> String {
        if utf16::len(text) <= 160 {
            return text.to_string();
        }
        format!("{}...", utf16::slice(text, 0, 157))
    }

    /// The path of a door below the workspace, as it stands before its redaction.
    fn relative(path: &str) -> String {
        let path = path.replace('\\', "/");
        path.trim_end_matches('/').to_string()
    }

    /// What a door answers for a text with a key: the redacted text in its place. None where the door
    /// writes the text otherwise before it redacts it, or splits it.
    fn told(door: &str, text: &str) -> Option<String> {
        let tool = |detail: &str| format!("- Pending \u{b7} T \u{b7} {detail}");
        let asked = |told: &str| format!("Permission required:\n{told}");
        let whole = redact_chat_text(text);
        Some(match door {
            "title" => format!("- Pending \u{b7} {}", joined(&whole)),
            "input, a text" | "input, command" | "input, path" | "input, file_path"
            | "input, filePath" | "input, prompt" => tool(&code(&middle(&joined(&whole)))),
            "path of an edit" => {
                let path = redact_chat_text(&relative(text));
                tool(&code(&middle(&joined(&path))))
            }
            "error" => format!("- Failed: {} \u{b7} T", head(&joined(&whole))),
            "request, title" | "request, description" => asked(&joined(&whole)),
            "request, title of an edit" => {
                let title = joined(&redact_chat_text(&format!("Edit {text}")));
                let title = title.strip_prefix("Edit")?.trim_start();
                asked(&format!("Editing {title}\n`a.txt`"))
            }
            "request, command" => asked(&format!("T\n{}", code(&middle(&whole)))),
            "request, path" => {
                let path = redact_chat_text(&relative(&joined(text)));
                asked(&format!("T\n{}", head(&code(&path))))
            }
            "request, path of an edit" => {
                let path = redact_chat_text(&relative(&joined(text)));
                asked(&format!("Editing {path}\n{}", head(&code(&path))))
            }
            "request, changes" => {
                let path = redact_chat_text(&relative(text));
                asked(&format!("T\n{}", head(&code(&path))))
            }
            "change summary" => format!(
                "Change summary: 1 files, `+3` `-2`\n- {} (`+1` `-1`)",
                code(&whole)
            ),
            "tool block" => format!("Tool calls:\n{}", tool(&code(&middle(&joined(&whole))))),
            "model's text" | "model's text, forced" => whole,
            _ => return None,
        })
    }

    /// Every text of an answer in one, without its blanks: a split takes blanks away.
    fn without_blanks(value: &Value) -> String {
        let text = match value {
            Value::Array(parts) => parts.iter().map(without_blanks).collect(),
            Value::Object(_) => without_blanks(&value["messages"]),
            _ => value.as_str().unwrap_or_default().to_string(),
        };
        text.split(is_js_whitespace).collect()
    }

    #[test]
    fn no_key_passes_a_door_and_the_redacted_text_stands_in_its_place() {
        let texts: Vec<(String, String)> = rows("extract", 49)
            .iter()
            .filter_map(|(_, row)| Some((text(&row["form"])?, text(&row["buffer"])?)))
            .collect();
        assert_eq!(texts.len(), 20, "forms of a key");
        let (mut passed, mut other, mut seen) = (Vec::new(), Vec::new(), 0);
        for (kind, count) in [
            ("tool", 368),
            ("permission", 565),
            ("blocks", 101),
            ("extract", 49),
        ] {
            for (line, row) in rows(kind, count) {
                let (Some(form), Some(door)) = (row["form"].as_str(), row["door"].as_str()) else {
                    continue;
                };
                seen += 1;
                let mut answer = answer(&row);
                // No piece of eight letters of the key stands in what goes out.
                let out = without_blanks(&answer);
                if (0..=KEY.len() - 8).any(|at| out.contains(&KEY[at..at + 8])) {
                    passed.push((line, form.to_string(), door.to_string()));
                }
                let (_, text) = texts
                    .iter()
                    .find(|(name, _)| name == form)
                    .expect("the text of a form");
                if kind == "tool" {
                    answer = answer[0].take();
                }
                if told(door, text)
                    .is_some_and(|told| without_blanks(&json!(told)) != without_blanks(&answer))
                {
                    other.push((line, form.to_string(), door.to_string()));
                }
            }
        }
        assert_eq!(seen, 20 * 21, "rows with a key");
        assert!(passed.is_empty(), "a key passes: {passed:?}");
        assert!(other.is_empty(), "not the redacted text: {other:?}");
    }

    #[test]
    fn a_path_inside_a_workspace_with_an_id_stays_readable() {
        let inside = "/work/a1b2c3d4e5f60718a9b0/repo/src/a.txt";
        let outside = "/other/a1b2c3d4e5f60718a9b0/b.txt";
        let options = BotReplyFormatOptions {
            workspace_path: Some("/work/a1b2c3d4e5f60718a9b0/repo".to_string()),
            ..english()
        };
        let redacted = redact_chat_text(outside);
        assert!(!redacted.contains("a1b2c3d4"), "the id is taken");
        let mut wrong = Vec::new();
        for (path, shown) in [(inside, "src/a.txt"), (outside, redacted.as_str())] {
            let edit = state(&json!({
                "toolId": "id", "title": "T", "kind": "edit", "input": { "file_path": path },
            }));
            let line = format_bot_tool_call_summary_line(&edit, &options);
            if line != format!("- Pending \u{b7} T \u{b7} {}", code(shown)) {
                wrong.push((shown == "src/a.txt", "a tool call"));
            }
            for (door, raw) in [
                ("a path", json!({ "path": path })),
                (
                    "a change",
                    json!({ "changes": { path: { "type": "update" } } }),
                ),
            ] {
                let request =
                    json!({ "title": "Edit", "description": "", "kind": "edit", "raw": raw });
                let told = permission(&request, &options);
                if told != format!("Permission required:\nEditing {shown}\n{}", code(shown)) {
                    wrong.push((shown == "src/a.txt", door));
                }
            }
        }
        assert!(wrong.is_empty(), "(inside, door): {wrong:?}");
        // What the original makes relative nowhere is redacted whole, inside the workspace too.
        let mut plain = Vec::new();
        for (kind, count) in [("tool", 368), ("permission", 565), ("blocks", 101)] {
            for (line, row) in rows(kind, count) {
                if row["note"] == "workspace with an id"
                    && without_blanks(&answer(&row)).contains("a1b2c3d4")
                {
                    plain.push(line);
                }
            }
        }
        assert!(plain.is_empty(), "the id goes out: lines {plain:?}");
    }

    #[test]
    fn a_value_with_a_blank_in_a_list_of_arguments_is_taken_whole() {
        let (mut seen, mut passed) = (0, Vec::new());
        for (line, row) in rows("permission", 565) {
            let Some(secrets) = row["secrets"].as_array() else {
                continue;
            };
            seen += 1;
            let out = answer(&row).to_string();
            if row["passes"] == true
                && secrets
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|secret| out.contains(secret))
            {
                passed.push(line);
            }
        }
        assert_eq!(seen, 27, "rows with a list of arguments");
        assert!(passed.is_empty(), "a word passes: lines {passed:?}");

        // The words of the rows show as keys by their own shape; these show by their option alone.
        let cases = [
            ("a blank", json!(["--password", "blue horse", "run"])),
            ("one member", json!(["--password=blue horse", "run"])),
            (
                "a double quote",
                json!(["--password", "blue\" horse", "run"]),
            ),
            (
                "a single quote",
                json!(["--password", "blue' horse", "run"]),
            ),
            (
                "a backslash at the end",
                json!(["--password", "blue horse\\", "run"]),
            ),
            ("a name and a colon", json!(["-u", "name:blue horse"])),
            (
                "a variable in a script",
                json!(["-c", "API_KEY=\"blue horse\" tool"]),
            ),
            (
                "an exported variable in a script",
                json!(["-c", "export API_KEY=\"blue horse\""]),
            ),
            (
                "a quoted word before the blank",
                json!(["--password", "say \"blue\" horse", "run"]),
            ),
        ];
        let mut passed = Vec::new();
        for (case, args) in cases {
            let request = json!({
                "title": "T", "description": "", "kind": "execute",
                "raw": { "input": { "command": "tool", "args": args } },
            });
            let out = permission(&request, &english());
            if ["blue", "horse"].iter().any(|word| out.contains(word)) {
                passed.push(case);
            }
        }
        assert!(passed.is_empty(), "a word passes: {passed:?}");
    }

    #[test]
    fn a_text_beyond_the_bound_is_named_by_its_length() {
        let mut wrong = Vec::new();
        for (line, row) in rows("beyond", 14) {
            let length = row["length"].as_u64().expect("a length");
            let long = "ab ".repeat(30_000);
            let long = format!(
                "{}z",
                &long[..usize::try_from(length).expect("a length") - 1]
            );
            let call = |more: Value| {
                let mut call = json!({ "toolId": "id", "title": "T" });
                for (name, member) in more.as_object().expect("members") {
                    call[name] = member.clone();
                }
                format_bot_tool_call_summary_line(&state(&call), &english())
            };
            let request = |title: &str, raw: Value| {
                let request =
                    json!({ "title": title, "description": "", "kind": "execute", "raw": raw });
                permission(&request, &english())
            };
            let door = row["door"].as_str().expect("a door");
            let out = match door {
                "input" => call(json!({ "input": { "command": long } })),
                "error" => call(json!({ "status": "failed", "error": long })),
                "command" => request("T", json!({ "command": long })),
                "path" => request("T", json!({ "path": long })),
                "title" => call(json!({ "title": long })),
                "request title" => request(&long, Value::Null),
                _ => {
                    // The model's own text has no bound.
                    let answer = extract_bot_assistant_response_messages(&long, true);
                    let lengths: Vec<usize> = answer
                        .messages
                        .iter()
                        .map(|part| utf16::len(part))
                        .collect();
                    if json!(lengths) != row["value"] {
                        wrong.push((line, length, door.to_string()));
                    }
                    continue;
                }
            };
            let right = if length > 65_536 {
                out.contains("[text too long to show: 65537 characters]") && !out.contains("ab ")
            } else if row["value"].is_number() {
                json!(utf16::len(&out)) == row["value"]
            } else {
                json!(out) == row["value"]
            };
            if !right {
                wrong.push((line, length, door.to_string()));
            }
        }
        assert!(wrong.is_empty(), "(line, length, door): {wrong:?}");
    }

    #[test]
    fn half_a_key_in_each_of_two_blocks_goes_out() {
        let told = |texts: &[&str]| {
            let blocks: Vec<_> = texts
                .iter()
                .map(|text| BotAssistantReplyBlock::Content(text.to_string()))
                .collect();
            format_bot_assistant_reply_blocks(&blocks, &english())
        };
        let whole = told(&["the text Invented1234567"]);
        assert_eq!(whole.len(), 1, "one block is one message");
        assert!(!whole[0].contains("Invented"), "the whole key is taken");
        let halves = told(&["the text Invente", "d1234567"]);
        assert!(halves == ["the text Invente", "d1234567"], "two halves");
    }
}
