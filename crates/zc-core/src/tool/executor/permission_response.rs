//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-response.ts`: how the
//! executor reads the answer to a permission request (deny, escalate, allow, modify).
//!
//! Differences: the failed result of a denial (`createPermissionErrorResult` /
//! `createErrorResult`, executor/errors.ts, not ported yet) is carried as the `CoreError` it is
//! made from ([`PermissionFlowResult::Denied`]); the caller turns it into the call's failure. The
//! responder outcome (`PermissionResponderRaceOutcome` of permission-responder-race.ts, not
//! ported: hooks do not run on the screen) is [`PermissionResponderOutcome`]. The executor
//! dependencies the TypeScript passes through to `preparePermissionInput` (its logger) are not
//! needed by the port of that function.

use serde_json::{Map, Value};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{PermissionApprovalMode, PermissionBrokerResult};
use zc_contracts::interfaces::session_port::CollaborationMode;

use crate::tool::executor::permission_input::{
    prepare_permission_input, snapshot_permission_input,
};
use crate::tool::types::{ExecutableToolCall, ToolEntry};

/// The outcome of the permission stage for one call.
#[derive(Debug, Clone)]
pub enum PermissionFlowResult {
    /// The call runs with this input.
    Allowed {
        /// The input the handler gets.
        execution_input: Value,
        /// Milliseconds spent waiting for the answer.
        permission_wait_ms: Option<i64>,
        /// The adjustments of the confirmation window that took effect.
        input_adjustments: Option<Map<String, Value>>,
    },
    /// The call fails with this error (the model reads its message).
    Denied(Box<CoreError>),
}

/// What happens after an answer.
#[derive(Debug, Clone)]
pub enum PermissionResponseTransition {
    /// The permission stage starts over with a changed input.
    Rewrite {
        /// The new input.
        input: Value,
    },
    /// The stage is over.
    Complete(PermissionFlowResult),
}

/// Who answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionResponderSource {
    /// A permission hook.
    Hook,
    /// The client, through the broker.
    Broker,
}

/// The answer and who gave it (`PermissionResponderRaceOutcome`).
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionResponderOutcome {
    /// The answer.
    pub result: PermissionBrokerResult,
    /// Who gave it.
    pub source: PermissionResponderSource,
}

/// What the decision that asked contributes.
#[derive(Debug, Clone, Copy)]
pub struct AskingDecision<'a> {
    /// The rule that asked.
    pub rule_id: &'a str,
    /// `user-once` for the guarded single-use question.
    pub approval_mode: Option<PermissionApprovalMode>,
}

/// Reads an answer: a denial or an escalation completes with the call's failure, an allowance
/// with the input (a `modify` answer, or in guarded mode any answer that carries an input,
/// replaces it after the runtime check; a hook's change in guarded mode starts the stage over).
/// In guarded mode an answer that is not well formed (or that would remember a rule for a
/// single-use question) is refused.
pub fn interpret_permission_response(
    tool_call: &ExecutableToolCall,
    entry: &ToolEntry,
    input: &Value,
    mode: CollaborationMode,
    decision: AskingDecision<'_>,
    outcome: &PermissionResponderOutcome,
    request_id: &str,
) -> Result<PermissionResponseTransition, Box<CoreError>> {
    let response = &outcome.result;
    let guarded = mode == CollaborationMode::Guarded;
    if guarded {
        validate_permission_response(
            response,
            decision.approval_mode == Some(PermissionApprovalMode::UserOnce),
        )?;
    }
    let context = |extra: &[(&str, Value)]| {
        let mut context = Map::new();
        context.insert("mode".to_string(), Value::from(mode.as_str()));
        context.insert("requestId".to_string(), Value::from(request_id));
        context.insert("ruleId".to_string(), Value::from(decision.rule_id));
        for (key, value) in extra {
            context.insert((*key).to_string(), value.clone());
        }
        context.insert("toolName".to_string(), Value::from(tool_call.name.as_str()));
        context
    };
    match response.decision {
        PermissionDecision::Deny => {
            let mut extra = Vec::new();
            if let Some(source) = &response.reason_source {
                extra.push((
                    "reasonSource",
                    serde_json::to_value(source).unwrap_or(Value::Null),
                ));
            }
            let message = response
                .reason
                .clone()
                .unwrap_or_else(|| format!("Permission denied for {}", tool_call.name));
            return Ok(PermissionResponseTransition::Complete(
                PermissionFlowResult::Denied(Box::new(create_core_error(
                    CoreErrorType::PermissionDenied,
                    &message,
                    Some(CreateCoreErrorOptions {
                        context: Some(context(&extra)),
                        recoverable: Some(true),
                        ..CreateCoreErrorOptions::default()
                    }),
                ))),
            ));
        }
        PermissionDecision::Escalate => {
            let message = response
                .reason
                .clone()
                .unwrap_or_else(|| "Permission escalation requested".to_string());
            return Ok(PermissionResponseTransition::Complete(
                PermissionFlowResult::Denied(Box::new(create_core_error(
                    CoreErrorType::PermissionEscalation,
                    &message,
                    Some(CreateCoreErrorOptions {
                        context: Some(context(&[])),
                        recoverable: Some(true),
                        ..CreateCoreErrorOptions::default()
                    }),
                ))),
            ));
        }
        PermissionDecision::Allow | PermissionDecision::Modify => {}
    }
    let mut execution_input = input.clone();
    if response.decision == PermissionDecision::Modify
        || (guarded && response.modified_input.is_some())
    {
        let modified = response.modified_input.as_ref().unwrap_or(input);
        execution_input = prepare_permission_input(modified, entry)?;
        if guarded {
            execution_input = snapshot_permission_input(&execution_input);
            if outcome.source == PermissionResponderSource::Hook {
                return Ok(PermissionResponseTransition::Rewrite {
                    input: execution_input,
                });
            }
        }
    }
    Ok(PermissionResponseTransition::Complete(
        PermissionFlowResult::Allowed {
            execution_input,
            permission_wait_ms: None,
            input_adjustments: None,
        },
    ))
}

/// The guarded-mode check of an answer: a known decision (no escalation for a single-use
/// question), a `modify` with an input, and no remembered rules for a single-use question.
fn validate_permission_response(
    response: &PermissionBrokerResult,
    once: bool,
) -> Result<(), Box<CoreError>> {
    let escalate_refused = once && response.decision == PermissionDecision::Escalate;
    let remembers = |updates: Option<usize>| once && updates.is_some_and(|count| count > 0);
    if escalate_refused
        || remembers(response.permission_updates.as_ref().map(Vec::len))
        || (response.decision == PermissionDecision::Modify && response.modified_input.is_none())
        || remembers(response.session_permission_updates.as_ref().map(Vec::len))
    {
        return Err(Box::new(create_core_error(
            CoreErrorType::InvalidInput,
            "Invalid permission response; single-use requests cannot persist project rules",
            Some(CreateCoreErrorOptions {
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::ask_user_question::ask_user_question_tool_entry;
    use serde_json::json;

    fn result(
        decision: PermissionDecision,
        modified_input: Option<Value>,
    ) -> PermissionBrokerResult {
        PermissionBrokerResult {
            decision,
            reason: None,
            preserve_reason_formatting: None,
            reason_source: None,
            modified_input,
            permission_updates: None,
            session_permission_updates: None,
            input_adjustments: None,
            resolved_at: None,
        }
    }

    /// The transitions the original printed (lanes/t3/block_a_probe.ts, `modify`, `deny`
    /// lines): a modify answer runs the handler with the normalized answered input; a denial
    /// fails with the answer's reason.
    #[test]
    fn modify_runs_with_the_answers_and_deny_fails_with_the_reason() {
        let entry = ask_user_question_tool_entry();
        let questions = json!([{"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server"}]}]);
        let call = ExecutableToolCall {
            id: "c".to_string(),
            name: "AskUserQuestion".to_string(),
            input: json!({"questions": questions}),
        };
        let decision = AskingDecision {
            rule_id: "tool.userInteraction",
            approval_mode: None,
        };
        let modify = PermissionResponderOutcome {
            result: result(
                PermissionDecision::Modify,
                Some(
                    json!({"annotations": {}, "answers": {"Which database should we use?": "Postgres"}, "questions": questions}),
                ),
            ),
            source: PermissionResponderSource::Broker,
        };
        let transition = interpret_permission_response(
            &call,
            &entry,
            &call.input,
            CollaborationMode::Build,
            decision,
            &modify,
            "perm_x",
        )
        .unwrap();
        let PermissionResponseTransition::Complete(PermissionFlowResult::Allowed {
            execution_input,
            ..
        }) = transition
        else {
            panic!("a modify answer allows the call");
        };
        assert_eq!(
            zc_json::stringify::to_string(&execution_input),
            r#"{"questions":[{"question":"Which database should we use?","header":"Database","options":[{"label":"SQLite (Recommended)","description":"One file, no server"},{"label":"Postgres","description":"A server"}],"multiSelect":false}],"answers":{"Which database should we use?":"Postgres"},"annotations":{}}"#
        );
        let mut denied = result(PermissionDecision::Deny, None);
        denied.reason = Some("Denied in TUI".to_string());
        let transition = interpret_permission_response(
            &call,
            &entry,
            &call.input,
            CollaborationMode::Build,
            decision,
            &PermissionResponderOutcome {
                result: denied,
                source: PermissionResponderSource::Broker,
            },
            "perm_x",
        )
        .unwrap();
        let PermissionResponseTransition::Complete(PermissionFlowResult::Denied(error)) =
            transition
        else {
            panic!("a denial fails the call");
        };
        assert_eq!(error.message, "Denied in TUI");
        assert_eq!(error.type_, CoreErrorType::PermissionDenied);
        let bad = interpret_permission_response(
            &call,
            &entry,
            &call.input,
            CollaborationMode::Build,
            decision,
            &PermissionResponderOutcome {
                result: result(
                    PermissionDecision::Modify,
                    Some(json!({"questions": questions, "answers": 5})),
                ),
                source: PermissionResponderSource::Broker,
            },
            "perm_x",
        )
        .unwrap_err();
        assert_eq!(bad.message, "Tool input failed inputSchema validation");
    }

    #[test]
    fn guarded_single_use_answers_cannot_escalate_or_modify_without_input() {
        let entry = ask_user_question_tool_entry();
        let call = ExecutableToolCall {
            id: "c".to_string(),
            name: "Bash".to_string(),
            input: json!({}),
        };
        let once = AskingDecision {
            rule_id: "safety.bash.git-reset-hard",
            approval_mode: Some(PermissionApprovalMode::UserOnce),
        };
        for decision in [PermissionDecision::Escalate, PermissionDecision::Modify] {
            let error = interpret_permission_response(
                &call,
                &entry,
                &call.input,
                CollaborationMode::Guarded,
                once,
                &PermissionResponderOutcome {
                    result: result(decision, None),
                    source: PermissionResponderSource::Broker,
                },
                "perm_y",
            )
            .unwrap_err();
            assert_eq!(
                error.message,
                "Invalid permission response; single-use requests cannot persist project rules"
            );
        }
    }
}
