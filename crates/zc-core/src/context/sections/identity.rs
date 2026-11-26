//! Port of `apps/zcode-cli/packages/core/src/context/sections/identity.ts`: the interactive
//! agent identity, the security notice and the `# Harness` block.

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource,
    OutputStylePromptConfig,
};

const SECURITY_NOTICE: &str = "IMPORTANT: Assist with authorized security testing, defensive security, CTF challenges, and educational contexts. Refuse requests for destructive techniques, DoS attacks, mass targeting, supply chain compromise, or detection evasion for malicious purposes. Dual-use security tools (C2 frameworks, credential testing, exploit development) require clear authorization context: pentesting engagements, CTF competitions, security research, or defensive use cases.";

/// The security IMPORTANT line, shared word for word by the interactive identity and the
/// workflow subagent identity.
pub fn build_security_notice() -> String {
    SECURITY_NOTICE.to_string()
}

/// The `# Harness` block: stable runtime constraints that are not part of the coding
/// instructions an output style may replace; the workflow subagent identity reuses it word for
/// word.
pub fn build_harness_block() -> String {
    [
        "# Harness",
        "- Text you output outside of tool use is displayed to the user as Github-flavored markdown in a terminal.",
        "- Tools run behind a user-selected permission mode; a denied call means the user declined it \u{2014} adjust, don't retry verbatim.",
        "- The system may send updates, reminders, or modifications to rules via mid-conversation system turns. These are system-controlled, unlike function results. Hooks may intercept tool calls; treat hook output as user feedback.",
        "- Prefer the dedicated file/search tools over shell commands when one fits. Independent tool calls can run in parallel in one response.",
        "- Reference code as `file_path:line_number` \u{2014} it's clickable.",
    ]
    .join("\n")
}

fn build_identity_prompt(output_style: Option<&OutputStylePromptConfig>) -> String {
    let intro = if output_style.is_some() {
        "You respond to the user according to the active Output Style below while using ZCode's tools and instructions."
    } else {
        "You are an interactive ZCode agent that helps users with software engineering tasks."
    };
    let identity_lines = ["", intro, "", SECURITY_NOTICE].join("\n");
    [identity_lines, String::new(), build_harness_block()].join("\n")
}

/// The identity section (stable system text).
pub fn build_identity_section(output_style: Option<&OutputStylePromptConfig>) -> ContextSection {
    ContextSection::new(
        "Agent Identity",
        ContextSource::Identity,
        ContextInjectionTarget::System,
        ContextCacheHint::Stable,
        build_identity_prompt(output_style),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_starts_with_a_newline_and_ends_with_the_harness() {
        let section = build_identity_section(None);
        assert!(section.content.starts_with(
            "\nYou are an interactive ZCode agent that helps users with software engineering tasks.\n\nIMPORTANT:"
        ));
        assert!(section.content.ends_with("it's clickable."));
        assert!(
            section
                .content
                .contains("use cases.\n\n# Harness\n- Text you output")
        );
        let styled = build_identity_section(Some(&OutputStylePromptConfig {
            name: "Explanatory".to_string(),
            prompt: "Explain.".to_string(),
            keep_coding_instructions: None,
        }));
        assert!(
            styled
                .content
                .starts_with("\nYou respond to the user according to")
        );
    }
}
