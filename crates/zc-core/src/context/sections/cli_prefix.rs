//! Port of `apps/zcode-cli/packages/core/src/context/sections/cli-prefix.ts`: the short leading
//! identity block of the system prompt.

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource,
};

const CLI_PREFIX_PROMPT: &str = "You are ZCode, an interactive coding agent";

/// The CLI prefix section.
pub fn build_cli_prefix_section() -> ContextSection {
    ContextSection::new(
        "CLI Prefix",
        ContextSource::CliPrefix,
        ContextInjectionTarget::System,
        ContextCacheHint::Stable,
        CLI_PREFIX_PROMPT.to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefix_is_one_stable_system_line() {
        let section = build_cli_prefix_section();
        assert_eq!(
            section.content,
            "You are ZCode, an interactive coding agent"
        );
        assert_eq!((section.chars, section.tokens), (42, 14));
        assert_eq!(section.preview, section.content);
    }
}
