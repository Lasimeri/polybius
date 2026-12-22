//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/skill.ts` (55 lines): `/skill`
//! without a name.

use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::types::{
    CommandCenterDeps, CommandCenterSkill, CommandCenterSkillListOutcome,
};

/// `handleSkillListCommand(deps)`.
pub fn handle_skill_list_command(deps: &CommandCenterDeps) -> TuiSubmitPromptResult {
    let Some(list_skills) = &deps.list_skills else {
        return deps.respond("Skill listing is not available in this client.");
    };
    deps.respond(match list_skills() {
        Ok(outcome) => format_command_center_skill_list(&outcome),
        Err(message) => format!("Unable to list skills: {message}"),
    })
}

fn format_command_center_skill_list(outcome: &CommandCenterSkillListOutcome) -> String {
    if outcome.skills.is_empty() {
        return "No skills found.".to_string();
    }
    let mut lines = vec![format!("Available skills ({})", outcome.skills.len())];
    for skill in &outcome.skills {
        let alias = match skill.qualified_name.as_deref() {
            Some(name) if !name.is_empty() => format!("; alias {}", skill.name),
            _ => String::new(),
        };
        let name = skill.qualified_name.as_deref().unwrap_or(&skill.name);
        lines.push(format!(
            "- {name} ({}/{}{alias})",
            skill.scope, skill.source
        ));
        lines.push(format!("  {}", format_description(skill)));
        lines.push(format!("  {}", skill.path));
    }
    lines.push(String::new());
    lines.push("Use /skill <name> [task] to load one.".to_string());
    lines.join("\n")
}

fn format_description(skill: &CommandCenterSkill) -> String {
    match skill.when_to_use.as_deref() {
        Some(when) if !when.is_empty() => format!("{} {when}", skill.description),
        _ => skill.description.clone(),
    }
}
