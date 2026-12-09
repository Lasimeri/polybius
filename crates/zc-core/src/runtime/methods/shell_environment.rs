//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/shell-environment.ts` (55 lines):
//! whether a resumed session gets a notice about its Bash tool shell, and the notice's text.
//!
//! Mapping: the type guard `selection is ExecutionShellSelection` of `hasShellDisplayChanged` is a
//! plain `bool`; `trim` uses the JavaScript whitespace set.

use zc_contracts::interfaces::execution_port::{
    ExecutionShellSelection, ExecutionShellSelectionDialect, ExecutionShellSource,
};

use super::bash_shell_snapshot::BashShellSnapshotRestoreStatus;

/// `ShellEnvironmentResumeNoticeKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEnvironmentResumeNoticeKind {
    /// `"display_change"`
    DisplayChange,
    /// `"windows_git_bash_auto_migration"`
    WindowsGitBashAutoMigration,
}

/// The options of `getShellEnvironmentResumeNoticeKind`.
#[derive(Debug, Clone, Copy)]
pub struct ShellEnvironmentResumeNoticeKindOptions<'a> {
    /// `persistedShell`.
    pub persisted_shell: Option<&'a str>,
    /// `restoreStatus`.
    pub restore_status: BashShellSnapshotRestoreStatus,
    /// `selection`.
    pub selection: Option<&'a ExecutionShellSelection>,
}

/// `getShellEnvironmentResumeNoticeKind(options)`.
pub fn get_shell_environment_resume_notice_kind(
    options: ShellEnvironmentResumeNoticeKindOptions<'_>,
) -> Option<ShellEnvironmentResumeNoticeKind> {
    let selection = options.selection?;
    if options.restore_status == BashShellSnapshotRestoreStatus::Restored {
        return None;
    }

    if is_windows_git_bash_auto_migration(selection) {
        return Some(ShellEnvironmentResumeNoticeKind::WindowsGitBashAutoMigration);
    }

    has_shell_display_changed(options.persisted_shell, Some(selection))
        .then_some(ShellEnvironmentResumeNoticeKind::DisplayChange)
}

/// `buildShellEnvironmentResumeNotice(kind, selection)`.
pub fn build_shell_environment_resume_notice(
    kind: ShellEnvironmentResumeNoticeKind,
    selection: &ExecutionShellSelection,
) -> String {
    if kind == ShellEnvironmentResumeNoticeKind::WindowsGitBashAutoMigration {
        return "The Bash tool shell is Git Bash.".to_string();
    }

    format!("The Bash tool shell is {}.", selection.display.name)
}

/// `hasShellDisplayChanged(previousShell, selection)`: both names present and different.
pub fn has_shell_display_changed(
    previous_shell: Option<&str>,
    selection: Option<&ExecutionShellSelection>,
) -> bool {
    let previous_display_name = normalize_shell_display_name(previous_shell);
    let next_display_name =
        normalize_shell_display_name(selection.map(|selection| selection.display.name.as_str()));
    match (previous_display_name, next_display_name) {
        (Some(previous), Some(next)) => previous != next,
        _ => false,
    }
}

/// `isWindowsGitBashAutoMigration(selection)`.
fn is_windows_git_bash_auto_migration(selection: &ExecutionShellSelection) -> bool {
    selection.dialect == ExecutionShellSelectionDialect::GitBash
        && selection.source == ExecutionShellSource::AutoDetected
}

/// `normalizeShellDisplayName(value)`: the trimmed name, `None` when empty.
fn normalize_shell_display_name(value: Option<&str>) -> Option<&str> {
    let trimmed = value?.trim_matches(zc_json::number::is_js_whitespace);
    (!trimmed.is_empty()).then_some(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_json::value::json;

    fn selection(dialect: &str, source: &str, name: &str) -> ExecutionShellSelection {
        serde_json::from_value(json!({
            "dialect": dialect,
            "source": source,
            "display": { "name": name }
        }))
        .expect("the selection fixture parses")
    }

    /// Pinned by `lanes/t5/part2_probe.ts` (section `shell environment`).
    #[test]
    fn the_resume_notice_is_the_originals() {
        let git_bash = selection("git-bash", "auto-detected", "Git Bash (auto)");
        let posix = selection("posix", "user-config", " zsh ");
        let kind = |persisted: Option<&str>,
                    status: BashShellSnapshotRestoreStatus,
                    selection: Option<&ExecutionShellSelection>| {
            get_shell_environment_resume_notice_kind(ShellEnvironmentResumeNoticeKindOptions {
                persisted_shell: persisted,
                restore_status: status,
                selection,
            })
        };
        use BashShellSnapshotRestoreStatus as S;
        use ShellEnvironmentResumeNoticeKind as K;
        let cases = [
            (Some("bash"), S::Missing, None, None),
            (Some("bash"), S::Restored, Some(&posix), None),
            (
                Some("bash"),
                S::Missing,
                Some(&git_bash),
                Some(K::WindowsGitBashAutoMigration),
            ),
            (
                Some("bash"),
                S::Fallback,
                Some(&posix),
                Some(K::DisplayChange),
            ),
            (Some("zsh"), S::Fallback, Some(&posix), None),
            (Some("  "), S::Missing, Some(&posix), None),
            (None, S::Stale, Some(&posix), None),
        ];
        for (persisted, status, selection, expected) in cases {
            assert_eq!(
                kind(persisted, status, selection),
                expected,
                "{persisted:?} {status:?}"
            );
        }
        assert_eq!(
            build_shell_environment_resume_notice(K::WindowsGitBashAutoMigration, &git_bash),
            "The Bash tool shell is Git Bash."
        );
        assert_eq!(
            build_shell_environment_resume_notice(K::DisplayChange, &posix),
            "The Bash tool shell is  zsh ."
        );
    }
}
