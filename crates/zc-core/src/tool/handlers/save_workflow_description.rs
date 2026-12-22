//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/save-workflow-description.ts`: the
//! model-facing description of SaveWorkflow.

use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

/// `SAVE_WORKFLOW_TOOL_DESCRIPTION`.
pub fn save_workflow_tool_description() -> String {
    [
        "Save a dynamic-workflow script with its metadata so it can be run again later by name (CreateWorkflow's `saved` source; ListSavedWorkflows lists them). The required `scope` decides whether it lives in this project or globally.".to_string(),
        String::new(),
        "NEVER call this tool unsolicited: saving writes a file into the user's repository, and that is their decision. When a workflow you just built looks reusable, suggest saving it in one sentence and wait; call SaveWorkflow only after the user agrees, or when the user asks directly.".to_string(),
        String::new(),
        format!(
            "Load the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill with the Skill tool first: it carries the file format, the argument declarations and the authoring rules. The call is refused until that skill has been loaded in this session. Pass `script` (the body only) or `script_path` (a draft file, saved without re-emitting it), never both."
        ),
    ]
    .join("\n")
}
