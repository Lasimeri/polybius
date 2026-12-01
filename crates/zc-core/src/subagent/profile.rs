//! Port of `apps/zcode-cli/packages/core/src/subagent/profile.ts`: the two built-in agent
//! profiles (general-purpose, Explore), the active profile list (`normalizeAgentProfiles`: the
//! built-ins, then every given profile, a profile of the same name replacing the earlier one in
//! its place), and the one-line description of a profile the agent listing shows.

use std::path::Path;

use zc_shared::model_selection::ModelSelection;
use zc_shared::subagents_types::AgentColor;

pub use zc_shared::subagent_profile::{
    AgentMemoryScope, AgentProfile, AgentProfileLoadResult, AgentProfileParseDiagnostic,
    AgentProfileSource,
};
pub use zc_shared::subagent_profile_parser::parse_agent_profile_from_markdown;
pub use zc_shared::subagents_types::AgentPermissionMode;

use crate::subagent::explore::EXPLORE_AGENT_TYPE;
use crate::subagent::explore_tools::format_explore_allowed_tools_for_agent_description;
use crate::subagent::general_purpose::{
    GENERAL_PURPOSE_AGENT_TYPE, build_general_purpose_system_prompt,
};
use crate::subagent::tool_policy::filter_subagent_child_tool_names;

/// `DEFAULT_SUBAGENT_TYPE`.
pub const DEFAULT_SUBAGENT_TYPE: &str = GENERAL_PURPOSE_AGENT_TYPE;

/// `BuiltInSubagentModelSelectionOverrides`: a model selection per built-in type.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuiltInSubagentModelSelectionOverrides {
    /// For general-purpose.
    pub general_purpose: Option<ModelSelection>,
    /// For Explore.
    pub explore: Option<ModelSelection>,
}

/// `createBuiltInExploreAgentProfile`.
pub fn create_built_in_explore_agent_profile(
    model_selection: Option<ModelSelection>,
) -> AgentProfile {
    AgentProfile {
        background: None,
        color: Some(AgentColor::Cyan),
        description: "Read-only search agent for broad fan-out searches - when answering means sweeping many files, directories, or naming conventions and you only need the conclusion, not the file dumps. It reads excerpts rather than whole files, so it locates code; it doesn't review or audit it. Specify search breadth: \"medium\" for moderate exploration, \"very thorough\" for multiple locations and naming conventions.".to_string(),
        disallowed_tools: None,
        inject_agents_md: Some(false),
        max_turns: None,
        mcp_servers: None,
        memory: None,
        model_selection,
        name: EXPLORE_AGENT_TYPE.to_string(),
        path: None,
        permission_mode: None,
        permission_mode_restrict_only: None,
        skills: None,
        source: AgentProfileSource::BuiltIn,
        system_prompt: String::new(),
        tools: Some(
            ["Bash", "Glob", "Grep", "Read", "WebFetch", "WebSearch", "TodoWrite"]
                .iter()
                .map(|tool| tool.to_string())
                .collect(),
        ),
    }
}

/// `isBuiltInExploreAgentProfile`: a user or project profile may take Explore's name, so the
/// built-in behaviour goes by name and source together.
pub fn is_built_in_explore_agent_profile(profile: &AgentProfile) -> bool {
    profile.name == EXPLORE_AGENT_TYPE && profile.source == AgentProfileSource::BuiltIn
}

/// `normalizeAgentProfiles`: general-purpose, Explore, then `profiles`; a later profile of the
/// same name replaces the earlier one and keeps its place (a `Map`'s insertion order).
pub fn normalize_agent_profiles(
    profiles: &[AgentProfile],
    built_in_model_selection_overrides: Option<&BuiltInSubagentModelSelectionOverrides>,
) -> Vec<AgentProfile> {
    let overrides = built_in_model_selection_overrides
        .cloned()
        .unwrap_or_default();
    let mut active: Vec<AgentProfile> = vec![
        create_built_in_general_purpose_agent_profile(overrides.general_purpose),
        create_built_in_explore_agent_profile(overrides.explore),
    ];
    for profile in profiles {
        match active.iter_mut().find(|known| known.name == profile.name) {
            Some(known) => *known = profile.clone(),
            None => active.push(profile.clone()),
        }
    }
    active
}

/// `createBuiltInGeneralPurposeAgentProfile`. The built-in profiles carry an explicit color, so
/// that the UI does not hash general-purpose's name into red.
pub fn create_built_in_general_purpose_agent_profile(
    model_selection: Option<ModelSelection>,
) -> AgentProfile {
    AgentProfile {
        background: None,
        color: Some(AgentColor::Blue),
        description: "General-purpose agent for researching complex questions, searching for code, and executing multi-step tasks. When you are searching for a keyword or file and are not confident that you will find the right match in the first few tries use this agent to perform the search for you.".to_string(),
        disallowed_tools: None,
        inject_agents_md: Some(true),
        max_turns: None,
        mcp_servers: None,
        memory: None,
        model_selection,
        name: DEFAULT_SUBAGENT_TYPE.to_string(),
        path: None,
        permission_mode: None,
        permission_mode_restrict_only: None,
        skills: None,
        source: AgentProfileSource::BuiltIn,
        system_prompt: build_general_purpose_system_prompt(),
        tools: Some(vec!["*".to_string()]),
    }
}

/// `formatAgentProfilesForPrompt`: the heading and one line per active profile.
pub fn format_agent_profiles_for_prompt(
    profiles: &[AgentProfile],
    embedded_search_enabled: Option<bool>,
) -> Option<String> {
    let active = normalize_agent_profiles(profiles, None);
    if active.is_empty() {
        return None;
    }
    let mut lines = vec!["Available agent types and the tools they have access to:".to_string()];
    lines.extend(
        active
            .iter()
            .map(|profile| format_agent_profile_for_prompt(profile, embedded_search_enabled)),
    );
    Some(lines.join("\n"))
}

/// `formatAgentProfileForPrompt`: `- <name>: <description>` and the tools in parentheses.
pub fn format_agent_profile_for_prompt(
    profile: &AgentProfile,
    embedded_search_enabled: Option<bool>,
) -> String {
    let tool_text = if is_built_in_explore_agent_profile(profile) {
        Some(format_explore_allowed_tools_for_agent_description(
            embedded_search_enabled,
        ))
    } else {
        profile.tools.as_ref().map(|tools| {
            filter_subagent_child_tool_names(tools, profile.disallowed_tools.as_deref()).join(", ")
        })
    };
    match tool_text.filter(|text| !text.is_empty()) {
        Some(tools) => format!(
            "- {}: {} (Tools: {tools})",
            profile.name, profile.description
        ),
        None => format!("- {}: {}", profile.name, profile.description),
    }
}

/// `agentProfileDisplayName`: the name, and the file name of its definition when it has one.
pub fn agent_profile_display_name(profile: &AgentProfile) -> String {
    match &profile.path {
        Some(path) if !path.is_empty() => {
            let base = Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{} ({base})", profile.name)
        }
        _ => profile.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project_profile(name: &str) -> AgentProfile {
        AgentProfile {
            source: AgentProfileSource::Project,
            name: name.to_string(),
            description: "Mine.".to_string(),
            tools: Some(vec!["Read".to_string(), "ExitPlanMode".to_string()]),
            path: Some("/p/.zcode/agents/mine.md".to_string()),
            ..create_built_in_explore_agent_profile(None)
        }
    }

    #[test]
    fn same_named_profiles_replace_the_built_ins_in_place() {
        let active = normalize_agent_profiles(
            &[project_profile("reviewer"), project_profile("Explore")],
            None,
        );
        let names: Vec<&str> = active.iter().map(|profile| profile.name.as_str()).collect();
        assert_eq!(names, ["general-purpose", "Explore", "reviewer"]);
        assert_eq!(active[1].source, AgentProfileSource::Project);
        // A project profile named Explore is no built-in: its own tools, minus the plan tools.
        assert_eq!(
            format_agent_profile_for_prompt(&active[1], None),
            "- Explore: Mine. (Tools: Read)"
        );
        assert_eq!(agent_profile_display_name(&active[2]), "reviewer (mine.md)");
        assert_eq!(agent_profile_display_name(&active[0]), "general-purpose");
    }

    #[test]
    fn the_prompt_listing_has_its_heading() {
        let listing = format_agent_profiles_for_prompt(&[], None).expect("two built-ins");
        let lines: Vec<&str> = listing.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            "Available agent types and the tools they have access to:"
        );
        assert!(lines[1].starts_with("- general-purpose: General-purpose agent"));
        assert!(lines[1].ends_with("(Tools: *)"));
        assert!(
            lines[2].ends_with("(Tools: Glob, Grep, Read, Bash, WebFetch, WebSearch, TodoWrite)")
        );
    }
}
