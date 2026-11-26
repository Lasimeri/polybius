//! Port of `packages/shared/src/subagent-profile-parser.ts`: parsing an agent profile from its
//! Markdown file.
//!
//! Differences from the TypeScript: the input object is [`ParseAgentProfileInput`] and the result
//! object [`ParsedAgentProfile`]; the closed sets of colors, permission modes and memory scopes
//! are read through the serde names of their enums.

use serde::de::DeserializeOwned;
use serde_json::Value;
use zc_json::number::{is_js_whitespace, parse_js_number};

use crate::subagent_markdown_selection::parse_subagent_markdown_selection;
use crate::subagent_profile::{
    AgentMemoryScope, AgentProfile, AgentProfileParseDiagnostic, AgentProfileSource,
};
use crate::subagent_profile_frontmatter::{parse_agent_frontmatter, split_markdown_frontmatter};
use crate::subagents_types::{AgentColor, AgentPermissionMode};
use zc_json::Maybe;

/// The input of [`parse_agent_profile_from_markdown`].
#[derive(Debug, Clone, Copy)]
pub struct ParseAgentProfileInput<'a> {
    /// The Markdown content.
    pub content: &'a str,
    /// The file path.
    pub path: Option<&'a str>,
    /// Where the profile comes from.
    pub source: AgentProfileSource,
}

/// The result of [`parse_agent_profile_from_markdown`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedAgentProfile {
    /// A diagnostic (with or without a profile).
    pub diagnostic: Option<AgentProfileParseDiagnostic>,
    /// The profile.
    pub profile: Option<AgentProfile>,
}

fn inline(path: Option<&str>) -> &str {
    path.unwrap_or("<inline>")
}

fn diagnostic(code: &str, message: String, path: Option<&str>) -> AgentProfileParseDiagnostic {
    AgentProfileParseDiagnostic {
        code: code.to_string(),
        message,
        path: path.map(str::to_string),
    }
}

/// `parseAgentProfileFromMarkdown`.
pub fn parse_agent_profile_from_markdown(input: ParseAgentProfileInput<'_>) -> ParsedAgentProfile {
    let parsed = split_markdown_frontmatter(input.content);
    let Some(frontmatter_text) = parsed.frontmatter.filter(|text| !text.is_empty()) else {
        return ParsedAgentProfile {
            diagnostic: Some(diagnostic(
                "agent_missing_frontmatter",
                format!(
                    "Agent Markdown must include frontmatter: {}",
                    inline(input.path)
                ),
                input.path,
            )),
            profile: None,
        };
    };

    let parsed_frontmatter = parse_agent_frontmatter(&frontmatter_text);
    let frontmatter = &parsed_frontmatter.values;
    let name = scalar_string(frontmatter.get("name"));
    let description =
        scalar_string(frontmatter.get("description")).map(|text| text.replace("\\n", "\n"));
    let Some(name) = name else {
        return missing_required_diagnostic("name", input.path);
    };
    let Some(description) = description else {
        return missing_required_diagnostic("description", input.path);
    };

    let model_selection = parse_subagent_markdown_selection(frontmatter);
    let color: Option<AgentColor> = closed_value(scalar_string(frontmatter.get("color")));
    let parsed_permission_mode: Option<AgentPermissionMode> =
        closed_value(scalar_string(frontmatter.get("permissionMode")));
    // Fix: a project-level subagent markdown is repository input and must not lift the child
    // runtime to bypass / yolo through frontmatter; project-level declarations are stripped
    // here. Plugin profiles are also parsed with source: "user" and are not stripped here; the
    // plugin loader marks permissionModeRestrictOnly, and when the child session is derived core
    // only takes a mode stricter than the parent session's.
    let permission_mode = if input.source == AgentProfileSource::Project {
        None
    } else {
        parsed_permission_mode
    };
    let max_turns = normalize_positive_integer(frontmatter.get("maxTurns"));
    let memory = parse_agent_memory_scope(frontmatter.get("memory"));
    let memory_diagnostic = (frontmatter.contains_key("memory") && memory.is_none()).then(|| {
        diagnostic(
            "agent_invalid_memory_scope",
            format!(
                "Agent frontmatter memory must be user, project, or local: {}",
                inline(input.path)
            ),
            input.path,
        )
    });
    let mcp_servers = match parsed_frontmatter.mcp_servers {
        Maybe::Null => {
            return ParsedAgentProfile {
                diagnostic: Some(diagnostic(
                    "agent_invalid_mcp_servers",
                    format!(
                        "Agent frontmatter mcpServers must be a list of parent server names: {}",
                        inline(input.path)
                    ),
                    input.path,
                )),
                profile: None,
            };
        }
        Maybe::Absent => None,
        Maybe::Value(servers) => Some(servers),
    };

    let tools = optional_list(ListKey::Tools, frontmatter.get("tools"));
    ParsedAgentProfile {
        diagnostic: memory_diagnostic,
        profile: Some(AgentProfile {
            background: optional_boolean(frontmatter.get("background")),
            color,
            description,
            disallowed_tools: optional_list(
                ListKey::DisallowedTools,
                frontmatter.get("disallowedTools"),
            ),
            inject_agents_md: optional_boolean(frontmatter.get("injectAgentsMd")),
            max_turns,
            mcp_servers,
            memory,
            model_selection,
            name,
            path: input
                .path
                .filter(|path| !path.is_empty())
                .map(str::to_string),
            permission_mode,
            permission_mode_restrict_only: None,
            skills: optional_list(ListKey::Skills, frontmatter.get("skills")),
            source: input.source,
            system_prompt: parsed.body.trim_matches(is_js_whitespace).to_string(),
            tools,
        }),
    }
}

/// A value of a closed string set, read through its serde name.
fn closed_value<T: DeserializeOwned>(value: Option<String>) -> Option<T> {
    serde_json::from_value(Value::String(value?)).ok()
}

fn parse_agent_memory_scope(value: Option<&Value>) -> Option<AgentMemoryScope> {
    match value {
        Some(Value::String(text)) => closed_value(Some(text.clone())),
        _ => None,
    }
}

fn missing_required_diagnostic(field: &str, path: Option<&str>) -> ParsedAgentProfile {
    ParsedAgentProfile {
        diagnostic: Some(diagnostic(
            "agent_missing_required_frontmatter",
            format!("Agent frontmatter must include {field}: {}", inline(path)),
            path,
        )),
        profile: None,
    }
}

fn parse_tool_list(value: Option<&Value>) -> Option<Vec<String>> {
    match value {
        Some(Value::Array(_)) => normalize_tool_names(normalize_string_list(value)),
        Some(Value::String(text)) => {
            let mut result = Vec::new();
            let mut current = String::new();
            let mut paren_depth = 0usize;
            for char in text.chars() {
                if char == '(' {
                    paren_depth += 1;
                }
                if char == ')' {
                    paren_depth = paren_depth.saturating_sub(1);
                }
                if paren_depth == 0 && (char == ',' || is_js_whitespace(char)) {
                    let trimmed = current.trim_matches(is_js_whitespace);
                    if !trimmed.is_empty() {
                        result.push(trimmed.to_string());
                    }
                    current.clear();
                    continue;
                }
                current.push(char);
            }
            let trimmed = current.trim_matches(is_js_whitespace);
            if !trimmed.is_empty() {
                result.push(trimmed.to_string());
            }
            normalize_tool_names(Some(result))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKey {
    DisallowedTools,
    Skills,
    Tools,
}

fn optional_list(key: ListKey, value: Option<&Value>) -> Option<Vec<String>> {
    let list = if key == ListKey::Skills {
        normalize_string_list(value)
    } else {
        parse_tool_list(value)
    };
    if let Some(list) = list.filter(|list| !list.is_empty()) {
        return Some(list);
    }
    if key == ListKey::Tools && matches!(value, Some(Value::Array(_))) {
        return Some(Vec::new());
    }
    None
}

fn optional_boolean(value: Option<&Value>) -> Option<bool> {
    match value {
        Some(Value::Bool(flag)) => Some(*flag),
        Some(Value::String(text)) => match text.to_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn normalize_string_list(value: Option<&Value>) -> Option<Vec<String>> {
    let list: Vec<String> = match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(text) if !text.is_empty() => Some(text.clone()),
                _ => None,
            })
            .collect(),
        Some(Value::String(text)) => text
            .split(|char: char| char == ',' || is_js_whitespace(char))
            .map(|item| item.trim_matches(is_js_whitespace))
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect(),
        _ => return None,
    };
    (!list.is_empty()).then_some(list)
}

fn scalar_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => {
            let trimmed = text.trim_matches(is_js_whitespace);
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        _ => None,
    }
}

fn normalize_positive_integer(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Number(number)) => {
            let number = number.as_f64()?;
            (number.is_finite() && number.fract() == 0.0 && number > 0.0).then_some(number as u64)
        }
        Some(Value::String(text))
            if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let parsed = parse_js_number(text);
            (parsed > 0.0).then_some(parsed as u64)
        }
        _ => None,
    }
}

fn normalize_tool_names(values: Option<Vec<String>>) -> Option<Vec<String>> {
    let names: Vec<String> = values?
        .iter()
        .map(|value| tool_name_from_spec(value))
        .filter(|item| !item.is_empty())
        .collect();
    (!names.is_empty()).then_some(names)
}

fn tool_name_from_spec(value: &str) -> String {
    let trimmed = value.trim_matches(is_js_whitespace);
    match trimmed.find('(') {
        None => trimmed.to_string(),
        Some(paren_index) => trimmed[..paren_index]
            .trim_matches(is_js_whitespace)
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_profiles_and_diagnostics() {
        let parsed = parse_agent_profile_from_markdown(ParseAgentProfileInput {
            content: "---\nname: reviewer\ndescription: Reviews\\ncode\ncolor: blue\npermissionMode: bypassPermissions\ntools: Read, Bash(git *) Grep\nmaxTurns: \"5\"\nmemory: team\nbackground: TRUE\n---\n  body  \n",
            path: Some("/a.md"),
            source: AgentProfileSource::Project,
        });
        let profile = parsed.profile.expect("a profile");
        assert_eq!(profile.description, "Reviews\ncode");
        assert_eq!(profile.color, Some(AgentColor::Blue));
        assert_eq!(profile.permission_mode, None);
        assert_eq!(
            profile.tools,
            Some(vec![
                "Read".to_string(),
                "Bash".to_string(),
                "Grep".to_string()
            ])
        );
        assert_eq!(profile.max_turns, Some(5));
        assert_eq!(profile.background, Some(true));
        assert_eq!(profile.system_prompt, "body");
        assert_eq!(
            parsed.diagnostic.map(|diagnostic| diagnostic.code),
            Some("agent_invalid_memory_scope".to_string())
        );
        let missing = parse_agent_profile_from_markdown(ParseAgentProfileInput {
            content: "no frontmatter",
            path: None,
            source: AgentProfileSource::User,
        });
        assert_eq!(
            missing.diagnostic.map(|diagnostic| diagnostic.message),
            Some("Agent Markdown must include frontmatter: <inline>".to_string())
        );
        let no_name = parse_agent_profile_from_markdown(ParseAgentProfileInput {
            content: "---\ndescription: d\n---\n",
            path: None,
            source: AgentProfileSource::User,
        });
        assert_eq!(
            no_name.diagnostic.map(|diagnostic| diagnostic.message),
            Some("Agent frontmatter must include name: <inline>".to_string())
        );
        let empty_tools = parse_agent_profile_from_markdown(ParseAgentProfileInput {
            content: "---\nname: n\ndescription: d\ntools: []\n---\n",
            path: None,
            source: AgentProfileSource::User,
        });
        assert_eq!(
            empty_tools.profile.and_then(|profile| profile.tools),
            Some(Vec::new())
        );
    }
}
