//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-rules.ts`: granted rules
//! merged into a permission ruleset.

use zc_contracts::interfaces::permission_port::{
    PermissionRuleBehavior, PermissionRuleValue, PermissionRuleset, PermissionRulesetVersion1,
    PermissionUpdate, PermissionUpdateType,
};

/// `current` with every `addRules` update appended to the rules of its behaviour, duplicates
/// (same tool and content) dropped, and `version` set to 1.
pub fn apply_permission_updates(
    current: &PermissionRuleset,
    updates: &[PermissionUpdate],
) -> PermissionRuleset {
    let mut next = PermissionRuleset {
        version: Some(PermissionRulesetVersion1),
        ..current.clone()
    };
    for update in updates {
        if update.type_ != PermissionUpdateType::AddRules {
            continue;
        }
        let slot = match update.behavior {
            PermissionRuleBehavior::Allow => &mut next.allow,
            PermissionRuleBehavior::Deny => &mut next.deny,
            PermissionRuleBehavior::Ask => &mut next.ask,
        };
        let mut rules = slot.take().unwrap_or_default();
        rules.extend(update.rules.iter().cloned());
        *slot = Some(dedupe_permission_rules(rules));
    }
    next
}

fn dedupe_permission_rules(rules: Vec<PermissionRuleValue>) -> Vec<PermissionRuleValue> {
    let mut seen = std::collections::HashSet::new();
    rules
        .into_iter()
        .filter(|rule| {
            seen.insert(format!(
                "{}\u{0}{}",
                rule.tool_name,
                rule.rule_content.as_deref().unwrap_or("")
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(tool: &str, content: Option<&str>) -> PermissionRuleValue {
        PermissionRuleValue {
            tool_name: tool.to_string(),
            rule_content: content.map(str::to_string),
        }
    }

    #[test]
    fn rules_are_appended_once_per_tool_and_content() {
        let update = |behavior, rules| PermissionUpdate {
            type_: PermissionUpdateType::AddRules,
            behavior,
            rules,
        };
        let first = apply_permission_updates(
            &PermissionRuleset::default(),
            &[update(
                PermissionRuleBehavior::Allow,
                vec![rule("Write", Some("/a")), rule("Bash", None)],
            )],
        );
        let second = apply_permission_updates(
            &first,
            &[
                update(
                    PermissionRuleBehavior::Allow,
                    vec![
                        rule("Write", Some("/a")),
                        rule("Bash", Some("")),
                        rule("Edit", Some("/a")),
                    ],
                ),
                update(
                    PermissionRuleBehavior::Deny,
                    vec![rule("Bash", Some("rm:*"))],
                ),
            ],
        );
        assert_eq!(
            serde_json::to_string(&second).unwrap(),
            r#"{"version":1,"allow":[{"toolName":"Write","ruleContent":"/a"},{"toolName":"Bash"},{"toolName":"Edit","ruleContent":"/a"}],"deny":[{"toolName":"Bash","ruleContent":"rm:*"}]}"#
        );
    }
}
