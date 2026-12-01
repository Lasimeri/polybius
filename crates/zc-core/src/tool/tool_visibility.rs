//! Port of `apps/zcode-cli/packages/core/src/tool/tool-visibility.ts`: tool rule names
//! (`Bash(git status)` names `Bash`), the `web_search` alias, and the filter that removes
//! disallowed tools from a tool list.

use std::collections::HashSet;

/// `normalizeToolNameAlias`: `web_search` is `WebSearch`.
pub fn normalize_tool_name_alias(tool_name: &str) -> &str {
    if tool_name == "web_search" {
        "WebSearch"
    } else {
        tool_name
    }
}

/// `getToolRuleName`: the tool a rule names (the text before `(`, trimmed).
pub fn get_tool_rule_name(rule: &str) -> String {
    let trimmed = rule.trim_matches(zc_json::number::is_js_whitespace);
    let raw_name = match trimmed.find('(') {
        Some(paren_index) if paren_index > 0 => &trimmed[..paren_index],
        _ => trimmed,
    };
    normalize_tool_name_alias(raw_name).to_string()
}

/// `createToolRuleNameSet`: the tools the rules name; `None` when there are none.
pub fn create_tool_rule_name_set(rules: Option<&[String]>) -> Option<HashSet<String>> {
    let rules = rules.filter(|rules| !rules.is_empty())?;
    let names: HashSet<String> = rules
        .iter()
        .map(|rule| get_tool_rule_name(rule))
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() { None } else { Some(names) }
}

/// `isToolNameDisallowed`.
pub fn is_tool_name_disallowed(tool_name: &str, disallowed_tools: Option<&[String]>) -> bool {
    create_tool_rule_name_set(disallowed_tools)
        .is_some_and(|disallowed| disallowed.contains(normalize_tool_name_alias(tool_name)))
}

/// `filterDisallowedToolNames`: `tool_names` without the disallowed ones, in their order.
pub fn filter_disallowed_tool_names(
    tool_names: &[String],
    disallowed_tools: Option<&[String]>,
) -> Vec<String> {
    let Some(disallowed) = create_tool_rule_name_set(disallowed_tools) else {
        return tool_names.to_vec();
    };
    tool_names
        .iter()
        .filter(|name| !disallowed.contains(normalize_tool_name_alias(name)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn rules_name_their_tool_and_filter_it_out() {
        assert_eq!(get_tool_rule_name("  Bash(git status) "), "Bash");
        assert_eq!(get_tool_rule_name("(x)"), "(x)");
        assert_eq!(get_tool_rule_name("web_search"), "WebSearch");
        let rules = names(&["Bash(rm *)", "web_search", " "]);
        assert!(is_tool_name_disallowed("Bash", Some(&rules)));
        assert!(is_tool_name_disallowed("web_search", Some(&rules)));
        assert!(!is_tool_name_disallowed("Read", Some(&rules)));
        assert!(!is_tool_name_disallowed("Read", None));
        assert_eq!(
            filter_disallowed_tool_names(&names(&["Read", "Bash", "WebSearch"]), Some(&rules)),
            names(&["Read"])
        );
        assert_eq!(
            filter_disallowed_tool_names(&names(&["Read"]), Some(&[])),
            names(&["Read"])
        );
    }
}
