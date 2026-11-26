//! Port of `packages/shared/src/permission-request-preview.ts`: the compact preview (title,
//! command, file paths, file changes) of a permission request's raw payload.
//!
//! `Object.entries` order is JavaScript enumeration order (`zc_json::stringify::js_entries`).
//! The `seen` sets of the TypeScript track object identity; here they hold the addresses of the
//! visited `Value` nodes of the one borrowed tree, which is the same identity.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_json::stringify::js_entries;

use crate::zcode_task_types_core::ZCodePermissionRequest;

/// What a permission request is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionRequestScope {
    /// `"command"`
    Command,
    /// `"file"`
    File,
    /// `"generic"`
    Generic,
}

/// The preview of a permission request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestPreview {
    /// The title.
    pub title: String,
    /// The command.
    pub command: Option<String>,
    /// The file paths (at most six).
    pub file_paths: Vec<String>,
    /// The scope.
    pub scope: PermissionRequestScope,
    /// The file change when there is exactly one.
    pub file_change: Option<PermissionRequestFileChange>,
    /// Every file change.
    pub file_changes: Vec<PermissionRequestFileChange>,
}

/// The type of a file change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionRequestFileChangeType {
    /// `"add"`
    Add,
    /// `"update"`
    Update,
}

/// A file change of a permission request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequestFileChange {
    /// The path.
    pub path: String,
    /// The type.
    #[serde(rename = "type")]
    pub change_type: PermissionRequestFileChangeType,
}

const COMMAND_KEYS: [&str; 4] = ["command", "cmd", "script", "shellcommand"];
const ARGUMENT_KEYS: [&str; 3] = ["args", "argv", "arguments"];
const FILE_PATH_KEYS: &[&str] = &[
    "path",
    "paths",
    "file",
    // ZCode Agent edit permissions often put the target file in file_path / filePath; missing it
    // would leave only the title in the preview.
    "file_path",
    "filepath",
    "files",
    "filename",
    "filenames",
    "target",
    "targets",
    "location",
    "locations",
];
const IGNORED_DIRECTORY_KEYS: [&str; 3] = ["cwd", "directory", "workingdirectory"];
const MAX_PERMISSION_FILE_PATHS: usize = 6;

type Seen = HashSet<*const Value>;

/// Marks `value` visited; false when it already was.
fn visit(seen: &mut Seen, value: &Value) -> bool {
    seen.insert(std::ptr::from_ref(value))
}

fn normalize_inline_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_space = false;
    for c in value.trim_matches(is_js_whitespace).chars() {
        if is_js_whitespace(c) {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

fn normalize_block_text(value: &str) -> String {
    value.trim_matches(is_js_whitespace).replace("\r\n", "\n")
}

fn get_string_array(value: &Value) -> Vec<String> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| match item {
            Value::String(text) => text.trim_matches(is_js_whitespace).to_owned(),
            Value::Number(number) => {
                zc_json::number::to_js_string(number.as_f64().unwrap_or(f64::NAN))
            }
            Value::Bool(flag) => flag.to_string(),
            _ => String::new(),
        })
        .filter(|item| !item.is_empty())
        .collect()
}

fn read_permission_input_source(raw_source: &Value) -> &Value {
    let Value::Object(record) = raw_source else {
        return raw_source;
    };
    if let Some(raw_input) = record.get("rawInput") {
        return raw_input;
    }
    // The ZCode protocol's requestPermission schema carries the tool arguments in input; reading
    // only the old rawInput would drop structured tools like Write / Edit back to the generic
    // JSON preview.
    record.get("input").unwrap_or(raw_source)
}

fn get_command_from_record(record: &Map<String, Value>) -> Option<String> {
    let entries = js_entries(record);
    for (key, value) in &entries {
        let Value::String(text) = value else {
            continue;
        };
        if !COMMAND_KEYS.contains(&key.to_lowercase().as_str()) {
            continue;
        }
        let command = normalize_block_text(text);
        if command.is_empty() {
            continue;
        }
        for (args_key, args_value) in &entries {
            if !ARGUMENT_KEYS.contains(&args_key.to_lowercase().as_str()) {
                continue;
            }
            let args = get_string_array(args_value);
            if !args.is_empty() {
                return Some(format!("{command} {}", args.join(" ")));
            }
        }
        return Some(command);
    }
    None
}

fn find_first_command(value: &Value, seen: &mut Seen, allow_bare_string: bool) -> Option<String> {
    match value {
        Value::String(text) => {
            if !allow_bare_string {
                return None;
            }
            let command = normalize_block_text(text);
            (!command.is_empty()).then_some(command)
        }
        Value::Array(items) => {
            if !visit(seen, value) {
                return None;
            }
            items
                .iter()
                .find_map(|item| find_first_command(item, seen, false))
        }
        Value::Object(record) => {
            if !visit(seen, value) {
                return None;
            }
            if let Some(command) = get_command_from_record(record) {
                return Some(command);
            }
            for key in ["rawInput", "input", "params", "toolCall"] {
                let Some(nested) = record.get(key) else {
                    continue;
                };
                let allow = matches!(key, "rawInput" | "input" | "params");
                if let Some(command) = find_first_command(nested, seen, allow) {
                    return Some(command);
                }
            }
            for (_, nested) in js_entries(record) {
                if !matches!(nested, Value::Array(_) | Value::Object(_)) {
                    continue;
                }
                if let Some(command) = find_first_command(nested, seen, false) {
                    return Some(command);
                }
            }
            None
        }
        _ => None,
    }
}

fn push_unique_path(paths: &mut Vec<String>, value: &str) {
    let normalized = normalize_inline_text(value);
    if normalized.is_empty() || paths.contains(&normalized) {
        return;
    }
    paths.push(normalized);
}

fn extract_paths_from_candidate(value: &Value, paths: &mut Vec<String>, seen: &mut Seen) {
    if paths.len() >= MAX_PERMISSION_FILE_PATHS {
        return;
    }
    match value {
        Value::String(text) => push_unique_path(paths, text),
        Value::Array(items) => {
            if !visit(seen, value) {
                return;
            }
            for item in items {
                extract_paths_from_candidate(item, paths, seen);
                if paths.len() >= MAX_PERMISSION_FILE_PATHS {
                    return;
                }
            }
        }
        Value::Object(record) => {
            if !visit(seen, value) {
                return;
            }
            if let Some(Value::String(path)) = record.get("path") {
                push_unique_path(paths, path);
                if paths.len() >= MAX_PERMISSION_FILE_PATHS {
                    return;
                }
            }
            for (_, nested) in js_entries(record) {
                extract_paths_from_candidate(nested, paths, seen);
                if paths.len() >= MAX_PERMISSION_FILE_PATHS {
                    return;
                }
            }
        }
        _ => {}
    }
}

fn collect_file_paths(value: &Value, paths: &mut Vec<String>, seen: &mut Seen) {
    if paths.len() >= MAX_PERMISSION_FILE_PATHS {
        return;
    }
    match value {
        Value::Array(items) => {
            if !visit(seen, value) {
                return;
            }
            for item in items {
                collect_file_paths(item, paths, seen);
                if paths.len() >= MAX_PERMISSION_FILE_PATHS {
                    return;
                }
            }
        }
        Value::Object(record) => {
            if !visit(seen, value) {
                return;
            }
            for (key, candidate) in js_entries(record) {
                let normalized_key = key.to_lowercase();
                if IGNORED_DIRECTORY_KEYS.contains(&normalized_key.as_str()) {
                    continue;
                }
                if FILE_PATH_KEYS.contains(&normalized_key.as_str()) {
                    extract_paths_from_candidate(candidate, paths, seen);
                    if paths.len() >= MAX_PERMISSION_FILE_PATHS {
                        return;
                    }
                    continue;
                }
                if !matches!(candidate, Value::Array(_) | Value::Object(_)) {
                    continue;
                }
                collect_file_paths(candidate, paths, seen);
                if paths.len() >= MAX_PERMISSION_FILE_PATHS {
                    return;
                }
            }
        }
        _ => {}
    }
}

fn collect_file_changes(
    value: &Value,
    changes: &mut Vec<PermissionRequestFileChange>,
    seen: &mut Seen,
) {
    match value {
        Value::Array(items) => {
            if !visit(seen, value) {
                return;
            }
            for item in items {
                collect_file_changes(item, changes, seen);
            }
        }
        Value::Object(record) => {
            if !visit(seen, value) {
                return;
            }
            if let Some(Value::Object(file_changes)) = record.get("changes") {
                for (path, change) in js_entries(file_changes) {
                    let Value::Object(change) = change else {
                        continue;
                    };
                    let change_type = match change.get("type").and_then(Value::as_str) {
                        Some("add") => PermissionRequestFileChangeType::Add,
                        Some("update") => PermissionRequestFileChangeType::Update,
                        _ => continue,
                    };
                    if changes
                        .iter()
                        .any(|item| item.path == *path && item.change_type == change_type)
                    {
                        continue;
                    }
                    changes.push(PermissionRequestFileChange {
                        path: path.clone(),
                        change_type,
                    });
                }
            }
            for (_, nested) in js_entries(record) {
                if !matches!(nested, Value::Array(_) | Value::Object(_)) {
                    continue;
                }
                collect_file_changes(nested, changes, seen);
            }
        }
        _ => {}
    }
}

/// `Pick<ZCodePermissionRequest, "title" | "description" | "kind" | "raw">`.
#[derive(Debug, Clone, Copy)]
pub struct PermissionRequestPreviewInput<'a> {
    /// The title.
    pub title: Option<&'a str>,
    /// The description.
    pub description: &'a str,
    /// The kind.
    pub kind: &'a str,
    /// The raw payload (`Value::Null` for `undefined`).
    pub raw: &'a Value,
}

impl<'a> From<&'a ZCodePermissionRequest> for PermissionRequestPreviewInput<'a> {
    fn from(request: &'a ZCodePermissionRequest) -> Self {
        Self {
            title: request.title.as_deref(),
            description: &request.description,
            kind: &request.kind,
            raw: &request.raw,
        }
    }
}

/// The preview of a permission request.
pub fn get_permission_request_preview(
    request: PermissionRequestPreviewInput<'_>,
) -> PermissionRequestPreview {
    let raw_source = request.raw;
    let mut file_paths: Vec<String> = Vec::new();
    collect_file_paths(raw_source, &mut file_paths, &mut Seen::new());
    // `request.title ?? request.description ?? request.kind`: description is a required string.
    let title = normalize_inline_text(request.title.unwrap_or(request.description));
    let title = if title.is_empty() {
        "permission".to_owned()
    } else {
        title
    };
    let command = find_first_command(
        read_permission_input_source(raw_source),
        &mut Seen::new(),
        true,
    );
    let mut file_changes: Vec<PermissionRequestFileChange> = Vec::new();
    collect_file_changes(raw_source, &mut file_changes, &mut Seen::new());
    let file_change = match file_changes.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    };
    let scope = if command.is_some() {
        PermissionRequestScope::Command
    } else if !file_paths.is_empty() {
        PermissionRequestScope::File
    } else {
        PermissionRequestScope::Generic
    };
    PermissionRequestPreview {
        title,
        command,
        file_paths,
        scope,
        file_change,
        file_changes,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn preview(title: Option<&str>, raw: &Value) -> Value {
        serde_json::to_value(get_permission_request_preview(
            PermissionRequestPreviewInput {
                title,
                description: "desc",
                kind: "edit",
                raw,
            },
        ))
        .expect("serializes")
    }

    // Pinned by lanes/q1/pin_permission_preview.ts.
    #[test]
    fn commands_with_arguments() {
        assert_eq!(
            preview(
                Some("  Run \n  bash  "),
                &json!({"rawInput": {"command": " ls\r\n-la ",
                "args": ["-x", 3, true, null, " "]}, "cwd": "/w"})
            ),
            json!({"title": "Run bash", "command": "ls\n-la -x 3 true", "filePaths": [],
                "scope": "command", "fileChange": null, "fileChanges": []})
        );
        assert_eq!(
            preview(None, &json!({"input": "echo hi"})),
            json!({"title": "desc", "command": "echo hi", "filePaths": [], "scope": "command",
                "fileChange": null, "fileChanges": []})
        );
    }

    #[test]
    fn file_paths_and_changes() {
        let raw = json!({"toolCall": {"input": {"file_path": "/w/a.ts", "edits": [
            {"path": "/w/b.ts"}]}}, "changes": {"/w/a.ts": {"type": "update"},
            "/w/c.ts": {"type": "delete"}}, "directory": "/ignored"});
        assert_eq!(
            preview(Some(""), &raw),
            json!({"title": "permission", "command": null,
                "filePaths": ["/w/a.ts", "/w/b.ts"], "scope": "file",
                "fileChange": {"path": "/w/a.ts", "type": "update"},
                "fileChanges": [{"path": "/w/a.ts", "type": "update"}]})
        );
        let many = json!({"paths": ["1", "2", "3", "4", "5", "6", "7"]});
        assert_eq!(
            preview(None, &many)["filePaths"],
            json!(["1", "2", "3", "4", "5", "6"])
        );
        assert_eq!(preview(None, &Value::Null)["scope"], json!("generic"));
    }
}
