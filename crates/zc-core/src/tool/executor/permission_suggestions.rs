//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-suggestions.ts`: the rules
//! an approval offers to remember when the tool suggests none of its own.

use serde_json::Value;
use zc_contracts::interfaces::permission_port::{
    PermissionCapabilityGroup, PermissionRuleBehavior, PermissionRuleValue, PermissionUpdate,
    PermissionUpdateType,
};
use zc_shared::zcode_protocol_legacy_types::OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME;

const PROJECT_RULE_INPUT_KEYS: [&str; 5] = ["command", "url", "file_path", "path", "pattern"];

/// One allow rule for `tool_name` and the input's subject (its command, URL, path or pattern);
/// for the official Computer Use group, the group's rule. The TypeScript throws for any other
/// capability group; [`PermissionCapabilityGroup`] has no other member, so that branch is gone.
pub fn build_default_permission_updates(
    tool_name: &str,
    input: &Value,
    capability_group: Option<PermissionCapabilityGroup>,
) -> Vec<PermissionUpdate> {
    if let Some(PermissionCapabilityGroup::OfficialCua) = capability_group {
        return vec![PermissionUpdate {
            type_: PermissionUpdateType::AddRules,
            behavior: PermissionRuleBehavior::Allow,
            rules: vec![PermissionRuleValue {
                tool_name: OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME.to_string(),
                rule_content: None,
            }],
        }];
    }
    vec![PermissionUpdate {
        type_: PermissionUpdateType::AddRules,
        behavior: PermissionRuleBehavior::Allow,
        rules: vec![PermissionRuleValue {
            tool_name: tool_name.to_string(),
            rule_content: rule_content_from_input(input),
        }],
    }]
}

fn rule_content_from_input(input: &Value) -> Option<String> {
    let is_blank = |text: &str| {
        text.trim_matches(zc_json::number::is_js_whitespace)
            .is_empty()
    };
    match input {
        Value::String(text) if !is_blank(text) => Some(text.clone()),
        Value::Object(record) => {
            PROJECT_RULE_INPUT_KEYS
                .iter()
                .find_map(|key| match record.get(*key) {
                    Some(Value::String(text)) if !is_blank(text) => Some(text.clone()),
                    _ => None,
                })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The suggestions the original printed (lanes/t3/approval_probe.ts, `suggested` lines).
    #[test]
    fn the_subject_of_the_input_becomes_the_rule() {
        let cases = [
            (
                "Write",
                json!({"file_path": "/w/a.txt", "content": "x"}),
                Some("/w/a.txt"),
            ),
            (
                "Bash",
                json!({"command": "make test", "description": "Run"}),
                Some("make test"),
            ),
            (
                "WebFetch",
                json!({"url": "https://example.com/x", "prompt": "p"}),
                Some("https://example.com/x"),
            ),
            ("TodoWrite", json!({"todos": []}), None),
            ("Bash", json!({"command": "   ", "path": "/p"}), Some("/p")),
            ("Mystery", json!("raw"), Some("raw")),
            ("Mystery", json!("  "), None),
            ("Mystery", json!(5), None),
        ];
        for (tool, input, content) in cases {
            let updates = build_default_permission_updates(tool, &input, None);
            assert_eq!(
                updates,
                [PermissionUpdate {
                    type_: PermissionUpdateType::AddRules,
                    behavior: PermissionRuleBehavior::Allow,
                    rules: vec![PermissionRuleValue {
                        tool_name: tool.to_string(),
                        rule_content: content.map(str::to_string),
                    }],
                }],
                "{tool} {input}"
            );
        }
        let group = build_default_permission_updates(
            "mcp__computer_use__click",
            &json!({"x": 1}),
            Some(PermissionCapabilityGroup::OfficialCua),
        );
        assert_eq!(
            group[0].rules[0].tool_name,
            "zcode:permission-capability:official_cua"
        );
    }
}
