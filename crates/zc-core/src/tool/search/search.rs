//! Port of `apps/zcode-cli/packages/core/src/tool/search/search.ts` (107 lines): the ranking
//! of ToolSearch queries over the candidate catalog.
//!
//! Differences from the original:
//! - The keyword pattern `new RegExp("\\b" + escaped(term) + "\\b")` ([`keyword_pattern`],
//!   with the original's escape pattern) and `/^mcp__(.+?)__(.+)$/` ([`split_mcp_name`]) are
//!   `zc_regex` patterns. The splits and replacements of `tokenize` and the query
//!   (`/\s+/`, `/[\s_.]+/`, `/([a-z])([A-Z])/g`, `/_/g`) stay hand-written character loops
//!   (pinned by the tests below); FOUNDATIONS supports their features, so they are the next
//!   candidates for the same change.
//! - `maxResults` is `Option<usize>`; `None` is `TOOL_SEARCH_DEFAULT_RESULTS`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use zc_regex::JsRegex;

use zc_contracts::tools::tool_search::{TOOL_SEARCH_DEFAULT_RESULTS, ToolSearchCandidate};
use zc_json::number::is_js_whitespace;

use crate::mcp::name::to_model_visible_mcp_name_part;

struct NameTokens {
    coarse: Vec<String>,
    parts: Vec<String>,
    full: String,
    mcp: bool,
}

fn is_line_terminator(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// A pattern of the original compiled once.
fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
    slot.get_or_init(|| {
        JsRegex::new(pattern, flags).expect("the original's pattern is a valid regular expression")
    })
}

/// `/^mcp__(.+?)__(.+)$/.exec(name)`: the two groups.
fn split_mcp_name(name: &str) -> Option<(&str, &str)> {
    static MCP_NAME: OnceLock<JsRegex> = OnceLock::new();
    let captures = regex(&MCP_NAME, "^mcp__(.+?)__(.+)$", "").captures(name)?;
    Some((captures.get(1)?.as_str(), captures.get(2)?.as_str()))
}

fn split_js_whitespace(text: &str) -> Vec<String> {
    text.split(is_js_whitespace)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn tokenize(tool: &ToolSearchCandidate) -> NameTokens {
    let name = tool.name.as_str();
    let mcp: Option<(&str, &str)> = match tool.mcp.as_ref() {
        Some(mcp) => Some((mcp.server_name.as_str(), mcp.tool_name.as_str())),
        None => split_mcp_name(name),
    };
    let coarse: Vec<String> = match mcp {
        Some((server, tool_name)) => vec![server.to_lowercase(), tool_name.to_lowercase()],
        None => vec![name.to_lowercase()],
    };
    let parts: Vec<String> = if mcp.is_some() {
        coarse
            .iter()
            .flat_map(|part| {
                part.split(|character: char| {
                    is_js_whitespace(character) || character == '_' || character == '.'
                })
                .filter(|piece| !piece.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
            })
            .collect()
    } else {
        let mut spaced = String::with_capacity(name.len() + 8);
        let mut previous: Option<char> = None;
        for character in name.chars() {
            if previous.is_some_and(|previous| previous.is_ascii_lowercase())
                && character.is_ascii_uppercase()
            {
                spaced.push(' ');
            }
            spaced.push(character);
            previous = Some(character);
        }
        split_js_whitespace(&spaced.replace('_', " ").to_lowercase())
    };
    let full = parts.join(" ");
    NameTokens {
        coarse,
        parts,
        full,
        mcp: mcp.is_some(),
    }
}

fn resolve_name<'a>(
    name: &str,
    catalog: &[&'a ToolSearchCandidate],
) -> Option<&'a ToolSearchCandidate> {
    catalog.iter().copied().find(|tool| {
        tool.name == name
            || tool
                .aliases
                .as_ref()
                .is_some_and(|aliases| aliases.iter().any(|alias| alias == name))
    })
}

/// `new RegExp(`\\b${term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`)`.
fn keyword_pattern(term: &str) -> JsRegex {
    static SPECIAL: OnceLock<JsRegex> = OnceLock::new();
    let escaped = regex(&SPECIAL, r"[.*+?^${}()|[\]\\]", "g").replace_all(term, r"\$&");
    JsRegex::new(&format!(r"\b{escaped}\b"), "")
        .expect("an escaped term is a valid regular expression")
}

/// `searchTools(query, catalog, maxResults = TOOL_SEARCH_DEFAULT_RESULTS)`.
pub fn search_tools(
    query: &str,
    catalog: &[ToolSearchCandidate],
    max_results: Option<usize>,
) -> Vec<String> {
    let max_results = max_results.unwrap_or(TOOL_SEARCH_DEFAULT_RESULTS as usize);
    let all: Vec<&ToolSearchCandidate> = catalog.iter().collect();
    let deferred: Vec<&ToolSearchCandidate> = catalog.iter().filter(|tool| tool.deferred).collect();
    let select = query
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("select:"))
        .map(|_| &query[7..])
        .filter(|rest| !rest.is_empty() && !rest.chars().any(is_line_terminator));
    if let Some(list) = select {
        let mut seen: HashSet<String> = HashSet::new();
        let mut names: Vec<String> = Vec::new();
        for value in list.split(',') {
            let name = value.trim_matches(is_js_whitespace);
            let found: Vec<String> =
                match resolve_name(name, &deferred).or_else(|| resolve_name(name, &all)) {
                    Some(exact) => vec![exact.name.clone()],
                    None => catalog
                        .iter()
                        .filter(|tool| {
                            tool.mcp.as_ref().is_some_and(|mcp| {
                                mcp.tool_name == name
                                    || to_model_visible_mcp_name_part(&mcp.tool_name) == name
                            })
                        })
                        .map(|tool| tool.name.clone())
                        .collect(),
                };
            for found in found {
                if seen.insert(found.clone()) {
                    names.push(found);
                }
            }
        }
        return names;
    }
    let text = query
        .to_lowercase()
        .trim_matches(is_js_whitespace)
        .to_string();
    let exact = deferred
        .iter()
        .find(|tool| tool.name.to_lowercase() == text)
        .or_else(|| all.iter().find(|tool| tool.name.to_lowercase() == text));
    if let Some(exact) = exact {
        return vec![exact.name.clone()];
    }
    if text.starts_with("mcp__") && text.chars().count() > 5 {
        let names: Vec<String> = deferred
            .iter()
            .filter(|tool| tool.name.to_lowercase().starts_with(&text))
            .take(max_results)
            .map(|tool| tool.name.clone())
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    let terms = split_js_whitespace(&text);
    let is_required = |term: &String| term.starts_with('+') && term.chars().count() > 1;
    let required: Vec<String> = terms
        .iter()
        .filter(|term| is_required(term))
        .map(|term| term[1..].to_string())
        .collect();
    let keywords: Vec<String> = if required.is_empty() {
        terms.clone()
    } else {
        required
            .iter()
            .cloned()
            .chain(terms.iter().filter(|term| !is_required(term)).cloned())
            .collect()
    };
    let patterns: HashMap<&str, JsRegex> = keywords
        .iter()
        .map(|term| (term.as_str(), keyword_pattern(term)))
        .collect();
    let word_bounded_match = |term: &str, text: &str| patterns[term].is_match(text);
    let mut scored: Vec<(String, i64)> = deferred
        .iter()
        .map(|tool| {
            let name = tokenize(tool);
            let description = tool
                .description
                .as_deref()
                .map(str::to_lowercase)
                .unwrap_or_default();
            let hint = tool
                .search_hint
                .as_deref()
                .map(str::to_lowercase)
                .unwrap_or_default();
            let meets_required = required.iter().all(|term| {
                name.parts.iter().any(|part| part.contains(term.as_str()))
                    || name.coarse.iter().any(|part| part.contains(term.as_str()))
                    || word_bounded_match(term, &description)
                    || word_bounded_match(term, &hint)
            });
            if !meets_required {
                return (tool.name.clone(), 0);
            }
            let mut score: i64 = 0;
            for term in &keywords {
                if name.parts.contains(term) {
                    score += if name.mcp { 12 } else { 10 };
                } else if name.parts.iter().any(|part| part.contains(term.as_str())) {
                    score += if name.mcp { 6 } else { 5 };
                }
                if name.coarse.contains(term) {
                    score += if name.mcp { 12 } else { 10 };
                } else if name.coarse.iter().any(|part| part.contains(term.as_str())) {
                    score += if name.mcp { 4 } else { 3 };
                }
                if name.full.contains(term.as_str()) && score == 0 {
                    score += 3;
                }
                if !hint.is_empty() && word_bounded_match(term, &hint) {
                    score += 4;
                }
                if word_bounded_match(term, &description) {
                    score += 2;
                }
            }
            (tool.name.clone(), score)
        })
        .filter(|(_, score)| *score > 0)
        .collect();
    scored.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
    scored
        .into_iter()
        .take(max_results)
        .map(|(name, _)| name)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn catalog() -> Vec<ToolSearchCandidate> {
        serde_json::from_value(json!([
            {"name": "Read", "description": "Read a file", "deferred": false},
            {"name": "TodoWrite", "aliases": ["Todo"], "description": "Write the todo list for tasks", "searchHint": "plan tasks", "deferred": true},
            {"name": "NotebookEdit", "description": "Edit a jupyter notebook cell", "deferred": true},
            {"name": "mcp__slack__send_message", "mcp": {"serverName": "slack", "toolName": "send_message"}, "description": "Send a Slack message", "deferred": true},
            {"name": "mcp__slack__read.channel", "mcp": {"serverName": "slack", "toolName": "read.channel"}, "description": "Read a channel", "deferred": true},
            {"name": "mcp__git_hub__create_issue", "description": "Create an issue (c++)", "deferred": true},
            {"name": "WebFetch", "description": "Fetch a URL; c++ pages too", "searchHint": "http web", "deferred": true},
            {"name": "Grep", "description": "Search file contents", "deferred": false},
        ]))
        .expect("catalog")
    }

    // Pinned by `lanes/t8/step11_probe.ts` (every line).
    #[test]
    fn searches_like_the_original() {
        let catalog = catalog();
        let send = "mcp__slack__send_message";
        let channel = "mcp__slack__read.channel";
        let cases: [(&str, &[&str]); 25] = [
            ("select:Read,TodoWrite", &["Read", "TodoWrite"]),
            (
                "select:Todo, NotebookEdit ,Missing",
                &["TodoWrite", "NotebookEdit"],
            ),
            ("SELECT:send_message", &[send]),
            ("select:read.channel,Read,Read", &[channel, "Read"]),
            ("todowrite", &["TodoWrite"]),
            ("read", &["Read"]),
            ("mcp__slack", &[send, channel]),
            ("mcp__", &[]),
            ("mcp__nothing", &[]),
            ("notebook jupyter", &["NotebookEdit"]),
            ("+slack send", &[send, channel]),
            ("+slack", &[send, channel]),
            ("+zzz send", &[]),
            ("tasks", &["TodoWrite"]),
            ("message", &[send]),
            ("slack", &[send, channel]),
            ("c++", &[]),
            ("issue", &["mcp__git_hub__create_issue"]),
            ("web fetch", &["WebFetch"]),
            ("edit", &["NotebookEdit"]),
            ("", &[]),
            ("   ", &[]),
            ("+", &[]),
            ("send.message", &[]),
            ("channel", &[channel]),
        ];
        for (query, expected) in cases {
            assert_eq!(search_tools(query, &catalog, None), expected, "{query:?}");
        }
        assert_eq!(search_tools("slack", &catalog, Some(1)), [send]);
        assert_eq!(search_tools("mcp__slack", &catalog, Some(1)), [send]);
    }
}
