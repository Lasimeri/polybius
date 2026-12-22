//! Port of `apps/zcode-cli/packages/adapters/src/skills/index.ts`: the skill port of the adapters
//! ([`NodeSkillAdapter`]): discovery over the skill roots (`roots`), the frontmatter of each
//! `SKILL.md` (a flat YAML subset with folded and literal block scalars), the plugin alias of
//! plugin skills, disabled skill paths, and the load of one skill's body (frontmatter removed,
//! cut at a byte limit).
//!
//! Differences: the port is blocking (`cancel` is checked before each step); `localeCompare` of
//! skill names is the ICU root order of printable ASCII as the original's runtime printed it
//! (lanes/t3/skill_order_probe.ts: space, `_`, `-`, the other punctuation and symbols in ICU's
//! order, digits, letters without case first, lower case before upper case on a tie); a
//! character outside ASCII sorts after every ASCII one by code point (ICU would place `e` with
//! an accent beside `e`); the body is decoded as UTF-8 with replacement characters, as
//! `Buffer.toString("utf8")` does; a file error's message is the operating system's text
//! (`Permission denied (os error 13)`), not node's (`EACCES: permission denied, open '...'`).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

use serde_json::Value;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::skills::index::{
    SkillContent, SkillDiagnostic, SkillDiagnosticCode, SkillDiagnosticSeverity,
    SkillDiscoverRequest, SkillLoadOutcome, SkillLoadRequest, SkillMetadata, SkillOperationOptions,
    SkillPolicy, SkillPort, SkillRoot, SkillSource,
};
use zc_rt::CancelToken;

use crate::skills::roots::{
    SkillRootResolutionOptions, basename, dirname, join, resolve_default_skill_roots, resolve_path,
};
use crate::skills::scan::{ScanSkillFilesOptions, scan_skill_files_under_root};

const MAX_DESCRIPTION_LENGTH: usize = 1024;
const SAFE_FRONTMATTER_KEYS: [&str; 5] =
    ["name", "description", "when_to_use", "license", "metadata"];
const DEFAULT_MAX_SKILL_BYTES: i64 = 100_000;
const MAX_PLUGIN_MANIFEST_SEARCH_DEPTH: usize = 5;
const PLUGIN_MANIFEST_RELATIVE_PATHS: [&str; 4] = [
    ".zcode-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    ".codex-plugin/plugin.json",
    ".cursor-plugin/plugin.json",
];

/// The adapter's settings: the root options and the disabled `SKILL.md` paths (from the
/// configuration's `skill.<path>.enable = false`).
#[derive(Debug, Clone, Default)]
pub struct NodeSkillAdapterOptions {
    /// Where the roots come from.
    pub roots: SkillRootResolutionOptions,
    /// Disabled `SKILL.md` paths.
    pub disabled_paths: Vec<String>,
}

/// The skill port over the local file system.
pub struct NodeSkillAdapter {
    options: NodeSkillAdapterOptions,
    disabled_paths: Vec<String>,
    plugin_name_by_skill_root: Mutex<HashMap<String, Option<String>>>,
}

impl NodeSkillAdapter {
    /// An adapter with `options`.
    pub fn new(options: NodeSkillAdapterOptions) -> NodeSkillAdapter {
        let cwd = cwd();
        let disabled_paths = options
            .disabled_paths
            .iter()
            .flat_map(|path| {
                let resolved = resolve_path(&cwd, path);
                match fs::canonicalize(&resolved).map(|path| path.display().to_string()) {
                    Ok(canonical) if canonical != resolved => vec![resolved, canonical],
                    _ => vec![resolved],
                }
            })
            .collect();
        NodeSkillAdapter {
            options,
            disabled_paths,
            plugin_name_by_skill_root: Mutex::new(HashMap::new()),
        }
    }

    fn skill_files_under_root(
        &self,
        root: &SkillRoot,
        diagnostics: &mut Vec<SkillDiagnostic>,
    ) -> Vec<String> {
        match scan_skill_files_under_root(
            &root.path,
            ScanSkillFilesOptions {
                follow_symbolic_links: root.source != SkillSource::Plugin,
            },
        ) {
            Ok(files) => files,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                diagnostics.push(SkillDiagnostic {
                    code: SkillDiagnosticCode::SkillScanFailed,
                    severity: SkillDiagnosticSeverity::Warning,
                    message: error.to_string(),
                    path: Some(root.path.clone()),
                    skill_name: None,
                });
                Vec::new()
            }
        }
    }

    fn parse_skill(
        &self,
        path: &str,
        root: &SkillRoot,
        diagnostics: &mut Vec<SkillDiagnostic>,
    ) -> Option<SkillMetadata> {
        let raw_content = match fs::read(path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                diagnostics.push(SkillDiagnostic {
                    code: SkillDiagnosticCode::SkillReadFailed,
                    severity: SkillDiagnosticSeverity::Warning,
                    message: error.to_string(),
                    path: Some(path.to_string()),
                    skill_name: None,
                });
                return None;
            }
        };
        let frontmatter = extract_frontmatter(&raw_content);
        // A hand-written skill without frontmatter still loads under its directory's name.
        let (values, keys) = match &frontmatter {
            Some(frontmatter) => parse_flat_yaml(frontmatter, path, diagnostics),
            None => (Vec::new(), Vec::new()),
        };
        let value_of = |key: &str| {
            values
                .iter()
                .rev()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };
        // `parseScalar(name) ?? (frontmatter ? undefined : basename(dirname(path)))`, then
        // `!name` refuses an empty one too.
        let name = parse_scalar(value_of("name"))
            .or_else(|| frontmatter.is_none().then(|| basename(&dirname(path))))
            .filter(|name| !name.is_empty());
        let Some(name) = name else {
            diagnostics.push(SkillDiagnostic {
                code: SkillDiagnosticCode::SkillMissingName,
                severity: SkillDiagnosticSeverity::Error,
                message: format!("Skill frontmatter must include a name: {path}"),
                path: Some(path.to_string()),
                skill_name: None,
            });
            return None;
        };
        let raw_description = parse_scalar(value_of("description"));
        if raw_description.as_deref().is_none_or(str::is_empty) && frontmatter.is_some() {
            diagnostics.push(SkillDiagnostic {
                code: SkillDiagnosticCode::SkillMissingDescription,
                severity: SkillDiagnosticSeverity::Error,
                message: format!("Skill frontmatter must include a description: {path}"),
                path: Some(path.to_string()),
                skill_name: Some(name),
            });
            return None;
        }
        let description = raw_description.unwrap_or_default();
        if description.encode_utf16().count() > MAX_DESCRIPTION_LENGTH {
            diagnostics.push(SkillDiagnostic {
                code: SkillDiagnosticCode::SkillDescriptionTooLong,
                severity: SkillDiagnosticSeverity::Error,
                message: format!("Skill description is too long: {name}"),
                path: Some(path.to_string()),
                skill_name: Some(name),
            });
            return None;
        }
        let (plugin_id, plugin_name, plugin_qualified) =
            self.resolve_plugin_skill_alias(&name, root);
        // The root's namespace is spread after the plugin alias: its name wins.
        let qualified_name = root
            .namespace
            .as_ref()
            .filter(|namespace| !namespace.is_empty())
            .map(|namespace| format!("{namespace}/{name}"))
            .or(plugin_qualified);
        Some(SkillMetadata {
            when_to_use: parse_scalar(value_of("when_to_use")),
            plugin_name,
            plugin_id,
            qualified_name,
            path: path.to_string(),
            directory: dirname(path),
            root_path: root.path.clone(),
            scope: root.scope,
            source: root.source,
            safe_to_auto_load: keys
                .iter()
                .all(|key| SAFE_FRONTMATTER_KEYS.contains(&key.as_str())),
            frontmatter_keys: keys,
            policy: Some(SkillPolicy {
                allow_implicit_invocation: Some(true),
            }),
            name,
            description,
        })
    }

    fn is_disabled_skill_path(&self, path: &str) -> bool {
        let resolved = resolve_path(&cwd(), path);
        if self.disabled_paths.contains(&resolved) {
            return true;
        }
        // The configuration may name a link's real target while the scan sees the link path.
        let canonical = fs::canonicalize(&resolved)
            .map(|path| path.display().to_string())
            .unwrap_or(resolved);
        self.disabled_paths.contains(&canonical)
    }

    /// The plugin id, plugin name and `plugin:skill` name of a plugin skill.
    fn resolve_plugin_skill_alias(
        &self,
        skill_name: &str,
        root: &SkillRoot,
    ) -> (Option<String>, Option<String>, Option<String>) {
        if root.source != SkillSource::Plugin {
            return (None, None, None);
        }
        let Some(plugin_name) = self.resolve_plugin_name(&root.path) else {
            return (None, None, None);
        };
        (
            // `...(root.pluginId ? { pluginId } : {})`: an empty id is left out.
            root.plugin_id.clone().filter(|id| !id.is_empty()),
            Some(plugin_name.clone()),
            Some(format!("{plugin_name}:{skill_name}")),
        )
    }

    fn resolve_plugin_name(&self, skill_root_path: &str) -> Option<String> {
        let resolved = resolve_path(&cwd(), skill_root_path);
        let mut cache = self
            .plugin_name_by_skill_root
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache
            .entry(resolved.clone())
            .or_insert_with(|| read_plugin_name_for_skill_root(&resolved))
            .clone()
    }
}

/// `createNodeSkillAdapter`.
pub fn create_node_skill_adapter(options: NodeSkillAdapterOptions) -> NodeSkillAdapter {
    NodeSkillAdapter::new(options)
}

impl SkillPort for NodeSkillAdapter {
    fn discover_skills(
        &self,
        request: &SkillDiscoverRequest,
        _options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillLoadOutcome, PortError> {
        throw_if_aborted(cancel)?;
        let working_directory = resolve_path(&cwd(), &request.working_directory);
        let mut roots = request.roots.clone().unwrap_or_else(|| {
            resolve_default_skill_roots(&working_directory, &self.options.roots)
        });
        roots.sort_by_key(|root| root.priority);
        let mut diagnostics = Vec::new();
        let mut selected: Vec<SkillMetadata> = Vec::new();
        let mut total_discovered = 0;
        // (root path, skill name) of every selected skill, for the replacement rule below.
        let mut selected_from: Vec<(String, String)> = Vec::new();
        for root in &roots {
            throw_if_aborted(cancel)?;
            // Ruling R-ROOT-1 (project level): a skill under a project's `.zcode/skills` is
            // replaced by a skill of the same name under the same project's `.polybius/skills`.
            let ported_root = zc_shared::project_names::port_path(Path::new(&root.path))
                .display()
                .to_string();
            let replaceable = ported_root != root.path;
            for path in self.skill_files_under_root(root, &mut diagnostics) {
                throw_if_aborted(cancel)?;
                let Some(parsed) = self.parse_skill(&path, root, &mut diagnostics) else {
                    continue;
                };
                if self.is_disabled_skill_path(&parsed.path) {
                    continue;
                }
                total_discovered += 1;
                // The same name may come from different ecosystems: the path is the identity.
                if selected.iter().any(|skill| skill.path == parsed.path) {
                    continue;
                }
                if replaceable
                    && selected_from
                        .iter()
                        .any(|(from, name)| *from == ported_root && *name == parsed.name)
                {
                    continue;
                }
                selected_from.push((root.path.clone(), parsed.name.clone()));
                selected.push(parsed);
            }
        }
        selected.sort_by(|a, b| locale_compare(&a.name, &b.name));
        Ok(SkillLoadOutcome {
            skills: selected,
            diagnostics,
            total_discovered,
        })
    }

    fn load_skill(
        &self,
        request: &SkillLoadRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillContent, PortError> {
        throw_if_aborted(cancel)?;
        let outcome = self.discover_skills(
            &SkillDiscoverRequest {
                working_directory: request.working_directory.clone(),
                roots: request.roots.clone(),
                trace: None,
            },
            options,
            cancel,
        )?;
        let Some(metadata) = outcome
            .skills
            .into_iter()
            .find(|skill| matches_skill_request(skill, &request.name))
        else {
            return Err(failed(format!("Skill not found: {}", request.name)));
        };
        let max_bytes = request.max_bytes.unwrap_or(DEFAULT_MAX_SKILL_BYTES);
        let size = fs::metadata(&metadata.path)
            .map_err(|error| failed(error.to_string()))?
            .len();
        let truncated = size as i64 > max_bytes;
        let buffer = if truncated {
            read_first_bytes(&metadata.path, max_bytes)?
        } else {
            fs::read(&metadata.path).map_err(|error| failed(error.to_string()))?
        };
        let raw_content = String::from_utf8_lossy(&buffer).into_owned();
        let content = strip_frontmatter(&raw_content)
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_string();
        Ok(SkillContent {
            base_directory: metadata.directory.clone(),
            metadata,
            content,
            bytes_read: buffer.len() as i64,
            size_bytes: size as i64,
            truncated,
        })
    }
}

fn cwd() -> String {
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_string())
}

fn failed(message: String) -> PortError {
    PortError::Failed {
        name: "Error".to_string(),
        message,
    }
}

fn throw_if_aborted(cancel: &CancelToken) -> Result<(), PortError> {
    if cancel.is_cancelled() {
        return Err(failed("Skill operation cancelled".to_string()));
    }
    Ok(())
}

/// Splits on `\n` with an optional `\r` before it (`/\r?\n/`).
fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

/// The frontmatter between a first `---` line and the next `---` line.
fn extract_frontmatter(content: &str) -> Option<String> {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !normalized.starts_with("---") {
        return None;
    }
    let lines = split_lines(normalized);
    if lines.first().map(|line| js_trim(line)) != Some("---") {
        return None;
    }
    let end_index = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| js_trim(line) == "---")
        .map(|(index, _)| index)?;
    Some(lines[1..end_index].join("\n"))
}

/// The content after the frontmatter (all of it when there is none).
fn strip_frontmatter(content: &str) -> String {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !normalized.starts_with("---") {
        return content.to_string();
    }
    let lines = split_lines(normalized);
    let end_index = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| js_trim(line) == "---")
        .map(|(index, _)| index);
    match end_index {
        Some(end_index) => lines[end_index + 1..].join("\n"),
        None => content.to_string(),
    }
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn starts_with_whitespace(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(zc_json::number::is_js_whitespace)
}

/// The top-level keys of a flat YAML frontmatter, in order, with folded (`>`) and literal (`|`)
/// block values; an indented line outside a block is skipped; a line without a key is a
/// warning.
fn parse_flat_yaml(
    frontmatter: &str,
    path: &str,
    diagnostics: &mut Vec<SkillDiagnostic>,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut values: Vec<(String, String)> = Vec::new();
    let mut keys = Vec::new();
    let lines = split_lines(frontmatter);
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if js_trim(line).is_empty()
            || js_trim(line).starts_with('#')
            || starts_with_whitespace(line)
        {
            index += 1;
            continue;
        }
        let separator = line.find(':');
        let Some(separator) = separator.filter(|separator| *separator > 0) else {
            diagnostics.push(SkillDiagnostic {
                code: SkillDiagnosticCode::SkillInvalidFrontmatter,
                severity: SkillDiagnosticSeverity::Warning,
                message: format!(
                    "Invalid frontmatter line {} in {}",
                    index + 1,
                    basename(path)
                ),
                path: Some(path.to_string()),
                skill_name: None,
            });
            index += 1;
            continue;
        };
        let key = js_trim(&line[..separator]).to_string();
        let value = js_trim(&line[separator + 1..]).to_string();
        keys.push(key.clone());
        match parse_block_scalar_style(&value) {
            Some(style) => {
                let (block, next_index) = read_block_scalar(&lines, index + 1, style);
                values.push((key, block));
                index = next_index;
            }
            None => {
                values.push((key, value));
                index += 1;
            }
        }
    }
    (values, keys)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockStyle {
    Folded,
    Literal,
}

fn parse_block_scalar_style(value: &str) -> Option<BlockStyle> {
    match value {
        ">" | ">+" | ">-" => Some(BlockStyle::Folded),
        "|" | "|+" | "|-" => Some(BlockStyle::Literal),
        _ => None,
    }
}

/// The block's lines (indented or blank) from `start_index`, dedented by their smallest indent.
fn read_block_scalar(lines: &[&str], start_index: usize, style: BlockStyle) -> (String, usize) {
    let mut raw_lines: Vec<&str> = Vec::new();
    let mut index = start_index;
    while index < lines.len() {
        let line = lines[index];
        if !js_trim(line).is_empty() && !starts_with_whitespace(line) {
            break;
        }
        raw_lines.push(line);
        index += 1;
    }
    let indent = raw_lines
        .iter()
        .filter(|line| !js_trim(line).is_empty())
        .map(|line| leading_whitespace_length(line))
        .min();
    let content_lines: Vec<String> = raw_lines
        .iter()
        .map(|line| {
            if js_trim(line).is_empty() {
                String::new()
            } else {
                utf16_slice_from(line, indent.unwrap_or(0))
            }
        })
        .collect();
    let value = match style {
        BlockStyle::Folded => fold_block_scalar_lines(&content_lines),
        BlockStyle::Literal => js_trim(&content_lines.join("\n")).to_string(),
    };
    (value, index)
}

/// The UTF-16 length of the leading white space (`/^(\s*)/`).
fn leading_whitespace_length(value: &str) -> usize {
    value
        .chars()
        .take_while(|character| zc_json::number::is_js_whitespace(*character))
        .map(char::len_utf16)
        .sum()
}

fn utf16_slice_from(value: &str, start: usize) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    String::from_utf16_lossy(&units[start.min(units.len())..])
}

/// Lines folded into paragraphs (joined by spaces), paragraphs joined by newlines.
fn fold_block_scalar_lines(lines: &[String]) -> String {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in lines {
        let trimmed = js_trim(line);
        if trimmed.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
            continue;
        }
        current.push(trimmed);
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    js_trim(&paragraphs.join("\n")).to_string()
}

/// A scalar without its quotes; `None` for a missing or blank value. A lone quote both starts
/// and ends the value: `slice(1, -1)` of it is empty.
fn parse_scalar(value: Option<&str>) -> Option<String> {
    let trimmed = js_trim(value?);
    if trimmed.is_empty() {
        return None;
    }
    let quoted = (trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with('\'') && trimmed.ends_with('\''));
    if quoted {
        // Both quotes are one byte; a lone quote leaves nothing between them.
        let inner = trimmed.get(1..trimmed.len() - 1).unwrap_or_default();
        return Some(js_trim(inner).to_string());
    }
    Some(trimmed.to_string())
}

fn matches_skill_request(skill: &SkillMetadata, request_name: &str) -> bool {
    skill.name == request_name || skill.qualified_name.as_deref() == Some(request_name)
}

/// The plugin name of the nearest plugin manifest at or above a plugin skill root (five levels).
fn read_plugin_name_for_skill_root(skill_root_path: &str) -> Option<String> {
    let mut current = skill_root_path.to_string();
    for _ in 0..=MAX_PLUGIN_MANIFEST_SEARCH_DEPTH {
        for relative_path in PLUGIN_MANIFEST_RELATIVE_PATHS {
            if let Some(name) = read_plugin_name_from_manifest(&join(&current, relative_path)) {
                return Some(name);
            }
        }
        let parent = dirname(&current);
        if parent == current {
            break;
        }
        current = parent;
    }
    None
}

fn read_plugin_name_from_manifest(manifest_path: &str) -> Option<String> {
    let text = fs::read_to_string(manifest_path).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;
    manifest
        .get("name")
        .and_then(Value::as_str)
        .map(js_trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn read_first_bytes(path: &str, max_bytes: i64) -> Result<Vec<u8>, PortError> {
    let mut file = fs::File::open(path).map_err(|error| failed(error.to_string()))?;
    let mut buffer = vec![0_u8; usize::try_from(max_bytes.max(0)).unwrap_or(0)];
    let mut filled = 0;
    while filled < buffer.len() {
        let read = file
            .read(&mut buffer[filled..])
            .map_err(|error| failed(error.to_string()))?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    buffer.truncate(filled);
    Ok(buffer)
}

/// Printable ASCII in the order `localeCompare` gives it (ICU root collation, punctuation not
/// ignorable), as lanes/t3/skill_order_probe.ts printed it (`ascii` line). An upper-case letter
/// follows its lower-case letter and shares its first-level weight (`groups` line).
const ICU_ASCII_ORDER: &[u8; 95] =
    b" _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789aAbBcCdDeEfFgGhHiIjJkKlLmMnNoOpPqQrRsStTuUvVwWxXyYzZ";

/// The first-level weight of every ASCII byte, built from [`ICU_ASCII_ORDER`] by the compiler
/// (control characters, outside the probe, weigh 0).
const ICU_ASCII_PRIMARY: [u8; 128] = {
    let mut table = [0_u8; 128];
    let mut seen = [false; 128];
    let mut weight = 0_u8;
    let mut index = 0;
    while index < ICU_ASCII_ORDER.len() {
        let byte = ICU_ASCII_ORDER[index];
        // The order names each printable character exactly once.
        assert!(byte >= 0x20 && byte < 0x7f && !seen[byte as usize]);
        seen[byte as usize] = true;
        if byte.is_ascii_uppercase() {
            table[byte as usize] = table[byte.to_ascii_lowercase() as usize];
        } else {
            weight += 1;
            table[byte as usize] = weight;
        }
        index += 1;
    }
    table
};

/// A character's first-level weight: ASCII from the table, anything else after all of ASCII
/// by code point.
fn primary_weight(character: char) -> u32 {
    if character.is_ascii() {
        u32::from(ICU_ASCII_PRIMARY[character as usize])
    } else {
        0x100 + u32::from(character)
    }
}

/// `left.localeCompare(right)` for skill names: the first-level weights over the whole names,
/// then case from the left (lower case first).
fn locale_compare(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(primary_weight)
        .cmp(right.chars().map(primary_weight))
        .then_with(|| {
            left.chars()
                .map(|character| character.is_ascii_uppercase())
                .cmp(
                    right
                        .chars()
                        .map(|character| character.is_ascii_uppercase()),
                )
        })
}

/// The fixture of lanes/t3/skill_probe.ts (lanes/t3/scratch/skills-fixture), file by file.
#[cfg(test)]
pub(crate) const SKILL_FIXTURE: [(&str, &str); 12] = [
    (
        "home/.polybius/skills/alpha/SKILL.md",
        "---\nname: alpha\ndescription: Formats the build report\nwhen_to_use: \"When the user asks for a build report\"\n---\n\n# Alpha\n\nRun the script in ${ZCODE_SKILL_DIR}/run.sh, then read ${CLAUDE_SKILL_DIR}/notes.md.\nKeep ${OTHER_DIR} as it is.\n",
    ),
    (
        "home/.polybius/skills/broken/SKILL.md",
        "---\nname: broken\n---\n\nA skill without a description.\n",
    ),
    (
        "home/.polybius/skills/nofront/SKILL.md",
        "A hand-written skill with no frontmatter.\n",
    ),
    (
        "home/.polybius/skills/category/deep/SKILL.md",
        "---\nname: deep\ndescription: Too deep to be found\n---\n",
    ),
    (
        "home/.polybius/skills/.hidden/SKILL.md",
        "---\nname: hidden\ndescription: A dot directory is not entered\n---\n",
    ),
    (
        "home/.agents/skills/beta/SKILL.md",
        "---\nname: beta\ndescription: >\n  Reviews the diff\n  line by line.\n\n  Second paragraph.\nversion: 2\nnocolon\n  indented: ignored\n---\nBeta body.\n",
    ),
    (
        "home/.agents/skills/alpha/SKILL.md",
        "---\nname: alpha\ndescription: The other alpha\n---\nSecond alpha.\n",
    ),
    (
        "project/.zcode/skills/gamma/SKILL.md",
        "---\nname: 'gamma'\ndescription: |\n  Line one\n    indented two\nlicense: MIT\n---\n\nGamma body line.\n",
    ),
    (
        "project/.agents/skills/SKILL.md",
        "---\nname: rooty\ndescription: \"The root skill\"\n---\nRoot body.\n",
    ),
    (
        "project/.zcode/skills/quoted/SKILL.md",
        "---\nname: quoted\ndescription: '\n---\nQuoted body.\n",
    ),
    (
        "plugin/.zcode-plugin/plugin.json",
        "{\"name\": \" plug \"}\n",
    ),
    (
        "plugin/skills/delta/SKILL.md",
        "---\nname: delta\ndescription: A plugin skill\n---\nDelta body.\n",
    ),
];

/// Builds the fixture under a new scratch directory beside the test executable (with a `.git`
/// marker at its root, so that the project walk stops there) and returns the directory.
#[cfg(test)]
pub(crate) fn build_skill_fixture(name: &str) -> String {
    let base = std::env::current_exe()
        .expect("the test executable has a path")
        .parent()
        .expect("the test executable lies in a directory")
        .join(format!("skills-{name}-{}", std::process::id()));
    for (path, content) in SKILL_FIXTURE {
        let file = base.join(path);
        fs::create_dir_all(file.parent().expect("fixture files have a directory"))
            .expect("the scratch directory is writable");
        fs::write(&file, content).expect("the scratch file is writable");
    }
    fs::create_dir_all(base.join(".git")).expect("the scratch directory is writable");
    base.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative(root: &str, value: &impl serde::Serialize) -> String {
        zc_json::stringify::to_string(&serde_json::to_value(value).unwrap()).replace(root, "<root>")
    }

    /// Roots, discovery, diagnostics and loads as the original answers them over the same
    /// fixture (lanes/t3/skill_probe.ts: `roots`, `discover`, `load` lines).
    #[test]
    fn the_fixture_is_discovered_and_loaded_as_the_original() {
        let root = build_skill_fixture("adapter");
        let roots_options = SkillRootResolutionOptions {
            home_directory: Some(format!("{root}/home")),
            ..SkillRootResolutionOptions::default()
        };
        let roots = resolve_default_skill_roots(&format!("{root}/project"), &roots_options);
        assert_eq!(
            relative(&root, &roots),
            r#"[{"path":"<root>/home/.polybius/skills","scope":"user","source":"zcode","priority":10},{"path":"<root>/home/.agents/skills","scope":"user","source":"agents","priority":20},{"path":"<root>/project/.zcode/skills","scope":"project","source":"zcode","priority":30},{"path":"<root>/project/.agents/skills","scope":"project","source":"agents","priority":40},{"path":"<root>/.zcode/skills","scope":"project","source":"zcode","priority":50},{"path":"<root>/.agents/skills","scope":"project","source":"agents","priority":60}]"#
        );
        let adapter = NodeSkillAdapter::new(NodeSkillAdapterOptions {
            roots: roots_options,
            disabled_paths: Vec::new(),
        });
        let cancel = CancelToken::new();
        let options = SkillOperationOptions::default();
        let outcome = adapter
            .discover_skills(
                &SkillDiscoverRequest {
                    working_directory: format!("{root}/project"),
                    roots: None,
                    trace: None,
                },
                &options,
                &cancel,
            )
            .unwrap();
        assert_eq!(
            relative(&root, &outcome.skills),
            r#"[{"name":"alpha","description":"Formats the build report","whenToUse":"When the user asks for a build report","path":"<root>/home/.polybius/skills/alpha/SKILL.md","directory":"<root>/home/.polybius/skills/alpha","rootPath":"<root>/home/.polybius/skills","scope":"user","source":"zcode","safeToAutoLoad":true,"frontmatterKeys":["name","description","when_to_use"],"policy":{"allowImplicitInvocation":true}},{"name":"alpha","description":"The other alpha","path":"<root>/home/.agents/skills/alpha/SKILL.md","directory":"<root>/home/.agents/skills/alpha","rootPath":"<root>/home/.agents/skills","scope":"user","source":"agents","safeToAutoLoad":true,"frontmatterKeys":["name","description"],"policy":{"allowImplicitInvocation":true}},{"name":"beta","description":"Reviews the diff line by line.\nSecond paragraph.","path":"<root>/home/.agents/skills/beta/SKILL.md","directory":"<root>/home/.agents/skills/beta","rootPath":"<root>/home/.agents/skills","scope":"user","source":"agents","safeToAutoLoad":false,"frontmatterKeys":["name","description","version"],"policy":{"allowImplicitInvocation":true}},{"name":"gamma","description":"Line one\n  indented two","path":"<root>/project/.zcode/skills/gamma/SKILL.md","directory":"<root>/project/.zcode/skills/gamma","rootPath":"<root>/project/.zcode/skills","scope":"project","source":"zcode","safeToAutoLoad":true,"frontmatterKeys":["name","description","license"],"policy":{"allowImplicitInvocation":true}},{"name":"nofront","description":"","path":"<root>/home/.polybius/skills/nofront/SKILL.md","directory":"<root>/home/.polybius/skills/nofront","rootPath":"<root>/home/.polybius/skills","scope":"user","source":"zcode","safeToAutoLoad":true,"frontmatterKeys":[],"policy":{"allowImplicitInvocation":true}},{"name":"rooty","description":"The root skill","path":"<root>/project/.agents/skills/SKILL.md","directory":"<root>/project/.agents/skills","rootPath":"<root>/project/.agents/skills","scope":"project","source":"agents","safeToAutoLoad":true,"frontmatterKeys":["name","description"],"policy":{"allowImplicitInvocation":true}}]"#
        );
        assert_eq!(
            relative(&root, &outcome.diagnostics),
            r#"[{"code":"skill_missing_description","severity":"error","message":"Skill frontmatter must include a description: <root>/home/.polybius/skills/broken/SKILL.md","path":"<root>/home/.polybius/skills/broken/SKILL.md","skillName":"broken"},{"code":"skill_invalid_frontmatter","severity":"warning","message":"Invalid frontmatter line 8 in SKILL.md","path":"<root>/home/.agents/skills/beta/SKILL.md"},{"code":"skill_missing_description","severity":"error","message":"Skill frontmatter must include a description: <root>/project/.zcode/skills/quoted/SKILL.md","path":"<root>/project/.zcode/skills/quoted/SKILL.md","skillName":"quoted"}]"#
        );
        assert_eq!(outcome.total_discovered, 6);
        let load = |name: &str, max_bytes: Option<i64>| {
            adapter.load_skill(
                &SkillLoadRequest {
                    name: name.to_string(),
                    working_directory: format!("{root}/project"),
                    roots: None,
                    max_bytes,
                    trace: None,
                },
                &options,
                &cancel,
            )
        };
        let alpha = load("alpha", None).unwrap();
        assert_eq!(
            alpha.content,
            "# Alpha\n\nRun the script in ${ZCODE_SKILL_DIR}/run.sh, then read ${CLAUDE_SKILL_DIR}/notes.md.\nKeep ${OTHER_DIR} as it is."
        );
        assert_eq!(
            (alpha.bytes_read, alpha.size_bytes, alpha.truncated),
            (234, 234, false)
        );
        assert_eq!(
            relative(&root, &alpha.base_directory),
            "\"<root>/home/.polybius/skills/alpha\""
        );
        let beta = load("beta", Some(20)).unwrap();
        assert_eq!(beta.content, "---\nname: beta\ndescr");
        assert_eq!(
            (beta.bytes_read, beta.size_bytes, beta.truncated),
            (20, 140, true)
        );
        let PortError::Failed { message, .. } = load("missing", None).unwrap_err() else {
            panic!("a failed load");
        };
        assert_eq!(message, "Skill not found: missing");
        let empty = NodeSkillAdapter::new(NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: Some(format!("{root}/nowhere")),
                ..SkillRootResolutionOptions::default()
            },
            disabled_paths: Vec::new(),
        })
        .discover_skills(
            &SkillDiscoverRequest {
                working_directory: format!("{root}/nowhere"),
                roots: None,
                trace: None,
            },
            &options,
            &cancel,
        )
        .unwrap();
        assert_eq!(
            relative(&root, &empty),
            r#"{"skills":[],"diagnostics":[],"totalDiscovered":0}"#
        );
        // A disabled path leaves discovery.
        let disabled = NodeSkillAdapter::new(NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: Some(format!("{root}/home")),
                ..SkillRootResolutionOptions::default()
            },
            disabled_paths: vec![format!("{root}/home/.agents/skills/beta/SKILL.md")],
        })
        .discover_skills(
            &SkillDiscoverRequest {
                working_directory: format!("{root}/project"),
                roots: None,
                trace: None,
            },
            &options,
            &cancel,
        )
        .unwrap();
        assert_eq!(disabled.total_discovered, 5);
        assert!(!disabled.skills.iter().any(|skill| skill.name == "beta"));
    }

    /// Ruling R-ROOT-1 (project level, this program's own rule, no probe): a project's
    /// `.polybius/skills` is listed before its `.zcode/skills` with the same priority, and a
    /// skill there replaces the `.zcode` skill of the same name; the other `.zcode` skills stay.
    #[test]
    fn a_polybius_skill_replaces_the_same_named_zcode_skill() {
        let root = build_skill_fixture("project-names");
        let skill = |dir: &str, name: &str, description: &str| {
            let file = Path::new(&root).join(format!("project/{dir}/skills/{name}/SKILL.md"));
            fs::create_dir_all(file.parent().expect("a directory")).expect("writable");
            fs::write(
                &file,
                format!("---\nname: {name}\ndescription: {description}\n---\n\nBody.\n"),
            )
            .expect("writable");
        };
        skill(".zcode", "same", "From zcode.");
        skill(".zcode", "only-zcode", "Only zcode.");
        skill(".polybius", "same", "From polybius.");
        let roots_options = SkillRootResolutionOptions {
            home_directory: Some(format!("{root}/home")),
            ..SkillRootResolutionOptions::default()
        };
        let roots = resolve_default_skill_roots(&format!("{root}/project"), &roots_options);
        let project: Vec<(String, i64)> = roots
            .iter()
            .filter(|item| item.path.contains("/project/."))
            .map(|item| (item.path.replace(&root, "<root>"), item.priority))
            .collect();
        assert_eq!(
            project,
            [
                ("<root>/project/.polybius/skills".to_string(), 30),
                ("<root>/project/.zcode/skills".to_string(), 30),
                ("<root>/project/.agents/skills".to_string(), 40),
            ]
        );
        let adapter = NodeSkillAdapter::new(NodeSkillAdapterOptions {
            roots: roots_options,
            disabled_paths: Vec::new(),
        });
        let outcome = adapter
            .discover_skills(
                &SkillDiscoverRequest {
                    working_directory: format!("{root}/project"),
                    roots: None,
                    trace: None,
                },
                &SkillOperationOptions::default(),
                &CancelToken::new(),
            )
            .expect("discovers");
        let found: Vec<(String, String)> = outcome
            .skills
            .iter()
            .filter(|item| item.name == "same" || item.name == "only-zcode")
            .map(|item| (item.name.clone(), item.description.clone()))
            .collect();
        assert_eq!(
            found,
            [
                ("only-zcode".to_string(), "Only zcode.".to_string()),
                ("same".to_string(), "From polybius.".to_string()),
            ]
        );
    }

    /// A plugin root: the manifest's trimmed name makes `plug:delta`, an empty plugin id is
    /// left out, a namespace's name wins over the plugin alias (lanes/t3/skill_probe.ts,
    /// `plugin` lines).
    #[test]
    fn a_plugin_root_is_named_as_the_original_names_it() {
        let root = build_skill_fixture("plugin");
        let adapter = NodeSkillAdapter::new(NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: Some(format!("{root}/home")),
                ..SkillRootResolutionOptions::default()
            },
            disabled_paths: Vec::new(),
        });
        let plugin_root = |namespace: Option<&str>, plugin_id: &str| {
            vec![SkillRoot {
                namespace: namespace.map(str::to_string),
                path: format!("{root}/plugin/skills"),
                scope: zc_contracts::skills::index::SkillScope::Project,
                source: SkillSource::Plugin,
                priority: 10,
                plugin_id: Some(plugin_id.to_string()),
            }]
        };
        let cancel = CancelToken::new();
        let options = SkillOperationOptions::default();
        let discover = |roots: Vec<SkillRoot>| {
            let outcome = adapter
                .discover_skills(
                    &SkillDiscoverRequest {
                        working_directory: format!("{root}/project"),
                        roots: Some(roots),
                        trace: None,
                    },
                    &options,
                    &cancel,
                )
                .unwrap();
            relative(&root, &outcome)
        };
        assert_eq!(
            discover(plugin_root(None, "")),
            r#"{"skills":[{"name":"delta","description":"A plugin skill","pluginName":"plug","qualifiedName":"plug:delta","path":"<root>/plugin/skills/delta/SKILL.md","directory":"<root>/plugin/skills/delta","rootPath":"<root>/plugin/skills","scope":"project","source":"plugin","safeToAutoLoad":true,"frontmatterKeys":["name","description"],"policy":{"allowImplicitInvocation":true}}],"diagnostics":[],"totalDiscovered":1}"#
        );
        // Compared as values: the original writes `pluginId` before `pluginName`, the contracts'
        // `SkillMetadata` declares them the other way round (lanes/t3/REQUESTS.md).
        let namespaced: Value =
            serde_json::from_str(&discover(plugin_root(Some("ns"), "pid"))).unwrap();
        let pinned: Value = serde_json::from_str(r#"{"skills":[{"name":"delta","description":"A plugin skill","pluginId":"pid","pluginName":"plug","qualifiedName":"ns/delta","path":"<root>/plugin/skills/delta/SKILL.md","directory":"<root>/plugin/skills/delta","rootPath":"<root>/plugin/skills","scope":"project","source":"plugin","safeToAutoLoad":true,"frontmatterKeys":["name","description"],"policy":{"allowImplicitInvocation":true}}],"diagnostics":[],"totalDiscovered":1}"#).unwrap();
        assert_eq!(namespaced, pinned);
        let load = |name: &str, roots: Vec<SkillRoot>| match adapter.load_skill(
            &SkillLoadRequest {
                name: name.to_string(),
                working_directory: format!("{root}/project"),
                roots: Some(roots),
                max_bytes: None,
                trace: None,
            },
            &options,
            &cancel,
        ) {
            Ok(loaded) => loaded.metadata.name,
            Err(PortError::Failed { message, .. }) => message,
            Err(other) => panic!("an unexpected failure {other:?}"),
        };
        assert_eq!(
            [
                load("plug:delta", plugin_root(None, "")),
                load("delta", plugin_root(None, "")),
                load("ns/delta", plugin_root(Some("ns"), "pid")),
                load("plug:delta", plugin_root(Some("ns"), "pid")),
            ],
            ["delta", "delta", "delta", "Skill not found: plug:delta"]
        );
    }

    /// The names of lanes/t3/skill_order_probe.ts (`names` line) without its two accented
    /// names, sorted as the original's `localeCompare` sorted them.
    #[test]
    fn names_sort_as_locale_compare_sorts_them() {
        let pinned = [
            "a",
            "A",
            "a b",
            "a_",
            "a_b",
            "a-",
            "a--b",
            "a-b",
            "a-B",
            "a,b",
            "a;b",
            "a:b",
            "a!b",
            "a?b",
            "a.b",
            "a'b",
            "a\"b",
            "a(b",
            "a[b",
            "a{b",
            "a@b",
            "a*b",
            "a\\b",
            "a&b",
            "a#b",
            "a%b",
            "a`b",
            "a^b",
            "a+b",
            "a<b",
            "a=b",
            "a>b",
            "a|b",
            "a$b",
            "a0",
            "a1",
            "a10",
            "a2",
            "a9",
            "ab",
            "aB",
            "Ab",
            "AB",
            "b",
            "b-a",
            "B-a",
            "e",
            "eb",
            "f",
            "plugin-creator:y",
            "x/y",
            "x~y",
            "zcode-guide:x",
        ];
        let mut names = pinned;
        names.reverse();
        names.sort_by(|left, right| locale_compare(left, right));
        assert_eq!(names, pinned);
        // Every printable character has its own weight, upper case shares the lower case's.
        assert_eq!(
            ICU_ASCII_PRIMARY[usize::from(b'a')],
            ICU_ASCII_PRIMARY[usize::from(b'A')]
        );
        assert_eq!(ICU_ASCII_PRIMARY[usize::from(b'z')], 69);
    }

    #[test]
    fn frontmatter_scalars_and_ordering() {
        assert_eq!(parse_scalar(Some(" 'gamma' ")).as_deref(), Some("gamma"));
        assert_eq!(parse_scalar(Some("\"\"")), Some(String::new()));
        assert_eq!(parse_scalar(Some("   ")), None);
        // The fixture's `description: '` is missing to the original (`quoted` diagnostic).
        assert_eq!(parse_scalar(Some(" ' ")), Some(String::new()));
        assert_eq!(parse_scalar(Some("\"")), Some(String::new()));
        assert_eq!(
            extract_frontmatter("---\nname: a\n---\nbody").as_deref(),
            Some("name: a")
        );
        assert_eq!(extract_frontmatter("--- x\nname: a\n---"), None);
        assert_eq!(strip_frontmatter("---\nname: a\n---\nbody"), "body");
        assert_eq!(strip_frontmatter("---\nunterminated"), "---\nunterminated");
        assert_eq!(locale_compare("alpha", "Beta"), Ordering::Less);
        assert_eq!(locale_compare("b", "B"), Ordering::Less);
        assert_eq!(locale_compare("a-b", "a1"), Ordering::Less);
    }
}
