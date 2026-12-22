//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/fill-workflow-hole-description.ts`
//! (19 lines): the model-facing description of FillWorkflowHole.

use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

/// `FILL_WORKFLOW_HOLE_TOOL_DESCRIPTION`.
pub fn fill_workflow_hole_tool_description() -> String {
    [
        "Supplies the body of a hole that a RUNNING dynamic-workflow run has reached and is waiting at. Starts nothing: the run keeps its id, journal and subagents, and grows by the statements you write.".to_string(),
        String::new(),
        "- Takes run_id and hole_id \u{2014} both from the hole notification (or from GetWorkflowRun's holes if that notification was lost). Only the branch parked at the hole waits; the rest of the run keeps going, and nothing times out.".to_string(),
        "- Read the run's draft at the path the notification names for context: the body is compiled WHERE THE HOLE STANDS and sees every binding declared before it. Write only the statements of the hole's function \u{2014} not the `hole(...)` call, not an arrow, not the script around it \u{2014} and return a value of the hole's type, or end with a new tail hole named for the next step when the workflow's shape is not known yet (the skill's \u{a7}15).".to_string(),
        "- Rehearse fixed logic in EvalWorkflowSnippet first. A hole is filled once: a body under a loop runs on every iteration with that iteration's bindings.".to_string(),
        "- On diagnostics the fill is saved to a fill file; edit that file in place and resubmit with `path` instead of pasting the body again. To change anything OUTSIDE the hole, use AmendWorkflow.".to_string(),
        String::new(),
        format!(
            "Load the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill with the Skill tool before writing a body: it carries the facade the body is checked against and the hole rules. A call is refused until that skill has been loaded in this session. Pass `script` (the statements inline) or `path` (a file holding them), never both."
        ),
    ]
    .join("\n")
}
