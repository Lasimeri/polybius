//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/amend-workflow-description.ts` (20 lines).
//!
//! The resident description of AmendWorkflow: routing only (when to amend instead of
//! recreating, do not stop first, do not wait); the rest lives in the `dynamic-workflows` skill.

use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

/// `AMEND_WORKFLOW_TOOL_DESCRIPTION`.
pub fn amend_workflow_tool_description() -> String {
    [
        "Amend an existing dynamic-workflow run with a revised script or revised settings. Starts a NEW run that supersedes the old one and imports its finished work as a cache, so only what you changed is paid for again. Works on ANY run of this project: completed, errored, stopped \u{2014} or still running.".to_string(),
        String::new(),
        "When to use:".to_string(),
        "- The run errored, or completed but needs one more stage: fix or extend the script and amend. Never rewrite the workflow from scratch with CreateWorkflow.".to_string(),
        "- The run is STILL RUNNING and is visibly going wrong: amend it NOW, in one call. Do not TaskStop it first and do not wait for it to finish \u{2014} this tool stops the running predecessor and starts the revision; the earlier you amend, the less is re-paid.".to_string(),
        "- The user wants the same workflow with fewer subagents at once, its subagents on another model, or another name: amend with only that field and neither `path` nor `script`.".to_string(),
        "- To continue a stopped run unchanged, use ResumeWorkflowRun instead.".to_string(),
        String::new(),
        format!(
            "Load the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill with the Skill tool before revising a script: it carries the cache rules, what each omitted field keeps, and the confirmation rule. A call that passes `path` or `script` is refused until that skill has been loaded in this session; a settings-only call is not. Pass `path` (the run's script file, edited in place \u{2014} the usual form) or `script` (the whole revised script inline), never both."
        ),
    ]
    .join("\n")
}
