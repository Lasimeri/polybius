//! Port of `apps/zcode-cli/packages/core/src/agent/loaded-skills.ts` (54 lines): "has this
//! history loaded a given skill" (docs/dynamic-workflow/authoring.md, "The authoring surface").
//!
//! The skill gate of the workflow authoring tools (tool/handlers/workflow-skill-gate.ts) asks
//! this question. The answer is taken from the runtime's provider-visible history on purpose,
//! not from a session-level set: the history is what the model remembers right now. When
//! compaction pushes the Skill call out, the skill's body is gone too and the gate closes
//! again; when resume or rewind rebuild the history, the answer is rebuilt with it, without a
//! second hydration.

use std::collections::HashSet;

use serde_json::Value;
use zc_contracts::model::index::ModelMessageRole;

use crate::agent::message_history::RuntimeMessageEntry;

const SKILL_TOOL_NAME: &str = "Skill";

/// `sessionHasLoadedSkill(entries, skillName)`: whether the history holds a **successfully
/// completed** `Skill` call that loaded `skillName`.
///
/// Success means the assistant's call has a matching tool result entry that is not an error.
/// A call without a result (still running, refused) or with an `isError` result does not
/// count. The skill name is read from the current shape `{ skill }` and the old shape
/// `{ name }` (the contracts' SkillInputSchema accepts both).
pub fn session_has_loaded_skill(entries: &[RuntimeMessageEntry], skill_name: &str) -> bool {
    let mut pending_call_ids: HashSet<&str> = HashSet::new();
    for entry in entries {
        let RuntimeMessageEntry::Message(entry) = entry else {
            continue;
        };
        let message = &entry.message;
        if message.role == ModelMessageRole::Assistant {
            for call in message.tool_calls.iter().flatten() {
                if call.name == SKILL_TOOL_NAME
                    && skill_input_names(&call.input) == Some(skill_name)
                {
                    pending_call_ids.insert(call.id.as_str());
                }
            }
            continue;
        }
        if message.role == ModelMessageRole::Tool
            && message
                .tool_call_id
                .as_deref()
                .is_some_and(|id| pending_call_ids.contains(id))
            && message.is_error != Some(true)
        {
            return true;
        }
    }
    false
}

fn skill_input_names(input: &Value) -> Option<&str> {
    let fields = input.as_object()?;
    if let Some(skill) = fields.get("skill").and_then(Value::as_str) {
        return Some(skill);
    }
    if let Some(name) = fields.get("name").and_then(Value::as_str) {
        return Some(name);
    }
    None
}

#[cfg(test)]
mod tests {
    //! Ported from `tests/loaded-skills.test.ts` (all four cases).

    use serde_json::json;
    use zc_contracts::model::index::ModelMessageContent;

    use super::*;
    use crate::agent::message_history::{
        MessageHistory, MessageHistoryImpl, MessageHistoryInit, MessageHistoryInput, ToolCallInput,
    };

    const SKILL: &str = "dynamic-workflows";

    fn history_with(steps: impl FnOnce(&mut MessageHistoryImpl)) -> MessageHistoryImpl {
        let mut history = MessageHistoryImpl::new();
        history.init(Some(MessageHistoryInit::SystemPrompt("system".to_string())));
        history.add_user(
            ModelMessageContent::Text("/workflow ship it".to_string()),
            None,
        );
        steps(&mut history);
        history
    }

    fn call(id: &str, name: &str, input: Value) -> ToolCallInput {
        ToolCallInput {
            model_call_wrapper: None,
            id: id.to_string(),
            name: name.to_string(),
            input,
        }
    }

    fn text(value: &str) -> ModelMessageContent {
        ModelMessageContent::Text(value.to_string())
    }

    #[test]
    fn is_true_after_a_completed_skill_call_for_that_skill() {
        let history = history_with(|h| {
            h.add_assistant(
                "",
                Some(&[call("call_1", "Skill", json!({ "skill": SKILL }))]),
                None,
                None,
                None,
            );
            h.add_tool_result(
                "call_1",
                "Skill",
                text("<skill_content name=\"dynamic-workflows\">\u{2026}</skill_content>"),
                true,
                None,
                None,
            );
        });
        assert!(session_has_loaded_skill(
            history.borrow_read_only_runtime_entries(),
            SKILL
        ));
    }

    #[test]
    fn accepts_the_legacy_name_input_shape() {
        let history = history_with(|h| {
            h.add_assistant(
                "",
                Some(&[call("call_1", "Skill", json!({ "name": SKILL }))]),
                None,
                None,
                None,
            );
            h.add_tool_result("call_1", "Skill", text("ok"), true, None, None);
        });
        assert!(session_has_loaded_skill(
            history.borrow_read_only_runtime_entries(),
            SKILL
        ));
    }

    #[test]
    fn is_false_without_result_with_error_result_or_for_another_skill() {
        let pending = history_with(|h| {
            h.add_assistant(
                "",
                Some(&[call("call_1", "Skill", json!({ "skill": SKILL }))]),
                None,
                None,
                None,
            );
        });
        assert!(!session_has_loaded_skill(
            pending.borrow_read_only_runtime_entries(),
            SKILL
        ));

        let failed = history_with(|h| {
            h.add_assistant(
                "",
                Some(&[call("call_1", "Skill", json!({ "skill": SKILL }))]),
                None,
                None,
                None,
            );
            h.add_tool_result(
                "call_1",
                "Skill",
                text("Skill not found"),
                false,
                None,
                None,
            );
        });
        assert!(!session_has_loaded_skill(
            failed.borrow_read_only_runtime_entries(),
            SKILL
        ));

        let other = history_with(|h| {
            h.add_assistant(
                "",
                Some(&[call(
                    "call_1",
                    "Skill",
                    json!({ "skill": "zcode-configuration-guide" }),
                )]),
                None,
                None,
                None,
            );
            h.add_tool_result("call_1", "Skill", text("ok"), true, None, None);
            h.add_assistant(
                "",
                Some(&[call("call_2", "Read", json!({ "file_path": "SKILL.md" }))]),
                None,
                None,
                None,
            );
            h.add_tool_result("call_2", "Read", text("\u{2026}"), true, None, None);
        });
        assert!(!session_has_loaded_skill(
            other.borrow_read_only_runtime_entries(),
            SKILL
        ));
    }

    #[test]
    fn forgets_the_load_once_compaction_replaces_the_history() {
        let mut history = history_with(|h| {
            h.add_assistant(
                "",
                Some(&[call("call_1", "Skill", json!({ "skill": SKILL }))]),
                None,
                None,
                None,
            );
            h.add_tool_result("call_1", "Skill", text("ok"), true, None, None);
        });
        assert!(session_has_loaded_skill(
            history.borrow_read_only_runtime_entries(),
            SKILL
        ));
        let replacement = [
            json!({ "role": "system", "content": "system" }),
            json!({ "role": "user", "content": "[summary] the user asked for a workflow" }),
        ]
        .map(|message| {
            MessageHistoryInput::Message(
                serde_json::from_value(message).expect("the test message is a model message"),
            )
        });
        history.replace_messages(&replacement);
        assert!(!session_has_loaded_skill(
            history.borrow_read_only_runtime_entries(),
            SKILL
        ));
    }
}
