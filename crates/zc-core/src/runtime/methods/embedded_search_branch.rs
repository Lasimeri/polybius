//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/embedded-search-branch.ts`
//! (52 lines): whether the runtime uses the embedded search branch (Bash-backed Glob/Grep), the
//! re-registration of the branch-aware built-in tools, and the visible-tool filter.
//!
//! Mapping: `runtime: AgentRuntimeInternal` is `runtime: &AgentRuntime` (ruling on R-T5-15);
//! the configuration and the fields read are copied out under one lock, released before the
//! registry is called. `resolveRuntimeDynamicWorkflowToolsIncluded(runtime)` is lane t6's
//! helper over `(config, dynamicWorkflowToolsActivated)`, the two fields it reads.
//!
//! Every function compiles (ninth run). No test yet: each takes a runtime, WAITS ON
//! `AgentRuntime::new`.

use crate::embedded_search::capability::{
    ResolveEmbeddedSearchBranchCapabilityInput, resolve_embedded_search_branch_capability,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::tool_allowlist::{
    resolve_built_in_tool_allowlist, resolve_runtime_dynamic_workflow_tools_included,
};
use crate::tool::handlers::{RegisterBuiltInToolsOptions, register_built_in_tools};
use crate::tool::tool_visibility::is_tool_name_disallowed;

/// `resolveRuntimeEmbeddedSearchEnabled(runtime)`.
pub fn resolve_runtime_embedded_search_enabled(runtime: &AgentRuntime) -> bool {
    let config = runtime.lock().config.clone();
    let built_in_tool_allowlist = resolve_built_in_tool_allowlist(&config);
    let decision =
        resolve_embedded_search_branch_capability(ResolveEmbeddedSearchBranchCapabilityInput {
            bash_available: built_in_tool_allowlist
                .as_ref()
                .is_none_or(|allowlist| allowlist.iter().any(|name| name == "Bash"))
                && !is_tool_name_disallowed("Bash", config.tool_disallowlist.as_deref()),
            embedded_search_branch_enabled: None,
        });
    decision.use_embedded_search_branch
}

/// `refreshBranchAwareBuiltInTools(runtime)`. This is the SECOND registration entry and
/// deliberately passes a reduced option set. For the gates that register only on `true`
/// (OffPeak / Cron / Workflow ...) leaving them out is safe; but the dynamic-workflow rollout
/// gate has the opposite polarity ("absent means on"): leaving it out would add back, at shell
/// snapshot initialization, the ten tools the first assembly removed (registry.register
/// overwrites the same name and silentDuplicateWarnings swallows the warning, so it is silent
/// throughout). The decision therefore shares the one helper with runtime-tools.ts and is not
/// rewritten here.
pub fn refresh_branch_aware_built_in_tools(runtime: &AgentRuntime) {
    let embedded_search_enabled = resolve_runtime_embedded_search_enabled(runtime);
    let (registry, config, include_skill, include_agent, include_dynamic_workflow) = {
        let guard = runtime.lock();
        (
            guard.registry.clone(),
            guard.config.clone(),
            guard.skill_port.is_some(),
            guard.subagent_port.is_some(),
            resolve_runtime_dynamic_workflow_tools_included(
                &guard.config,
                guard.dynamic_workflow_tools_activated,
            ),
        )
    };
    if embedded_search_enabled {
        registry.unregister("Glob");
        registry.unregister("Grep");
    }
    register_built_in_tools(
        registry.as_ref(),
        RegisterBuiltInToolsOptions {
            bash_timeout_policy: config.bash_timeout_policy,
            include_skill: Some(include_skill),
            include_agent: Some(include_agent),
            embedded_search_enabled: Some(embedded_search_enabled),
            include_dynamic_workflow: Some(include_dynamic_workflow),
            allowed_tools: resolve_built_in_tool_allowlist(&config),
            disallowed_tools: config.tool_disallowlist.clone(),
            silent_duplicate_warnings: Some(true),
            ..Default::default()
        },
    );
    runtime.lock().cached_tools = None;
}

/// `filterEmbeddedSearchRuntimeVisibleTools(runtime, tools)`.
pub fn filter_embedded_search_runtime_visible_tools(
    runtime: &AgentRuntime,
    tools: Vec<crate::runtime::deps::ModelToolContract>,
) -> Vec<crate::runtime::deps::ModelToolContract> {
    if !resolve_runtime_embedded_search_enabled(runtime) {
        return tools;
    }
    tools
        .into_iter()
        .filter(|tool| tool.name != "Glob" && tool.name != "Grep")
        .collect()
}
