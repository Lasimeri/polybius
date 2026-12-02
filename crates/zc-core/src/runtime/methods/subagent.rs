//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/subagent.ts`, in part: the two
//! decisions a profile makes about its child that the chat screen needs (lane t3, BRIEF-17):
//! - the child's permission mode (`resolveSubagentPermissionMode`): the parent's mode (plan when
//!   the parent's plan mode is on), changed only by the profile's `permissionMode`;
//!   `bypassPermissions` and `dontAsk` derive yolo (guarded stays guarded), `acceptEdits` edit,
//!   `auto` auto, `plan` plan; a restrict-only profile (the plugin loader's mark) can only tighten
//!   the parent's mode; and the child's execution state (`resolveExecutionState` over it: a plan
//!   child keeps the parent's base mode with plan mode on);
//! - the child's tool allowlist (`resolveSubagentToolAllowlist`): a profile that allows nothing
//!   or `*` inherits every tool the parent has (without the dispatch tools Agent and Task), a
//!   profile with its own list gets that list; the plan tools, the configuration's disallow list
//!   and the profile's disallowed tools are never allowed; RespondToCoordinator always is
//!   (`appendCoordinatorResponseTool`).
//!
//! Not ported here (named): the child runtime itself (`createDefaultSubagentPort`,
//! `runExploreAgent`: the chat screen runs a child as one more run of its turn loop,
//! `polybius::chat_subagent`), the MCP access of a child (the screen borrows the parent's MCP
//! tools by name), the computer-use validation and the official computer-use skills'
//! exclusion from the filtered skill port (no computer use on the screen), the persistent agent
//! memory, the off-peak and model override factories.
//!
//! Also here: the filtered skill port of a child ([`FilteredSkillPort`]): a profile that names
//! skills sees and loads only those.
//!
//! Differences from the TypeScript: the parent's tools are handed in by name (the runtime reads
//! its registry and the MCP snapshot); the result is a `Vec`.

use std::sync::Arc;

use zc_contracts::interfaces::session_port::{
    CollaborationMode, PortError, inherit_permission_mode, restrict_permission_mode,
};
use zc_contracts::skills::index::{
    SkillContent, SkillDiscoverRequest, SkillLoadOutcome, SkillLoadRequest, SkillMetadata,
    SkillOperationOptions, SkillPort,
};
use zc_contracts::tools::respond_to_coordinator::RESPOND_TO_COORDINATOR_TOOL_NAME;
use zc_rt::CancelToken;
use zc_shared::subagents_types::AgentPermissionMode;

use crate::subagent::tool_policy::{
    build_subagent_child_disallow_rules, filter_subagent_child_tool_names,
};
use crate::tool::compat::is_subagent_dispatch_tool_name;

/// `resolveSubagentPermissionMode`. `parent_mode`: the parent's mode as the runtime reads it
/// (`plan` while its plan mode is on, else its configured mode, `None` when unset).
pub fn resolve_subagent_permission_mode(
    parent_mode: Option<CollaborationMode>,
    permission_mode: Option<AgentPermissionMode>,
    restrict_only: bool,
) -> Option<CollaborationMode> {
    // A plugin's declaration may only tighten: the stricter of the parent's mode and the
    // declared one (an unset parent mode compares as build, getMode's default).
    let apply_declared = |mode: CollaborationMode| {
        if restrict_only {
            restrict_permission_mode(parent_mode.unwrap_or(CollaborationMode::Build), mode)
        } else {
            mode
        }
    };
    match permission_mode {
        Some(AgentPermissionMode::BypassPermissions) | Some(AgentPermissionMode::DontAsk) => {
            inherit_permission_mode(parent_mode, Some(CollaborationMode::Yolo)).map(apply_declared)
        }
        Some(AgentPermissionMode::AcceptEdits) => Some(apply_declared(CollaborationMode::Edit)),
        Some(AgentPermissionMode::Auto) => Some(apply_declared(CollaborationMode::Auto)),
        Some(AgentPermissionMode::Plan) => Some(apply_declared(CollaborationMode::Plan)),
        Some(AgentPermissionMode::Default) | None => parent_mode,
    }
}

/// The child's execution state from its resolved mode (`resolveExecutionState({ mode: childMode
/// === "plan" ? config.mode : childMode, planEnabled: childMode === "plan" })`): the base mode
/// and whether plan mode is on. `parent_base_mode`: the parent's configured mode (not plan); a
/// mode that is no execution mode (plan, unset) falls back to build.
pub fn resolve_subagent_execution_state(
    child_mode: Option<CollaborationMode>,
    parent_base_mode: Option<CollaborationMode>,
) -> (CollaborationMode, bool) {
    let execution_mode = |mode: Option<CollaborationMode>| match mode {
        Some(CollaborationMode::Plan) | None => CollaborationMode::Build,
        Some(mode) => mode,
    };
    if child_mode == Some(CollaborationMode::Plan) {
        (execution_mode(parent_base_mode), true)
    } else {
        // `planEnabled: false` is given, so an invalid mode keeps build without plan mode.
        (execution_mode(child_mode), false)
    }
}

/// `resolveSubagentToolAllowlist`. `available`: the parent's tool names (its registry's, then
/// its allowed MCP tools); `allowed`: the request's allowed tools (the runner's
/// `resolveAllowedTools`); `disallowed`: the configuration's disallow list, then the request's
/// disallowed tools.
pub fn resolve_subagent_tool_allowlist(
    available: &[String],
    allowed: &[String],
    disallowed: &[String],
) -> Vec<String> {
    let rules = build_subagent_child_disallow_rules(Some(disallowed));
    let inherits = allowed.is_empty() || allowed.iter().any(|name| name == "*");
    let names = if inherits {
        let mut unique: Vec<String> = Vec::new();
        for name in available {
            if !unique.contains(name) {
                unique.push(name.clone());
            }
        }
        unique
            .into_iter()
            .filter(|name| !is_subagent_dispatch_tool_name(Some(name)))
            .filter(|name| {
                !filter_subagent_child_tool_names(std::slice::from_ref(name), Some(&rules))
                    .is_empty()
            })
            .collect()
    } else {
        filter_subagent_child_tool_names(allowed, Some(&rules))
    };
    append_coordinator_response_tool(names)
}

/// `appendCoordinatorResponseTool`: the child's control channel is not bound by the profile's
/// list (the global disallow list still applies where the runtime registers tools).
fn append_coordinator_response_tool(mut names: Vec<String>) -> Vec<String> {
    if !names
        .iter()
        .any(|name| name == RESPOND_TO_COORDINATOR_TOOL_NAME)
    {
        names.push(RESPOND_TO_COORDINATOR_TOOL_NAME.to_string());
    }
    names
}

/// `FilteredSkillPort` without its computer-use policy (no computer use on the screen): a child
/// whose profile names skills discovers only those (by name or qualified name) and loads only
/// those; a bare name that matches more than one allowed skill is refused.
pub struct FilteredSkillPort {
    parent: Arc<dyn SkillPort>,
    allowed: Option<Vec<String>>,
}

impl FilteredSkillPort {
    /// `resolveSubagentSkillPort`: the parent's port filtered by `skill_names` (none or an empty
    /// list allows every skill).
    pub fn new(parent: Arc<dyn SkillPort>, skill_names: Option<&[String]>) -> FilteredSkillPort {
        FilteredSkillPort {
            parent,
            allowed: skill_names
                .filter(|names| !names.is_empty())
                .map(<[String]>::to_vec),
        }
    }

    /// `isAllowedSkill`.
    pub fn is_allowed_skill(&self, skill: &SkillMetadata) -> bool {
        match &self.allowed {
            None => true,
            Some(allowed) => {
                allowed.contains(&skill.name)
                    || skill
                        .qualified_name
                        .as_ref()
                        .is_some_and(|qualified| allowed.contains(qualified))
            }
        }
    }

    /// The core error of a refused load (`ToolExecutionFailed`, recoverable).
    fn refused(message: &str) -> PortError {
        PortError::named("CoreError", message)
    }
}

impl SkillPort for FilteredSkillPort {
    fn discover_skills(
        &self,
        request: &SkillDiscoverRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillLoadOutcome, PortError> {
        let mut outcome = self.parent.discover_skills(request, options, cancel)?;
        outcome.skills.retain(|skill| self.is_allowed_skill(skill));
        outcome.total_discovered = outcome.skills.len() as i64;
        Ok(outcome)
    }

    fn load_skill(
        &self,
        request: &SkillLoadRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillContent, PortError> {
        // `resolveAllowedSkillRequestName`: bound to the filtered metadata, so that a bare alias
        // never loads a same-named skill the child may not use.
        let outcome = self.discover_skills(
            &SkillDiscoverRequest {
                working_directory: request.working_directory.clone(),
                roots: request.roots.clone(),
                trace: request.trace.clone(),
            },
            options,
            cancel,
        )?;
        let matches: Vec<&SkillMetadata> = outcome
            .skills
            .iter()
            .filter(|skill| {
                skill.name == request.name || skill.qualified_name.as_ref() == Some(&request.name)
            })
            .collect();
        let resolved = match matches.as_slice() {
            [] => return Err(Self::refused("Skill is not allowed for subagent")),
            [skill] => skill
                .qualified_name
                .clone()
                .unwrap_or_else(|| skill.name.clone()),
            _ => {
                return Err(Self::refused(
                    "Skill name is ambiguous for subagent; use the fully qualified skill name",
                ));
            }
        };
        self.parent.load_skill(
            &SkillLoadRequest {
                name: resolved,
                ..request.clone()
            },
            options,
            cancel,
        )
    }
}

/// Expected values: lanes/t3/profile_probe.ts (`C.<profile>.tools`, `P.shared.permissions`,
/// `C.planner.second.last`): the reviewer's list without its disallowed Grep and the plan tool,
/// an empty or missing list inheriting everything, a user profile's bypass deriving yolo, a
/// plan profile's child in plan mode.
#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_profile_changes_the_parents_mode_only_by_its_permission_mode() {
        use CollaborationMode::{Build, Edit, Guarded, Plan, Yolo};
        let bypass = Some(AgentPermissionMode::BypassPermissions);
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), None, false),
            Some(Build)
        );
        assert_eq!(resolve_subagent_permission_mode(None, None, false), None);
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), bypass, false),
            Some(Yolo)
        );
        assert_eq!(
            resolve_subagent_permission_mode(Some(Guarded), bypass, false),
            Some(Guarded)
        );
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), Some(AgentPermissionMode::Plan), false),
            Some(Plan)
        );
        assert_eq!(
            resolve_subagent_permission_mode(
                Some(Plan),
                Some(AgentPermissionMode::AcceptEdits),
                false
            ),
            Some(Edit)
        );
        // Restrict-only: never wider than the parent.
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), bypass, true),
            Some(Build)
        );
        assert_eq!(
            resolve_subagent_permission_mode(Some(Edit), Some(AgentPermissionMode::Plan), true),
            Some(Plan)
        );
        assert_eq!(
            resolve_subagent_execution_state(Some(Plan), Some(Edit)),
            (Edit, true)
        );
        assert_eq!(
            resolve_subagent_execution_state(Some(Plan), Some(Plan)),
            (Build, true)
        );
        assert_eq!(
            resolve_subagent_execution_state(Some(Yolo), Some(Build)),
            (Yolo, false)
        );
        assert_eq!(
            resolve_subagent_execution_state(None, Some(Edit)),
            (Build, false)
        );
    }

    #[test]
    fn the_allowlist_inherits_or_follows_the_profile() {
        let parent = names(&[
            "Agent",
            "Bash",
            "Edit",
            "Read",
            "Write",
            "ExitPlanMode",
            "Task",
        ]);
        // The reviewer of the probe: its list without Grep (disallowed) and ExitPlanMode.
        let allowed = names(&["Read", "Glob", "Bash", "ExitPlanMode", "Agent", "Write"]);
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &allowed, &names(&["Grep"])),
            names(&[
                "Read",
                "Glob",
                "Bash",
                "Agent",
                "Write",
                "RespondToCoordinator"
            ])
        );
        // An empty list and `*` inherit the parent's tools without the dispatch and plan tools.
        let inherited = names(&["Bash", "Edit", "Read", "Write", "RespondToCoordinator"]);
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &[], &[]),
            inherited
        );
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &names(&["*"]), &[]),
            inherited
        );
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &[], &names(&["Edit"])),
            names(&["Bash", "Read", "Write", "RespondToCoordinator"])
        );
    }
}
