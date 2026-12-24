//! Port of `apps/zcode-cli/packages/adapters/src/commands/index.ts` (409 lines): custom slash
//! commands from Markdown files (`<root>/**/*.md`, the path below the root is the name, `/`
//! becomes `:`), with a flat YAML frontmatter.
//!
//! Differences: blocking (`std::fs`); `signal.aborted` is `cancel.is_cancelled()`, answered
//! with the original's `Error` (`Custom command operation cancelled`). A file system error's
//! diagnostic message is the operating system's text, not node's (`EACCES: ...`). The
//! directory listing order is the operating system's, as node's `readdir`. String lengths and
//! cuts count UTF-16 units, `trim` and `\s` are JavaScript's (U+FEFF included).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use zc_contracts::commands::index::{
    CustomCommandContent, CustomCommandDiagnostic, CustomCommandDiagnosticCode,
    CustomCommandDiagnosticSeverity, CustomCommandDiscoverRequest, CustomCommandLoadOutcome,
    CustomCommandLoadRequest, CustomCommandMetadata, CustomCommandOperationOptions,
    CustomCommandPort, CustomCommandRoot,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_json::number::is_js_whitespace;
use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_rt::CancelToken;

use super::roots::{CustomCommandRootResolutionOptions, resolve_default_custom_command_roots};
use crate::context::index::resolve;

const COMMAND_EXTENSION: &str = ".md";
const DEFAULT_MAX_COMMAND_BYTES: i64 = 100_000;
const MAX_DESCRIPTION_LENGTH: usize = 1024;
const MAX_SCAN_DEPTH: usize = 12;
const SAFE_FRONTMATTER_KEYS: [&str; 6] = [
    "allowed-tools",
    "argument-hint",
    "description",
    "disable-noninteractive",
    "model",
    "skills",
];

/// `NodeCustomCommandAdapterOptions`: the root resolution options plus the disabled command
/// files (absolute `.md` paths from `command.<path>.enable=false` of config.json), which are
/// dropped during discovery so that discover, load and inspect agree.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeCustomCommandAdapterOptions {
    pub roots: CustomCommandRootResolutionOptions,
    pub disabled_paths: Option<Vec<String>>,
}

/// `NodeCustomCommandAdapter`.
#[derive(Debug, Clone)]
pub struct NodeCustomCommandAdapter {
    options: NodeCustomCommandAdapterOptions,
    disabled_paths: HashSet<PathBuf>,
}

/// `{ keys, values }` of the flat frontmatter.
#[derive(Debug, Default)]
struct Frontmatter {
    keys: Vec<String>,
    values: HashMap<String, String>,
}

impl NodeCustomCommandAdapter {
    /// `new NodeCustomCommandAdapter(options)`.
    pub fn new(options: NodeCustomCommandAdapterOptions) -> NodeCustomCommandAdapter {
        let disabled_paths = options
            .disabled_paths
            .iter()
            .flatten()
            .map(resolve)
            .collect();
        NodeCustomCommandAdapter {
            options,
            disabled_paths,
        }
    }

    /// `commandFilesUnderRoot`.
    fn command_files_under_root(
        &self,
        root: &CustomCommandRoot,
        diagnostics: &mut Vec<CustomCommandDiagnostic>,
    ) -> Vec<PathBuf> {
        match std::fs::metadata(&root.path) {
            Ok(info) if !info.is_dir() => Vec::new(),
            Ok(_) => scan_markdown_files(Path::new(&root.path), diagnostics, 0),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                diagnostics.push(diagnostic(
                    CustomCommandDiagnosticCode::CustomCommandScanFailed,
                    CustomCommandDiagnosticSeverity::Warning,
                    error.to_string(),
                    Some(root.path.clone()),
                    None,
                ));
                Vec::new()
            }
        }
    }

    /// `parseCommand`.
    fn parse_command(
        &self,
        path: &Path,
        root: &CustomCommandRoot,
        diagnostics: &mut Vec<CustomCommandDiagnostic>,
    ) -> Option<CustomCommandMetadata> {
        let path_text = path.display().to_string();
        let raw_content = match std::fs::read(path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                diagnostics.push(diagnostic(
                    CustomCommandDiagnosticCode::CustomCommandReadFailed,
                    CustomCommandDiagnosticSeverity::Warning,
                    error.to_string(),
                    Some(path_text),
                    None,
                ));
                return None;
            }
        };

        let name = command_name_from_path(path, Path::new(&root.path));
        if !is_command_name(&name) {
            diagnostics.push(diagnostic(
                CustomCommandDiagnosticCode::CustomCommandInvalidName,
                CustomCommandDiagnosticSeverity::Error,
                format!("Invalid custom command name: {name}"),
                Some(path_text),
                Some(name),
            ));
            return None;
        }

        let parsed = match extract_frontmatter(&raw_content) {
            Some(frontmatter) => parse_flat_yaml(&frontmatter, path, diagnostics),
            None => Frontmatter::default(),
        };
        let body = js_trim(&strip_frontmatter(&raw_content)).to_string();
        let description = parse_scalar(parsed.values.get("description").map(String::as_str))
            .or_else(|| extract_description(&body));
        let description = match description {
            Some(description) if !description.is_empty() => description,
            _ => {
                diagnostics.push(diagnostic(
                    CustomCommandDiagnosticCode::CustomCommandInvalidFrontmatter,
                    CustomCommandDiagnosticSeverity::Error,
                    format!(
                        "Custom command must include a description or non-empty body: {path_text}"
                    ),
                    Some(path_text),
                    Some(name),
                ));
                return None;
            }
        };

        for key in &parsed.keys {
            if SAFE_FRONTMATTER_KEYS.contains(&key.as_str()) {
                continue;
            }
            diagnostics.push(diagnostic(
                CustomCommandDiagnosticCode::CustomCommandUnknownFrontmatter,
                CustomCommandDiagnosticSeverity::Warning,
                format!("Unknown custom command frontmatter key: {key}"),
                Some(path_text.clone()),
                Some(name.clone()),
            ));
        }

        let value = |key: &str| parsed.values.get(key).map(String::as_str);
        Some(CustomCommandMetadata {
            allowed_tools: parse_list(value("allowed-tools")),
            argument_hint: parse_scalar(value("argument-hint")),
            description: truncate(&description, MAX_DESCRIPTION_LENGTH),
            disable_non_interactive: parse_boolean(value("disable-noninteractive")),
            frontmatter_keys: parsed.keys.clone(),
            model: parse_scalar(value("model")),
            name: match root.namespace.as_deref() {
                Some(namespace) if !namespace.is_empty() => {
                    format!("{}/{name}", namespace.to_lowercase())
                }
                _ => name,
            },
            path: path_text,
            plugin: root.plugin.clone(),
            root_path: root.path.clone(),
            scope: root.scope,
            skills: parse_list(value("skills")),
            source: root.source,
        })
    }
}

impl CustomCommandPort for NodeCustomCommandAdapter {
    /// `discoverCommands`: every command of every root, lowest priority number first; the first
    /// command of a name wins, later ones are `custom_command_duplicate_name` warnings.
    fn discover_commands(
        &self,
        request: &CustomCommandDiscoverRequest,
        _options: &CustomCommandOperationOptions,
        cancel: &CancelToken,
    ) -> Result<CustomCommandLoadOutcome, PortError> {
        throw_if_aborted(cancel)?;

        let working_directory = resolve(&request.working_directory).display().to_string();
        let mut roots = match &request.roots {
            Some(roots) => roots.clone(),
            None => resolve_default_custom_command_roots(&working_directory, &self.options.roots),
        };
        roots.sort_by_key(|root| root.priority);
        let mut diagnostics = Vec::new();
        let mut selected: Vec<CustomCommandMetadata> = Vec::new();
        let mut total_discovered = 0;

        for root in &roots {
            throw_if_aborted(cancel)?;
            let command_paths = self.command_files_under_root(root, &mut diagnostics);
            for path in command_paths {
                throw_if_aborted(cancel)?;
                let Some(parsed) = self.parse_command(&path, root, &mut diagnostics) else {
                    continue;
                };
                // A command on the config's disabled list never becomes available.
                if self.disabled_paths.contains(&resolve(&parsed.path)) {
                    continue;
                }
                total_discovered += 1;
                if selected.iter().any(|command| command.name == parsed.name) {
                    diagnostics.push(diagnostic(
                        CustomCommandDiagnosticCode::CustomCommandDuplicateName,
                        CustomCommandDiagnosticSeverity::Warning,
                        format!("Duplicate custom command ignored: {}", parsed.name),
                        Some(path.display().to_string()),
                        Some(parsed.name),
                    ));
                    continue;
                }
                selected.push(parsed);
            }
        }

        selected.sort_by(|a, b| compare_names(&a.name, &b.name));
        Ok(CustomCommandLoadOutcome {
            commands: selected,
            diagnostics,
            total_discovered,
        })
    }

    /// `loadCommand`: the command's body without its frontmatter, at most `max_bytes` (100,000)
    /// bytes read.
    fn load_command(
        &self,
        request: &CustomCommandLoadRequest,
        options: &CustomCommandOperationOptions,
        cancel: &CancelToken,
    ) -> Result<CustomCommandContent, PortError> {
        throw_if_aborted(cancel)?;

        let outcome = self.discover_commands(
            &CustomCommandDiscoverRequest {
                roots: request.roots.clone(),
                trace: None,
                working_directory: request.working_directory.clone(),
            },
            options,
            cancel,
        )?;
        let normalized_name = normalize_command_name(&request.name);
        let metadata = outcome
            .commands
            .into_iter()
            .find(|command| command.name == normalized_name)
            .ok_or_else(|| {
                PortError::failed(format!("Custom command not found: {}", request.name))
            })?;

        let max_bytes = request.max_bytes.unwrap_or(DEFAULT_MAX_COMMAND_BYTES);
        let size = std::fs::metadata(&metadata.path)
            .map_err(|error| PortError::failed(error.to_string()))?
            .len();
        let size_bytes = i64::try_from(size).unwrap_or(i64::MAX);
        let truncated = size_bytes > max_bytes;
        let buffer = if truncated {
            read_first_bytes(Path::new(&metadata.path), max_bytes)
        } else {
            std::fs::read(&metadata.path)
        }
        .map_err(|error| PortError::failed(error.to_string()))?;

        Ok(CustomCommandContent {
            bytes_read: i64::try_from(buffer.len()).unwrap_or(i64::MAX),
            content: js_trim(&strip_frontmatter(&String::from_utf8_lossy(&buffer))).to_string(),
            metadata,
            size_bytes,
            truncated,
        })
    }
}

/// `createNodeCustomCommandAdapter`.
pub fn create_node_custom_command_adapter(
    options: NodeCustomCommandAdapterOptions,
) -> NodeCustomCommandAdapter {
    NodeCustomCommandAdapter::new(options)
}

fn diagnostic(
    code: CustomCommandDiagnosticCode,
    severity: CustomCommandDiagnosticSeverity,
    message: String,
    path: Option<String>,
    command_name: Option<String>,
) -> CustomCommandDiagnostic {
    CustomCommandDiagnostic {
        code,
        severity,
        message,
        path,
        command_name,
    }
}

/// `scanMarkdownFiles`: the `.md` files (any case) below `directory`, at most 12 levels deep;
/// symbolic links are followed, a dangling one is skipped.
fn scan_markdown_files(
    directory: &Path,
    diagnostics: &mut Vec<CustomCommandDiagnostic>,
    depth: usize,
) -> Vec<PathBuf> {
    if depth > MAX_SCAN_DEPTH {
        return Vec::new();
    }
    let entries = match std::fs::read_dir(directory)
        .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
    {
        Ok(entries) => entries,
        Err(error) => {
            diagnostics.push(diagnostic(
                CustomCommandDiagnosticCode::CustomCommandScanFailed,
                CustomCommandDiagnosticSeverity::Warning,
                error.to_string(),
                Some(directory.display().to_string()),
                None,
            ));
            return Vec::new();
        }
    };
    // node's readdir gives the names sorted by their bytes.
    let mut entries = entries;
    entries.sort_by_key(|entry| entry.file_name());
    let mut results = Vec::new();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = resolve(directory.join(&name));
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let (mut is_directory, mut is_file) = (kind.is_dir(), kind.is_file());
        if kind.is_symlink() {
            // A dangling link or one without permission: skip it, scan the rest.
            let Ok(target) = std::fs::metadata(&path) else {
                continue;
            };
            is_directory = target.is_dir();
            is_file = target.is_file();
        }
        if is_directory {
            results.extend(scan_markdown_files(&path, diagnostics, depth + 1));
        } else if is_file && name.to_lowercase().ends_with(COMMAND_EXTENSION) {
            results.push(path);
        }
    }
    results
}

/// `commandNameFromPath`: the path below the root without the extension, `/` as `:`.
fn command_name_from_path(path: &Path, root_path: &Path) -> String {
    let relative_path = relative(&resolve(root_path), &resolve(path));
    let units = zc_json::utf16::len(&relative_path) as i64;
    let without_extension = zc_json::utf16::slice(
        &relative_path,
        0,
        units - zc_json::utf16::len(COMMAND_EXTENSION) as i64,
    );
    let joined = without_extension
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(":");
    let joined = if without_extension.starts_with(['\\', '/']) {
        format!(":{joined}")
    } else {
        joined
    };
    normalize_command_name(&joined)
}

/// node's `path.relative` of two resolved paths.
fn relative(from: &Path, to: &Path) -> String {
    let from: Vec<Component> = from.components().collect();
    let to: Vec<Component> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_string(); from.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// `normalizeCommandName`: trimmed, leading slashes dropped, lowercase.
fn normalize_command_name(name: &str) -> String {
    js_trim(name).trim_start_matches('/').to_lowercase()
}

/// `COMMAND_NAME_PATTERN`: `^[a-z0-9][a-z0-9_:-]{0,63}$`.
fn is_command_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..].iter().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b':' | b'-')
        })
}

/// `content.split(/\r?\n/)`.
fn split_lines(content: &str) -> Vec<&str> {
    content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

/// `extractFrontmatter`: the lines between a first `---` line and the next one.
fn extract_frontmatter(content: &str) -> Option<String> {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !normalized.starts_with("---") {
        return None;
    }
    let lines = split_lines(normalized);
    if js_trim(lines[0]) != "---" {
        return None;
    }
    let end_index = lines
        .iter()
        .enumerate()
        .position(|(index, line)| index > 0 && js_trim(line) == "---")?;
    Some(lines[1..end_index].join("\n"))
}

/// `stripFrontmatter`: the lines after the frontmatter; the content unchanged without one.
fn strip_frontmatter(content: &str) -> String {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !normalized.starts_with("---") {
        return content.to_string();
    }
    let lines = split_lines(normalized);
    match lines
        .iter()
        .enumerate()
        .position(|(index, line)| index > 0 && js_trim(line) == "---")
    {
        Some(end_index) => lines[end_index + 1..].join("\n"),
        None => content.to_string(),
    }
}

/// `parseFlatYaml`: top-level `key: value` lines; comments, blank and indented lines are
/// skipped, a line without a key is a warning.
fn parse_flat_yaml(
    frontmatter: &str,
    path: &Path,
    diagnostics: &mut Vec<CustomCommandDiagnostic>,
) -> Frontmatter {
    let mut parsed = Frontmatter::default();
    for (index, line) in split_lines(frontmatter).into_iter().enumerate() {
        let trimmed = js_trim(line);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if line.starts_with(is_js_whitespace) {
            continue;
        }
        let separator = line.find(':').unwrap_or(0);
        if separator == 0 {
            let base_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            diagnostics.push(diagnostic(
                CustomCommandDiagnosticCode::CustomCommandInvalidFrontmatter,
                CustomCommandDiagnosticSeverity::Warning,
                format!("Invalid frontmatter line {} in {base_name}", index + 1),
                Some(path.display().to_string()),
                None,
            ));
            continue;
        }
        let key = js_trim(&line[..separator]).to_string();
        parsed.keys.push(key.clone());
        parsed
            .values
            .insert(key, js_trim(&line[separator + 1..]).to_string());
    }
    parsed
}

/// `parseScalar`: trimmed, one pair of surrounding quotes removed; `None` when empty.
fn parse_scalar(value: Option<&str>) -> Option<String> {
    let trimmed = js_trim(value?);
    if trimmed.is_empty() {
        return None;
    }
    let quoted = |q: char| trimmed.starts_with(q) && trimmed.ends_with(q);
    if quoted('"') || quoted('\'') {
        let units = zc_json::utf16::len(trimmed) as i64;
        return Some(js_trim(&zc_json::utf16::slice(trimmed, 1, units - 1)).to_string());
    }
    Some(trimmed.to_string())
}

/// `parseBoolean`: `true` or `yes`, any case.
fn parse_boolean(value: Option<&str>) -> bool {
    matches!(
        parse_scalar(value).map(|s| s.to_lowercase()).as_deref(),
        Some("true" | "yes")
    )
}

/// `parseList`: `a, b` or `[a, b]`.
fn parse_list(value: Option<&str>) -> Vec<String> {
    let Some(scalar) = parse_scalar(value).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let without_open = scalar.strip_prefix('[').unwrap_or(&scalar);
    let without_brackets = without_open.strip_suffix(']').unwrap_or(without_open);
    without_brackets
        .split(',')
        .map(js_trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// `extractDescription`: the first non-empty body line without heading or list markers.
fn extract_description(body: &str) -> Option<String> {
    split_lines(body)
        .into_iter()
        .map(|candidate| {
            let no_heading = strip_heading_marker(candidate);
            let no_bullet = strip_bullet_marker(no_heading);
            js_trim(no_bullet).to_string()
        })
        .find(|line| !line.is_empty())
        .map(|line| truncate(&line, MAX_DESCRIPTION_LENGTH))
}

/// `.replace(/^#+\s*/, "")`.
fn strip_heading_marker(line: &str) -> &str {
    let rest = line.trim_start_matches('#');
    if rest.len() == line.len() {
        return line;
    }
    rest.trim_start_matches(is_js_whitespace)
}

/// `.replace(/^[-*]\s*/, "")`.
fn strip_bullet_marker(line: &str) -> &str {
    match line.strip_prefix(['-', '*']) {
        Some(rest) => rest.trim_start_matches(is_js_whitespace),
        None => line,
    }
}

/// `truncate`: at most `max_length` UTF-16 units.
fn truncate(value: &str, max_length: usize) -> String {
    if zc_json::utf16::len(value) > max_length {
        zc_json::utf16::slice(value, 0, max_length as i64)
    } else {
        value.to_string()
    }
}

/// `readFirstBytes`.
fn read_first_bytes(path: &Path, max_bytes: i64) -> std::io::Result<Vec<u8>> {
    let limit = u64::try_from(max_bytes.max(0)).unwrap_or(0);
    let mut buffer = Vec::new();
    std::fs::File::open(path)?
        .take(limit)
        .read_to_end(&mut buffer)?;
    Ok(buffer)
}

/// `throwIfAborted`.
fn throw_if_aborted(cancel: &CancelToken) -> Result<(), PortError> {
    if cancel.is_cancelled() {
        return Err(PortError::failed("Custom command operation cancelled"));
    }
    Ok(())
}

/// JavaScript's `String.prototype.trim`.
fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

/// `a.localeCompare(b)`; the workflow store uses it for ISO timestamps and definition ids.
pub(crate) fn compare_names(a: &str, b: &str) -> Ordering {
    locale_compare(a, b, CompareOptions::default())
}

/// The pairs of texts of lanes/t23/locale_compare_probe.out, each with the sign that real node's
/// `left.localeCompare(right)` gives: the judge of the places of this crate that order names.
#[cfg(test)]
pub(crate) mod node_rows {
    use std::cmp::Ordering;

    use serde_json::Value;

    /// Asks `compare` about each pair whose texts `reach` both lets through, in both directions.
    /// Fails with the number of pairs it answers otherwise than node and the first five of them;
    /// gives the number of pairs asked.
    pub(crate) fn judge(
        reach: impl Fn(&str) -> bool,
        compare: impl Fn(&str, &str) -> Ordering,
    ) -> usize {
        let mut asked = 0;
        let mut wrong = Vec::new();
        let record = include_str!("../../../../lanes/t23/locale_compare_probe.out");
        for (number, line) in record.lines().enumerate() {
            let row: Value = serde_json::from_str(line).expect("a row of the record");
            if row["kind"] != "pair" {
                continue;
            }
            let text = |key: &str| row[key].as_str().expect("a text");
            let (left, right) = (text("left"), text("right"));
            if !reach(left) || !reach(right) {
                continue;
            }
            asked += 1;
            // The fourth sign is that of the call without options.
            let node = row["signs"][3].as_i64().expect("a sign").cmp(&0);
            let (there, back) = (compare(left, right), compare(right, left));
            if there != node || back != node.reverse() {
                let set = &row["set"];
                wrong.push(format!("line {} {set}: {there:?}, {back:?}", number + 1));
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(
            wrong.is_empty(),
            "{} of {asked} pairs differ from node: {first:?}",
            wrong.len()
        );
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value, json};

    /// A command's name is made of names of files: every character but U+0000.
    #[test]
    fn names_stand_in_the_order_of_node() {
        let asked = node_rows::judge(|name| !name.contains('\0'), compare_names);
        assert_eq!(asked, 2101);
    }

    const PROBE: &str = include_str!("../../../../lanes/t20/commands_probe.out");

    fn scratch() -> PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("commands-{}", std::process::id()))
    }

    /// The probe's tree, file for file.
    fn files() -> Vec<(&'static str, String)> {
        vec![
            (
                "home/.polybius/commands/hello.md",
                "---\ndescription: \"Say hello\"\nallowed-tools: [Read, Bash, ]\nmodel: fast\n\
                 argument-hint: <name>\ndisable-noninteractive: Yes\nskills: a,b\ncolor: red\n  \
                 indented: skipped\n# comment\nnot a pair\n---\n\nHello $ARGUMENTS\n"
                    .to_string(),
            ),
            ("home/.agents/commands/hello.md", "Duplicate hello\n".into()),
            (
                "home/.agents/commands/agent-only.md",
                "\u{feff}# Agent only heading\nbody\n".into(),
            ),
            ("proj/.git/HEAD", "ref: refs/heads/main\n".into()),
            (
                "proj/.zcode/commands/git/commit.md",
                "## - Commit the work\n\nMore text\n".into(),
            ),
            ("proj/.zcode/commands/Bad Name.md", "bad\n".into()),
            (
                "proj/.zcode/commands/empty.md",
                "---\ndescription: ''\n---\n".into(),
            ),
            (
                "proj/.zcode/commands/blank.md",
                "---\nmodel: x\n---\n   \n\n".into(),
            ),
            (
                "proj/.zcode/commands/UPPER.MD",
                "Upper case extension\n".into(),
            ),
            ("proj/.zcode/commands/notes.txt", "not a command\n".into()),
            (
                "proj/.agents/commands/quoted.md",
                "---\ndescription: ' quoted '\n---\nbody\n".into(),
            ),
            ("proj/.agents/commands/disabled.md", "Disabled one\n".into()),
            (
                "proj/pkg/.zcode/commands/deep.md",
                "* Deep command\n".into(),
            ),
            (
                "proj/pkg/.zcode/commands/long.md",
                format!("{}\n", "x".repeat(1100)),
            ),
            (
                "other/.zcode/commands/tool.md",
                "---\ndescription: Other tool\n---\nTool body text that is long enough\n".into(),
            ),
            (
                "shared/linked.md",
                "Linked through a directory link\n".into(),
            ),
        ]
    }

    /// The probe's `clean`: the root as `<root>`, a run of 100 or more `x` as `x*<count>`.
    fn clean(root: &str, text: &str) -> String {
        let text = text.replace(root, "<root>");
        let mut out = String::new();
        let mut run = 0;
        let flush = |out: &mut String, run: &mut usize| {
            if *run >= 100 {
                out.push_str(&format!("x*{run}"));
            } else {
                out.push_str(&"x".repeat(*run));
            }
            *run = 0;
        };
        for c in text.chars() {
            if c == 'x' {
                run += 1;
                continue;
            }
            flush(&mut out, &mut run);
            out.push(c);
        }
        flush(&mut out, &mut run);
        out
    }

    /// A root in the original's key order: path, scope, source, priority, namespace.
    fn root_json(root: &CustomCommandRoot) -> String {
        let mut map = Map::new();
        map.insert("path".into(), json!(root.path));
        map.insert("scope".into(), json!(root.scope.as_str()));
        map.insert("source".into(), json!(root.source.as_str()));
        map.insert("priority".into(), json!(root.priority));
        if let Some(namespace) = &root.namespace {
            map.insert("namespace".into(), json!(namespace));
        }
        zc_json::stringify::to_string(&Value::Object(map))
    }

    #[test]
    fn discovery_and_loading_equal_the_original() {
        let base = scratch();
        let root_text = base.display().to_string();
        for (path, content) in files() {
            let full = base.join(with_data_root(path));
            std::fs::create_dir_all(full.parent().expect("a parent")).expect("mkdir");
            std::fs::write(full, content).expect("write");
        }
        std::os::unix::fs::symlink(
            base.join("shared"),
            base.join("proj/.agents/commands/shared"),
        )
        .expect("a directory link");
        std::os::unix::fs::symlink(
            base.join("missing"),
            base.join("proj/.agents/commands/dangling.md"),
        )
        .expect("a dangling link");
        let at = |p: &str| base.join(p).display().to_string();
        let options = NodeCustomCommandAdapterOptions {
            roots: CustomCommandRootResolutionOptions {
                home_directory: Some(at("home")),
                additional_directories: Some(vec![at("other"), at("proj/pkg"), at("other")]),
                extra_roots: Some(vec!["~/extra".into(), "rel/extra".into()]),
                ..CustomCommandRootResolutionOptions::default()
            },
            disabled_paths: Some(vec![at("proj/.agents/commands/disabled.md")]),
        };
        let cwd = at("proj/pkg");
        let mut lines = Vec::new();

        for root in resolve_default_custom_command_roots(&cwd, &options.roots) {
            assert!(
                root.path.starts_with(&root_text),
                "{} is in the scratch root",
                root.path
            );
            lines.push(format!("root\t{}", clean(&root_text, &root_json(&root))));
        }

        let adapter = create_node_custom_command_adapter(options);
        let cancel = CancelToken::new();
        let opts = CustomCommandOperationOptions::default();
        let outcome = adapter
            .discover_commands(
                &CustomCommandDiscoverRequest {
                    roots: None,
                    trace: None,
                    working_directory: cwd.clone(),
                },
                &opts,
                &cancel,
            )
            .expect("discovery");
        for command in &outcome.commands {
            let json = zc_json::stringify::to_string(&serde_json::to_value(command).unwrap());
            lines.push(format!("command\t{}", clean(&root_text, &json)));
        }
        let mut diagnostics: Vec<String> = outcome
            .diagnostics
            .iter()
            .map(|d| {
                let json = zc_json::stringify::to_string(&serde_json::to_value(d).unwrap());
                clean(&root_text, &json)
            })
            .collect();
        diagnostics.sort();
        lines.extend(diagnostics.into_iter().map(|d| format!("diagnostic\t{d}")));
        lines.push(format!("total\t{}", outcome.total_discovered));

        let loads: [(&str, Option<i64>); 5] = [
            ("hello", None),
            ("/GIT:COMMIT", Some(10)),
            ("agent-only", None),
            ("nope", None),
            ("other/tool", Some(0)),
        ];
        for (name, max_bytes) in loads {
            let request = CustomCommandLoadRequest {
                max_bytes,
                name: name.into(),
                roots: None,
                trace: None,
                working_directory: cwd.clone(),
            };
            let line = match adapter.load_command(&request, &opts, &cancel) {
                Ok(content) => {
                    let json = json!({
                        "name": content.metadata.name,
                        "bytesRead": content.bytes_read,
                        "content": content.content,
                        "sizeBytes": content.size_bytes,
                        "truncated": content.truncated,
                    });
                    clean(&root_text, &zc_json::stringify::to_string(&json))
                }
                Err(PortError::Failed { message, .. }) => format!("error {message}"),
                Err(other) => format!("error {other:?}"),
            };
            lines.push(format!("load\t{name}\t{line}"));
        }

        let rows: Vec<String> = PROBE.lines().map(with_data_root).collect();
        assert_eq!(lines, rows);
    }

    /// The original's `.zcodium` in a probe row or tree path, as the port's data root name
    /// (ruling R-ROOT-1); the fixture keeps the original's text.
    fn with_data_root(text: &str) -> String {
        zc_shared::data_root::port_names(text)
    }

    #[test]
    fn a_cancelled_token_answers_the_original_error() {
        let cancel = CancelToken::new();
        cancel.cancel(zc_rt::CancelReason::User);
        let result = create_node_custom_command_adapter(NodeCustomCommandAdapterOptions::default())
            .discover_commands(
                &CustomCommandDiscoverRequest {
                    roots: Some(Vec::new()),
                    trace: None,
                    working_directory: "/".into(),
                },
                &CustomCommandOperationOptions::default(),
                &cancel,
            );
        assert!(matches!(
            result,
            Err(PortError::Failed { message, .. }) if message == "Custom command operation cancelled"
        ));
    }

    /// The rows of site `commands` of lanes/t23/listing_order_probe.out: which of two commands with
    /// one name wins, and the order of the diagnostics, follow node's sorted listing.
    #[test]
    fn the_order_of_a_listing_equals_the_original() {
        let base = scratch().with_extension("order");
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/listing_order_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row["site"] != "commands" {
                continue;
            }
            rows += 1;
            let root = base.join(row["case"].as_str().expect("a case"));
            for file in row["files"].as_array().expect("files") {
                let path = root.join(file[0].as_str().expect("a path"));
                std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
                std::fs::write(path, file[1].as_str().expect("a text")).expect("write");
            }
            let root_text = root.display().to_string();
            let commands_root: CustomCommandRoot = serde_json::from_value(json!({
                "path": format!("{root_text}/c"), "priority": 10, "scope": "project",
                "source": "zcode",
            }))
            .expect("a root");
            let outcome =
                create_node_custom_command_adapter(NodeCustomCommandAdapterOptions::default())
                    .discover_commands(
                        &CustomCommandDiscoverRequest {
                            roots: Some(vec![commands_root]),
                            trace: None,
                            working_directory: root_text.clone(),
                        },
                        &CustomCommandOperationOptions::default(),
                        &CancelToken::new(),
                    )
                    .expect("discovery");
            let commands: Vec<Value> = outcome
                .commands
                .iter()
                .map(|one| json!([one.name, one.description, one.path]))
                .collect();
            let diagnostics: Vec<Value> = outcome
                .diagnostics
                .iter()
                .map(|one| json!([one.code, one.command_name, one.path]))
                .collect();
            let answer = json!({
                "commands": commands, "diagnostics": diagnostics,
                "totalDiscovered": outcome.total_discovered,
            });
            assert_eq!(
                answer.to_string().replace(&root_text, "SCRATCH"),
                row["out"].to_string(),
                "{}",
                row["case"]
            );
        }
        assert_eq!(rows, 3);
        std::fs::remove_dir_all(&base).expect("the scratch directory is removed");
    }

    #[test]
    fn names_and_scalars() {
        assert!(is_command_name("a"));
        assert!(is_command_name(&"a".repeat(64)));
        assert!(!is_command_name(&"a".repeat(65)));
        assert!(!is_command_name("_a"));
        assert_eq!(parse_scalar(Some("\"")), Some(String::new()));
        assert_eq!(parse_list(Some("[a, , b]")), vec!["a", "b"]);
        assert_eq!(strip_heading_marker("## - x"), "- x");
        assert_eq!(compare_names("a_b", "a-b"), Ordering::Less);
        assert_eq!(compare_names("a:b", "a1"), Ordering::Less);
    }
}
