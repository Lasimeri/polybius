//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/eval-workflow-snippet-description.ts`:
//! the model-facing description of EvalWorkflowSnippet.

use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

/// `EVAL_WORKFLOW_SNIPPET_TOOL_DESCRIPTION`.
pub fn eval_workflow_snippet_tool_description() -> String {
    [
        "Compile and run a small dynamic-workflow TypeScript snippet synchronously, against the same compiler, sandbox and world-read execution path a real run uses. It is the test bench for workflow authoring: check a parser against real command output, see what a glob actually returns, or exercise a gate predicate on real repository state before putting it in a CreateWorkflow script. No agent()/report(); nothing persists; the result comes back in this call.".to_string(),
        String::new(),
        format!(
            "Load the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill with the Skill tool first: it carries the snippet facade and the rules. The call is refused until that skill has been loaded in this session. Pass `code` (inline) or `path` (a file holding the snippet), never both."
        ),
    ]
    .join("\n")
}
