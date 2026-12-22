//! Port of `apps/zcode-cli/packages/bootstrap/src/permission-options.ts` (177 lines): the options
//! a permission request offers, shared by both protocol versions. It lies outside the protocol
//! directories so that the current projection does not depend on the old protocol.

use serde_json::{Value, json};
use zc_contracts::interfaces::permission_port::{
    PermissionOptionsPolicy, PermissionRuleBehavior, PermissionRuleValue, PermissionUpdate,
    PermissionUpdateType,
};
use zc_json::number::is_js_whitespace;
use zc_shared::zcode_protocol_legacy_types::OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME;

const PROJECT_RULE_INPUT_KEYS: [&str; 5] = ["command", "url", "file_path", "path", "pattern"];

/// What the model is told when the user refuses an ordinary interactive permission: the tool did
/// not run, and it waits for the user. The same text is the tool result the provider sees.
pub const PERMISSION_DENIED_BY_USER_CONTENT: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed.";

/// `buildPermissionDeniedContent(feedback)`.
pub fn build_permission_denied_content(feedback: Option<&str>) -> String {
    match feedback.map(|feedback| feedback.trim_matches(is_js_whitespace)) {
        Some(feedback) if !feedback.is_empty() => format!(
            "{PERMISSION_DENIED_BY_USER_CONTENT} To tell you how to proceed, the user said:\n{feedback}"
        ),
        _ => PERMISSION_DENIED_BY_USER_CONTENT.to_string(),
    }
}

/// The id of the session option, passed through the wire unchanged (the broker matches it).
const SESSION_ALLOW_PERMISSION_OPTION_ID: &str = "allowSession";
/// `SESSION_ALLOW_PERMISSION_OPTION_KIND`: an internal kind; the current protocol maps it to its
/// closed set.
pub const SESSION_ALLOW_PERMISSION_OPTION_KIND: &str = "allow_session";
/// The name is the key the interface localizes by.
const SESSION_ALLOW_PERMISSION_OPTION_NAME: &str = "Always allow in this session";

/// `PermissionOptionSource`.
#[derive(Debug, Clone, Default)]
pub struct PermissionOptionSource {
    /// `approvalMode === "user-once"`.
    pub user_once: bool,
    /// `input`.
    pub input: Option<Value>,
    /// `suggestedPermissionUpdates`.
    pub suggested_permission_updates: Option<Vec<PermissionUpdate>>,
    /// `optionsPolicy`.
    pub options_policy: Option<PermissionOptionsPolicy>,
    /// `toolName`.
    pub tool_name: String,
}

/// `buildProtocolPermissionOptions(source)`: the options as the protocol's JSON
/// (`ZCodePermissionOption`), keys in the original's order.
pub fn build_protocol_permission_options(source: &PermissionOptionSource) -> Vec<Value> {
    let permission_updates = source
        .suggested_permission_updates
        .clone()
        .filter(|updates| !updates.is_empty())
        .unwrap_or_else(|| default_permission_updates(source));
    let official_cua = permission_updates.iter().any(|update| {
        update
            .rules
            .iter()
            .any(|rule| rule.tool_name == OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME)
    });
    let mut options = vec![json!({
        "kind": "allow_once",
        "name": "Allow once",
        "optionId": "allow_once",
        "response": { "decision": "allow", "reason": "Approved once" },
    })];
    // A tool may refuse "always allow": when every call is other code, a lasting rule would not
    // remember this decision, it would switch the question off for good. The session option
    // carries no updates: the broker makes the session grant, in memory only.
    match source.options_policy {
        _ if source.user_once => {}
        Some(PermissionOptionsPolicy::NoAlwaysAllow) => {}
        Some(PermissionOptionsPolicy::SessionAlwaysAllow) => options.push(json!({
            "description": "Do not ask again for this tool in this session",
            "kind": SESSION_ALLOW_PERMISSION_OPTION_KIND,
            "name": SESSION_ALLOW_PERMISSION_OPTION_NAME,
            "optionId": SESSION_ALLOW_PERMISSION_OPTION_ID,
            "response": { "decision": "allow", "reason": "Approved for this session" },
        })),
        None => {
            let (description, name) = if official_cua {
                (
                    "Do not ask again for official Computer Use tools in this project",
                    "Always allow Computer Use in this project",
                )
            } else {
                (
                    "Do not ask again for matching requests in this project",
                    "Always allow in this project",
                )
            };
            options.push(json!({
                "description": description,
                "kind": "allow_always",
                "name": name,
                "optionId": "allow_project",
                "response": {
                    "decision": "allow",
                    "permissionUpdates": permission_updates,
                    "reason": "Approved for this project",
                },
            }));
        }
    }
    options.push(json!({
        "kind": "deny",
        "name": "Deny",
        "optionId": "deny",
        "response": { "decision": "deny", "reason": PERMISSION_DENIED_BY_USER_CONTENT },
    }));
    options
}

fn allow_rule(tool_name: &str, rule_content: Option<String>) -> Vec<PermissionUpdate> {
    vec![PermissionUpdate {
        type_: PermissionUpdateType::AddRules,
        behavior: PermissionRuleBehavior::Allow,
        rules: vec![PermissionRuleValue {
            tool_name: tool_name.to_string(),
            rule_content,
        }],
    }]
}

/// `buildSessionPermissionUpdates(toolName)`: a session grant is for the tool as a whole, since
/// the script differs in every call.
pub fn build_session_permission_updates(tool_name: &str) -> Vec<PermissionUpdate> {
    allow_rule(tool_name, None)
}

/// `toLegacyPermissionOptionsPolicy(policy)`: the old protocol does not know the session grant
/// (an old desktop sends the option's response text back), so both policies only take "always
/// allow" away there.
pub fn to_legacy_permission_options_policy(
    policy: Option<PermissionOptionsPolicy>,
) -> Option<PermissionOptionsPolicy> {
    policy.map(|_| PermissionOptionsPolicy::NoAlwaysAllow)
}

fn default_permission_updates(source: &PermissionOptionSource) -> Vec<PermissionUpdate> {
    allow_rule(
        &source.tool_name,
        rule_content_from_permission_input(source.input.as_ref()),
    )
}

fn rule_content_from_permission_input(input: Option<&Value>) -> Option<String> {
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.trim_matches(is_js_whitespace).is_empty())
            .map(str::to_string)
    };
    let input = input?;
    text(input).or_else(|| {
        PROJECT_RULE_INPUT_KEYS
            .iter()
            .find_map(|key| text(input.get(key)?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `options`, `denied`, `session-updates` and `legacy-policy` row of
    /// lanes/t23/event_mapper_probe.out, compared as text.
    #[test]
    fn options_are_the_recorded_ones() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/event_mapper_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let input = &row[1];
            let policy = |value: &Value| serde_json::from_value(value.clone()).ok();
            let answer = match row[0].as_str() {
                Some("options") => {
                    json!(build_protocol_permission_options(&PermissionOptionSource {
                        user_once: input["approvalMode"] == "user-once",
                        input: input.get("input").cloned(),
                        suggested_permission_updates: input.get("suggestedPermissionUpdates").map(
                            |updates| serde_json::from_value(updates.clone()).expect("updates")
                        ),
                        options_policy: policy(&input["optionsPolicy"]),
                        tool_name: input["toolName"].as_str().expect("a tool").to_string(),
                    }))
                }
                Some("denied") => json!(build_permission_denied_content(input.as_str())),
                Some("session-updates") => json!(build_session_permission_updates(
                    input.as_str().expect("a tool")
                )),
                Some("legacy-policy") => {
                    json!(to_legacy_permission_options_policy(policy(input)))
                }
                _ => continue,
            };
            rows += 1;
            assert_eq!(answer.to_string(), row[2].to_string(), "row {line}");
        }
        assert_eq!(rows, 16);
    }
}
