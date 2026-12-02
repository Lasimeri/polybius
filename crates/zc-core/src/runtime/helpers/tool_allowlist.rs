//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/tool-allowlist.ts`: the tools a
//! runtime registers (allow list, structural deny list, the dynamic workflow gate).
//!
//! A JavaScript `Set` used for de-duplication keeps the first insertion order, as a `Vec` with a
//! membership check does here. `resolveRuntimeDynamicWorkflowToolsIncluded` takes the two
//! values it reads (`{ config, dynamicWorkflowToolsActivated }`).

use zc_contracts::interfaces::session_store_port::SessionTaskType;
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::fill_workflow_hole::FILL_WORKFLOW_HOLE_TOOL_NAME;
use zc_contracts::tools::resolve_workflow_question::RESOLVE_WORKFLOW_QUESTION_TOOL_NAME;
use zc_contracts::tools::respond_to_coordinator::RESPOND_TO_COORDINATOR_TOOL_NAME;
use zc_contracts::tools::resume_workflow_run::RESUME_WORKFLOW_RUN_TOOL_NAME;
use zc_contracts::tools::save_workflow::SAVE_WORKFLOW_TOOL_NAME;

use crate::runtime::types::{AgentRuntimeConfig, RuntimeToolset};
use crate::subagent::explore_tools::EXPLORE_AGENT_ALLOWED_TOOLS;
use crate::tool::tool_visibility::normalize_tool_name_alias;

/// `WORKFLOW_CHILD_DISALLOWED_TOOLS`: the tools a workflow child runtime never registers.
///
/// Root cause: a workflow child (`/workflow`, `/expert` and the agent calls of a script
/// workflow) is forced into yolo mode, and its interaction events are mirrored to the parent
/// session only on the subagent path. CreateWorkflow declares alwaysAsk, so a script that
/// compiles would raise, inside the child, a confirmation the parent screen never shows, and
/// hang until the permission timeout. Not registering the tool gives the child a clean "tool
/// unavailable" error instead of an invisible hang. The lasting fix is to mirror the workflow
/// child's interaction events to the parent too, together with the execution engine.
const WORKFLOW_CHILD_DISALLOWED_TOOLS: [&str; 6] = [
    CREATE_WORKFLOW_TOOL_NAME,
    // AmendWorkflow sits behind the same alwaysAsk gate and the same nested orchestration as
    // CreateWorkflow: listed for the same root cause.
    AMEND_WORKFLOW_TOOL_NAME,
    // SaveWorkflow is listed for the same root cause: it also declares alwaysAsk, so in a child
    // it raises a confirmation the parent never shows and hangs until the timeout.
    // ListSavedWorkflows is not listed: that ban is about a dialog with no window, which a
    // read-only query does not need (like the two run introspection tools).
    SAVE_WORKFLOW_TOOL_NAME,
    // Structurally disabled: a child must not orchestrate again. Resuming re-runs the whole
    // script (finished nodes replay, unfinished ones are dispatched again), the same capability
    // tier as starting with CreateWorkflow; even without the missing-window problem, nested
    // orchestration (a child starting or reviving a run) stays closed.
    RESUME_WORKFLOW_RUN_TOOL_NAME,
    // Structurally disabled like ResumeWorkflowRun, guarding another invariant: an escalated
    // question is asked by an actor and answered by whoever created the workflow. A child that
    // answered it would quietly turn "hand the judgement back to the one who can change the
    // gate" into actors persuading each other, and an actor stopped at the same gate is the
    // least entitled to decide.
    //
    // Deliberately duplicated with the bootstrap's `ACTOR_DISALLOWED_TOOLS` (CreateWorkflow
    // already has the same double listing): that one subtracts from the driver's persona tool
    // surface; this one covers every workflow child by task type and does not depend on the
    // driver remembering it.
    RESOLVE_WORKFLOW_QUESTION_TOOL_NAME,
    // FillWorkflowHole has the same root cause as AmendWorkflow (alwaysAsk has no window in a
    // child) plus the same invariant (a hole asks the main agent for code; a subagent must not
    // write it): listed together.
    FILL_WORKFLOW_HOLE_TOOL_NAME,
];

/// `resolveRuntimeDisallowedTools`: the turn's deny list plus the structural bans of the task
/// type. It lives here rather than at the child runtimes' construction points because there are
/// two of those, and two lists would drift apart.
pub fn resolve_runtime_disallowed_tools(config: &AgentRuntimeConfig) -> Option<Vec<String>> {
    if config.task_type != Some(SessionTaskType::WorkflowChild) {
        return config.tool_disallowlist.clone();
    }

    let mut disallowed: Vec<String> = Vec::new();
    for tool_name in config.tool_disallowlist.iter().flatten() {
        if !disallowed.contains(tool_name) {
            disallowed.push(tool_name.clone());
        }
    }
    for tool_name in WORKFLOW_CHILD_DISALLOWED_TOOLS {
        if !disallowed.iter().any(|name| name == tool_name) {
            disallowed.push(tool_name.to_string());
        }
    }
    Some(disallowed)
}

/// `resolveRuntimeDynamicWorkflowToolsIncluded`: the gray release gate of the dynamic workflow
/// tools at registration. Absent means on: the standalone CLI writes true or false from
/// `--workflow-mode`, a protocol session is controlled by the trusted host, and a workflow child
/// inherits its parent's configuration; the fail-closed defaults live at the CLI entry and in
/// the protocol server's preferences, not in this layer. Both registration entries (the first
/// tool setup and the embedded search branch refresh) use this one rule, so a refresh never
/// registers workflow tools that were turned off.
pub fn resolve_runtime_dynamic_workflow_tools_included(
    config: &AgentRuntimeConfig,
    dynamic_workflow_tools_activated: bool,
) -> bool {
    // enabled and (not on demand or activated): the activation state belongs to the runtime,
    // and a session that is not on demand is born activated, so always-on, TUI and headless
    // sessions only look at enabled here.
    config.dynamic_workflow_enabled != Some(false) && dynamic_workflow_tools_activated
}

/// `resolveBuiltInToolAllowlist`: the normalized allow list, narrowed to the Explore tools for
/// the explore tool set, with the child control tool of a subagent child added back.
pub fn resolve_built_in_tool_allowlist(config: &AgentRuntimeConfig) -> Option<Vec<String>> {
    let normalized_allowlist = normalize_built_in_tool_allowlist(config.tool_allowlist.as_deref());

    if config.toolset != Some(RuntimeToolset::Explore) {
        return append_child_control_tool(config, normalized_allowlist);
    }

    let Some(normalized_allowlist) = normalized_allowlist else {
        return append_child_control_tool(
            config,
            Some(
                EXPLORE_AGENT_ALLOWED_TOOLS
                    .iter()
                    .map(|name| name.to_string())
                    .collect(),
            ),
        );
    };

    append_child_control_tool(
        config,
        Some(
            normalized_allowlist
                .into_iter()
                .filter(|tool_name| EXPLORE_AGENT_ALLOWED_TOOLS.contains(&tool_name.as_str()))
                .collect(),
        ),
    )
}

/// `appendChildControlTool`.
fn append_child_control_tool(
    config: &AgentRuntimeConfig,
    allowlist: Option<Vec<String>>,
) -> Option<Vec<String>> {
    let mut allowlist = allowlist?;

    if config.task_type == Some(SessionTaskType::SubagentChild) {
        if allowlist
            .iter()
            .any(|name| name == RESPOND_TO_COORDINATOR_TOOL_NAME)
        {
            return Some(allowlist);
        }
        // Explore intersects the tools again before the runtime registers them, so the child
        // control tool must be added back to the final result.
        allowlist.push(RESPOND_TO_COORDINATOR_TOOL_NAME.to_string());
        return Some(allowlist);
    }

    // A workflow child has no allow-list narrowing (personas have no tool tiers, the tool
    // surface only subtracts); submit_result and escalate are registered by their own gates
    // and need not be added back here.
    Some(allowlist)
}

/// `normalizeBuiltInToolAllowlist`.
fn normalize_built_in_tool_allowlist(allowlist: Option<&[String]>) -> Option<Vec<String>> {
    allowlist.map(|allowlist| {
        allowlist
            .iter()
            .map(|tool_name| normalize_tool_name_alias(tool_name).to_string())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(
        task_type: Option<SessionTaskType>,
        toolset: Option<RuntimeToolset>,
        allow: Option<&[&str]>,
        deny: Option<&[&str]>,
    ) -> AgentRuntimeConfig {
        let list = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        AgentRuntimeConfig {
            task_type,
            toolset,
            tool_allowlist: allow.map(list),
            tool_disallowlist: deny.map(list),
            ..AgentRuntimeConfig::default()
        }
    }

    fn names(values: &[&str]) -> Option<Vec<String>> {
        Some(values.iter().map(|name| name.to_string()).collect())
    }

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn disallowed_tools() {
        assert_eq!(
            resolve_runtime_disallowed_tools(&config(None, None, None, Some(&["Bash"]))),
            names(&["Bash"])
        );
        assert_eq!(
            resolve_runtime_disallowed_tools(&config(None, None, None, None)),
            None
        );
        let child = Some(SessionTaskType::WorkflowChild);
        assert_eq!(
            resolve_runtime_disallowed_tools(&config(
                child,
                None,
                None,
                Some(&["Bash", "SaveWorkflow"])
            )),
            names(&[
                "Bash",
                "SaveWorkflow",
                "CreateWorkflow",
                "AmendWorkflow",
                "ResumeWorkflowRun",
                "ResolveWorkflowQuestion",
                "FillWorkflowHole"
            ])
        );
        assert_eq!(
            resolve_runtime_disallowed_tools(&config(child, None, None, None)),
            names(&[
                "CreateWorkflow",
                "AmendWorkflow",
                "SaveWorkflow",
                "ResumeWorkflowRun",
                "ResolveWorkflowQuestion",
                "FillWorkflowHole"
            ])
        );
    }

    #[test]
    fn dynamic_workflow_gate() {
        let mut runtime_config = AgentRuntimeConfig::default();
        assert!(resolve_runtime_dynamic_workflow_tools_included(
            &runtime_config,
            true
        ));
        runtime_config.dynamic_workflow_enabled = Some(false);
        assert!(!resolve_runtime_dynamic_workflow_tools_included(
            &runtime_config,
            true
        ));
        runtime_config.dynamic_workflow_enabled = Some(true);
        assert!(!resolve_runtime_dynamic_workflow_tools_included(
            &runtime_config,
            false
        ));
    }

    #[test]
    fn built_in_allowlists() {
        let subagent = Some(SessionTaskType::SubagentChild);
        let explore = Some(RuntimeToolset::Explore);
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(None, None, None, None)),
            None
        );
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(
                None,
                None,
                Some(&["Read", "web_search"]),
                None
            )),
            names(&["Read", "WebSearch"])
        );
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(subagent, None, Some(&["Read"]), None)),
            names(&["Read", "RespondToCoordinator"])
        );
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(
                subagent,
                None,
                Some(&["RespondToCoordinator", "Read"]),
                None
            )),
            names(&["RespondToCoordinator", "Read"])
        );
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(None, explore, None, None)),
            names(&[
                "ToolSearch",
                "DeferredToolCall",
                "Bash",
                "Glob",
                "Grep",
                "Read",
                "WebFetch",
                "WebSearch",
                "TodoWrite"
            ])
        );
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(
                None,
                explore,
                Some(&["Read", "Write", "web_search", "Grep"]),
                None
            )),
            names(&["Read", "WebSearch", "Grep"])
        );
        assert_eq!(
            resolve_built_in_tool_allowlist(&config(subagent, explore, Some(&["Write"]), None)),
            names(&["RespondToCoordinator"])
        );
    }
}
