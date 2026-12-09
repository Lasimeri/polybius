//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-skill-gate.ts` (66 lines):
//! the script-writing workflow tools refuse until the `dynamic-workflows` skill was loaded in
//! this session; a session without the probe lets every call through.

use serde_json::Value;
use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

use crate::tool::types::{ToolHandlerFailure, ToolInputResolutionContext};

/// `WORKFLOW_SKILL_NOT_LOADED_CODE`.
pub const WORKFLOW_SKILL_NOT_LOADED_CODE: i64 = 428;

/// `isDynamicWorkflowSkillLoaded(context)`.
pub fn is_dynamic_workflow_skill_loaded(context: &ToolInputResolutionContext) -> bool {
    context
        .has_loaded_skill
        .as_ref()
        .is_none_or(|has_loaded_skill| has_loaded_skill(DYNAMIC_WORKFLOW_SKILL_NAME))
}

/// `requireDynamicWorkflowSkill(context, toolName)`: `None` lets the call through.
pub fn require_dynamic_workflow_skill(
    context: &ToolInputResolutionContext,
    tool_name: &str,
) -> Option<ToolHandlerFailure> {
    if is_dynamic_workflow_skill_loaded(context) {
        return None;
    }
    Some(ToolHandlerFailure {
        result: false,
        error_code: WORKFLOW_SKILL_NOT_LOADED_CODE,
        message: format!(
            "{tool_name} needs the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill loaded in this session before it accepts a script. Call the Skill tool with skill \"{DYNAMIC_WORKFLOW_SKILL_NAME}\" first \u{2014} it carries the facade declarations the script is checked against, the authoring rules and this tool's full contract \u{2014} then call {tool_name} again. Nothing was started."
        ),
    })
}

/// `createWorkflowNeedsSkill(input)`: running a saved workflow by name writes no script.
pub fn create_workflow_needs_skill(input: &Value) -> bool {
    let Some(fields) = as_record(input) else {
        return true;
    };
    let runs_saved_only = fields.contains_key("saved")
        && !fields.contains_key("script")
        && !fields.contains_key("path");
    !runs_saved_only
}

/// `amendWorkflowNeedsSkill(input)`: a settings-only amend keeps the predecessor's script.
pub fn amend_workflow_needs_skill(input: &Value) -> bool {
    let Some(fields) = as_record(input) else {
        return true;
    };
    fields.contains_key("script") || fields.contains_key("path")
}

/// `asRecord(value)`.
fn as_record(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;

    /// lanes/t14/shared_probe.ts (skill gate block).
    #[test]
    fn gates_as_the_original() {
        let open = ToolInputResolutionContext::default();
        assert_eq!(
            require_dynamic_workflow_skill(&open, "CreateWorkflow"),
            None
        );
        let closed = ToolInputResolutionContext {
            has_loaded_skill: Some(Arc::new(|_| false)),
            ..ToolInputResolutionContext::default()
        };
        assert_eq!(
            require_dynamic_workflow_skill(&closed, "CreateWorkflow"),
            Some(ToolHandlerFailure {
                result: false,
                error_code: 428,
                message: "CreateWorkflow needs the `dynamic-workflows` skill loaded in this session before it accepts a script. Call the Skill tool with skill \"dynamic-workflows\" first \u{2014} it carries the facade declarations the script is checked against, the authoring rules and this tool's full contract \u{2014} then call CreateWorkflow again. Nothing was started.".to_string(),
            })
        );
        assert!(!create_workflow_needs_skill(&json!({ "saved": "s" })));
        assert!(create_workflow_needs_skill(
            &json!({ "saved": "s", "path": "p" })
        ));
        assert!(create_workflow_needs_skill(&json!(null)));
        assert!(!amend_workflow_needs_skill(&json!({ "run_id": "r" })));
        assert!(amend_workflow_needs_skill(&json!({ "script": "x" })));
    }
}
