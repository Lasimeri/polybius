//! Port of `packages/shared/src/conversation-preview-artifacts.ts`: finding the files an
//! assistant message refers to (citations, markdown links, `file://` URLs, quoted and bare
//! paths) and turning them into preview card candidates.
//!
//! Differences from the TypeScript:
//! - Offsets (`start`, `end`) are UTF-16 offsets, as JavaScript reports them.
//! - `DELIMITED_FILE_PATH_RE` closes with a backreference (`\1`) and `FILE_PATH_RE` ends in a
//!   lookahead; `zc_regex::JsRegex` supports neither. The first is the alternation of the
//!   three quote characters (the body excludes all three, so the closing quote must be the
//!   opening one). The second consumes its terminating character instead of looking at it, and
//!   the scan resumes at the end of the path (group 1), which is where JavaScript's `lastIndex`
//!   stands after a lookahead match.
//! - `new URL(value)` is `zc_net::url::Url::parse`. That parser has no Windows drive-letter
//!   rules for `file:` URLs: `file://C:/x` is an error there (and so no candidate), where
//!   JavaScript reads host `""` and path `/C:/x`. `file:///C:/x` behaves the same in both.
//! - `ConversationPreviewArtifactType` (`ConversationArtifactType | "video" | "audio"`) is its
//!   own enum with a `From<ConversationArtifactType>`; the object parameters of the two build
//!   functions are the structs [`ConversationPreviewArtifactCandidatesInput`] and
//!   [`ConversationPreviewArtifactCandidatesFromReferencesInput`].

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;
use zc_json::utf16;
use zc_net::url::Url;
use zc_regex::JsRegex;

use crate::media_preview::{MEDIA_PREVIEW_FORMATS, MediaPreviewKind};
use crate::zcode_protocol_v4::rows::ConversationArtifactType;
pub use crate::zcode_protocol_v4::rows::conversation_artifact_type_schema;

crate::wire_string_enum! {
    /// The kind of a previewable file.
    pub enum ConversationPreviewFileKind {
        /// Markdown.
        Markdown = "markdown",
        /// HTML.
        Html = "html",
        /// Word.
        Docx = "docx",
        /// Excel.
        Xlsx = "xlsx",
        /// PowerPoint.
        Pptx = "pptx",
        /// PDF.
        Pdf = "pdf",
        /// Video.
        Video = "video",
        /// Audio.
        Audio = "audio",
    }
}

crate::wire_string_enum! {
    /// The artifact type of a preview candidate: a conversation artifact type, or `video` /
    /// `audio`.
    pub enum ConversationPreviewArtifactType {
        /// PDF.
        Pdf = "pdf",
        /// PowerPoint.
        Pptx = "pptx",
        /// Word.
        Docx = "docx",
        /// Excel.
        Xlsx = "xlsx",
        /// An image.
        Image = "image",
        /// HTML.
        Html = "html",
        /// Markdown.
        Md = "md",
        /// Plain text.
        Text = "text",
        /// Video.
        Video = "video",
        /// Audio.
        Audio = "audio",
    }
}

impl From<ConversationArtifactType> for ConversationPreviewArtifactType {
    fn from(value: ConversationArtifactType) -> Self {
        match value {
            ConversationArtifactType::Pdf => ConversationPreviewArtifactType::Pdf,
            ConversationArtifactType::Pptx => ConversationPreviewArtifactType::Pptx,
            ConversationArtifactType::Docx => ConversationPreviewArtifactType::Docx,
            ConversationArtifactType::Xlsx => ConversationPreviewArtifactType::Xlsx,
            ConversationArtifactType::Image => ConversationPreviewArtifactType::Image,
            ConversationArtifactType::Html => ConversationPreviewArtifactType::Html,
            ConversationArtifactType::Md => ConversationPreviewArtifactType::Md,
            ConversationArtifactType::Text => ConversationPreviewArtifactType::Text,
        }
    }
}

/// A reference to a previewable file found in a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationPreviewFileReference {
    /// The end offset in the text (UTF-16 units).
    pub end: usize,
    /// The kind of the file.
    pub kind: ConversationPreviewFileKind,
    /// The resolved absolute path.
    pub path: String,
    /// The text as written.
    pub raw: String,
    /// The start offset in the text (UTF-16 units).
    pub start: usize,
}

crate::wire_string_enum! {
    /// Whether a file change is still in effect.
    pub enum ConversationPreviewFileChangeState {
        /// The change is in effect.
        Active = "active",
        /// The change was reverted.
        Reverted = "reverted",
    }
}

/// A file the turn changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationPreviewFileChange {
    /// The path.
    pub path: String,
    /// The state; absent counts as active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ConversationPreviewFileChangeState>,
}

crate::wire_string_enum! {
    /// Where a preview candidate comes from.
    pub enum ConversationPreviewSourceKind {
        /// An attachment of the user's input.
        UserInputAttachment = "user_input_attachment",
        /// A preview card of the assistant.
        AssistantPreviewCard = "assistant_preview_card",
    }
}

/// A candidate for a preview card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationPreviewArtifactCandidate {
    /// The artifact type.
    pub artifact_type: ConversationPreviewArtifactType,
    /// The name shown on the card.
    pub display_name: String,
    /// The MIME type.
    pub mime_type: String,
    /// The preview kind.
    pub preview_kind: ConversationPreviewFileKind,
    /// The product turn.
    pub product_turn_id: String,
    /// Where the candidate comes from.
    pub source_kind: ConversationPreviewSourceKind,
    /// The path the card refers to.
    pub source_ref: String,
    /// Whether the file must be among the turn's file changes.
    pub requires_file_changes: bool,
}

/// What a file extension means for preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFileTypeDefinition {
    /// The extensions with their dot, lower case.
    pub extensions: Vec<&'static str>,
    /// The kind.
    pub kind: ConversationPreviewFileKind,
    /// The MIME type.
    pub mime_type: &'static str,
    /// The artifact type.
    pub artifact_type: ConversationPreviewArtifactType,
}

fn preview_file_types() -> &'static [PreviewFileTypeDefinition] {
    static TABLE: OnceLock<Vec<PreviewFileTypeDefinition>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = vec![
            PreviewFileTypeDefinition {
                extensions: vec![".md"],
                kind: ConversationPreviewFileKind::Markdown,
                mime_type: "text/markdown",
                artifact_type: ConversationPreviewArtifactType::Md,
            },
            PreviewFileTypeDefinition {
                extensions: vec![".html", ".htm"],
                kind: ConversationPreviewFileKind::Html,
                mime_type: "text/html",
                artifact_type: ConversationPreviewArtifactType::Html,
            },
            PreviewFileTypeDefinition {
                extensions: vec![".docx"],
                kind: ConversationPreviewFileKind::Docx,
                mime_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                artifact_type: ConversationPreviewArtifactType::Docx,
            },
            PreviewFileTypeDefinition {
                extensions: vec![".xlsx"],
                kind: ConversationPreviewFileKind::Xlsx,
                mime_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                artifact_type: ConversationPreviewArtifactType::Xlsx,
            },
            PreviewFileTypeDefinition {
                extensions: vec![".pptx"],
                kind: ConversationPreviewFileKind::Pptx,
                mime_type: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                artifact_type: ConversationPreviewArtifactType::Pptx,
            },
            PreviewFileTypeDefinition {
                extensions: vec![".pdf"],
                kind: ConversationPreviewFileKind::Pdf,
                mime_type: "application/pdf",
                artifact_type: ConversationPreviewArtifactType::Pdf,
            },
        ];
        table.extend(MEDIA_PREVIEW_FORMATS.iter().map(|format| {
            let (kind, artifact_type) = match format.kind {
                MediaPreviewKind::Video => (
                    ConversationPreviewFileKind::Video,
                    ConversationPreviewArtifactType::Video,
                ),
                MediaPreviewKind::Audio => (
                    ConversationPreviewFileKind::Audio,
                    ConversationPreviewArtifactType::Audio,
                ),
            };
            PreviewFileTypeDefinition {
                extensions: vec![format.extension],
                kind,
                mime_type: format.media_type,
                artifact_type,
            }
        }));
        table
    })
}

/// The most candidates a message can produce.
pub const CONVERSATION_PREVIEW_CARD_CANDIDATE_LIMIT: usize = 15;
/// The most cards shown at once.
pub const CONVERSATION_PREVIEW_CARD_VISIBLE_LIMIT: usize = 10;

/// The extensions the path expressions accept.
const PREVIEW_EXTENSIONS: &str =
    "md|html?|docx|xlsx|pptx|pdf|mp4|mov|webm|m4v|mp3|wav|m4a|ogg|opus|flac|weba";

/// Characters that may follow or precede a path in running text.
const SEPARATORS: &str = "，。！？；：、";

fn compile(source: &str, flags: &str) -> JsRegex {
    JsRegex::new(source, flags).expect("the constant pattern is a valid JavaScript expression")
}

fn file_url_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| compile(r#"\bfile:\/\/[^\s<>()\]`"'*，。！？；：、]+"#, "giu"))
}

fn file_citation_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| compile(r":{1,2}zcode-file-citation\{([^}]*)\}", "giu"))
}

fn markdown_link_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| compile(r"\[([^\]\n]*)\]\(([^)\n]+)\)", "g"))
}

/// `DELIMITED_FILE_PATH_RE` without the backreference: one alternative per quote character.
fn delimited_file_path_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        let body = format!(r#"[^`"'\r\n]+?\.(?:{PREVIEW_EXTENSIONS})(?::\d+(?::\d+)?)?"#);
        compile(&format!("`({body})`|\"({body})\"|'({body})'"), "giu")
    })
}

/// `FILE_PATH_RE` with its closing lookahead turned into a consumed character.
fn file_path_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        let word = r"[\p{L}\p{N}\p{M}\p{S}_.@()-]";
        let spaced = r"[\p{L}\p{N}\p{M}\p{S}_.@() -]";
        let source = format!(
            concat!(
                r#"(?:^|[\s("'`,.;:!?{sep}])"#,
                r"((?:(?:\.{{1,2}}[\\/]|[a-zA-Z]:[\\/]|\/|{word}+[\\/]){spaced}+?",
                r"(?:[\\/]{spaced}+?)*|{word}+)",
                r"\.(?:{ext})(?::\d+(?::\d+)?)?)",
                r#"(?:$|[\s)"'`,.;:!?{sep}])"#
            ),
            sep = SEPARATORS,
            word = word,
            spaced = spaced,
            ext = PREVIEW_EXTENSIONS,
        );
        compile(&source, "giu")
    })
}

fn trailing_punctuation_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| compile(r"[.,;!?，。！？；：、]+$", "gu"))
}

fn line_column_suffix_re() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| compile(r":\d+(?::\d+)?$", "u"))
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

fn normalize_slashes(path: &str) -> String {
    path.replace('\\', "/")
}

fn clean_path(path: &str) -> String {
    let without_punctuation = trailing_punctuation_re().replace(js_trim(path), "");
    line_column_suffix_re().replace(&without_punctuation, "")
}

/// `decodeURI`: like `decodeURIComponent`, except that an escape which decodes to one of the
/// reserved characters `; / ? : @ & = + $ , #` stays as written. `None` where JavaScript throws
/// a `URIError`.
fn decode_uri(input: &str) -> Option<String> {
    fn hex_byte(bytes: &[u8], at: usize) -> Option<u8> {
        if bytes.get(at) != Some(&b'%') {
            return None;
        }
        let high = char::from(*bytes.get(at + 1)?).to_digit(16)?;
        let low = char::from(*bytes.get(at + 2)?).to_digit(16)?;
        u8::try_from(high * 16 + low).ok()
    }

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    let mut literal_start = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            index += 1;
            continue;
        }
        out.push_str(&input[literal_start..index]);
        let lead = hex_byte(bytes, index)?;
        let width = match lead {
            0x00..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return None,
        };
        let mut sequence = vec![lead];
        for step in 1..width {
            let continuation = hex_byte(bytes, index + step * 3)?;
            if continuation & 0xc0 != 0x80 {
                return None;
            }
            sequence.push(continuation);
        }
        let decoded = std::str::from_utf8(&sequence).ok()?;
        if width == 1 && ";/?:@&=+$,#".contains(decoded) {
            out.push_str(&input[index..index + 3]);
        } else {
            out.push_str(decoded);
        }
        index += width * 3;
        literal_start = index;
    }
    out.push_str(&input[literal_start..]);
    Some(out)
}

fn decode_path(path: &str) -> String {
    decode_uri(path).unwrap_or_else(|| path.to_string())
}

fn is_windows_drive_path(path: &str, separators: &[u8]) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && separators.contains(&bytes[2])
}

fn parse_file_url_path(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    let pathname = decode_path(url.pathname());
    if let Some(drive) = pathname.strip_prefix('/')
        && is_windows_drive_path(drive, b"/")
    {
        return Some(drive.to_string());
    }
    let hostname = url.hostname();
    if !hostname.is_empty() && hostname != "localhost" {
        return Some(format!("//{hostname}{pathname}"));
    }
    Some(pathname)
}

fn is_absolute_path(path: &str) -> bool {
    path.starts_with('/') || is_windows_drive_path(path, b"\\/") || path.starts_with("\\\\")
}

fn normalize_relative_path(path: &str) -> Option<String> {
    let mut segments: Vec<&str> = Vec::new();
    let normalized = normalize_slashes(path);
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            segments.pop()?;
            continue;
        }
        segments.push(segment);
    }
    Some(segments.join("/"))
}

fn collapse_slashes(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut previous_slash = false;
    for ch in path.chars() {
        let slash = ch == '/';
        if !(slash && previous_slash) {
            out.push(ch);
        }
        previous_slash = slash;
    }
    out
}

fn normalize_absolute_path(path: &str) -> String {
    let normalized = collapse_slashes(&normalize_slashes(path));
    let prefix = if normalized.starts_with('/') { "/" } else { "" };
    let mut segments: Vec<&str> = Vec::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            segments.pop();
            continue;
        }
        segments.push(segment);
    }
    format!("{prefix}{}", segments.join("/"))
}

fn strip_one_trailing_slash(path: &str) -> &str {
    path.strip_suffix('/').unwrap_or(path)
}

/// Resolves a path as written in a message against the workspace; `None` when it is not a
/// stable reference (empty, home-relative, outside the workspace through `..`, or a malformed
/// `file://` URL).
pub fn resolve_conversation_preview_path(workspace_path: &str, raw_path: &str) -> Option<String> {
    let cleaned = clean_path(raw_path);
    if cleaned.is_empty() {
        return None;
    }
    // A home-relative path as the shell shows it is not a stable preview card reference; only
    // an explicit citation, a Markdown link or a file URL may become a candidate, so that a
    // `~/...` in the body text is not shared as a workspace file.
    if cleaned.starts_with("~/") || cleaned.starts_with("~\\") {
        return None;
    }
    let is_file_url = cleaned
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"));
    let file_path = if is_file_url {
        parse_file_url_path(&cleaned)?
    } else {
        cleaned
    };
    if file_path.is_empty() {
        return None;
    }
    if is_absolute_path(&file_path) {
        return Some(normalize_absolute_path(&file_path));
    }
    let relative = normalize_relative_path(&file_path)?;
    let workspace = normalize_absolute_path(workspace_path);
    Some(format!(
        "{}/{relative}",
        strip_one_trailing_slash(&workspace)
    ))
}

/// The preview file type of a path by its extension.
pub fn get_conversation_preview_file_type(
    path: &str,
) -> Option<&'static PreviewFileTypeDefinition> {
    let normalized = clean_path(path).to_lowercase();
    preview_file_types().iter().find(|definition| {
        definition
            .extensions
            .iter()
            .any(|extension| normalized.ends_with(extension))
    })
}

fn get_path_leaf(path: &str) -> String {
    let normalized = normalize_slashes(path);
    normalized
        .trim_end_matches('/')
        .split('/')
        .rfind(|segment| !segment.is_empty())
        .map_or_else(|| path.to_string(), str::to_string)
}

fn is_inside_workspace(path: &str, workspace_path: &str) -> bool {
    let normalized_path = normalize_absolute_path(path);
    let normalized_path = strip_one_trailing_slash(&normalized_path);
    let normalized_workspace = normalize_absolute_path(workspace_path);
    let normalized_workspace = strip_one_trailing_slash(&normalized_workspace);
    normalized_path == normalized_workspace
        || normalized_path
            .strip_prefix(normalized_workspace)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn ranges_overlap(start: usize, end: usize, ranges: &[(usize, usize)]) -> bool {
    ranges
        .iter()
        .any(|&(range_start, range_end)| start < range_end && end > range_start)
}

fn read_directive_parameter(parameters: &str, name: &str) -> Option<String> {
    let pattern = compile(&format!(r#"{name}\s*=\s*["']([^"']+)["']"#), "iu");
    let captures = pattern.captures(parameters)?;
    let value = js_trim(captures.get(1)?.as_str());
    (!value.is_empty()).then(|| value.to_string())
}

fn add_reference(
    references: &mut Vec<ConversationPreviewFileReference>,
    workspace_path: &str,
    raw: &str,
    start: usize,
    end: usize,
) {
    let Some(path) = resolve_conversation_preview_path(workspace_path, raw) else {
        return;
    };
    let Some(definition) = get_conversation_preview_file_type(&path) else {
        return;
    };
    references.push(ConversationPreviewFileReference {
        end,
        kind: definition.kind,
        path,
        raw: raw.to_string(),
        start,
    });
}

/// Finds the previewable files a message refers to, oldest reference first, each file once (the
/// latest mention wins).
pub fn extract_conversation_preview_file_references(
    content: &str,
    workspace_path: &str,
) -> Vec<ConversationPreviewFileReference> {
    if js_trim(content).is_empty() {
        return Vec::new();
    }
    let mut references: Vec<ConversationPreviewFileReference> = Vec::new();
    let mut protected_ranges: Vec<(usize, usize)> = Vec::new();

    for captures in file_citation_re().captures_iter(content) {
        let whole = captures.whole();
        let start = whole.utf16_start();
        let end = start + utf16::len(whole.as_str());
        protected_ranges.push((start, end));
        let parameters = captures.get(1).map_or("", |group| group.as_str());
        let Some(raw_path) = read_directive_parameter(parameters, "path") else {
            continue;
        };
        let artifact_kind =
            read_directive_parameter(parameters, "artifact_kind").map(|kind| kind.to_lowercase());
        let path = resolve_conversation_preview_path(workspace_path, &raw_path);
        let definition = path.as_deref().and_then(get_conversation_preview_file_type);
        let citation_kind = definition.map(|definition| definition.kind).filter(|kind| {
            matches!(
                kind,
                ConversationPreviewFileKind::Docx
                    | ConversationPreviewFileKind::Xlsx
                    | ConversationPreviewFileKind::Pptx
                    | ConversationPreviewFileKind::Pdf
                    | ConversationPreviewFileKind::Video
                    | ConversationPreviewFileKind::Audio
            )
        });
        let expected_kind = match artifact_kind.as_deref() {
            Some("document") => Some(ConversationPreviewFileKind::Docx),
            Some("presentation") => Some(ConversationPreviewFileKind::Pptx),
            Some("workbook") => Some(ConversationPreviewFileKind::Xlsx),
            _ => None,
        };
        if let (Some(path), Some(citation_kind)) = (path, citation_kind)
            && (expected_kind.is_none() || expected_kind == Some(citation_kind))
        {
            references.push(ConversationPreviewFileReference {
                end,
                kind: citation_kind,
                path,
                raw: raw_path,
                start,
            });
        }
    }

    for captures in markdown_link_re().captures_iter(content) {
        let whole = captures.whole();
        let href = js_trim(captures.get(2).map_or("", |group| group.as_str()));
        let href = href.strip_prefix('<').unwrap_or(href);
        let href = href.strip_suffix('>').unwrap_or(href);
        let start = whole.utf16_start();
        let end = start + utf16::len(whole.as_str());
        if ranges_overlap(start, end, &protected_ranges) {
            continue;
        }
        protected_ranges.push((start, end));
        add_reference(&mut references, workspace_path, href, start, end);
    }

    for whole in file_url_re().find_iter(content) {
        let raw = clean_path(whole.as_str());
        let start = whole.utf16_start();
        let end = start + utf16::len(whole.as_str());
        if ranges_overlap(start, end, &protected_ranges) {
            continue;
        }
        protected_ranges.push((start, end));
        add_reference(&mut references, workspace_path, &raw, start, end);
    }

    for captures in delimited_file_path_re().captures_iter(content) {
        let whole = captures.whole();
        let body = (1..=3)
            .find_map(|index| captures.get(index))
            .map_or("", |group| group.as_str());
        let raw = js_trim(body);
        let full_start = whole.utf16_start();
        let full_end = full_start + utf16::len(whole.as_str());
        if raw.is_empty() || ranges_overlap(full_start, full_end, &protected_ranges) {
            continue;
        }
        protected_ranges.push((full_start, full_end));
        let raw_offset = whole
            .as_str()
            .find(raw)
            .map_or(0, |byte| utf16::len(&whole.as_str()[..byte]));
        let start = full_start + raw_offset;
        add_reference(
            &mut references,
            workspace_path,
            raw,
            start,
            start + utf16::len(raw),
        );
    }

    let mut position = 0;
    while let Some(captures) = file_path_re().captures_at(content, position) {
        let Some(path_group) = captures.get(1) else {
            break;
        };
        // The terminating character is not part of the JavaScript match: resume at the path.
        position = path_group.end();
        let raw = path_group.as_str();
        let start = path_group.utf16_start();
        let end = start + utf16::len(raw);
        if raw.is_empty() || ranges_overlap(start, end, &protected_ranges) {
            continue;
        }
        add_reference(&mut references, workspace_path, raw, start, end);
    }

    let mut seen: HashSet<String> = HashSet::new();
    references.sort_by(|left, right| {
        right
            .start
            .cmp(&left.start)
            .then_with(|| right.end.cmp(&left.end))
    });
    let mut deduplicated_from_latest: Vec<ConversationPreviewFileReference> = references
        .into_iter()
        .filter(|reference| seen.insert(normalize_absolute_path(&reference.path)))
        .collect();
    deduplicated_from_latest.reverse();
    deduplicated_from_latest
}

/// The input of [`build_conversation_preview_artifact_candidates_from_references`].
#[derive(Debug, Clone, Copy)]
pub struct ConversationPreviewArtifactCandidatesFromReferencesInput<'a> {
    /// The references.
    pub references: &'a [ConversationPreviewFileReference],
    /// The product turn.
    pub product_turn_id: &'a str,
    /// The workspace path.
    pub workspace_path: &'a str,
    /// The files the turn changed.
    pub file_changes: Option<&'a [ConversationPreviewFileChange]>,
    /// `false` lets references outside the workspace through; absent enforces the boundary.
    pub enforce_workspace_boundary: Option<bool>,
}

fn change_path_set(
    changes: &[ConversationPreviewFileChange],
    workspace_path: &str,
    reverted: bool,
) -> HashSet<String> {
    changes
        .iter()
        .filter(|change| {
            (change.state == Some(ConversationPreviewFileChangeState::Reverted)) == reverted
        })
        .map(|change| {
            normalize_absolute_path(
                &resolve_conversation_preview_path(workspace_path, &change.path)
                    .unwrap_or_else(|| change.path.clone()),
            )
        })
        .collect()
}

/// Turns references into preview card candidates, latest mention first, at most
/// [`CONVERSATION_PREVIEW_CARD_CANDIDATE_LIMIT`].
pub fn build_conversation_preview_artifact_candidates_from_references(
    input: &ConversationPreviewArtifactCandidatesFromReferencesInput<'_>,
) -> Vec<ConversationPreviewArtifactCandidate> {
    let changes = input.file_changes.unwrap_or(&[]);
    let active_paths = change_path_set(changes, input.workspace_path, false);
    let reverted_paths = change_path_set(changes, input.workspace_path, true);

    let mut seen: HashSet<String> = HashSet::new();
    let mut references: Vec<&ConversationPreviewFileReference> = input.references.iter().collect();
    references.sort_by(|left, right| {
        right
            .start
            .cmp(&left.start)
            .then_with(|| right.end.cmp(&left.end))
    });
    let mut candidates: Vec<ConversationPreviewArtifactCandidate> = Vec::new();
    for reference in references {
        let Some(definition) = get_conversation_preview_file_type(&reference.path) else {
            continue;
        };
        let normalized_path = normalize_absolute_path(&reference.path);
        if input.enforce_workspace_boundary != Some(false)
            && !is_inside_workspace(&normalized_path, input.workspace_path)
        {
            continue;
        }
        let requires_file_changes = matches!(
            reference.kind,
            ConversationPreviewFileKind::Markdown | ConversationPreviewFileKind::Html
        );
        if requires_file_changes
            && (!active_paths.contains(&normalized_path)
                || reverted_paths.contains(&normalized_path))
        {
            continue;
        }
        if !seen.insert(normalized_path) {
            continue;
        }
        candidates.push(ConversationPreviewArtifactCandidate {
            artifact_type: definition.artifact_type,
            display_name: get_path_leaf(&reference.path),
            mime_type: definition.mime_type.to_string(),
            preview_kind: definition.kind,
            product_turn_id: input.product_turn_id.to_string(),
            source_kind: ConversationPreviewSourceKind::AssistantPreviewCard,
            source_ref: reference.path.clone(),
            requires_file_changes,
        });
    }
    candidates.truncate(CONVERSATION_PREVIEW_CARD_CANDIDATE_LIMIT);
    candidates
}

/// The input of [`build_conversation_preview_artifact_candidates`].
#[derive(Debug, Clone, Copy)]
pub struct ConversationPreviewArtifactCandidatesInput<'a> {
    /// The assistant text.
    pub assistant_text: &'a str,
    /// The product turn.
    pub product_turn_id: &'a str,
    /// The workspace path.
    pub workspace_path: &'a str,
    /// The files the turn changed.
    pub file_changes: Option<&'a [ConversationPreviewFileChange]>,
}

/// The preview card candidates of an assistant message.
pub fn build_conversation_preview_artifact_candidates(
    input: &ConversationPreviewArtifactCandidatesInput<'_>,
) -> Vec<ConversationPreviewArtifactCandidate> {
    let references =
        extract_conversation_preview_file_references(input.assistant_text, input.workspace_path);
    build_conversation_preview_artifact_candidates_from_references(
        &ConversationPreviewArtifactCandidatesFromReferencesInput {
            references: &references,
            product_turn_id: input.product_turn_id,
            workspace_path: input.workspace_path,
            file_changes: input.file_changes,
            enforce_workspace_boundary: None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKSPACE: &str = "/workspace";

    fn file_change(path: &str) -> ConversationPreviewFileChange {
        ConversationPreviewFileChange {
            path: path.to_string(),
            state: Some(ConversationPreviewFileChangeState::Active),
        }
    }

    fn reverted(path: &str) -> ConversationPreviewFileChange {
        ConversationPreviewFileChange {
            path: path.to_string(),
            state: Some(ConversationPreviewFileChangeState::Reverted),
        }
    }

    fn candidates(
        text: &str,
        changes: Option<&[ConversationPreviewFileChange]>,
    ) -> Vec<ConversationPreviewArtifactCandidate> {
        build_conversation_preview_artifact_candidates(
            &ConversationPreviewArtifactCandidatesInput {
                assistant_text: text,
                product_turn_id: "turn-1",
                workspace_path: WORKSPACE,
                file_changes: changes,
            },
        )
    }

    fn names(list: &[ConversationPreviewArtifactCandidate]) -> Vec<&str> {
        list.iter().map(|c| c.display_name.as_str()).collect()
    }

    #[test]
    fn markdown_is_typed_md_and_not_html() {
        let list = candidates("已生成 报告.md", Some(&[file_change("/workspace/报告.md")]));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].artifact_type, ConversationPreviewArtifactType::Md);
        assert_eq!(list[0].mime_type, "text/markdown");
        assert_eq!(list[0].preview_kind, ConversationPreviewFileKind::Markdown);
        assert_eq!(list[0].display_name, "报告.md");
    }

    #[test]
    fn explicit_references_win_over_unreferenced_file_changes() {
        let list = candidates(
            "已生成 report.pdf",
            Some(&[
                file_change("/workspace/report.pdf"),
                file_change("/workspace/temp.pdf"),
            ]),
        );
        let refs: Vec<&str> = list.iter().map(|c| c.source_ref.as_str()).collect();
        assert_eq!(refs, ["/workspace/report.pdf"]);
    }

    #[test]
    fn office_and_pdf_need_no_file_changes() {
        let list = candidates("下载 report.pdf 和 slides.pptx", None);
        assert_eq!(names(&list), ["slides.pptx", "report.pdf"]);
    }

    #[test]
    fn only_explicit_references_count_and_video_is_supported() {
        let list = candidates(
            "~/Code/vibe/shows/deliver/晨报.pdf ::zcode-file-citation{path=\"/workspace/晨报.pdf\"} out/a.mp4 out/b.mp4 out/c.mp4",
            None,
        );
        assert_eq!(names(&list), ["c.mp4", "b.mp4", "a.mp4", "晨报.pdf"]);
        assert_eq!(
            list.iter()
                .filter(|c| c.artifact_type == ConversationPreviewArtifactType::Video)
                .count(),
            3
        );
    }

    #[test]
    fn markdown_and_html_require_active_file_changes() {
        let list = candidates(
            "README.md index.html report.pdf",
            Some(&[
                file_change("/workspace/README.md"),
                file_change("/workspace/index.html"),
            ]),
        );
        assert_eq!(names(&list), ["report.pdf", "index.html", "README.md"]);
        assert!(candidates("README.md index.html", None).is_empty());
    }

    #[test]
    fn escaped_paths_and_unknown_extensions_are_rejected() {
        assert!(candidates("../secret.pdf /tmp/other.pdf report.txt", None).is_empty());
    }

    #[test]
    fn latest_duplicate_is_kept_before_the_limit() {
        let list = candidates("report.pdf summary.pdf ./report.pdf", None);
        let refs: Vec<&str> = list.iter().map(|c| c.source_ref.as_str()).collect();
        assert_eq!(refs, ["/workspace/report.pdf", "/workspace/summary.pdf"]);
    }

    #[test]
    fn reverted_markdown_and_html_are_dropped_but_office_stays() {
        let list = candidates(
            "README.md index.html report.pdf",
            Some(&[
                reverted("/workspace/README.md"),
                reverted("/workspace/index.html"),
            ]),
        );
        assert_eq!(names(&list), ["report.pdf"]);
    }

    // Every expected value below was printed by the original under `./x js`
    // (lanes/s09/probe_preview.ts).

    #[test]
    fn paths_resolve_like_the_original() {
        let cases: [(&str, &str, Option<&str>); 26] = [
            (WORKSPACE, "report.pdf", Some("/workspace/report.pdf")),
            (
                WORKSPACE,
                "./a/../b/report.pdf:12:3",
                Some("/workspace/b/report.pdf"),
            ),
            (WORKSPACE, "../report.pdf", None),
            (WORKSPACE, "~/report.pdf", None),
            (WORKSPACE, "~\\report.pdf", None),
            (WORKSPACE, "file:///tmp/a%20b.pdf", Some("/tmp/a b.pdf")),
            (WORKSPACE, "FILE:///tmp/a%2Fb.pdf", Some("/tmp/a%2Fb.pdf")),
            (
                WORKSPACE,
                "file://host/share/a.pdf",
                Some("/host/share/a.pdf"),
            ),
            (WORKSPACE, "file://localhost/tmp/a.pdf", Some("/tmp/a.pdf")),
            (WORKSPACE, "file:///C:/Users/a.pdf", Some("C:/Users/a.pdf")),
            (
                WORKSPACE,
                "file:///tmp/%E4%B8%AD.pdf",
                Some("/tmp/\u{4e2d}.pdf"),
            ),
            (WORKSPACE, "file:///tmp/%E4%B8.pdf", Some("/tmp/%E4%B8.pdf")),
            (
                WORKSPACE,
                "file:///tmp/a%3Fb%23c.pdf",
                Some("/tmp/a%3Fb%23c.pdf"),
            ),
            (
                WORKSPACE,
                "file:///tmp/a%2fb%3b.pdf",
                Some("/tmp/a%2fb%3b.pdf"),
            ),
            (WORKSPACE, "C:\\Users\\a.pdf", Some("C:/Users/a.pdf")),
            (WORKSPACE, "C:/Users/./x/../a.pdf", Some("C:/Users/a.pdf")),
            (
                WORKSPACE,
                "\\\\server\\share\\a.pdf",
                Some("/server/share/a.pdf"),
            ),
            (WORKSPACE, "/abs//dir/./x/../a.pdf", Some("/abs/dir/a.pdf")),
            (WORKSPACE, "   a.pdf!!!  ", Some("/workspace/a.pdf")),
            (WORKSPACE, "", None),
            (WORKSPACE, ".", None),
            (WORKSPACE, "a/b/", Some("/workspace/a/b")),
            ("/work/space/", "x.md", Some("/work/space/x.md")),
            ("/work//space/./y/..", "x.md", Some("/work/space/x.md")),
            ("C:\\proj", "x.md", Some("C:/proj/x.md")),
            ("", "x.md", Some("/x.md")),
        ];
        for (workspace, raw, expected) in cases {
            assert_eq!(
                resolve_conversation_preview_path(workspace, raw).as_deref(),
                expected,
                "workspace {workspace:?} raw {raw:?}"
            );
        }
    }

    #[test]
    fn file_types_follow_the_extension() {
        let cases = [
            ("a.MD", Some(("markdown", "text/markdown", "md"))),
            ("a.HTM", Some(("html", "text/html", "html"))),
            ("a.html:3", Some(("html", "text/html", "html"))),
            (
                "a.docx.",
                Some((
                    "docx",
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                    "docx",
                )),
            ),
            ("a.Mp4", Some(("video", "video/mp4", "video"))),
            ("a.weba", Some(("audio", "audio/webm", "audio"))),
            ("a.txt", None),
            (
                "a.xlsx,",
                Some((
                    "xlsx",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    "xlsx",
                )),
            ),
            ("x.pdf:1:2", Some(("pdf", "application/pdf", "pdf"))),
        ];
        for (path, expected) in cases {
            let found = get_conversation_preview_file_type(path)
                .map(|d| (d.kind.as_str(), d.mime_type, d.artifact_type.as_str()));
            assert_eq!(found, expected, "path {path:?}");
        }
    }

    fn reference(
        start: usize,
        end: usize,
        kind: ConversationPreviewFileKind,
        path: &str,
        raw: &str,
    ) -> ConversationPreviewFileReference {
        ConversationPreviewFileReference {
            end,
            kind,
            path: path.to_string(),
            raw: raw.to_string(),
            start,
        }
    }

    #[test]
    fn references_are_extracted_like_the_original() {
        use ConversationPreviewFileKind as K;
        let cases: Vec<(&str, Vec<ConversationPreviewFileReference>)> = vec![
            (
                "已生成 报告.md",
                vec![reference(
                    4,
                    9,
                    K::Markdown,
                    "/workspace/报告.md",
                    "报告.md",
                )],
            ),
            (
                "see ./out/Report.PDF and `docs/My File.docx` plus 'a b/c.xlsx:12:3'.",
                vec![
                    reference(
                        4,
                        20,
                        K::Pdf,
                        "/workspace/out/Report.PDF",
                        "./out/Report.PDF",
                    ),
                    reference(
                        26,
                        43,
                        K::Docx,
                        "/workspace/docs/My File.docx",
                        "docs/My File.docx",
                    ),
                    reference(51, 66, K::Xlsx, "/workspace/a b/c.xlsx", "a b/c.xlsx:12:3"),
                ],
            ),
            (
                "[deck](slides.pptx) [x](<./out/a b.pdf>) [y](https://e.com/z.pdf) [bad](../x.pdf)",
                vec![
                    reference(0, 19, K::Pptx, "/workspace/slides.pptx", "slides.pptx"),
                    reference(20, 40, K::Pdf, "/workspace/out/a b.pdf", "./out/a b.pdf"),
                    reference(
                        41,
                        65,
                        K::Pdf,
                        "/workspace/https:/e.com/z.pdf",
                        "https://e.com/z.pdf",
                    ),
                ],
            ),
            (
                "file:///workspace/a.pdf, file:///workspace/b%20c.pdf; (file:///workspace/d.mp4)",
                vec![
                    reference(0, 24, K::Pdf, "/workspace/a.pdf", "file:///workspace/a.pdf"),
                    reference(
                        25,
                        53,
                        K::Pdf,
                        "/workspace/b c.pdf",
                        "file:///workspace/b%20c.pdf",
                    ),
                    reference(
                        55,
                        78,
                        K::Video,
                        "/workspace/d.mp4",
                        "file:///workspace/d.mp4",
                    ),
                ],
            ),
            (
                "x ::zcode-file-citation{path=\"/workspace/a.docx\" artifact_kind=\"document\"} y",
                vec![reference(
                    2,
                    74,
                    K::Docx,
                    "/workspace/a.docx",
                    "/workspace/a.docx",
                )],
            ),
            (
                "x :zcode-file-citation{path=\"/workspace/a.docx\" artifact_kind=\"workbook\"} y",
                vec![],
            ),
            (
                "::zcode-file-citation{path='out/z.mp3'} ::zcode-file-citation{nothing}",
                vec![reference(
                    0,
                    39,
                    K::Audio,
                    "/workspace/out/z.mp3",
                    "out/z.mp3",
                )],
            ),
            (
                "a.pdf a.pdf ./a.pdf /workspace/a.pdf b.pdf",
                vec![
                    reference(20, 36, K::Pdf, "/workspace/a.pdf", "/workspace/a.pdf"),
                    reference(37, 42, K::Pdf, "/workspace/b.pdf", "b.pdf"),
                ],
            ),
            (
                "路径 报告/月报.pdf，另见 数据/表格 一.xlsx。",
                vec![
                    reference(3, 12, K::Pdf, "/workspace/报告/月报.pdf", "报告/月报.pdf"),
                    reference(
                        16,
                        28,
                        K::Xlsx,
                        "/workspace/数据/表格 一.xlsx",
                        "数据/表格 一.xlsx",
                    ),
                ],
            ),
            (
                "(c.mp3) c.mp3, \"d.wav\" e.opus; f.flac! g.m4a?",
                vec![
                    reference(0, 6, K::Audio, "/workspace/(c.mp3", "(c.mp3"),
                    reference(8, 13, K::Audio, "/workspace/c.mp3", "c.mp3"),
                    reference(16, 21, K::Audio, "/workspace/d.wav", "d.wav"),
                    reference(23, 29, K::Audio, "/workspace/e.opus", "e.opus"),
                    reference(31, 37, K::Audio, "/workspace/f.flac", "f.flac"),
                    reference(39, 44, K::Audio, "/workspace/g.m4a", "g.m4a"),
                ],
            ),
            ("no refs here", vec![]),
            ("   ", vec![]),
            (
                "end.pdf",
                vec![reference(0, 7, K::Pdf, "/workspace/end.pdf", "end.pdf")],
            ),
            (
                "\u{1F600}x.pdf \u{1F600}`y z.pdf` [\u{1F600}](w.pdf)",
                vec![
                    reference(0, 7, K::Pdf, "/workspace/\u{1F600}x.pdf", "\u{1F600}x.pdf"),
                    reference(11, 18, K::Pdf, "/workspace/y z.pdf", "y z.pdf"),
                    reference(20, 31, K::Pdf, "/workspace/w.pdf", "w.pdf"),
                ],
            ),
            (
                "a.pdf:1:2:3 b.pdf:4",
                vec![
                    reference(0, 9, K::Pdf, "/workspace/a.pdf", "a.pdf:1:2"),
                    reference(12, 19, K::Pdf, "/workspace/b.pdf", "b.pdf:4"),
                ],
            ),
            (
                "[l](file:///workspace/a.pdf) file:///workspace/a.pdf `/workspace/a.pdf` /workspace/a.pdf",
                vec![reference(
                    72,
                    88,
                    K::Pdf,
                    "/workspace/a.pdf",
                    "/workspace/a.pdf",
                )],
            ),
            (
                "README.md,index.html and LICENSE.md.",
                vec![
                    reference(0, 9, K::Markdown, "/workspace/README.md", "README.md"),
                    reference(10, 20, K::Html, "/workspace/index.html", "index.html"),
                    reference(25, 35, K::Markdown, "/workspace/LICENSE.md", "LICENSE.md"),
                ],
            ),
            ("~/home.pdf ~/x/y.pdf", vec![]),
            (
                "dir/sub dir/file.pdf",
                vec![reference(
                    0,
                    20,
                    K::Pdf,
                    "/workspace/dir/sub dir/file.pdf",
                    "dir/sub dir/file.pdf",
                )],
            ),
        ];
        for (content, expected) in cases {
            assert_eq!(
                extract_conversation_preview_file_references(content, WORKSPACE),
                expected,
                "content {content:?}"
            );
        }
    }

    fn tuples(
        list: &[ConversationPreviewArtifactCandidate],
    ) -> Vec<(&'static str, &str, &'static str, &str, bool)> {
        list.iter()
            .map(|c| {
                (
                    c.artifact_type.as_str(),
                    c.display_name.as_str(),
                    c.preview_kind.as_str(),
                    c.source_ref.as_str(),
                    c.requires_file_changes,
                )
            })
            .collect()
    }

    #[test]
    fn candidates_follow_the_original() {
        let list = candidates(
            "README.md and index.html and a.pdf",
            Some(&[
                file_change("README.md"),
                file_change("/workspace/index.html"),
            ]),
        );
        assert_eq!(
            tuples(&list),
            [
                ("pdf", "a.pdf", "pdf", "/workspace/a.pdf", false),
                ("html", "index.html", "html", "/workspace/index.html", true),
                ("md", "README.md", "markdown", "/workspace/README.md", true),
            ]
        );
        let list = candidates("a.pdf ../b.pdf /tmp/c.pdf", None);
        assert_eq!(
            tuples(&list),
            [("pdf", "a.pdf", "pdf", "/workspace/a.pdf", false)]
        );

        let many: Vec<String> = (0..20).map(|i| format!("f{i}.pdf")).collect();
        let list = candidates(&many.join(" "), None);
        assert_eq!(list.len(), CONVERSATION_PREVIEW_CARD_CANDIDATE_LIMIT);
        assert_eq!(list[0].display_name, "f19.pdf");
        assert_eq!(list[14].display_name, "f5.pdf");

        let no_state = ConversationPreviewFileChange {
            path: "x.md".to_string(),
            state: None,
        };
        let list = candidates("x.md", Some(&[no_state]));
        assert_eq!(
            tuples(&list),
            [("md", "x.md", "markdown", "/workspace/x.md", true)]
        );

        let list = candidates("x.md", Some(&[file_change("x.md"), reverted("./x.md")]));
        assert!(list.is_empty());
    }

    #[test]
    fn workspace_boundary_can_be_lifted() {
        let references = extract_conversation_preview_file_references("/tmp/c.pdf", WORKSPACE);
        let input = ConversationPreviewArtifactCandidatesFromReferencesInput {
            references: &references,
            product_turn_id: "turn-1",
            workspace_path: WORKSPACE,
            file_changes: None,
            enforce_workspace_boundary: None,
        };
        assert!(build_conversation_preview_artifact_candidates_from_references(&input).is_empty());
        let lifted = ConversationPreviewArtifactCandidatesFromReferencesInput {
            enforce_workspace_boundary: Some(false),
            ..input
        };
        let list = build_conversation_preview_artifact_candidates_from_references(&lifted);
        assert_eq!(names(&list), ["c.pdf"]);
        assert_eq!(
            list[0].source_kind,
            ConversationPreviewSourceKind::AssistantPreviewCard
        );
    }

    #[test]
    fn candidates_serialize_in_declared_key_order() {
        let list = candidates("a.pdf", None);
        assert_eq!(
            serde_json::to_string(&list[0]).unwrap_or_default(),
            concat!(
                r#"{"artifactType":"pdf","displayName":"a.pdf","mimeType":"application/pdf","#,
                r#""previewKind":"pdf","productTurnId":"turn-1","#,
                r#""sourceKind":"assistant_preview_card","sourceRef":"/workspace/a.pdf","#,
                r#""requiresFileChanges":false}"#
            )
        );
    }

    #[test]
    fn decode_uri_keeps_reserved_escapes() {
        assert_eq!(
            decode_uri("a%20b%2Fc%3B%3b%e4%b8%ad").as_deref(),
            Some("a b%2Fc%3B%3b\u{4e2d}")
        );
        assert_eq!(decode_uri("%E4%B8"), None);
        assert_eq!(decode_uri("%zz"), None);
        assert_eq!(decode_uri("plain").as_deref(), Some("plain"));
    }
}
