//! Port of `apps/zcode-cli/packages/tui/src/app-question-state.ts`: the keys of the question
//! panel, which collects the answers of an AskUserQuestion request one question after the other,
//! then shows them for review.
//!
//! Keys on a question: up/`k` and down/`j` move, `1`-`9` pick (and toggle on a multiple-choice
//! question), Space toggles, `o` types a custom answer ("Other"), `s` skips, Enter answers,
//! Escape declines. While typing the custom answer: printable keys add, Backspace removes,
//! Ctrl+U clears, Enter accepts, Escape cancels. On the review page: Enter submits (the request
//! is answered with `modify`: the questions with the collected answers and annotations), Tab
//! goes back to the first question, Page Up to the last, Escape declines (`deny`).
//!
//! Differences: the TypeScript hands updates to the React queue setter and compares prompts by
//! identity; here the first prompt of the queue (the one the panel shows) is changed in place, and
//! the wall time for `resolvedAt` is a parameter.

use std::collections::BTreeSet;

use serde_json::Value;
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::PermissionBrokerResult;
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::tools::ask_user_question::{AskUserQuestionAnnotation, AskUserQuestionInput};

use crate::app_model::{ApprovalAnswer, ApprovalPrompt, QuestionPromptState};
use crate::app_selection_keyboard::{TuiKeyEvent, clamp_index, printable_key};

/// The state of a new question panel: the first question, its first option highlighted.
pub fn create_question_prompt_state(input: AskUserQuestionInput) -> QuestionPromptState {
    QuestionPromptState {
        annotations: JsRecord::new(),
        answers: JsRecord::new(),
        current_question_index: 0,
        editing_other: false,
        input,
        multi_selections: JsRecord::new(),
        other_buffer: String::new(),
        other_text: JsRecord::new(),
        reviewing: false,
        selected_option_index: 0,
    }
}

/// A key while the first prompt of `approval_queue` shows its questions. An answered or
/// declined request leaves the queue; `set_status` receives the status texts; the waiting requester
/// gets its answer after both.
pub fn handle_question_key(
    key: &TuiKeyEvent,
    approval_queue: &mut Vec<ApprovalPrompt>,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) {
    if let Some(answer) = answer_question_key(key, approval_queue, set_status, now_ms) {
        answer.deliver();
    }
}

/// [`handle_question_key`] for a caller with setters of its own to call: the answer of a request
/// that is done is handed back, to be delivered after them.
pub fn answer_question_key(
    key: &TuiKeyEvent,
    approval_queue: &mut Vec<ApprovalPrompt>,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) -> Option<ApprovalAnswer> {
    let state = approval_queue.first()?.question_state.clone()?;
    if state.reviewing {
        return handle_question_review_key(key, approval_queue, &state, set_status, now_ms);
    }
    let question = state.input.questions.get(state.current_question_index)?;
    let other_index = question.options.len();
    let multi_select = question.multi_select;
    if state.editing_other {
        handle_other_answer_key(key, approval_queue, &state, set_status);
        return None;
    }
    let lower = printable_key(key).map(|character| character.to_lowercase());
    match key.name.as_str() {
        "escape" => return Some(deny_question(approval_queue, set_status, now_ms)),
        "up" => update(approval_queue, |draft| {
            draft.selected_option_index =
                clamp_index(draft.selected_option_index as i64 - 1, other_index + 1);
        }),
        _ if lower.as_deref() == Some("k") => update(approval_queue, |draft| {
            draft.selected_option_index =
                clamp_index(draft.selected_option_index as i64 - 1, other_index + 1);
        }),
        "down" => update(approval_queue, |draft| {
            draft.selected_option_index =
                clamp_index(draft.selected_option_index as i64 + 1, other_index + 1);
        }),
        _ if lower.as_deref() == Some("j") => update(approval_queue, |draft| {
            draft.selected_option_index =
                clamp_index(draft.selected_option_index as i64 + 1, other_index + 1);
        }),
        "o" => {
            update(approval_queue, |draft| {
                let Some(target) = draft.input.questions.get(draft.current_question_index) else {
                    return;
                };
                let text = target.question.clone();
                let options = target.options.len();
                draft.editing_other = true;
                draft.other_buffer = draft.other_text.get(&text).cloned().unwrap_or_default();
                draft.selected_option_index = options;
            });
            set_status("Type a custom answer. Press Enter to accept.".to_string());
        }
        "s" => skip_question_answer(approval_queue, &state, set_status),
        "space" if multi_select => update(approval_queue, toggle_question_selection),
        name if is_option_digit(name) => {
            let selected = i64::from(name.as_bytes()[0] - b'0') - 1;
            update(approval_queue, |draft| {
                draft.selected_option_index = clamp_index(selected, other_index + 1);
                if multi_select {
                    toggle_question_selection(draft);
                }
            });
        }
        "return" => submit_question_answer(approval_queue, &state, set_status),
        _ => {}
    }
    None
}

/// `/^[1-9]$/`.
fn is_option_digit(name: &str) -> bool {
    matches!(name.as_bytes(), [b'1'..=b'9'])
}

/// Changes the question state of the first prompt (`update(recipe)` on a clone).
fn update(approval_queue: &mut [ApprovalPrompt], recipe: impl FnOnce(&mut QuestionPromptState)) {
    if let Some(state) = approval_queue
        .first_mut()
        .and_then(|approval| approval.question_state.as_mut())
    {
        recipe(state);
    }
}

fn handle_question_review_key(
    key: &TuiKeyEvent,
    approval_queue: &mut Vec<ApprovalPrompt>,
    state: &QuestionPromptState,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) -> Option<ApprovalAnswer> {
    match key.name.as_str() {
        "return" => {
            let approval = approval_queue.remove(0);
            let mut modified = serde_json::Map::new();
            modified.insert(
                "annotations".to_string(),
                serde_json::to_value(&state.annotations).unwrap_or(Value::Null),
            );
            modified.insert(
                "answers".to_string(),
                serde_json::to_value(&state.answers).unwrap_or(Value::Null),
            );
            modified.insert(
                "questions".to_string(),
                serde_json::to_value(&state.input.questions).unwrap_or(Value::Null),
            );
            let result = PermissionBrokerResult {
                decision: PermissionDecision::Modify,
                reason: Some("Answered in TUI".to_string()),
                preserve_reason_formatting: None,
                reason_source: None,
                modified_input: Some(Value::Object(modified)),
                permission_updates: None,
                session_permission_updates: None,
                input_adjustments: None,
                resolved_at: Some(now_ms),
            };
            set_status(format!(
                "Answered {} clarification questions.",
                state.answers.len()
            ));
            return Some(ApprovalAnswer::new(approval, result));
        }
        "escape" => return Some(deny_question(approval_queue, set_status, now_ms)),
        "tab" | "pageup" => {
            let last = key.name == "pageup";
            update(approval_queue, |draft| {
                draft.reviewing = false;
                draft.current_question_index = if last {
                    draft.input.questions.len().saturating_sub(1)
                } else {
                    0
                };
                draft.selected_option_index = 0;
            });
        }
        _ => {}
    }
    None
}

fn handle_other_answer_key(
    key: &TuiKeyEvent,
    approval_queue: &mut [ApprovalPrompt],
    state: &QuestionPromptState,
    set_status: &mut dyn FnMut(String),
) {
    match key.name.as_str() {
        "return" => {
            let other = state
                .other_buffer
                .trim_matches(zc_json::number::is_js_whitespace)
                .to_string();
            if other.is_empty() {
                set_status("Other answer cannot be empty.".to_string());
                return;
            }
            update(approval_queue, |draft| {
                let Some(target) = draft.input.questions.get(draft.current_question_index) else {
                    return;
                };
                let text = target.question.clone();
                let options = target.options.len();
                let multi_select = target.multi_select;
                draft.other_text.insert(text.clone(), other);
                draft.selected_option_index = options;
                draft.editing_other = false;
                draft.other_buffer.clear();
                if multi_select {
                    let mut labels = draft
                        .multi_selections
                        .get(&text)
                        .cloned()
                        .unwrap_or_default();
                    if !labels.iter().any(|label| label == "Other") {
                        labels.push("Other".to_string());
                    }
                    draft.multi_selections.insert(text, unique(labels));
                }
            });
            set_status("Other answer added.".to_string());
        }
        "escape" => {
            update(approval_queue, |draft| {
                draft.editing_other = false;
                draft.other_buffer.clear();
            });
            set_status("Other input cancelled.".to_string());
        }
        "backspace" => update(approval_queue, |draft| {
            // `slice(0, -1)` drops the last UTF-16 unit.
            let mut units: Vec<u16> = draft.other_buffer.encode_utf16().collect();
            units.pop();
            draft.other_buffer = String::from_utf16_lossy(&units);
        }),
        "u" if key.ctrl => {
            update(approval_queue, |draft| draft.other_buffer.clear());
            set_status("Other answer cleared.".to_string());
        }
        _ => {
            if let Some(character) = printable_key(key) {
                update(approval_queue, |draft| {
                    draft.other_buffer.push_str(&character)
                });
            }
        }
    }
}

fn submit_question_answer(
    approval_queue: &mut [ApprovalPrompt],
    state: &QuestionPromptState,
    set_status: &mut dyn FnMut(String),
) {
    let Some(question) = state.input.questions.get(state.current_question_index) else {
        return;
    };
    let other_index = question.options.len();
    let has_other_text = state
        .other_text
        .get(&question.question)
        .is_some_and(|text| !text.is_empty());
    if state.selected_option_index == other_index && !has_other_text {
        update(approval_queue, |draft| {
            draft.editing_other = true;
            draft.other_buffer.clear();
        });
        set_status("Type a custom answer. Press Enter to accept.".to_string());
        return;
    }
    if answer_current_question(state).is_none() {
        set_status("Select at least one option, or choose Other.".to_string());
        return;
    }
    update(approval_queue, |draft| {
        let Some(text) = draft
            .input
            .questions
            .get(draft.current_question_index)
            .map(|target| target.question.clone())
        else {
            return;
        };
        let Some((answer, annotation)) = answer_current_question(draft) else {
            return;
        };
        draft.answers.insert(text.clone(), answer);
        match annotation {
            Some(annotation) => {
                draft.annotations.insert(text, annotation);
            }
            None => {
                draft.annotations.remove(&text);
            }
        }
        advance(draft);
    });
    set_status("Review answers, then press Enter to submit.".to_string());
}

fn skip_question_answer(
    approval_queue: &mut [ApprovalPrompt],
    state: &QuestionPromptState,
    set_status: &mut dyn FnMut(String),
) {
    if state
        .input
        .questions
        .get(state.current_question_index)
        .is_none()
    {
        return;
    }
    update(approval_queue, |draft| {
        let Some(text) = draft
            .input
            .questions
            .get(draft.current_question_index)
            .map(|target| target.question.clone())
        else {
            return;
        };
        // Focus only serves keyboard navigation: an explicit skip clears this question's draft
        // and moves on, never writing the focused option or a localized "skip" text into the
        // shared answers.
        draft.answers.remove(&text);
        draft.annotations.remove(&text);
        draft.multi_selections.remove(&text);
        draft.other_text.remove(&text);
        advance(draft);
    });
    let last = state.current_question_index + 1 >= state.input.questions.len();
    set_status(if last {
        "Review answers, then press Enter to submit.".to_string()
    } else {
        "Question skipped.".to_string()
    });
}

/// The next question, or the review page after the last one.
fn advance(draft: &mut QuestionPromptState) {
    if draft.current_question_index + 1 >= draft.input.questions.len() {
        draft.reviewing = true;
    } else {
        draft.current_question_index += 1;
        draft.selected_option_index = 0;
    }
}

fn deny_question(
    approval_queue: &mut Vec<ApprovalPrompt>,
    set_status: &mut dyn FnMut(String),
    now_ms: i64,
) -> ApprovalAnswer {
    let approval = approval_queue.remove(0);
    let result = PermissionBrokerResult {
        decision: PermissionDecision::Deny,
        reason: Some("Denied in TUI".to_string()),
        preserve_reason_formatting: None,
        reason_source: None,
        modified_input: None,
        permission_updates: None,
        session_permission_updates: None,
        input_adjustments: None,
        resolved_at: Some(now_ms),
    };
    set_status("Clarification declined.".to_string());
    ApprovalAnswer::new(approval, result)
}

/// Toggles the highlighted label of a multiple-choice question ("Other" for the last row).
fn toggle_question_selection(state: &mut QuestionPromptState) {
    let Some(question) = state.input.questions.get(state.current_question_index) else {
        return;
    };
    let label = if state.selected_option_index == question.options.len() {
        "Other".to_string()
    } else {
        match question.options.get(state.selected_option_index) {
            Some(option) if !option.label.is_empty() => option.label.clone(),
            _ => return,
        }
    };
    let text = question.question.clone();
    let mut current = state
        .multi_selections
        .get(&text)
        .cloned()
        .unwrap_or_default();
    match current.iter().position(|existing| *existing == label) {
        Some(position) => {
            current.remove(position);
        }
        None => current.push(label),
    }
    state.multi_selections.insert(text, unique(current));
}

/// `[...new Set(labels)]`: the first of each label, in order.
fn unique(labels: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    labels
        .into_iter()
        .filter(|label| seen.insert(label.clone()))
        .collect()
}

/// The answer of the current question (labels joined by `, `; "Other" stands for the custom
/// text) and the previews of the chosen options; `None` when nothing usable is chosen.
fn answer_current_question(
    state: &QuestionPromptState,
) -> Option<(String, Option<AskUserQuestionAnnotation>)> {
    let question = state.input.questions.get(state.current_question_index)?;
    let selected_labels: Vec<String> = if question.multi_select {
        state
            .multi_selections
            .get(&question.question)
            .cloned()
            .unwrap_or_default()
    } else {
        let label = if state.selected_option_index == question.options.len() {
            Some("Other".to_string())
        } else {
            question
                .options
                .get(state.selected_option_index)
                .map(|option| option.label.clone())
        };
        label
            .into_iter()
            .filter(|label| !label.is_empty())
            .collect()
    };
    let answers: Vec<String> = selected_labels
        .iter()
        .filter_map(|label| {
            if label == "Other" {
                state.other_text.get(&question.question).cloned()
            } else {
                Some(label.clone())
            }
        })
        .filter(|label| {
            !label
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        })
        .collect();
    if answers.is_empty() {
        return None;
    }
    let previews: Vec<String> = selected_labels
        .iter()
        .filter_map(|label| {
            question
                .options
                .iter()
                .find(|option| option.label == *label)
                .and_then(|option| option.preview.clone())
        })
        .filter(|preview| !preview.is_empty())
        .collect();
    let annotation = (!previews.is_empty()).then(|| AskUserQuestionAnnotation {
        preview: Some(previews.join("\n\n")),
        notes: None,
    });
    Some((answers.join(", "), annotation))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::interfaces::permission_port::PermissionBrokerRequest;
    use zc_contracts::interfaces::session_port::{CollaborationMode, RiskLevel};

    fn input() -> AskUserQuestionInput {
        serde_json::from_value(json!({"questions": [
            {"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server", "preview": "docker run postgres"}]},
            {"question": "Which features do you want?", "header": "Features", "multiSelect": true, "options": [{"label": "Search", "description": "Full text"}, {"label": "Export", "description": "CSV files"}]}
        ]}))
        .unwrap()
    }

    fn request() -> PermissionBrokerRequest {
        PermissionBrokerRequest {
            approval_mode: None,
            request_id: "perm_q".to_string(),
            session_id: "s".to_string(),
            turn_id: None,
            trace_id: "t".to_string(),
            tool_call_id: "c".to_string(),
            tool_name: "AskUserQuestion".to_string(),
            input: json!({}),
            mode: CollaborationMode::Build,
            rule_id: "tool.userInteraction".to_string(),
            reason: "Tool AskUserQuestion requires user interaction".to_string(),
            risk_level: RiskLevel::Low,
            side_effect_scope: None,
            suggested_permission_updates: None,
            options_policy: None,
            requested_at: 0,
            origin: None,
        }
    }

    fn key(name: &str) -> TuiKeyEvent {
        TuiKeyEvent {
            name: name.to_string(),
            sequence: if name.chars().count() == 1 {
                name.to_string()
            } else {
                String::new()
            },
            ..TuiKeyEvent::default()
        }
    }

    /// Runs `keys` on a fresh question prompt: the statuses, the answer without its time, the
    /// queue length and the state left.
    fn flow(
        keys: &[TuiKeyEvent],
    ) -> (
        Vec<String>,
        Option<Value>,
        usize,
        Option<QuestionPromptState>,
    ) {
        let (resolver, deferred) = zc_rt::deferred();
        let mut queue = vec![ApprovalPrompt {
            question_state: Some(create_question_prompt_state(input())),
            plan_review: None,
            request: request(),
            resolve: resolver,
            selected_decision: crate::app_model::ApprovalDecision::Deny,
        }];
        let mut statuses = Vec::new();
        for key in keys {
            if queue.is_empty() {
                break;
            }
            let mut set_status = |status| {
                assert!(!deferred.is_resolved(), "the answer comes after the status");
                statuses.push(status);
            };
            handle_question_key(key, &mut queue, &mut set_status, 5);
        }
        let answer = if queue.is_empty() {
            let mut value =
                serde_json::to_value(deferred.wait(&zc_rt::CancelToken::new()).unwrap()).unwrap();
            value.as_object_mut().unwrap().remove("resolvedAt");
            Some(value)
        } else {
            None
        };
        let state = queue
            .first()
            .and_then(|prompt| prompt.question_state.clone());
        (statuses, answer, queue.len(), state)
    }

    const QUESTIONS: &str = r#""questions":[{"question":"Which database should we use?","header":"Database","options":[{"label":"SQLite (Recommended)","description":"One file, no server"},{"label":"Postgres","description":"A server","preview":"docker run postgres"}],"multiSelect":false},{"question":"Which features do you want?","header":"Features","options":[{"label":"Search","description":"Full text"},{"label":"Export","description":"CSV files"}],"multiSelect":true}]"#;

    /// The flows of lanes/t3/block_a_probe.ts (`flow` lines): statuses, answers and states as
    /// the original printed them (the questions in the schema's key order, as the requester
    /// passes the parsed input).
    #[test]
    fn answering_reviewing_and_submitting_follow_the_original() {
        let (statuses, answer, queue, _) = flow(&[
            key("down"),
            key("return"),
            key("space"),
            key("down"),
            key("space"),
            key("return"),
            key("return"),
        ]);
        assert_eq!(
            statuses,
            [
                "Review answers, then press Enter to submit.",
                "Review answers, then press Enter to submit.",
                "Answered 2 clarification questions."
            ]
        );
        assert_eq!(queue, 0);
        assert_eq!(
            zc_json::stringify::to_string(&answer.unwrap()),
            format!(
                r#"{{"decision":"modify","reason":"Answered in TUI","modifiedInput":{{"annotations":{{"Which database should we use?":{{"preview":"docker run postgres"}}}},"answers":{{"Which database should we use?":"Postgres","Which features do you want?":"Search, Export"}},{QUESTIONS}}}}}"#
            )
        );
        let (statuses, answer, _, _) = flow(&[key("2"), key("return"), key("s"), key("return")]);
        assert_eq!(
            statuses,
            [
                "Review answers, then press Enter to submit.",
                "Review answers, then press Enter to submit.",
                "Answered 1 clarification questions."
            ]
        );
        assert_eq!(
            answer.unwrap()["modifiedInput"]["answers"],
            json!({"Which database should we use?": "Postgres"})
        );
    }

    #[test]
    fn the_custom_answer_and_declining_follow_the_original() {
        let mut shifted = key("i");
        shifted.shift = true;
        shifted.sequence = "I".to_string();
        let (statuses, answer, _, _) = flow(&[
            key("o"),
            key("h"),
            shifted,
            key("space"),
            key("x"),
            key("backspace"),
            key("return"),
            key("return"),
            key("1"),
            key("2"),
            key("1"),
            key("return"),
            key("tab"),
            key("escape"),
        ]);
        assert_eq!(
            statuses,
            [
                "Type a custom answer. Press Enter to accept.",
                "Other answer added.",
                "Review answers, then press Enter to submit.",
                "Review answers, then press Enter to submit.",
                "Clarification declined."
            ]
        );
        assert_eq!(
            answer.unwrap(),
            json!({"decision": "deny", "reason": "Denied in TUI"})
        );
        let (statuses, answer, queue, state) = flow(&[
            key("down"),
            key("down"),
            key("return"),
            key("return"),
            key("escape"),
            key("k"),
            key("j"),
            key("j"),
            key("j"),
            key("return"),
        ]);
        assert_eq!(
            statuses,
            [
                "Type a custom answer. Press Enter to accept.",
                "Other answer cannot be empty.",
                "Other input cancelled.",
                "Type a custom answer. Press Enter to accept."
            ]
        );
        assert_eq!((answer, queue), (None, 1));
        let state = state.unwrap();
        assert!(state.editing_other);
        assert_eq!(state.selected_option_index, 2);
        assert_eq!(state.other_buffer, "");
    }

    #[test]
    fn a_multiple_choice_question_needs_a_selection() {
        let mut clear = key("u");
        clear.ctrl = true;
        clear.sequence = String::new();
        let (statuses, answer, _, _) = flow(&[
            key("s"),
            key("return"),
            key("down"),
            key("o"),
            key("a"),
            clear,
            key("b"),
            key("return"),
            key("return"),
            key("pageup"),
            key("return"),
            key("return"),
        ]);
        assert_eq!(
            statuses,
            [
                "Question skipped.",
                "Select at least one option, or choose Other.",
                "Type a custom answer. Press Enter to accept.",
                "Other answer cleared.",
                "Other answer added.",
                "Review answers, then press Enter to submit.",
                "Review answers, then press Enter to submit.",
                "Answered 1 clarification questions."
            ]
        );
        let answer = answer.unwrap();
        assert_eq!(
            answer["modifiedInput"]["answers"],
            json!({"Which features do you want?": "b"})
        );
        assert_eq!(answer["modifiedInput"]["annotations"], json!({}));
        let (statuses, answer, _, _) = flow(&[key("escape")]);
        assert_eq!(statuses, ["Clarification declined."]);
        assert_eq!(answer.unwrap()["decision"], "deny");
    }
}
