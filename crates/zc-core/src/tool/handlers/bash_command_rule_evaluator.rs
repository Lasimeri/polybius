//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-command-rule-evaluator.ts`:
//! whether the permission rules of one behaviour apply to a Bash command, sub-command by
//! sub-command.

use zc_contracts::interfaces::permission_port::{PermissionRuleBehavior, PermissionRuleValue};

use crate::permission::rule_matching::wildcard_to_reg_exp;

/// `BashRuleEvaluationInput`.
#[derive(Debug, Clone, Copy)]
pub struct BashRuleEvaluationInput<'a> {
    pub all_subject_groups: &'a [Vec<String>],
    pub behavior: PermissionRuleBehavior,
    pub exact_commands: &'a [String],
    pub required_subject_groups: &'a [Vec<String>],
    pub rules: &'a [PermissionRuleValue],
    pub safe: bool,
}

/// `evaluateBashRules`: a rule without content applies to everything; an exact command rule
/// applies; otherwise (only for a line the analysis can rely on) an allow rule must cover every
/// command that is not read-only, and an ask or deny rule any command.
pub fn evaluate_bash_rules(input: &BashRuleEvaluationInput<'_>) -> bool {
    if input
        .rules
        .iter()
        .any(|rule| rule.rule_content.as_deref().is_none_or(str::is_empty))
    {
        return true;
    }
    if input
        .exact_commands
        .iter()
        .any(|command| !command.is_empty())
        && input.rules.iter().any(|rule| {
            let content = rule.rule_content.as_deref().unwrap_or("");
            input
                .exact_commands
                .iter()
                .any(|command| command == content)
        })
    {
        return true;
    }
    if !input.safe {
        return false;
    }
    let subject_groups = if input.behavior == PermissionRuleBehavior::Allow {
        input.required_subject_groups
    } else {
        input.all_subject_groups
    };
    if subject_groups.is_empty() {
        return false;
    }
    let group_matches = |subjects: &Vec<String>| {
        subjects.iter().any(|subject| {
            input
                .rules
                .iter()
                .any(|rule| matches_invocation_rule(subject, rule.rule_content.as_deref()))
        })
    };
    if input.behavior != PermissionRuleBehavior::Allow {
        return subject_groups.iter().any(group_matches);
    }
    subject_groups.iter().all(group_matches)
}

fn matches_invocation_rule(subject: &str, rule_content: Option<&str>) -> bool {
    let Some(rule_content) = rule_content.filter(|content| !content.is_empty()) else {
        return true;
    };
    if let Some(prefix) = rule_content.strip_suffix(":*") {
        return subject == prefix
            || subject.starts_with(&format!("{prefix} "))
            || subject.starts_with(&format!("{prefix}\t"));
    }
    if rule_content.contains('*') {
        return wildcard_to_reg_exp(rule_content).is_some_and(|regex| regex.is_match(subject));
    }
    subject == rule_content
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(content: &str) -> PermissionRuleValue {
        PermissionRuleValue {
            tool_name: "Bash".to_string(),
            rule_content: Some(content.to_string()),
        }
    }

    #[test]
    fn allow_rules_cover_every_required_command_and_deny_rules_any() {
        let groups = vec![
            vec!["npm run build".to_string()],
            vec!["make all".to_string()],
        ];
        let exact = vec!["npm run build && make all".to_string()];
        let input = |behavior, rules: &'static [&'static str]| {
            let rules: Vec<PermissionRuleValue> = rules.iter().map(|r| rule(r)).collect();
            evaluate_bash_rules(&BashRuleEvaluationInput {
                all_subject_groups: &groups,
                behavior,
                exact_commands: &exact,
                required_subject_groups: &groups,
                rules: &rules,
                safe: true,
            })
        };
        assert!(!input(PermissionRuleBehavior::Allow, &["npm run build:*"]));
        assert!(input(
            PermissionRuleBehavior::Allow,
            &["npm run build:*", "make *"]
        ));
        assert!(input(PermissionRuleBehavior::Deny, &["make:*"]));
        assert!(input(
            PermissionRuleBehavior::Allow,
            &["npm run build && make all"]
        ));
        assert!(matches_invocation_rule("git\tstatus", Some("git:*")));
        assert!(!matches_invocation_rule("gitx", Some("git:*")));
    }
}
