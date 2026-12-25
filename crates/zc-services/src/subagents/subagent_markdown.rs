//! Port of `packages/services/src/subagents/subagentMarkdown.ts` (435 lines): an agent's Markdown
//! file read into its summary, and an agent's configuration written as such a file.
//!
//! THE READER IS THE ORIGINAL'S, also where it is loose: the command line reads the same files by
//! the same loose rule. A key's value is what stands behind it on its line, and an escape inside
//! quotes stays as it is written; YAML's reading counts for the MCP servers and for a key that the
//! loose rule does not see.
//!
//! THE WRITER writes the original's text wherever that is read back to the same value. The
//! original's text is not for a value with a double quote or a backslash: each save adds
//! backslashes (`round` rows). There, and only there, a RECORDED DEVIATION: the port takes the
//! first of the value in single quotes and the bare value that the loose rule reads back whole and
//! that YAML accepts. The `text` rows show that both of the original's readers, this file's and
//! the command line's (subagent-profile-frontmatter.ts), read those texts back.
//!
//! NAMED, WITH NO TEXT THAT IS READ BACK, so the original's text stands and the value is lost or
//! changed as in the original:
//! - a tool or a skill with a line break is written over two lines and cut at the break; one with
//!   a line `---` inside ends the frontmatter there;
//! - a line break in a name, a carriage return, a backslash before an `n` in a description, blanks
//!   around a value, a value that begins with one kind of quote and ends with the other, and some
//!   values that hold both kinds.
//!
//! Differences:
//! - RECORDED DEVIATION: a file with a number in an MCP server's entry that is not finite is
//!   refused, with a diagnostic that names the number's place and quotes no value. The original
//!   loads it and writes `.inf` or `.nan` again (40 `number` rows: those spellings, a number
//!   beyond a double, one behind an alias, one in inline JSON that the loose rule reads). A JSON
//!   value, which holds the servers here, has no such number. As a key it is a text, as in the
//!   original (`Infinity`); a key with an anchor, or an alias to such a number as a key, is
//!   refused too (read, not probed).
//! - RECORDED DEVIATION: in a list of MCP servers that are names, a name is written in double
//!   quotes exactly when YAML reads its bare text as a number. The original writes it bare and
//!   reads a number back; in quotes both of its readers read the name (10 of the 42 `name` rows:
//!   `.inf`, `.Inf`, `.INF`, `.nan`, `.NaN`, `.NAN`, `5.`, `1.e3`, `0x10`, `0o17`).
//! - `maxTurns` above u64 is held at the greatest u64 (the original keeps a float), so the text of
//!   such a file changes at its next save.
//!
//! No Debug: [`ParseSubagentMarkdownInput`] and [`ParseSubagentMarkdownResult`], which hold the
//! content of a user's file.
//!
//! Proven, all under lanes/t26/, by the 316 rows of subagent_markdown_probe.out, the 810 `text`
//! rows of subagent_markdown_texts_probe.out, the 76 of subagent_markdown_numbers_probe.out and the
//! 42 of subagent_markdown_names_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::sync::LazyLock;

use serde_json::{Map, Value};
use zc_json::js_parse::js_json_parse;
use zc_json::number::{canonical, is_js_whitespace, parse_js_number, to_js_string};
use zc_json::stringify::quote;
use zc_json::utf16;
use zc_libs::yaml::{self, StringifyOptions};
use zc_regex::JsRegex;
use zc_shared::subagent_markdown_selection::{
    format_subagent_markdown_model, parse_subagent_markdown_selection,
};
use zc_shared::subagents_types::{
    AgentDiagnostic, AgentScope, AgentSource, AgentStateIdInput, AgentSummary, SubAgentConfig,
    create_agent_state_id,
};

fn regex(source: &str, flags: &str) -> JsRegex {
    JsRegex::new(source, flags).expect("the constant pattern is a valid JavaScript expression")
}

static LIST_ITEM: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^\s*-\s+(.*)$", "u"));
static KEY_VALUE: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^([A-Za-z][A-Za-z0-9_-]*)\s*:\s*(.*)$", "u"));
static WORD_SCALAR: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^(?:false|null|true|~)$", "iu"));
static NUMBER_SCALAR: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^[-+]?(?:\d+|\d*\.\d+)(?:e[-+]?\d+)?$", "iu"));
static INDICATOR: LazyLock<JsRegex> = LazyLock::new(|| regex(r#"^[*?:,[\]{}&!|>'"%@`-]"#, "u"));
static COLON_AND_BLANK: LazyLock<JsRegex> = LazyLock::new(|| regex(r":\s", "u"));
static PLAIN_SCALAR: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^[A-Za-z0-9_./@*][A-Za-z0-9_./@*\s()-]*$", "u"));

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A file of an agent.
pub struct ParseSubagentMarkdownInput<'a> {
    /// The file's text.
    pub content: &'a str,
    /// The file's path, for the answer.
    pub path: &'a str,
    /// Where the agent is defined.
    pub scope: AgentScope,
}

/// What a file is read as.
pub enum ParseSubagentMarkdownResult {
    /// The agent.
    Agent(Box<AgentSummary>),
    /// Why the file holds none.
    Diagnostic(AgentDiagnostic),
}

/// Reads a file of an agent.
pub fn parse_subagent_markdown(
    input: &ParseSubagentMarkdownInput<'_>,
) -> ParseSubagentMarkdownResult {
    let normalized = input
        .content
        .strip_prefix('\u{feff}')
        .unwrap_or(input.content)
        .replace("\r\n", "\n");
    let Some((frontmatter, body)) = split_markdown_frontmatter(&normalized) else {
        return ParseSubagentMarkdownResult::Diagnostic(AgentDiagnostic {
            code: "agent_missing_frontmatter".to_owned(),
            message: format!(
                "Agent Markdown must include frontmatter: {path}",
                path = input.path
            ),
            path: Some(input.path.to_owned()),
        });
    };
    let values = parse_runtime_compatible_frontmatter(&frontmatter);
    let value = |key: &str| values.get(key);

    let Some(name) = value("name").and_then(scalar_string) else {
        return missing_required_diagnostic("name", input.path);
    };
    let Some(description) = value("description").and_then(read_description) else {
        return missing_required_diagnostic("description", input.path);
    };
    let mcp_servers = value("mcpServers").and_then(Value::as_array).cloned();
    if let Some(servers) = &mcp_servers
        && let Some(place) = find_number_not_finite(&frontmatter, servers)
    {
        return ParseSubagentMarkdownResult::Diagnostic(AgentDiagnostic {
            code: "agent_mcp_server_number_not_finite".to_owned(),
            message: format!(
                "Agent frontmatter has a number that is not finite at {place}: {path}",
                path = input.path
            ),
            path: Some(input.path.to_owned()),
        });
    }
    let source = if input.scope == AgentScope::BuiltIn {
        AgentSource::BuiltIn
    } else {
        AgentSource::User
    };
    ParseSubagentMarkdownResult::Agent(Box::new(AgentSummary {
        id: create_agent_state_id(AgentStateIdInput {
            name: &name,
            scope: input.scope,
            source,
        }),
        name,
        description,
        system_prompt: js_trim(&body).to_owned(),
        color: value("color").and_then(normalize_enum),
        model_selection: parse_subagent_markdown_selection(&values),
        default_model_selection: None,
        model_selection_override: None,
        tools: value("tools").and_then(parse_tool_spec_list),
        disallowed_tools: value("disallowedTools").and_then(parse_tool_spec_list),
        inject_agents_md: value("injectAgentsMd").and_then(parse_optional_boolean),
        skills: value("skills").and_then(parse_string_list),
        permission_mode: value("permissionMode").and_then(normalize_enum),
        max_turns: value("maxTurns").and_then(normalize_positive_integer),
        background: value("background").and_then(parse_optional_boolean),
        mcp_servers,
        path: input.path.to_owned(),
        scope: input.scope,
        source,
        enabled: true,
        read_only: Some(input.scope == AgentScope::BuiltIn),
        project_path: None,
        plugin_id: None,
        plugin_name: None,
        diagnostics: None,
    }))
}

/// The place of the first number in the servers that is not finite. A JSON value cannot hold one,
/// so the frontmatter is read a second time with a mark, a text that the servers do not hold, in
/// the place of each.
fn find_number_not_finite(frontmatter: &str, servers: &[Value]) -> Option<String> {
    let texts = servers.iter().map(Value::to_string).collect::<String>();
    let mut mark = "\u{ffff}".to_owned();
    while texts.contains(&mark) {
        mark.push('\u{ffff}');
    }
    let mut document = parse_yaml_frontmatter(frontmatter);
    if let Some(contents) = &mut document.contents {
        replace_not_finite(contents, NodeRole::Value, &|role, anchored, name| {
            (role == NodeRole::Value || anchored).then(|| format!("{mark}{name}"))
        });
    }
    let by_yaml = document
        .to_value()
        .ok()
        .and_then(|values| values.get("mcpServers").cloned())
        .filter(Value::is_array);
    let marked = by_yaml.or_else(|| {
        read_loose_frontmatter(frontmatter, |item| read_marked_item(item, &mark))
            .remove("mcpServers")
    })?;
    find_mark(&marked, &mark, "mcpServers")
}

/// An item of the loose rule, with the mark in the place of a number that is not finite: digits
/// beyond a double are null there, and one in an inline JSON mapping is the greatest double.
fn read_marked_item(item: &str, mark: &str) -> Value {
    let mut value = parse_scalar_value(item);
    if value.is_null() {
        return Value::String(mark.to_owned());
    }
    // serde_json refuses a number beyond a double, so the greatest double itself is no find.
    if value.is_object()
        && serde_json::from_str::<Value>(strip_inline_comment(js_trim(item))).is_err()
    {
        mark_greatest(&mut value, mark);
    }
    value
}

fn mark_greatest(value: &mut Value, mark: &str) {
    match value {
        Value::Number(number) if number.as_f64().map(f64::abs) == Some(f64::MAX) => {
            *value = Value::String(mark.to_owned());
        }
        Value::Array(items) => items.iter_mut().for_each(|item| mark_greatest(item, mark)),
        Value::Object(members) => members
            .values_mut()
            .for_each(|member| mark_greatest(member, mark)),
        _ => {}
    }
}

/// The place of the first text or key that begins with the mark, by members and positions alone.
fn find_mark(value: &Value, mark: &str, place: &str) -> Option<String> {
    match value {
        Value::String(text) => text.starts_with(mark).then(|| place.to_owned()),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(index, item)| find_mark(item, mark, &format!("{place}[{index}]"))),
        Value::Object(members) => members.iter().find_map(|(key, member)| {
            let marked_key = key.strip_prefix(mark);
            let name = marked_key.unwrap_or(key);
            let is_plain = !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
            let place = if is_plain {
                format!("{place}.{name}")
            } else {
                format!("{place}[{}]", quote(name))
            };
            find_mark(member, mark, &place).or_else(|| marked_key.map(|_| place))
        }),
        _ => None,
    }
}

/// Writes the file of an agent.
pub fn serialize_subagent_markdown(config: &SubAgentConfig) -> String {
    let mut lines = vec![
        format!("name: {}", format_quoted("name", &config.name)),
        format!(
            "description: {}",
            format_quoted("description", &config.description)
        ),
    ];
    append_scalar(&mut lines, "color", wire_text(&config.color).as_deref());
    if let Some(selection) = &config.model_selection {
        let model = format_subagent_markdown_model(selection);
        append_scalar(&mut lines, "model", Some(&model));
        let level = selection
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.as_deref());
        append_scalar(&mut lines, "thoughtLevel", level);
    }
    append_list(&mut lines, "tools", config.tools.as_deref());
    append_list(
        &mut lines,
        "disallowedTools",
        config.disallowed_tools.as_deref(),
    );
    append_list(&mut lines, "skills", config.skills.as_deref());
    append_scalar(
        &mut lines,
        "permissionMode",
        wire_text(&config.permission_mode).as_deref(),
    );
    if let Some(max_turns) = config.max_turns {
        lines.push(format!("maxTurns: {max_turns}"));
    }
    if let Some(background) = config.background {
        lines.push(format!("background: {background}"));
    }
    if let Some(inject) = config.inject_agents_md {
        lines.push(format!("injectAgentsMd: {inject}"));
    }
    append_mcp_servers(&mut lines, config.mcp_servers.as_deref());
    format!(
        "---\n{}\n---\n{}",
        lines.join("\n"),
        format_body(&config.system_prompt)
    )
}

/// The frontmatter and the body; `None` when there is no frontmatter or an empty one.
fn split_markdown_frontmatter(normalized: &str) -> Option<(String, String)> {
    let lines: Vec<&str> = normalized.split('\n').collect();
    let is_fence = |line: &&str| js_trim(line) == "---";
    if !normalized.starts_with("---") || !is_fence(&lines[0]) {
        return None;
    }
    let end = 1 + lines[1..].iter().position(is_fence)?;
    let frontmatter = lines[1..end].join("\n");
    (!frontmatter.is_empty()).then(|| (frontmatter, lines[end + 1..].join("\n")))
}

/// The loose values over YAML's, but for a list of MCP servers, which is YAML's.
fn parse_runtime_compatible_frontmatter(frontmatter: &str) -> Map<String, Value> {
    let mut values = match parse_yaml_frontmatter(frontmatter).to_value() {
        Ok(Value::Object(values)) => values,
        _ => Map::new(),
    };
    let servers = values
        .get("mcpServers")
        .filter(|servers| servers.is_array())
        .cloned();
    values.extend(parse_loose_frontmatter(frontmatter));
    if let Some(servers) = servers {
        values.insert("mcpServers".to_owned(), servers);
    }
    values
}

/// YAML's nodes, in which a key that is a number and not finite is its JavaScript text already: a
/// JSON value could not hold it. One with an anchor stays, for an alias can use it as a number.
fn parse_yaml_frontmatter(frontmatter: &str) -> yaml::Document {
    let mut document = yaml::parse_document(frontmatter);
    if let Some(contents) = &mut document.contents {
        replace_not_finite(contents, NodeRole::Value, &|role, anchored, name| {
            (role == NodeRole::Key && !anchored).then_some(name)
        });
    }
    document
}

/// What a YAML node is to the value it stands in.
#[derive(Clone, Copy, PartialEq)]
enum NodeRole {
    Value,
    Key,
    /// Below a key that is a collection.
    WithinKey,
}

/// Puts a text in the place of each number that is not finite and for which `text_of` has one. It
/// is asked with the node's role, whether the node has an anchor, and the number's text.
fn replace_not_finite(
    node: &mut yaml::Node,
    role: NodeRole,
    text_of: &dyn Fn(NodeRole, bool, String) -> Option<String>,
) {
    let anchored = node.anchor.is_some();
    let (key_role, value_role) = match role {
        NodeRole::Value => (NodeRole::Key, NodeRole::Value),
        NodeRole::Key | NodeRole::WithinKey => (NodeRole::WithinKey, NodeRole::WithinKey),
    };
    match &mut node.kind {
        yaml::Kind::Scalar(scalar) => {
            if let yaml::ScalarValue::Num(number) = scalar.value
                && !number.is_finite()
                && let Some(text) = text_of(role, anchored, to_js_string(number))
            {
                scalar.value = yaml::ScalarValue::Str(text);
            }
        }
        yaml::Kind::Seq(seq) => {
            for item in &mut seq.items {
                replace_not_finite(item, value_role, text_of);
            }
        }
        yaml::Kind::Map(map) => {
            for pair in &mut map.items {
                replace_not_finite(&mut pair.key, key_role, text_of);
                if let Some(value) = &mut pair.value {
                    replace_not_finite(value, value_role, text_of);
                }
            }
        }
        yaml::Kind::Alias(_) => {}
    }
}

fn parse_loose_frontmatter(frontmatter: &str) -> Map<String, Value> {
    read_loose_frontmatter(frontmatter, parse_scalar_value)
}

/// The loose rule, with the reader of a list's items handed in.
fn read_loose_frontmatter(
    frontmatter: &str,
    read_item: impl Fn(&str) -> Value,
) -> Map<String, Value> {
    let mut values = Map::new();
    let mut pending_list_key: Option<String> = None;
    for raw_line in frontmatter.split('\n') {
        let line = raw_line.trim_end_matches(is_js_whitespace);
        let content = js_trim(line);
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        if let Some(key) = &pending_list_key
            && let Some(item) = LIST_ITEM.captures(line)
        {
            let item = read_item(item.get(1).map_or("", |item| item.as_str()));
            if let Some(Value::Array(items)) = values.get_mut(key) {
                items.push(item);
            }
            continue;
        }
        pending_list_key = None;
        let Some(key_value) = KEY_VALUE.captures(line) else {
            continue;
        };
        let group = |index| key_value.get(index).map_or("", |group| group.as_str());
        let key = group(1).to_owned();
        if js_trim(group(2)).is_empty() {
            values.insert(key.clone(), Value::Array(Vec::new()));
            pending_list_key = Some(key);
        } else {
            values.insert(key, parse_scalar_value(group(2)));
        }
    }
    values
}

fn parse_scalar_value(raw_value: &str) -> Value {
    let value = strip_inline_comment(js_trim(raw_value));
    match value {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ if is_digits(value) => {
            return canonical(parse_js_number(value)).map_or(Value::Null, Value::Number);
        }
        _ => {}
    }
    if value.starts_with('[') && value.ends_with(']') {
        return split_top_level_list(&value[1..value.len() - 1])
            .iter()
            .map(|item| Value::String(unquote_scalar(strip_inline_comment(js_trim(item)))))
            .collect();
    }
    if value.starts_with('{') && value.ends_with('}') {
        // An invalid inline mapping stays a text, which the strict readers behind this refuse.
        return js_json_parse(value).unwrap_or_else(|_| Value::String(value.to_owned()));
    }
    Value::String(unquote_scalar(value))
}

fn strip_inline_comment(value: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut previous: Option<char> = None;
    for (index, char) in value.char_indices() {
        if matches!(char, '"' | '\'') && previous != Some('\\') {
            quote = match quote {
                Some(open) if open == char => None,
                open => open.or(Some(char)),
            };
        }
        if quote.is_none() && char == '#' && previous.is_some_and(is_js_whitespace) {
            return value[..index].trim_end_matches(is_js_whitespace);
        }
        previous = Some(char);
    }
    value
}

fn split_top_level_list(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0_usize;
    for char in value.chars() {
        match (char, quote) {
            ('"' | '\'', None) => quote = Some(char),
            (_, Some(open)) if open == char => quote = None,
            ('(', None) => depth += 1,
            (')', None) => depth = depth.saturating_sub(1),
            (',', None) if depth == 0 => {
                push_trimmed(&mut items, &mut current);
                continue;
            }
            _ => {}
        }
        current.push(char);
    }
    push_trimmed(&mut items, &mut current);
    items
}

/// Ends an item: what stands in `current` goes into the list unless it is blank.
fn push_trimmed(items: &mut Vec<String>, current: &mut String) {
    let item = js_trim(current);
    if !item.is_empty() {
        items.push(item.to_owned());
    }
    current.clear();
}

fn unquote_scalar(value: &str) -> String {
    let quoted_by = |quote| value.starts_with(quote) && value.ends_with(quote);
    if quoted_by('"') || quoted_by('\'') {
        utf16::slice(value, 1, -1)
    } else {
        value.to_owned()
    }
}

fn missing_required_diagnostic(field: &str, path: &str) -> ParseSubagentMarkdownResult {
    ParseSubagentMarkdownResult::Diagnostic(AgentDiagnostic {
        code: "agent_missing_required_frontmatter".to_owned(),
        message: format!("Agent frontmatter must include {field}: {path}"),
        path: Some(path.to_owned()),
    })
}

fn scalar_string(value: &Value) -> Option<String> {
    let text = js_trim(value.as_str()?);
    (!text.is_empty()).then(|| text.to_owned())
}

fn read_description(value: &Value) -> Option<String> {
    scalar_string(value).map(|text| text.replace("\\n", "\n"))
}

/// A member of an enum by its wire name.
fn normalize_enum<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(Value::String(scalar_string(value)?)).ok()
}

fn parse_optional_boolean(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(value) => Some(*value),
        Value::String(text) if text.eq_ignore_ascii_case("true") => Some(true),
        Value::String(text) if text.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn normalize_positive_integer(value: &Value) -> Option<u64> {
    let number = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) if is_digits(text) => parse_js_number(text),
        _ => return None,
    };
    // The conversion holds a number above the range at the greatest one.
    (number > 0.0 && (number.fract() == 0.0 || number.is_infinite())).then_some(number as u64)
}

fn parse_string_list(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Array(items) => trimmed_texts(items),
        Value::String(text) => non_empty_list(
            text.split(|char| char == ',' || is_js_whitespace(char))
                .map(str::to_owned)
                .collect(),
        ),
        _ => None,
    }
}

fn parse_tool_spec_list(value: &Value) -> Option<Vec<String>> {
    let text = match value {
        Value::Array(items) => return trimmed_texts(items),
        Value::String(text) => text,
        _ => return None,
    };
    let mut result = Vec::new();
    let mut current = String::new();
    let mut depth = 0_usize;
    for char in text.chars() {
        match char {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && (char == ',' || is_js_whitespace(char)) {
            push_trimmed(&mut result, &mut current);
        } else {
            current.push(char);
        }
    }
    push_trimmed(&mut result, &mut current);
    non_empty_list(result)
}

fn trimmed_texts(items: &[Value]) -> Option<Vec<String>> {
    non_empty_list(
        items
            .iter()
            .filter_map(Value::as_str)
            .map(|item| js_trim(item).to_owned())
            .collect(),
    )
}

fn non_empty_list(mut values: Vec<String>) -> Option<Vec<String>> {
    values.retain(|item| !item.is_empty());
    (!values.is_empty()).then_some(values)
}

/// The wire name of an enum's member.
fn wire_text<T: serde::Serialize>(value: &Option<T>) -> Option<String> {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => Some(text),
        _ => None,
    }
}

fn append_scalar(lines: &mut Vec<String>, key: &str, value: Option<&str>) {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        let text = readable_text(value, format_yaml_scalar(value), |text| {
            is_read_as(&format!("{key}: {text}"), key, value)
        });
        lines.push(format!("{key}: {text}"));
    }
}

fn append_list(lines: &mut Vec<String>, key: &str, values: Option<&[String]>) {
    let Some(values) = values.filter(|values| !values.is_empty()) else {
        return;
    };
    lines.push(format!("{key}:"));
    for value in values {
        let text = readable_text(value, format_yaml_scalar(value), |text| {
            let list = format!("{key}:\n  - {text}");
            let read = parse_loose_frontmatter(&list).remove(key);
            let read = read.as_ref().and_then(parse_string_list);
            read.is_some_and(|items| items == [value.as_str()]) && yaml::parse(&list).is_ok()
        });
        lines.push(format!("  - {text}"));
    }
}

/// The MCP servers are read by YAML's rule. The original's text of a name is read back but for one
/// that YAML reads as a number: that one is in double quotes here.
fn append_mcp_servers(lines: &mut Vec<String>, values: Option<&[Value]>) {
    let Some(values) = values.filter(|values| !values.is_empty()) else {
        return;
    };
    if let Some(names) = values.iter().map(Value::as_str).collect::<Option<Vec<_>>>() {
        lines.push("mcpServers:".to_owned());
        lines.extend(names.into_iter().map(|name| {
            let text = format_yaml_scalar(name);
            let is_number = yaml::parse_document(&text).contents.is_some_and(|node| {
                matches!(node.kind, yaml::Kind::Scalar(scalar)
                    if matches!(scalar.value, yaml::ScalarValue::Num(_)))
            });
            if is_number {
                format!("  - \"{}\"", escape_yaml_string(name))
            } else {
                format!("  - {text}")
            }
        }));
        return;
    }
    // Saving writes the whole frontmatter anew: servers that are mappings keep their structure.
    let options = StringifyOptions {
        line_width: 0,
        ..StringifyOptions::default()
    };
    let servers = serde_json::json!({ "mcpServers": values });
    let text = yaml::stringify_with(&servers, &options);
    lines.push(text.trim_end_matches(is_js_whitespace).to_owned());
}

/// A name or a description, which the original always quotes.
fn format_quoted(key: &str, value: &str) -> String {
    let original = format!("\"{}\"", escape_yaml_string(value));
    // The reader turns the two characters of an escaped line break in a description into one.
    let line = if key == "description" {
        value.replace('\n', "\\n")
    } else {
        value.to_owned()
    };
    readable_text(&line, original, |text| {
        is_read_as(&format!("{key}: {text}"), key, value)
    })
}

/// The original's text if it is read back, else the first other text that is, else the original's
/// (see the header).
fn readable_text(value: &str, original: String, is_read_back: impl Fn(&str) -> bool) -> String {
    if is_read_back(&original) {
        return original;
    }
    [format!("'{value}'"), value.to_owned()]
        .into_iter()
        .find(|text| is_read_back(text))
        .unwrap_or(original)
}

/// Whether the loose rule reads the line's value as `value` and YAML accepts the line.
fn is_read_as(line: &str, key: &str, value: &str) -> bool {
    let read = parse_loose_frontmatter(line).remove(key);
    let read = read.as_ref().and_then(if key == "description" {
        read_description
    } else {
        scalar_string
    });
    read.as_deref() == Some(value) && yaml::parse(line).is_ok()
}

fn format_yaml_scalar(value: &str) -> String {
    if is_safe_plain_yaml_scalar(value) {
        value.to_owned()
    } else {
        format!("\"{}\"", escape_yaml_string(value))
    }
}

fn is_safe_plain_yaml_scalar(value: &str) -> bool {
    !value.is_empty()
        && js_trim(value) == value
        && !WORD_SCALAR.is_match(value)
        && !NUMBER_SCALAR.is_match(value)
        && !INDICATOR.is_match(value)
        && !value.contains('#')
        && !COLON_AND_BLANK.is_match(value)
        && PLAIN_SCALAR.is_match(value)
}

fn escape_yaml_string(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn format_body(system_prompt: &str) -> String {
    match js_trim(system_prompt) {
        "" => "\n".to_owned(),
        body => format!("\n{body}\n"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_json::js_parse::js_json_parse;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/subagent_markdown_probe.out");
    const TEXTS: &str = include_str!("../../../../lanes/t26/subagent_markdown_texts_probe.out");
    const PATH: &str = "/invented/audit.md";

    fn rows(record: &str, kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = record
            .lines()
            .map(|line| js_json_parse(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    fn text<'a>(value: &'a Value, name: &str) -> &'a str {
        value[name].as_str().expect("a text")
    }

    fn read(content: &str, scope: AgentScope) -> ParseSubagentMarkdownResult {
        parse_subagent_markdown(&ParseSubagentMarkdownInput {
            content,
            path: PATH,
            scope,
        })
    }

    fn agent(content: &str) -> Option<AgentSummary> {
        match read(content, AgentScope::User) {
            ParseSubagentMarkdownResult::Agent(agent) => Some(*agent),
            ParseSubagentMarkdownResult::Diagnostic(_) => None,
        }
    }

    /// Equality of JSON values in which a number is its value, not its type.
    fn same(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
            (Value::Array(left), Value::Array(right)) => {
                left.len() == right.len() && left.iter().zip(right).all(|(a, b)| same(a, b))
            }
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len()
                    && left
                        .iter()
                        .all(|(key, a)| right.get(key).is_some_and(|b| same(a, b)))
            }
            _ => left == right,
        }
    }

    fn is_answer(result: &ParseSubagentMarkdownResult, answer: &Value) -> bool {
        let answered = match result {
            ParseSubagentMarkdownResult::Agent(agent) => json!({ "agent": agent }),
            ParseSubagentMarkdownResult::Diagnostic(diagnostic) => {
                json!({ "diagnostic": diagnostic })
            }
        };
        let mut answer = answer.clone();
        // The recorded difference: turns above the type's range are the greatest it holds.
        if let Some(turns) = answer.pointer_mut("/agent/maxTurns")
            && turns.as_f64().is_some_and(|turns| turns > u64::MAX as f64)
        {
            *turns = json!(u64::MAX);
        }
        same(&answered, &answer)
    }

    /// How many of the fields that a user writes freely are read back as they were.
    fn kept(content: &str, config: &SubAgentConfig) -> usize {
        agent(content).map_or(0, |agent| {
            [
                agent.name == config.name,
                agent.description == config.description,
                agent.tools == config.tools,
                agent.disallowed_tools == config.disallowed_tools,
                agent.skills == config.skills,
                agent.system_prompt == config.system_prompt,
            ]
            .into_iter()
            .filter(|kept| *kept)
            .count()
        })
    }

    /// Whether the port writes another text than the original; it may only where that is read
    /// back better.
    fn writes_another(config: &Value, original: &str, case: &str) -> bool {
        let config: SubAgentConfig =
            serde_json::from_value(config.clone()).unwrap_or_else(|_| panic!("{case}: no config"));
        let written = serialize_subagent_markdown(&config);
        if written == original {
            return false;
        }
        assert!(
            kept(&written, &config) > kept(original, &config),
            "{case}: another text that is read no better"
        );
        true
    }

    #[test]
    fn files_are_read_as_the_rows_say() {
        for (index, row) in rows(RECORD, "parse", 146).iter().enumerate() {
            let scope = serde_json::from_value(row["scope"].clone()).expect("a scope");
            let content = text(row, "content");
            let result = read(content, scope);
            // The record shows the number that is not finite as null.
            let as_expected = if content.contains("1e400") {
                is_refused(&result, "mcpServers[4]")
            } else {
                is_answer(&result, &row["answer"])
            };
            assert!(as_expected, "parse row {index}");
        }
    }

    /// Whether the answer is the diagnostic of the number at `place`, to the letter.
    fn is_refused(result: &ParseSubagentMarkdownResult, place: &str) -> bool {
        let ParseSubagentMarkdownResult::Diagnostic(diagnostic) = result else {
            return false;
        };
        diagnostic.code == "agent_mcp_server_number_not_finite"
            && diagnostic.message
                == format!("Agent frontmatter has a number that is not finite at {place}: {PATH}")
            && diagnostic.path.as_deref() == Some(PATH)
    }

    /// The recorded deviation: the original loads such a server and writes `.inf` again.
    #[test]
    fn a_number_of_a_server_that_is_not_finite_is_refused_and_named() {
        let (mut failed, mut refused) = (Vec::new(), 0);
        for (index, row) in rows(NUMBERS, "number", 76).iter().enumerate() {
            let result = read(text(row, "content"), AgentScope::User);
            let as_expected = if let Some(place) = row["place"].as_str() {
                refused += 1;
                is_refused(&result, place)
            } else if !is_answer(&result, &row["answer"]) {
                false
            } else if let ParseSubagentMarkdownResult::Agent(agent) = &result {
                let config = serde_json::from_value(row["answer"]["agent"].clone());
                let written = serialize_subagent_markdown(&config.expect("a config"));
                // One text of the original turns a server's name into such a number.
                let is_text = row["againPlace"].is_string() || row["text"] == written.as_str();
                let again = read(&written, AgentScope::User);
                is_text
                    && matches!(again, ParseSubagentMarkdownResult::Agent(again)
                        if again.mcp_servers == agent.mcp_servers)
            } else {
                true
            };
            if !as_expected {
                failed.push(index);
            }
        }
        assert!(failed.is_empty(), "number rows {failed:?}");
        assert_eq!(refused, 40);
    }

    /// The writer's rule for a list of names: the original's text where its settings' reader reads
    /// that back, else double quotes, which both of its readers read back.
    #[test]
    fn a_server_name_is_written_as_a_text_that_the_original_reads_back() {
        let (mut failed, mut others) = (Vec::new(), 0);
        for (index, row) in rows(NAMES, "name", 42).iter().enumerate() {
            let servers = json!([row["name"], "z"]);
            let is_kept = row["original"]["settings"] == servers;
            let by_both =
                row["quoted"]["settings"] == servers && row["quoted"]["runtime"] == servers;
            let line = if is_kept {
                text(row, "line").to_owned()
            } else {
                others += 1;
                format!("  - \"{}\"\n", text(row, "name"))
            };
            let config = json!({
                "name": "audit", "description": "audits", "systemPrompt": "Body", "mcpServers": servers,
            });
            let config = serde_json::from_value(config).expect("a config");
            let written = serialize_subagent_markdown(&config);
            let is_line = written.contains(&format!("\nmcpServers:\n{line}  - z\n---\n"));
            let read_back = agent(&written).is_some_and(|agent| {
                agent.mcp_servers.map(Value::Array).as_ref() == Some(&servers)
            });
            if !is_line || !read_back || !(is_kept || by_both) {
                // The line of the record: the first is `meta`.
                failed.push(index + 2);
            }
        }
        assert!(
            failed.is_empty(),
            "names, by the record's lines: {failed:?}"
        );
        assert_eq!(others, 10);
    }

    const NUMBERS: &str = include_str!("../../../../lanes/t26/subagent_markdown_numbers_probe.out");
    const NAMES: &str = include_str!("../../../../lanes/t26/subagent_markdown_names_probe.out");

    #[test]
    fn files_are_written_as_the_rows_say() {
        let others = rows(RECORD, "write", 85)
            .iter()
            .enumerate()
            .filter(|(index, row)| {
                writes_another(
                    &row["config"],
                    text(row, "text"),
                    &format!("write row {index}"),
                )
            })
            .count();
        assert_eq!(others, 3);
    }

    #[test]
    fn written_files_are_read_and_written_again_as_the_rows_say() {
        for (index, row) in rows(RECORD, "round", 85).iter().enumerate() {
            let result = read(text(row, "text"), AgentScope::User);
            assert!(is_answer(&result, &row["answer"]), "round row {index}");
            if let Some(again) = row["again"].as_str() {
                let case = format!("round row {index}");
                writes_another(&row["answer"]["agent"], again, &case);
            }
        }
    }

    /// The writer's rule: the original's text where it is read back, else the first other text
    /// that both of the original's readers read back, else the original's.
    #[test]
    fn a_value_is_written_as_a_text_that_the_original_reads_back() {
        let rows = rows(TEXTS, "text", 810);
        let mut others = 0;
        for (index, forms) in rows.chunks(5).enumerate() {
            let (field, value) = (text(&forms[0], "field"), text(&forms[0], "value"));
            let read_back = |form: &Value| form["whole"] == true && form["read"] == value;
            let by_both = |form: &&Value| {
                let runtime = form["runtime"].as_str().map(|text| {
                    if field == "description" {
                        text.replace("\\n", "\n")
                    } else {
                        text.to_owned()
                    }
                });
                read_back(form) && runtime.as_deref() == Some(value)
            };
            let chosen = if read_back(&forms[0]) {
                &forms[0]
            } else {
                forms[1..3].iter().find(by_both).unwrap_or(&forms[0])
            };
            let mut config = json!({ "name": "NN", "description": "DD", "systemPrompt": "Body" });
            config[field] = if field == "skills" {
                json!([value, "zz"])
            } else {
                json!(value)
            };
            let config = serde_json::from_value(config).expect("a config");
            let written = serialize_subagent_markdown(&config);
            let line = match field {
                "name" => format!("---\nname: {}\n", text(chosen, "text")),
                "description" => format!("\ndescription: {}\n---\n", text(chosen, "text")),
                _ => format!("\nskills:\n  - {}\n  - zz\n---\n", text(chosen, "text")),
            };
            assert!(written.contains(&line), "{field} value {}", index % 54);
            if chosen["form"] != "original" {
                others += 1;
                let agent = agent(&written).expect("an agent");
                let read = match field {
                    "name" => agent.name,
                    "description" => agent.description,
                    _ => agent.skills.expect("skills").remove(0),
                };
                assert!(read == value, "{field} value {}: read back", index % 54);
            }
        }
        assert!(others > 60, "{others} other texts");
    }
}
