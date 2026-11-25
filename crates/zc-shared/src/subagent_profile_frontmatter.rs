//! Port of `packages/shared/src/subagent-profile-frontmatter.ts`: splitting a Markdown agent
//! profile into frontmatter and body, and the loose frontmatter parser of agent profiles.
//!
//! Differences from the TypeScript: every regular expression runs through `zc_regex::JsRegex`
//! (the `u` and `i` flags keep their JavaScript case folding). `mcpServers` distinguishes absent
//! from `null` with `zc_json::Maybe`. A numeric scalar whose value is not finite (`1e999`)
//! cannot live in a JSON value and becomes `null`.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_json::number::{canonical, is_js_whitespace, parse_js_number};
use zc_regex::JsRegex;

fn regex(source: &str, flags: &str) -> JsRegex {
    JsRegex::new(source, flags).expect("the constant pattern is a valid JavaScript expression")
}

static LINE_BREAK: LazyLock<JsRegex> = LazyLock::new(|| regex(r"\r?\n", "u"));
static LIST_ITEM: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^\s*-\s+(.*)$", "u"));
static INDENTED: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^\s+", "u"));
static KEY_VALUE: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^([A-Za-z][A-Za-z0-9_-]*)\s*:\s*(.*)$", "u"));
static MAPPING_ENTRY: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^[^:]+:(?:\s|$)", "u"));
static NULL_SCALAR: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^(?:null|~)$", "iu"));
static BOOL_SCALAR: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^(?:true|false)$", "iu"));
static NUMBER_SCALAR: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$", "iu"));
static DIGITS: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^\d+$", "u"));

fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

fn split_lines(value: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut start = 0;
    for found in LINE_BREAK.find_iter(value) {
        lines.push(value[start..found.start()].to_string());
        start = found.end();
    }
    lines.push(value[start..].to_string());
    lines
}

/// A Markdown document split at its frontmatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMarkdownFrontmatter {
    /// The body after the frontmatter.
    pub body: String,
    /// The frontmatter between the `---` fences, when there is one.
    pub frontmatter: Option<String>,
}

/// `splitMarkdownFrontmatter`.
pub fn split_markdown_frontmatter(content: &str) -> SplitMarkdownFrontmatter {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    let whole = || SplitMarkdownFrontmatter {
        body: normalized.to_string(),
        frontmatter: None,
    };
    if !normalized.starts_with("---") {
        return whole();
    }
    let lines = split_lines(normalized);
    if lines.first().map(|line| js_trim(line)) != Some("---") {
        return whole();
    }
    let Some(end_index) = lines
        .iter()
        .enumerate()
        .position(|(index, line)| index > 0 && js_trim(line) == "---")
    else {
        return whole();
    };
    SplitMarkdownFrontmatter {
        frontmatter: Some(lines[1..end_index].join("\n")),
        body: lines[end_index + 1..].join("\n"),
    }
}

/// The parsed frontmatter of an agent profile.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedAgentFrontmatter {
    /// The MCP server names: absent when the key is not configured, `null` when it is
    /// configured but not a plain list of non-empty names.
    pub mcp_servers: Maybe<Vec<String>>,
    /// Every parsed key, in source order.
    pub values: Map<String, Value>,
}

/// `parseAgentFrontmatter`.
pub fn parse_agent_frontmatter(frontmatter: &str) -> ParsedAgentFrontmatter {
    let LooseFrontmatter {
        bare_value_keys,
        invalid_nested_list_keys,
        mut values,
    } = parse_loose_frontmatter(frontmatter);
    if bare_value_keys.contains("tools") {
        values.shift_remove("tools");
    }
    let mcp_servers = parse_mcp_server_names(
        values.get("mcpServers"),
        values.contains_key("mcpServers"),
        bare_value_keys.contains("mcpServers"),
        invalid_nested_list_keys.contains("mcpServers"),
    );
    ParsedAgentFrontmatter {
        mcp_servers,
        values,
    }
}

struct LooseFrontmatter {
    bare_value_keys: HashSet<String>,
    invalid_nested_list_keys: HashSet<String>,
    values: Map<String, Value>,
}

fn parse_loose_frontmatter(frontmatter: &str) -> LooseFrontmatter {
    let mut bare_value_keys = HashSet::new();
    let mut invalid_nested_list_keys = HashSet::new();
    let mut values = Map::new();
    let mut pending_list_key: Option<String> = None;

    for raw_line in split_lines(frontmatter) {
        let line = raw_line.trim_end_matches(is_js_whitespace);
        if js_trim(line).is_empty()
            || line
                .trim_start_matches(is_js_whitespace)
                .starts_with('#')
        {
            continue;
        }

        if let Some(key) = pending_list_key.clone()
            && let Some(list_match) = LIST_ITEM.captures(line)
        {
            bare_value_keys.remove(&key);
            let raw_list_item = list_match.get(1).map_or("", |item| item.as_str());
            if key == "mcpServers" && is_unquoted_mapping_value(raw_list_item) {
                invalid_nested_list_keys.insert(key.clone());
            }
            let mut existing = match values.get(&key) {
                Some(Value::Array(items)) => items.clone(),
                _ => Vec::new(),
            };
            existing.push(if key == "mcpServers" {
                parse_mcp_server_list_item(raw_list_item)
            } else {
                parse_scalar_value(raw_list_item, false)
            });
            values.insert(key, Value::Array(existing));
            continue;
        }

        if let Some(key) = pending_list_key.take()
            && INDENTED.is_match(&raw_line)
        {
            // A block mapping is not a server-name list; it must not be swallowed as an empty
            // array and widen the child MCP scope.
            invalid_nested_list_keys.insert(key);
            continue;
        }

        let Some(key_value) = KEY_VALUE.captures(line) else {
            continue;
        };
        let key = key_value
            .get(1)
            .map_or_else(String::new, |key| key.as_str().to_string());
        let raw_value = key_value.get(2).map_or("", |value| value.as_str());
        if js_trim(raw_value).is_empty() {
            values.insert(key.clone(), Value::Array(Vec::new()));
            bare_value_keys.insert(key.clone());
            pending_list_key = Some(key);
            continue;
        }
        if key == "mcpServers" && has_unquoted_inline_mapping_item(raw_value) {
            invalid_nested_list_keys.insert(key.clone());
        }
        let parsed = parse_scalar_value(raw_value, key == "mcpServers");
        values.insert(key, parsed);
    }

    LooseFrontmatter {
        bare_value_keys,
        invalid_nested_list_keys,
        values,
    }
}

fn parse_mcp_server_names(
    value: Option<&Value>,
    is_configured: bool,
    has_bare_value: bool,
    has_invalid_nested_value: bool,
) -> Maybe<Vec<String>> {
    if !is_configured {
        return Maybe::Absent;
    }
    let Some(Value::Array(items)) = value else {
        return Maybe::Null;
    };
    if has_bare_value || has_invalid_nested_value {
        return Maybe::Null;
    }
    let mut names = Vec::new();
    for item in items {
        let Value::String(item) = item else {
            return Maybe::Null;
        };
        let name = js_trim(item);
        if name.is_empty() {
            return Maybe::Null;
        }
        names.push(name.to_string());
    }
    Maybe::Value(names)
}

fn is_quoted(value: &str) -> bool {
    (value.starts_with('"') && value.ends_with('"'))
        || (value.starts_with('\'') && value.ends_with('\''))
}

fn has_unquoted_inline_mapping_item(raw_value: &str) -> bool {
    let value = strip_inline_comment(js_trim(raw_value));
    if !value.starts_with('[') || !value.ends_with(']') {
        return false;
    }
    split_top_level_list(&js_slice_inner(&value), true, false)
        .iter()
        .any(|item| is_unquoted_mapping_value(item))
}

/// `value.slice(1, -1)`.
fn js_slice_inner(value: &str) -> String {
    zc_json::utf16::slice(value, 1, -1)
}

fn is_unquoted_mapping_value(raw_value: &str) -> bool {
    let value = strip_inline_comment(js_trim(raw_value));
    if is_quoted(&value) {
        return false;
    }
    (value.starts_with('{') && value.ends_with('}')) || MAPPING_ENTRY.is_match(&value)
}

fn number_value(text: &str) -> Value {
    canonical(parse_js_number(text)).map_or(Value::Null, Value::Number)
}

fn parse_mcp_server_list_item(raw_value: &str) -> Value {
    let value = strip_inline_comment(js_trim(raw_value));
    if is_quoted(&value) {
        return Value::String(unquote_scalar(&value));
    }
    if value.starts_with('[') && value.ends_with(']') {
        return Value::Null;
    }
    if NULL_SCALAR.is_match(&value) {
        return Value::Null;
    }
    if BOOL_SCALAR.is_match(&value) {
        return Value::Bool(value.to_lowercase() == "true");
    }
    if NUMBER_SCALAR.is_match(&value) {
        return number_value(&value);
    }
    Value::String(value)
}

fn parse_scalar_value(raw_value: &str, parse_inline_item_scalars: bool) -> Value {
    let value = strip_inline_comment(js_trim(raw_value));
    if value == "true" {
        return Value::Bool(true);
    }
    if value == "false" {
        return Value::Bool(false);
    }
    if DIGITS.is_match(&value) {
        return number_value(&value);
    }
    if value.starts_with('[') && value.ends_with(']') {
        return Value::Array(
            split_top_level_list(
                &js_slice_inner(&value),
                parse_inline_item_scalars,
                parse_inline_item_scalars,
            )
            .iter()
            .map(|item| {
                if parse_inline_item_scalars {
                    parse_mcp_server_list_item(item)
                } else {
                    Value::String(unquote_scalar(&strip_inline_comment(js_trim(item))))
                }
            })
            .collect(),
        );
    }
    if value.starts_with('{') && value.ends_with('}') {
        return serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value));
    }
    Value::String(unquote_scalar(&value))
}

fn strip_inline_comment(value: &str) -> String {
    let mut quote: Option<char> = None;
    let mut previous: Option<char> = None;
    for (index, char) in value.char_indices() {
        if (char == '"' || char == '\'') && previous != Some('\\') {
            quote = if quote == Some(char) {
                None
            } else {
                Some(quote.unwrap_or(char))
            };
        }
        if quote.is_none() && char == '#' && previous.is_some_and(is_js_whitespace) {
            return value[..index]
                .trim_end_matches(is_js_whitespace)
                .to_string();
        }
        previous = Some(char);
    }
    value.to_string()
}

fn unquote_scalar(value: &str) -> String {
    if is_quoted(value) {
        return js_slice_inner(value);
    }
    value.to_string()
}

fn split_top_level_list(
    value: &str,
    track_container_depth: bool,
    preserve_empty_items: bool,
) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut paren_depth = 0usize;
    for char in value.chars() {
        if (char == '"' || char == '\'') && quote.is_none() {
            quote = Some(char);
            current.push(char);
            continue;
        }
        if quote == Some(char) {
            quote = None;
            current.push(char);
            continue;
        }
        if quote.is_none() {
            match char {
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                '{' if track_container_depth => brace_depth += 1,
                '}' if track_container_depth => brace_depth = brace_depth.saturating_sub(1),
                '[' if track_container_depth => bracket_depth += 1,
                ']' if track_container_depth => bracket_depth = bracket_depth.saturating_sub(1),
                _ => {}
            }
        }
        if quote.is_none()
            && paren_depth == 0
            && brace_depth == 0
            && bracket_depth == 0
            && char == ','
        {
            let trimmed = js_trim(&current);
            if !trimmed.is_empty() || preserve_empty_items {
                items.push(trimmed.to_string());
            }
            current.clear();
            continue;
        }
        current.push(char);
    }
    let trimmed = js_trim(&current);
    if !trimmed.is_empty() {
        items.push(trimmed.to_string());
    }
    items
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn splits_frontmatter() {
        let split = split_markdown_frontmatter("\u{feff}---\r\nname: a\n---\nbody\nline");
        assert_eq!(split.frontmatter.as_deref(), Some("name: a"));
        assert_eq!(split.body, "body\nline");
        let none = split_markdown_frontmatter("---\nname: a\n");
        assert_eq!(none.frontmatter, None);
        assert_eq!(none.body, "---\nname: a\n");
        let not_fence = split_markdown_frontmatter("---x\n---\n");
        assert_eq!(not_fence.frontmatter, None);
    }

    #[test]
    fn parses_loose_values_and_mcp_servers() {
        let parsed = parse_agent_frontmatter(
            "name: reviewer # comment\ntools:\nmcpServers:\n  - github\n  - \"docs\"\ncount: 7\nflag: true\nlist: [a, 'b', c]\nobj: {\"k\": 1}\n",
        );
        assert_eq!(
            parsed.values,
            json!({"name": "reviewer", "mcpServers": ["github", "docs"], "count": 7,
                "flag": true, "list": ["a", "b", "c"], "obj": {"k": 1}})
            .as_object()
            .expect("object")
            .clone()
        );
        assert_eq!(
            parsed.mcp_servers,
            Maybe::Value(vec!["github".to_string(), "docs".to_string()])
        );
        let absent = parse_agent_frontmatter("name: x");
        assert_eq!(absent.mcp_servers, Maybe::Absent);
        let bare = parse_agent_frontmatter("mcpServers:\nname: x");
        assert_eq!(bare.mcp_servers, Maybe::Null);
        let nested = parse_agent_frontmatter("mcpServers:\n  github:\n    url: x");
        assert_eq!(nested.mcp_servers, Maybe::Null);
        let mapping = parse_agent_frontmatter("mcpServers:\n  - github: {}\n");
        assert_eq!(mapping.mcp_servers, Maybe::Null);
        let inline = parse_agent_frontmatter("mcpServers: [a, {b: 1}]");
        assert_eq!(inline.mcp_servers, Maybe::Null);
        let inline_ok = parse_agent_frontmatter("mcpServers: [ a , \"b\" ]");
        assert_eq!(
            inline_ok.mcp_servers,
            Maybe::Value(vec!["a".to_string(), "b".to_string()])
        );
        let empty_item = parse_agent_frontmatter("mcpServers: [a,,b]");
        assert_eq!(empty_item.values["mcpServers"], json!(["a", "", "b"]));
        assert_eq!(empty_item.mcp_servers, Maybe::Null);
        let typed = parse_agent_frontmatter("mcpServers:\n  - ~\n  - 1.5e2\n  - TRUE");
        assert_eq!(typed.values["mcpServers"], json!([null, 150, true]));
    }
}
