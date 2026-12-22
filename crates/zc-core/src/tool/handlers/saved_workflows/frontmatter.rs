//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/frontmatter.ts`
//! (125 lines): the frontmatter codec of a saved workflow file.
//!
//! File shape:
//!
//! ```text
//! /* zcode-workflow
//! description: ...
//! args:
//!   pr: { type: string, required: true }
//! */
//! <plain dwf script>
//! ```
//!
//! A block comment rather than a Markdown `---` fence: the saved file is `.dwf.ts`, users open
//! and edit it in an editor, and a block comment keeps the whole file valid TypeScript. The body
//! is YAML rather than JSON because a person edits it by hand.
//!
//! Differences: the npm `yaml` package is `zc_libs::yaml`; `SavedWorkflowMetaSchema.safeParse`
//! is the zod 3 parse of `zc_contracts`' schema, its data decoded into `SavedWorkflowMeta`;
//! JavaScript `trim()` trims the JavaScript whitespace set.

use serde_json::{Map, Value};
use zc_contracts::tools::saved_workflow::{SavedWorkflowMeta, saved_workflow_meta_schema};
use zc_libs::yaml;
use zc_schema::PathSegment;

/// The opening marker of the frontmatter; must be the first non-blank content of the file.
pub const SAVED_WORKFLOW_SENTINEL: &str = "/* zcode-workflow";

/// The closing marker: a line holding only the end of the block comment.
const SAVED_WORKFLOW_TERMINATOR: &str = "*/";

/// `SavedWorkflowParseErrorReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedWorkflowParseErrorReason {
    MissingFrontmatter,
    UnterminatedFrontmatter,
    InvalidYaml,
    InvalidMetadata,
}

impl SavedWorkflowParseErrorReason {
    /// The string literal of the TypeScript union.
    pub fn as_str(self) -> &'static str {
        match self {
            SavedWorkflowParseErrorReason::MissingFrontmatter => "missing_frontmatter",
            SavedWorkflowParseErrorReason::UnterminatedFrontmatter => "unterminated_frontmatter",
            SavedWorkflowParseErrorReason::InvalidYaml => "invalid_yaml",
            SavedWorkflowParseErrorReason::InvalidMetadata => "invalid_metadata",
        }
    }
}

/// `SavedWorkflowParseResult`.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedWorkflowParseResult {
    Ok {
        meta: SavedWorkflowMeta,
        script: String,
        /// How many lines precede the body (leading blank lines + opening marker + YAML +
        /// closing line): `fileLine = bodyLine + bodyLineOffset`.
        body_line_offset: i64,
    },
    Failed {
        reason: SavedWorkflowParseErrorReason,
        detail: String,
    },
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// `serializeSavedWorkflow(meta, script)`: metadata + script to the file text. The script is
/// placed byte for byte after the closing line.
pub fn serialize_saved_workflow(meta: &SavedWorkflowMeta, script: &str) -> String {
    // Fixed key order (description, whenToUse, args): saving twice must give the same bytes.
    let mut body: Map<String, Value> = Map::new();
    body.insert(
        "description".to_string(),
        Value::String(meta.description.clone()),
    );
    if let Some(when_to_use) = &meta.when_to_use {
        body.insert("whenToUse".to_string(), Value::String(when_to_use.clone()));
    }
    if let Some(args) = &meta.args {
        body.insert(
            "args".to_string(),
            serde_json::to_value(args).unwrap_or(Value::Null),
        );
    }

    // stringify ends with a newline, so the closing line follows it directly.
    format!(
        "{SAVED_WORKFLOW_SENTINEL}\n{}{SAVED_WORKFLOW_TERMINATOR}\n{script}",
        yaml::stringify(&Value::Object(body))
    )
}

/// `parseSavedWorkflow(source)`: the file text to metadata + script. The four failures each
/// have a name because each calls for different advice.
pub fn parse_saved_workflow(source: &str) -> SavedWorkflowParseResult {
    let lines: Vec<&str> = source.split('\n').collect();

    let mut start = 0;
    while start < lines.len() && js_trim(lines[start]).is_empty() {
        start += 1;
    }
    if start >= lines.len() || js_trim(lines[start]) != SAVED_WORKFLOW_SENTINEL {
        return SavedWorkflowParseResult::Failed {
            reason: SavedWorkflowParseErrorReason::MissingFrontmatter,
            detail: format!(
                "file does not start with the `{SAVED_WORKFLOW_SENTINEL}` metadata block"
            ),
        };
    }

    let mut end = start + 1;
    while end < lines.len() && js_trim(lines[end]) != SAVED_WORKFLOW_TERMINATOR {
        end += 1;
    }
    if end >= lines.len() {
        return SavedWorkflowParseResult::Failed {
            reason: SavedWorkflowParseErrorReason::UnterminatedFrontmatter,
            detail: format!("metadata block is never closed with `{SAVED_WORKFLOW_TERMINATOR}`"),
        };
    }

    let body_text = lines[start + 1..end].join("\n");
    // Everything after the closing line is the script, kept as it is.
    let script = lines[end + 1..].join("\n");

    let body = match yaml::parse(&body_text) {
        Ok(body) => body,
        Err(error) => {
            return SavedWorkflowParseResult::Failed {
                reason: SavedWorkflowParseErrorReason::InvalidYaml,
                detail: error.message,
            };
        }
    };

    let parsed = zc_schema::zod3::safe_parse(&saved_workflow_meta_schema(), &body);
    let meta = match parsed.into_result() {
        Ok(data) => {
            serde_json::from_value::<SavedWorkflowMeta>(data).map_err(|error| error.to_string())
        }
        Err(error) => Err(error
            .issues
            .iter()
            .map(|issue| {
                let path: Vec<String> = issue
                    .path
                    .iter()
                    .map(|segment| match segment {
                        PathSegment::Key(key) => key.clone(),
                        PathSegment::Index(index) => index.to_string(),
                    })
                    .collect();
                let path = path.join(".");
                let path = if path.is_empty() {
                    "(root)".to_string()
                } else {
                    path
                };
                format!("{path}: {}", issue.message)
            })
            .collect::<Vec<_>>()
            .join("; ")),
    };
    let meta = match meta {
        Ok(meta) => meta,
        Err(detail) => {
            return SavedWorkflowParseResult::Failed {
                reason: SavedWorkflowParseErrorReason::InvalidMetadata,
                detail,
            };
        }
    };

    // The body starts on the line after the closing line: exactly `end + 1` lines precede it.
    SavedWorkflowParseResult::Ok {
        meta,
        script,
        body_line_offset: (end + 1) as i64,
    }
}
