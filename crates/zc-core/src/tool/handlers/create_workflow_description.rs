//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/create-workflow-description.ts` (38 lines).
//!
//! The resident description of CreateWorkflow: what it is, when (not) to use it, read the skill
//! first. The facade, the authoring rules and the full field semantics live in the
//! `dynamic-workflows` skill, which the skill gate on `resolveInput` makes the model read first.

use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

const INTRO: &str = "Create and run a dynamic workflow: a TypeScript script that orchestrates multiple model-driven subagents with plain control flow (loops, conditionals, fan-out) and typed intermediate results. The script is typechecked, the user is asked to confirm it, and the run starts in the background; you are notified with its final result when it settles. Compilation errors come back as diagnostics.";

/// Routing only by "did the user name it": a workflow starts from `/workflow` or an explicit
/// request, never on the model's own decision.
const WHEN_TO_USE: [&str; 3] = [
    "When to use:",
    "- The user explicitly asks for a workflow \u{2014} \"use a workflow\", \"with a workflow\", \"\u{4f7f}\u{7528} workflow\", \"\u{7528}\u{5de5}\u{4f5c}\u{6d41}\", or any phrasing that names workflow/\u{5de5}\u{4f5c}\u{6d41} as the means: this tool is mandatory. Do not substitute the Agent/Task subagent tools, do not do the work inline yourself, and do not judge the task too small for a workflow \u{2014} the user chose the tool, and that choice is theirs. Size only decides how many subagents the script gets, never whether it is written.",
    "- Without such an explicit request, do not start a workflow: delegate with the Agent tool or do the work yourself, even for multi-step or multi-subagent tasks.",
];

fn skill_gate() -> String {
    format!(
        "Before writing or revising a script, load the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill with the Skill tool: it carries the facade declarations the script is checked against, the authoring rules, and this tool's full contract. A call that submits a script is refused until that skill has been loaded in this session; running a saved workflow by name is exempt."
    )
}

const SOURCES: &str = "Pass exactly one source: `script` (a one-off script written inline; it is saved to a draft file the result names \u{2014} revise that file and resubmit with `path`, never paste the script again), `saved` (a workflow saved in this project or globally, by name; check ListSavedWorkflows before writing one from scratch), or `path` (a script file on disk, normally the file a previous result named). To change a run that already exists \u{2014} errored, completed, stopped or still running \u{2014} call AmendWorkflow instead of starting over.";

/// `CREATE_WORKFLOW_TOOL_DESCRIPTION`.
pub fn create_workflow_tool_description() -> String {
    [
        INTRO.to_string(),
        String::new(),
        WHEN_TO_USE.join("\n"),
        String::new(),
        skill_gate(),
        String::new(),
        SOURCES.to_string(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_has_its_four_blocks() {
        let description = create_workflow_tool_description();
        assert_eq!(description.split("\n\n").count(), 4);
        assert!(description.contains("load the `dynamic-workflows` skill"));
    }
}
