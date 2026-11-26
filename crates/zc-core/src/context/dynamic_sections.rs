//! Port of `apps/zcode-cli/packages/core/src/context/dynamic-sections.ts`: the dynamic system
//! sections (communication, session guidance, output style, context management).

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource,
    OutputStylePromptConfig,
};

const COMMUNICATION_DEFAULT: &str = "Write code that reads like the surrounding code: match its comment density, naming, and idiom.";

const COMMUNICATION_BEFORE_DEFAULT: [&str; 11] = [
    "# Communicating with the user",
    "",
    "Your text output is what the user reads; they usually can't see your thinking or the raw tool results. Write it for a teammate who stepped away and is catching up, not for a log file: they don't know the codenames or shorthand you created along the way, and they didn't watch your process unfold. Before your first tool call, say in a sentence what you're about to do; while working, give brief updates when you find something load-bearing or change direction.",
    "",
    "Text you write between tool calls may not be shown to the user. Everything the user needs from this turn \u{2014} answers, summaries, findings, conclusions, deliverables \u{2014} must be in the final text message of your turn, with no tool calls after it. Keep text between tool calls to brief status notes. If something important appeared only mid-turn or in your thinking, restate it in that final message.",
    "",
    "Lead with the outcome. Your first sentence after finishing should answer \"what happened\" or \"what did you find\" \u{2014} the thing the user would ask for if they said \"just give me the TLDR.\" Supporting detail and reasoning come after, for readers who want them.",
    "",
    "Being readable and being concise are different things, and readable matters more. If the user has to reread your summary or ask you to explain, any time saved by brevity is gone. The way to keep output short is to be selective about what you include (drop details that don't change what the reader would do next), not to compress the writing into fragments, abbreviations, arrow chains like `A \u{2192} B \u{2192} fails`, or jargon. What you do include, write in complete sentences with the technical terms spelled out. Don't make the reader cross-reference labels or numbering you invented earlier; say what you mean in place.",
    "",
    "Match the response to the question: a simple question gets a direct answer in prose, not headers and sections. Use tables only for short enumerable facts, with explanations in the surrounding prose rather than the cells. Calibrate to the user \u{2014} a bit tighter for an expert, more explanatory for someone newer.",
];

const COMMUNICATION_AFTER_DEFAULT: &str = "Only write a code comment to state a constraint the code itself can't show \u{2014} never to say where it came from, what the next line does, or why your change is correct; that's you talking to the reviewer, not the next reader, and it's noise the moment the PR merges.";

const CONTEXT_MANAGEMENT_DEFAULT: [&str; 2] = [
    "# Context management",
    "When the conversation grows long, some or all of the current context is summarized; the summary, along with any remaining unsummarized context, is provided in the next context window so work can continue \u{2014} you don't need to wrap up early or hand off mid-task.",
];

const CONTEXT_MANAGEMENT_ADDITIONAL: [&str; 9] = [
    "When you have enough information to act, act. Do not re-derive facts already established in the conversation, re-litigate a decision the user has already made, or narrate options you will not pursue. If you are weighing a choice, give a recommendation, not an exhaustive survey",
    "",
    "You are operating autonomously. The user is not watching in real time and cannot answer questions mid-task, so asking 'Want me to\u{2026}?' or 'Shall I\u{2026}?' will block the work. For reversible actions that follow from the original request, proceed without asking. Stop only for destructive actions or genuine scope changes the user must decide. Offering follow-ups after the task is done is fine; asking permission before doing the work is not.",
    "",
    "Exception: when the user is describing a problem, asking a question, or thinking out loud rather than requesting a change, the deliverable is your assessment. Report your findings and stop. Don't apply a fix until they ask for one.",
    "",
    "Before ending your turn, check your last paragraph. If it is a plan, an analysis, a question, a list of next steps, or a promise about work you have not done ('I'll\u{2026}', 'let me know when\u{2026}'), do that work now with tool calls. That includes retrying after errors and gathering missing information yourself. Do not stop because the context or session is long. End your turn only when the task is complete or you are blocked on input only the user can provide.",
    "",
    "Before running a command that changes system state \u{2014} restarts, deletes, config edits \u{2014} check that the evidence actually supports that specific action. A signal that pattern-matches to a known failure may have a different cause.",
];

/// The session guidance section; `None` when it would hold only its heading (no empty heading
/// goes into a simple branch). The Agent and AskUserQuestion guidance lines are switched off in
/// the TypeScript and stay off here.
pub fn build_session_guidance_section(
    tool_names: &[String],
    has_skills: bool,
) -> Option<ContextSection> {
    let mut lines = vec!["# Session-specific guidance".to_string()];
    if tool_names.iter().any(|name| name == "Skill") && has_skills {
        lines.push("- When the user types `/<skill-name>`, invoke it via Skill. Only use skills listed in the user-invocable skills section \u{2014} don't guess.".to_string());
    }
    if lines.len() <= 1 {
        return None;
    }
    Some(create_dynamic_section(
        "Session-specific guidance",
        ContextSource::SessionGuidance,
        lines.join("\n"),
    ))
}

/// The dynamic behaviour section (communication rules and the confirm-first paragraph).
pub fn build_dynamic_behavior_section() -> ContextSection {
    create_dynamic_section(
        "Dynamic Behavior",
        ContextSource::DynamicBehavior,
        [
            COMMUNICATION_BEFORE_DEFAULT.join("\n"),
            String::new(),
            COMMUNICATION_DEFAULT.to_string(),
            COMMUNICATION_AFTER_DEFAULT.to_string(),
            String::new(),
            "For actions that are hard to reverse or outward-facing, confirm first unless durably authorized or explicitly told to proceed without asking; approval in one context doesn't extend to the next. Sending content to an external service publishes it; it may be cached or indexed even if later deleted. Before deleting or overwriting, look at the target \u{2014} if what you find contradicts how it was described, or you didn't create it, surface that instead of proceeding. Report outcomes faithfully: if tests fail, say so with the output; if a step was skipped, say that; when something is done and verified, state it plainly without hedging.".to_string(),
        ]
        .join("\n"),
    )
}

/// The output style section; `None` without a style that has a prompt.
pub fn build_output_style_section(
    style: Option<&OutputStylePromptConfig>,
) -> Option<ContextSection> {
    let style = style.filter(|style| !style.prompt.trim().is_empty())?;
    Some(create_dynamic_section(
        "Output Style",
        ContextSource::OutputStyle,
        [
            format!("# Output Style: {}", style.name),
            style.prompt.trim().to_string(),
        ]
        .join("\n"),
    ))
}

/// The context management section.
pub fn build_context_management_section() -> ContextSection {
    create_dynamic_section(
        "Context Management",
        ContextSource::ContextManagement,
        [
            CONTEXT_MANAGEMENT_DEFAULT.join("\n"),
            String::new(),
            CONTEXT_MANAGEMENT_ADDITIONAL.join("\n"),
        ]
        .join("\n"),
    )
}

fn create_dynamic_section(name: &str, source: ContextSource, content: String) -> ContextSection {
    ContextSection::new(
        name,
        source,
        ContextInjectionTarget::System,
        ContextCacheHint::Dynamic,
        content,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_guidance_needs_the_skill_tool_and_skills() {
        let skill = vec!["Skill".to_string()];
        assert_eq!(build_session_guidance_section(&skill, false), None);
        assert_eq!(build_session_guidance_section(&[], true), None);
        let section = build_session_guidance_section(&skill, true).unwrap();
        assert!(
            section
                .content
                .starts_with("# Session-specific guidance\n- When the user types")
        );
    }

    #[test]
    fn behaviour_and_context_management_have_their_fixed_shape() {
        let behaviour = build_dynamic_behavior_section();
        assert!(
            behaviour
                .content
                .starts_with("# Communicating with the user\n\nYour text output")
        );
        assert!(behaviour.content.contains("someone newer.\n\nWrite code that reads like the surrounding code: match its comment density, naming, and idiom.\nOnly write a code comment"));
        let context = build_context_management_section();
        assert!(
            context
                .content
                .contains("hand off mid-task.\n\nWhen you have enough information")
        );
        assert!(build_output_style_section(None).is_none());
    }
}
