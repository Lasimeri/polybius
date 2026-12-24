//! Port of `apps/zcode-cli/packages/tui/src/app-approval.ts`: the decisions an approval offers,
//! their labels, the texts the approval panel shows for a request, the keys of the panel, and the
//! broker result each decision gives.
//!
//! Differences: `handleApprovalKey` takes the queue itself in place of the React state setter,
//! and the wall time for `resolvedAt`. An approval that carries a question state (AskUserQuestion)
//! hands every key to `handleQuestionKey`; the approval itself reads the key names `up`, `down`,
//! `return`, `escape`, every other key does nothing. The answer of a resolved approval is an
//! [`ApprovalAnswer`], delivered after the setters, as the promise of the original goes on after
//! them.

use serde_json::{Map, Value};
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{
    PermissionApprovalMode, PermissionBrokerRequest, PermissionBrokerResult,
    PermissionRuleBehavior, PermissionRuleValue, PermissionUpdate, PermissionUpdateType,
};
use zc_shared::zcode_protocol_legacy_types::OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME;

use crate::app_model::{APPROVAL_DECISIONS, ApprovalAnswer, ApprovalDecision, ApprovalPrompt};
use crate::app_question_state::answer_question_key;
use crate::app_selection_keyboard::TuiKeyEvent;

const COMMAND_INPUT_FIELD: &str = "command";
const DESCRIPTION_INPUT_FIELD: &str = "description";

/// The decisions offered for `request`: a single-use request cannot be remembered.
pub fn decisions_for_approval(request: &PermissionBrokerRequest) -> Vec<ApprovalDecision> {
    if request.approval_mode == Some(PermissionApprovalMode::UserOnce) {
        vec![ApprovalDecision::AllowOnce, ApprovalDecision::Deny]
    } else {
        APPROVAL_DECISIONS.to_vec()
    }
}

/// A key while the first approval of `approval_queue` is shown: up and down move the selection
/// (clamped to the offered decisions), Enter resolves the selected decision, Escape denies. A
/// resolved approval leaves the queue, `set_status` receives the status text, and only then the
/// waiting requester gets its answer.
pub fn handle_approval_key(
    key: &TuiKeyEvent,
    approval_queue: &mut Vec<ApprovalPrompt>,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) {
    if let Some(answer) = answer_approval_key(key, approval_queue, set_status, now_ms) {
        answer.deliver();
    }
}

/// [`handle_approval_key`] for a caller with setters of its own to call: the answer of a resolved
/// approval is handed back, to be delivered after them.
pub fn answer_approval_key(
    key: &TuiKeyEvent,
    approval_queue: &mut Vec<ApprovalPrompt>,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) -> Option<ApprovalAnswer> {
    let first = approval_queue.first_mut()?;
    if first.question_state.is_some() {
        return answer_question_key(key, approval_queue, set_status, now_ms);
    }
    let key_name = key.name.as_str();
    if key_name == "up" || key_name == "down" {
        let decisions = decisions_for_approval(&first.request);
        let delta: i64 = if key_name == "up" { -1 } else { 1 };
        let selected_index = decisions
            .iter()
            .position(|decision| *decision == first.selected_decision)
            .map_or(-1, |index| index as i64);
        first.selected_decision = decisions
            .get(clamp_index(selected_index + delta, decisions.len()))
            .copied()
            .unwrap_or(ApprovalDecision::Deny);
        return None;
    }
    let decision = match key_name {
        "return" => first.selected_decision,
        "escape" => ApprovalDecision::Deny,
        _ => return None,
    };
    Some(resolve_approval(
        approval_queue,
        decision,
        set_status,
        now_ms,
    ))
}

/// The label of a decision in the panel.
pub fn approval_decision_label(
    decision: ApprovalDecision,
    request: Option<&PermissionBrokerRequest>,
) -> &'static str {
    match decision {
        ApprovalDecision::AllowOnce => "Allow once",
        ApprovalDecision::AllowProject => {
            if request.is_some_and(is_official_cua_project_approval) {
                "Always allow Computer Use in this project"
            } else {
                "Always allow in this project"
            }
        }
        ApprovalDecision::Deny => "Deny",
    }
}

/// True when remembering `request` would allow the official Computer Use tools as a group.
pub fn is_official_cua_project_approval(request: &PermissionBrokerRequest) -> bool {
    permission_updates_for_approval(request)
        .iter()
        .any(|update| {
            update.type_ == PermissionUpdateType::AddRules
                && update.behavior == PermissionRuleBehavior::Allow
                && update
                    .rules
                    .iter()
                    .any(|rule| rule.tool_name == OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME)
        })
}

/// The first row of the panel: the input's `description` (Bash), else the request's reason.
pub fn approval_request_description(request: &PermissionBrokerRequest) -> String {
    string_field(&request.input, DESCRIPTION_INPUT_FIELD)
        .unwrap_or(&request.reason)
        .to_string()
}

/// The input as one line: its `command`, a string input as it is, anything else as JSON.
pub fn preview_permission_input(input: &Value) -> String {
    if let Some(command) = string_field(input, COMMAND_INPUT_FIELD) {
        return command.to_string();
    }
    if let Value::String(text) = input {
        return text.clone();
    }
    zc_json::stringify::to_string(input)
}

/// What a remembered Bash rule would cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalPermissionScopeKind {
    /// Exactly this command.
    Exact,
    /// Every command with this prefix (a rule ending in `:*`).
    Prefix,
}

/// One scope row of the panel (`{ kind, text }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalPermissionScope {
    /// Exact or prefix.
    pub kind: ApprovalPermissionScopeKind,
    /// The command, or the prefix followed by ` ...` (U+2026).
    pub text: String,
}

/// The Bash commands "Always allow in this project" would remember, at most five.
pub fn approval_permission_scopes(
    request: &PermissionBrokerRequest,
) -> Vec<ApprovalPermissionScope> {
    let mut scopes = Vec::new();
    for update in permission_updates_for_approval(request) {
        if update.type_ != PermissionUpdateType::AddRules
            || update.behavior != PermissionRuleBehavior::Allow
        {
            continue;
        }
        for rule in &update.rules {
            if rule.tool_name.to_lowercase() != "bash" {
                continue;
            }
            let Some(content) = rule.rule_content.as_deref().map(js_trim) else {
                continue;
            };
            if content.is_empty() {
                continue;
            }
            scopes.push(match content.strip_suffix(":*") {
                Some(prefix) => ApprovalPermissionScope {
                    kind: ApprovalPermissionScopeKind::Prefix,
                    text: format!("{prefix} \u{2026}"),
                },
                None => ApprovalPermissionScope {
                    kind: ApprovalPermissionScopeKind::Exact,
                    text: content.to_string(),
                },
            });
        }
    }
    scopes.truncate(5);
    scopes
}

/// Removes the first approval of the queue, reports the status, and gives back the answer
/// `decision` makes.
fn resolve_approval(
    approval_queue: &mut Vec<ApprovalPrompt>,
    decision: ApprovalDecision,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) -> ApprovalAnswer {
    let approval = approval_queue.remove(0);
    let result = create_approval_result(&approval.request, decision, now_ms);
    set_status(format!(
        "Permission {} for {}.",
        approval_status_label(decision),
        approval.request.tool_name
    ));
    ApprovalAnswer::new(approval, result)
}

/// The broker result of `decision`: "Always allow in this project" on a single-use request is a
/// denial; it carries the rules to remember otherwise.
pub fn create_approval_result(
    request: &PermissionBrokerRequest,
    decision: ApprovalDecision,
    now_ms: i64,
) -> PermissionBrokerResult {
    let result = |decision: PermissionDecision, reason: &str, updates| PermissionBrokerResult {
        decision,
        reason: Some(reason.to_string()),
        preserve_reason_formatting: None,
        reason_source: None,
        modified_input: None,
        permission_updates: updates,
        session_permission_updates: None,
        input_adjustments: None,
        resolved_at: Some(now_ms),
    };
    if decision == ApprovalDecision::Deny
        || (decision == ApprovalDecision::AllowProject
            && request.approval_mode == Some(PermissionApprovalMode::UserOnce))
    {
        return result(PermissionDecision::Deny, "Denied in TUI", None);
    }
    if decision == ApprovalDecision::AllowProject {
        return result(
            PermissionDecision::Allow,
            "Approved for this project in TUI",
            Some(permission_updates_for_approval(request)),
        );
    }
    result(PermissionDecision::Allow, "Approved in TUI", None)
}

/// The rules the request suggests, else one allow rule for the tool and the input's subject.
fn permission_updates_for_approval(request: &PermissionBrokerRequest) -> Vec<PermissionUpdate> {
    if let Some(suggested) = &request.suggested_permission_updates
        && !suggested.is_empty()
    {
        return suggested.clone();
    }
    let rule_content = rule_content_from_approval_input(&request.input).filter(|c| !c.is_empty());
    vec![PermissionUpdate {
        type_: PermissionUpdateType::AddRules,
        behavior: PermissionRuleBehavior::Allow,
        rules: vec![PermissionRuleValue {
            tool_name: request.tool_name.clone(),
            rule_content,
        }],
    }]
}

fn approval_status_label(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Deny => "denied",
        ApprovalDecision::AllowProject => "approved for this project",
        ApprovalDecision::AllowOnce => "approved",
    }
}

fn rule_content_from_approval_input(input: &Value) -> Option<String> {
    if let Value::String(text) = input {
        return Some(text.clone());
    }
    [COMMAND_INPUT_FIELD, "url", "file_path", "path", "pattern"]
        .iter()
        .find_map(|key| string_field(input, key))
        .map(str::to_string)
}

/// `stringField(asRecord(value), key)`: a non-empty string field of an object.
fn string_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    value
        .as_object()
        .unwrap_or_else(|| EMPTY.get_or_init(Map::new))
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// `clampIndex` (app-selection-keyboard.ts).
fn clamp_index(index: i64, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    index.clamp(0, length as i64 - 1) as usize
}

/// `String.prototype.trim` (JavaScript white space).
fn js_trim(value: &str) -> &str {
    value.trim_matches(zc_json::number::is_js_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The request the executor builds for a call (lanes/t3/approval_probe.ts `request`).
    fn request(tool_name: &str, input: Value) -> PermissionBrokerRequest {
        let rule_content = rule_content_from_approval_input(&input).filter(|c| !c.is_empty());
        PermissionBrokerRequest {
            approval_mode: None,
            request_id: "perm_1".to_string(),
            session_id: "s".to_string(),
            turn_id: Some("u".to_string()),
            trace_id: "t".to_string(),
            tool_call_id: "call_1".to_string(),
            tool_name: tool_name.to_string(),
            input,
            mode: zc_contracts::interfaces::session_port::CollaborationMode::Build,
            rule_id: "mode.build.sideEffect".to_string(),
            reason: "Tool has side effects and requires approval".to_string(),
            risk_level: zc_contracts::interfaces::session_port::RiskLevel::Medium,
            side_effect_scope: Some(zc_contracts::tools::contract::ToolSideEffectScope::Workspace),
            suggested_permission_updates: Some(vec![PermissionUpdate {
                type_: PermissionUpdateType::AddRules,
                behavior: PermissionRuleBehavior::Allow,
                rules: vec![PermissionRuleValue {
                    tool_name: tool_name.to_string(),
                    rule_content,
                }],
            }]),
            options_policy: None,
            requested_at: 0,
            origin: None,
        }
    }

    fn bash_rules(contents: &[(&str, &str)]) -> Option<Vec<PermissionUpdate>> {
        Some(vec![PermissionUpdate {
            type_: PermissionUpdateType::AddRules,
            behavior: PermissionRuleBehavior::Allow,
            rules: contents
                .iter()
                .map(|(tool, content)| PermissionRuleValue {
                    tool_name: tool.to_string(),
                    rule_content: (!content.is_empty()).then(|| content.to_string()),
                })
                .collect(),
        }])
    }

    fn result_json(result: &PermissionBrokerResult) -> String {
        let mut value = serde_json::to_value(result).unwrap();
        value.as_object_mut().unwrap().remove("resolvedAt");
        value.to_string()
    }

    /// Every value below was printed by the original (lanes/t3/approval_probe.ts).
    #[test]
    fn the_panel_texts_and_results_are_the_originals() {
        let write = request("Write", json!({"file_path": "/w/a.txt", "content": "x"}));
        let bash = request(
            "Bash",
            json!({"command": "make test", "description": "Run the tests"}),
        );
        let mut prefix = request("Bash", json!({"command": "git status"}));
        prefix.suggested_permission_updates =
            bash_rules(&[("Bash", "git status:*"), ("Bash", "  "), ("Read", "/x")]);
        let mut once = request("Bash", json!({"command": "rm -rf build"}));
        once.approval_mode = Some(PermissionApprovalMode::UserOnce);
        once.suggested_permission_updates = Some(Vec::new());
        let text_input = request("Mystery", json!("raw text input"));
        let mut no_suggestion = request("Mystery", json!({"other": 1}));
        no_suggestion.suggested_permission_updates = None;
        let mut cua = request("mcp__computer_use__click", json!({"x": 1}));
        cua.suggested_permission_updates =
            bash_rules(&[(OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME, "")]);

        let labels = |request: &PermissionBrokerRequest| -> Vec<&str> {
            decisions_for_approval(request)
                .into_iter()
                .map(|decision| approval_decision_label(decision, Some(request)))
                .collect()
        };
        assert_eq!(
            labels(&write),
            ["Allow once", "Always allow in this project", "Deny"]
        );
        assert_eq!(labels(&once), ["Allow once", "Deny"]);
        assert_eq!(
            labels(&cua),
            [
                "Allow once",
                "Always allow Computer Use in this project",
                "Deny"
            ]
        );
        assert!(is_official_cua_project_approval(&cua));
        assert!(!is_official_cua_project_approval(&write));

        assert_eq!(
            approval_request_description(&write),
            "Tool has side effects and requires approval"
        );
        assert_eq!(approval_request_description(&bash), "Run the tests");
        assert_eq!(
            preview_permission_input(&write.input),
            r#"{"file_path":"/w/a.txt","content":"x"}"#
        );
        assert_eq!(preview_permission_input(&bash.input), "make test");
        assert_eq!(
            preview_permission_input(&text_input.input),
            "raw text input"
        );
        assert_eq!(
            preview_permission_input(&no_suggestion.input),
            r#"{"other":1}"#
        );

        let scope = |kind, text: &str| ApprovalPermissionScope {
            kind,
            text: text.to_string(),
        };
        assert_eq!(approval_permission_scopes(&write), []);
        assert_eq!(
            approval_permission_scopes(&bash),
            [scope(ApprovalPermissionScopeKind::Exact, "make test")]
        );
        assert_eq!(
            approval_permission_scopes(&prefix),
            [scope(
                ApprovalPermissionScopeKind::Prefix,
                "git status \u{2026}"
            )]
        );
        assert_eq!(
            approval_permission_scopes(&once),
            [scope(ApprovalPermissionScopeKind::Exact, "rm -rf build")]
        );

        let cases = [
            (
                &write,
                ApprovalDecision::AllowOnce,
                r#"{"decision":"allow","reason":"Approved in TUI"}"#,
            ),
            (
                &write,
                ApprovalDecision::AllowProject,
                r#"{"decision":"allow","reason":"Approved for this project in TUI","permissionUpdates":[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Write","ruleContent":"/w/a.txt"}]}]}"#,
            ),
            (
                &write,
                ApprovalDecision::Deny,
                r#"{"decision":"deny","reason":"Denied in TUI"}"#,
            ),
            (
                &prefix,
                ApprovalDecision::AllowProject,
                r#"{"decision":"allow","reason":"Approved for this project in TUI","permissionUpdates":[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Bash","ruleContent":"git status:*"},{"toolName":"Bash","ruleContent":"  "},{"toolName":"Read","ruleContent":"/x"}]}]}"#,
            ),
            (
                &once,
                ApprovalDecision::AllowOnce,
                r#"{"decision":"allow","reason":"Approved in TUI"}"#,
            ),
            (
                &once,
                ApprovalDecision::AllowProject,
                r#"{"decision":"deny","reason":"Denied in TUI"}"#,
            ),
            (
                &text_input,
                ApprovalDecision::AllowProject,
                r#"{"decision":"allow","reason":"Approved for this project in TUI","permissionUpdates":[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Mystery","ruleContent":"raw text input"}]}]}"#,
            ),
            (
                &no_suggestion,
                ApprovalDecision::AllowProject,
                r#"{"decision":"allow","reason":"Approved for this project in TUI","permissionUpdates":[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Mystery"}]}]}"#,
            ),
        ];
        for (request, decision, expected) in cases {
            let result = create_approval_result(request, decision, 5);
            assert_eq!(result.resolved_at, Some(5));
            // Key order differs from the original's object literals (serde follows the struct);
            // the values are the original's.
            let parsed: Value = serde_json::from_str(&result_json(&result)).unwrap();
            assert_eq!(
                parsed,
                serde_json::from_str::<Value>(expected).unwrap(),
                "{decision:?}"
            );
        }
    }

    /// The traces, statuses and results printed by the original for the same key sequences.
    #[test]
    fn keys_move_clamp_confirm_and_deny() {
        let run = |request: PermissionBrokerRequest, keys: &[&str]| {
            let (resolver, deferred) = zc_rt::deferred();
            let mut queue = vec![ApprovalPrompt {
                question_state: None,
                plan_review: None,
                request,
                resolve: resolver,
                selected_decision: ApprovalDecision::Deny,
            }];
            let mut statuses = Vec::new();
            let mut trace = Vec::new();
            for key in keys {
                if queue.is_empty() {
                    break;
                }
                handle_approval_key(
                    &TuiKeyEvent::named(key),
                    &mut queue,
                    &mut |status| {
                        assert!(!deferred.is_resolved(), "the answer comes after the status");
                        statuses.push(status);
                    },
                    0,
                );
                trace.push(queue.first().map(|approval| approval.selected_decision));
            }
            let result = deferred
                .wait_timeout(std::time::Duration::ZERO, &zc_rt::CancelToken::new())
                .ok()
                .flatten()
                .map(|result| result_json(&result));
            (trace, statuses, result)
        };
        use ApprovalDecision::{AllowOnce, AllowProject, Deny};
        let write = || request("Write", json!({"file_path": "/w/a.txt", "content": "x"}));
        let (trace, statuses, result) = run(write(), &["up", "up", "up", "return"]);
        assert_eq!(
            trace,
            [Some(AllowProject), Some(AllowOnce), Some(AllowOnce), None]
        );
        assert_eq!(statuses, ["Permission approved for Write."]);
        assert_eq!(
            result.as_deref(),
            Some(r#"{"decision":"allow","reason":"Approved in TUI"}"#)
        );
        let (trace, statuses, _) = run(write(), &["down", "return"]);
        assert_eq!(trace, [Some(Deny), None]);
        assert_eq!(statuses, ["Permission denied for Write."]);
        let (_, statuses, result) = run(write(), &["up", "return"]);
        assert_eq!(
            statuses,
            ["Permission approved for this project for Write."]
        );
        assert!(result.unwrap().contains("Approved for this project in TUI"));
        let (trace, statuses, result) = run(write(), &["up", "up", "escape"]);
        assert_eq!(trace, [Some(AllowProject), Some(AllowOnce), None]);
        assert_eq!(statuses, ["Permission denied for Write."]);
        assert_eq!(
            result.as_deref(),
            Some(r#"{"decision":"deny","reason":"Denied in TUI"}"#)
        );
        let (trace, statuses, result) = run(write(), &["a", "tab", "left", "space"]);
        assert_eq!(trace, [Some(Deny); 4]);
        assert!(statuses.is_empty());
        assert_eq!(result, None);
        let mut once = request("Bash", json!({"command": "rm -rf build"}));
        once.approval_mode = Some(PermissionApprovalMode::UserOnce);
        let (trace, statuses, _) = run(once.clone(), &["up", "up", "return"]);
        assert_eq!(trace, [Some(AllowOnce), Some(AllowOnce), None]);
        assert_eq!(statuses, ["Permission approved for Bash."]);
        let (trace, _, _) = run(once, &["up", "down", "down"]);
        assert_eq!(trace, [Some(AllowOnce), Some(Deny), Some(Deny)]);
    }
}
