//! Port of `apps/zcode-cli/packages/core/src/workflow/definition.ts` (129 lines).
//!
//! `workflowDefinitionPhaseMap` returns a `Map`; its callers only look phases up, so it is a
//! `HashMap` here (a later duplicate replaces an earlier one, as `new Map(entries)` does).

use std::collections::HashMap;

use serde_json::json;
use zc_contracts::workflow::index::{
    WorkflowClarifyStrategy, WorkflowDefinition, WorkflowExecutorStrategy,
    WorkflowFinalCriticStrategy, WorkflowPhaseDefinition, WorkflowReactLoopStrategy,
    WorkflowStrategy, workflow_definition_schema,
};

pub const BUILT_IN_EXPERT_WORKFLOW_KIND: &str = "expert";
pub const BUILT_IN_EXPERT_WORKFLOW_DEFINITION_ID: &str = "expert";
pub const BUILT_IN_EXPERT_WORKFLOW_DEFINITION_VERSION: &str = "2";

pub const DEFAULT_EXPERT_WORKFLOW_STRATEGY: WorkflowStrategy = WorkflowStrategy {
    clarify: WorkflowClarifyStrategy {
        confidence_threshold: 0.8,
        max_rounds: 3,
        min_rounds: 1,
    },
    executor: WorkflowExecutorStrategy {
        draining_change_hours: 1.0,
        frontier_target: 3,
        max_concurrent_loops: 2,
        max_consecutive_errors: 3,
        max_planner_runs: 10,
    },
    final_critic: WorkflowFinalCriticStrategy { max_iterations: 3 },
    react_loop: WorkflowReactLoopStrategy { max_rounds: 30 },
};

pub fn create_expert_workflow_definition() -> WorkflowDefinition {
    let strategy = serde_json::to_value(DEFAULT_EXPERT_WORKFLOW_STRATEGY)
        .expect("the default strategy is plain data and always serializes");
    let input = json!({
        "definitionId": BUILT_IN_EXPERT_WORKFLOW_DEFINITION_ID,
        "definitionVersion": BUILT_IN_EXPERT_WORKFLOW_DEFINITION_VERSION,
        "description":
            "Durable long-task workflow for large NL->Code work. Child agent sessions perform each phase.",
        "kind": BUILT_IN_EXPERT_WORKFLOW_KIND,
        "phaseOrder": [
            "clarify",
            "task_analysis",
            "arch_decompose",
            "env_setup",
            "meta_prompt",
            "exec",
            "final_critic",
            "complete",
        ],
        "phases": [
            {
                "artifactPath": "artifacts/01-clarify.md",
                "behavior": "agent",
                "description":
                    "Refine the user goal, assumptions, acceptance criteria, and unresolved questions. Ask only if blocking.",
                "phase": "clarify",
                "title": "Clarify",
            },
            {
                "artifactPath": "artifacts/02-task-analysis.md",
                "behavior": "agent",
                "description":
                    "Map the task to repo context, constraints, risks, likely files, validation, and failure paths.",
                "phase": "task_analysis",
                "title": "Task Analysis",
            },
            {
                "artifactPath": "artifacts/03-architecture-decompose.md",
                "behavior": "agent",
                "description":
                    "Decompose the work into a dependency graph of implementation and verification nodes.",
                "phase": "arch_decompose",
                "seedGraphFromArtifact": {
                    "gateAfterPhase": "meta_prompt",
                    "targetPhase": "exec",
                },
                "title": "Architecture Decompose",
            },
            {
                "artifactPath": "artifacts/04-env-setup.md",
                "behavior": "agent",
                "description":
                    "Check whether environment setup, dependencies, credentials, or local services are required.",
                "phase": "env_setup",
                "title": "Environment Setup",
            },
            {
                "artifactPath": "artifacts/05-meta-prompt.md",
                "behavior": "agent",
                "description":
                    "Create the execution instructions, constraints, and node prompts needed for downstream work.",
                "nodePromptsFromArtifact": {
                    "targetPhase": "exec",
                },
                "phase": "meta_prompt",
                "title": "Meta Prompt",
            },
            {
                "artifactPath": "artifacts/06-exec.md",
                "behavior": "scheduled_graph",
                "description":
                    "Execute the planned work through the normal agent runtime. Preserve small steps and validation.",
                "phase": "exec",
                "title": "Execute",
            },
            {
                "artifactPath": "artifacts/07-final-critic.md",
                "behavior": "critic",
                "description":
                    "Review results against acceptance criteria, identify regressions, missing tests, and residual risk.",
                "phase": "final_critic",
                "title": "Final Critic",
            },
            {
                "behavior": "complete",
                "description": "Write final report and mark the run completed.",
                "phase": "complete",
                "title": "Complete",
            },
        ],
        "strategy": strategy,
        "title": "Expert Workflow",
    });
    let parsed = zc_schema::zod3::parse(&workflow_definition_schema(), &input)
        .expect("the built-in expert definition satisfies WorkflowDefinitionSchema");
    serde_json::from_value(parsed).expect("a parsed workflow definition deserializes")
}

pub fn workflow_definition_phase_map(
    definition: &WorkflowDefinition,
) -> HashMap<String, WorkflowPhaseDefinition> {
    definition
        .phases
        .iter()
        .map(|phase| (phase.phase.clone(), phase.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `JSON.stringify(createExpertWorkflowDefinition())`: the first line printed by
    /// `lanes/t19/prompts_probe.ts`.
    #[test]
    fn the_expert_definition_matches_the_original() {
        let rows = include_str!("../../../../lanes/t19/prompts_probe.out");
        let expected = rows.lines().next().expect("the first probe line");
        let got = serde_json::to_value(create_expert_workflow_definition()).expect("value");
        assert_eq!(zc_json::stringify::to_string(&got), expected);
        let map = workflow_definition_phase_map(&create_expert_workflow_definition());
        assert_eq!(map.len(), 8);
        assert_eq!(map["exec"].title, "Execute");
    }
}
