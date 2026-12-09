//! Port of `apps/zcode-cli/packages/core/src/embedded-search/shell.ts` (15 lines).

use zc_contracts::interfaces::execution_port::{
    ExecutionShellSelection, ExecutionShellSelectionDialect,
};

/// The provider-visible embedded branch is on by default; the execution layer injects the
/// find()/grep() aliases only into a session shell that clearly supports POSIX shell functions.
const ENABLE_EMBEDDED_SEARCH_BASH_PRELUDE: bool = true;

/// Whether the Bash prelude of the embedded search is injected.
pub fn should_inject_embedded_search_bash_prelude() -> bool {
    ENABLE_EMBEDDED_SEARCH_BASH_PRELUDE
}

/// Whether the session shell supports the embedded search's shell functions.
pub fn supports_embedded_search_shell_selection(
    selection: Option<&ExecutionShellSelection>,
) -> bool {
    matches!(
        selection.map(|selection| selection.dialect),
        Some(ExecutionShellSelectionDialect::Posix | ExecutionShellSelectionDialect::GitBash)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::interfaces::execution_port::{ExecutionShellDisplay, ExecutionShellSource};

    /// Pinned by lanes/t7/small_callees_probe.ts (`prelude`, `shell-*`).
    #[test]
    fn prelude_and_shell_selection_match_the_original() {
        assert!(should_inject_embedded_search_bash_prelude());
        let selection = |dialect| ExecutionShellSelection {
            id: None,
            label: None,
            path: None,
            dialect,
            source: ExecutionShellSource::AutoDetected,
            display: ExecutionShellDisplay {
                name: String::new(),
            },
        };
        assert!(!supports_embedded_search_shell_selection(None));
        let cases = [
            (ExecutionShellSelectionDialect::Cmd, false),
            (ExecutionShellSelectionDialect::Posix, true),
            (ExecutionShellSelectionDialect::GitBash, true),
            (ExecutionShellSelectionDialect::LegacyShell, false),
        ];
        for (dialect, expected) in cases {
            assert_eq!(
                supports_embedded_search_shell_selection(Some(&selection(dialect))),
                expected
            );
        }
    }
}
