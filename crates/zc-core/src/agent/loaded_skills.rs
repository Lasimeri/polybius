//! Port of `apps/zcode-cli/packages/core/src/agent/loaded-skills.ts` (54 lines): "has this
//! history loaded a given skill" (docs/dynamic-workflow/authoring.md, "The authoring surface").
//!
//! WAITS ON: `RuntimeMessageEntry` of agent/message_history.rs (lane t5), which waits on
//! `SystemReminderSource`, `SYSTEM_REMINDER_SOURCES` (system_reminder/source.rs, lane t3) and
//! `build_prompt_attachment_reminder_bodies`, `PromptAttachmentReminderInput`
//! (system_reminder/prompt_attachment.rs, lane t3). Written, not compiled.
//!
//! The skill gate of the workflow authoring tools (tool/handlers/workflow-skill-gate.ts) asks
//! this question. The answer is taken from the runtime's provider-visible history on purpose,
//! not from a session-level set: the history is what the model remembers right now. When
//! compaction pushes the Skill call out, the skill's body is gone too and the gate closes
//! again; when resume or rewind rebuild the history, the answer is rebuilt with it, without a
//! second hydration.

#[cfg(any())]
mod unverified {
    use std::collections::HashSet;

    use serde_json::Value;
    use zc_contracts::model::index::ModelMessageRole;

    use crate::agent::message_history::RuntimeMessageEntry;

    const SKILL_TOOL_NAME: &str = "Skill";

    /// `sessionHasLoadedSkill(entries, skillName)`: whether the history holds a **successfully
    /// completed** `Skill` call that loaded `skillName`.
    ///
    /// Success means the assistant's call has a matching tool result entry that is not an
    /// error. A call without a result (still running, refused) or with an `isError` result does
    /// not count. The skill name is read from the current shape `{ skill }` and the old shape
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
}
