//! Port of `apps/zcode-cli/packages/core/src/context/sections/workflow-actor.ts`: the identity
//! section of a dynamic workflow subagent.
//!
//! It replaces the interactive agent identity (the reader of a subagent is a script, not a
//! person) but no other base section: the security IMPORTANT line and the `# Harness` block are
//! reused word for word from the identity section, memory, skills and project instructions are
//! added by the builder as usual. The author's persona comes after the opening sentence and
//! before the contract. The contract states the tool surface outright, so that a subagent knows
//! what it has before it is told where evidence comes from.

use crate::context::sections::identity::{build_harness_block, build_security_notice};
use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource, WorkflowActorContext,
};

/// What the subagent has, and what it does not have, so that the model does not guess.
const TOOL_SURFACE: &str = "You have the regular working tools \u{2014} reading, searching, editing, running commands \u{2014} plus `submit_result` and `escalate`. There is no tool that asks a person anything.";

/// The evidence standard: cite what was read or run, or the material the ask brought; a check
/// counts only when it ran, at the scale the ask names.
const EVIDENCE_RULE: &str = "Ground every claim in something you read or ran in this session, or in the material the ask gave you, and say which. Cite code as `path:line`. A check counts as passed only if you executed it here; if you could not run it, report it as not run. Run the check an ask names rather than a faster substitute, and say exactly which command you ran.";

fn build_workflow_contract() -> String {
    [
        "# Working inside a workflow".to_string(),
        format!("- {TOOL_SURFACE}"),
        "- Each ask states what to do. When the ask carries a result schema, finish by calling `submit_result` with a conforming value; otherwise your final message is the result.".to_string(),
        format!("- {EVIDENCE_RULE}"),
        "- Report outcomes faithfully. If part of the task is impossible, out of scope, or contradicted by what you found, say so in the result instead of filling a field with a plausible guess. Never fake a passing result to satisfy an instruction.".to_string(),
        "- When you are blocked by something outside your reach \u{2014} a gate that cannot pass, instructions that contradict each other, a fact only the run's owner knows \u{2014} call `escalate`. Questions written in prose reach nobody.".to_string(),
        "- Do not write report or summary files on your own initiative; findings go in the result. When the ask names an output path, write exactly there and return that path in the result \u{2014} the script publishes it to the user.".to_string(),
    ]
    .join("\n")
}

fn build_workflow_actor_identity_prompt(actor: &WorkflowActorContext) -> String {
    let named = match actor
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(name) => format!(", named \"{name}\""),
        None => String::new(),
    };
    let opening = format!(
        "You are a subagent inside a dynamic workflow run{named}. A script created you and hands you work one ask at a time; the script \u{2014} not a person \u{2014} consumes what you return. There is no user in this conversation to talk to."
    );
    let mut parts = vec![opening];
    // No CLI prefix comes first any more, so this is the first line of the system text and does
    // not start with a blank line.
    if let Some(persona) = actor
        .persona
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        parts.push(String::new());
        parts.push(persona.to_string());
    }
    parts.push(String::new());
    parts.push(build_security_notice());
    parts.push(String::new());
    parts.push(build_harness_block());
    parts.push(String::new());
    parts.push(build_workflow_contract());
    parts.join("\n")
}

/// The workflow subagent identity section.
pub fn build_workflow_actor_identity_section(actor: &WorkflowActorContext) -> ContextSection {
    ContextSection::new(
        "Workflow Actor Identity",
        ContextSource::WorkflowActorIdentity,
        ContextInjectionTarget::System,
        ContextCacheHint::Stable,
        build_workflow_actor_identity_prompt(actor),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_and_persona_shape_the_opening() {
        let section = build_workflow_actor_identity_section(&WorkflowActorContext {
            name: Some(" scout ".to_string()),
            persona: Some("Be careful.".to_string()),
        });
        assert!(
            section
                .content
                .starts_with("You are a subagent inside a dynamic workflow run, named \"scout\".")
        );
        assert!(
            section
                .content
                .contains("to talk to.\n\nBe careful.\n\nIMPORTANT:")
        );
        assert!(
            section
                .content
                .ends_with("the script publishes it to the user.")
        );
        let anonymous = build_workflow_actor_identity_section(&WorkflowActorContext::default());
        assert!(anonymous.content.contains("workflow run. A script"));
    }
}
