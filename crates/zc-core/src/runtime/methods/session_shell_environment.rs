//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/session-shell-environment.ts` (226
//! lines): the session's Bash shell, a session-start snapshot kept in the runtime config.
//!
//! The whole file compiles (eighteenth run: the last gates, on
//! `refresh_branch_aware_built_in_tools` and `rebuild_context_prefix`, are gone).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `runtime` is `&AgentRuntime`, one lock per stretch,
//! released before each call of another runtime function. The overloaded generic
//! `applySessionShellToEnvInfo<T extends { shell?: string }>` is written for the one `T` the
//! runtime passes, the contracts' `EnvInfo`. `refreshPreConversationShellContext` calls
//! `rebuildContextPrefix`, which throws when the context build fails; that error propagates
//! through `applySessionShellEnvironment` as `Err`, as the original's throw does.

use zc_contracts::interfaces::context_source_port::EnvInfo;
use zc_contracts::interfaces::execution_port::ExecutionShellSelection;

use zc_contracts::tracing::tracer::TraceContext;

use crate::agent::message_history::{RuntimeMessageEntry, RuntimeMessageSource};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_methods::ShellSelectionArg;
use crate::runtime::methods::bash_shell_snapshot::{
    BashShellSnapshotRestore, PersistBashShellSelectionSnapshotOptions,
    persist_bash_shell_selection_snapshot,
};
use crate::runtime::methods::shell_environment::{
    ShellEnvironmentResumeNoticeKindOptions, build_shell_environment_resume_notice,
    get_shell_environment_resume_notice_kind,
};
use crate::runtime::types::AgentRuntimeConfig;
use crate::system_reminder::source::SystemReminderSource;

use crate::agent::message_history::{MessageHistoryInput, count_context_prefix_messages};
use crate::runtime::methods::bash_shell_snapshot::{
    ReadPersistedBashShellSelectionSnapshotOptions, ResolveBashShellSnapshotForResumeOptions,
    read_persisted_bash_shell_selection_snapshot, resolve_bash_shell_snapshot_for_resume,
};
use crate::runtime::methods::context_refresh::{
    RebuildContextPrefixOptions, rebuild_context_prefix,
};
use crate::runtime::methods::embedded_search_branch::refresh_branch_aware_built_in_tools;
use crate::runtime::types::RuntimeError;

/// `SessionShellConfig = Pick<AgentRuntimeConfig, "bashShellSelection">`: the config is passed
/// whole and only `bash_shell_selection` is read.
type SessionShellConfig = AgentRuntimeConfig;

/// `SessionShellEnvironmentCandidate = ExecutionShellSelection | (() => ExecutionShellSelection)`
/// (the trait argument type of internal_methods.rs).
pub type SessionShellEnvironmentCandidate = ShellSelectionArg;

/// `SessionShellEnvironment`.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionShellEnvironment {
    /// `selection`.
    pub selection: ExecutionShellSelection,
    /// `promptShell`.
    pub prompt_shell: String,
}

/// `getSessionShellSelectionFromConfig(config)`.
pub fn get_session_shell_selection_from_config(
    config: &SessionShellConfig,
) -> Option<&ExecutionShellSelection> {
    config.bash_shell_selection.as_ref()
}

/// `getSessionShellEnvironment(runtime)`.
pub fn get_session_shell_environment(runtime: &AgentRuntime) -> Option<SessionShellEnvironment> {
    let internal = runtime.lock();
    let selection = get_session_shell_selection_from_config(&internal.config)?;
    Some(SessionShellEnvironment {
        prompt_shell: selection.display.name.clone(),
        selection: selection.clone(),
    })
}

/// `getSessionShellSelection(runtime)`.
pub fn get_session_shell_selection(runtime: &AgentRuntime) -> Option<ExecutionShellSelection> {
    get_session_shell_environment(runtime).map(|environment| environment.selection)
}

/// `getContextSourceShellDisplayName(runtime)`.
pub fn get_context_source_shell_display_name(runtime: &AgentRuntime) -> Option<String> {
    get_session_shell_environment(runtime).map(|environment| environment.prompt_shell)
}

/// `initializeSessionShellEnvironmentIfNeeded(runtime, candidate)`.
pub fn initialize_session_shell_environment_if_needed(
    runtime: &AgentRuntime,
    candidate: SessionShellEnvironmentCandidate,
) -> Result<bool, RuntimeError> {
    if get_session_shell_environment(runtime).is_some() {
        return Ok(false);
    }

    // The Bash shell is a session-start snapshot. Every entry only states "the current
    // candidate"; the runtime initializes it once, before the first real user execution. The
    // candidate may be a lazy resolver, so a session that already has a snapshot does not
    // probe the shell again outside.
    apply_session_shell_environment(
        runtime,
        Some(resolve_session_shell_candidate(candidate)),
        ApplySessionShellEnvironmentOptions {
            refresh_pre_conversation_context: Some(true),
        },
    )?;
    Ok(true)
}

/// The `options` of `applySessionShellEnvironment`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApplySessionShellEnvironmentOptions {
    /// `refreshPreConversationContext?`.
    pub refresh_pre_conversation_context: Option<bool>,
}

/// `applySessionShellEnvironment(runtime, selection, options = {})`.
pub fn apply_session_shell_environment(
    runtime: &AgentRuntime,
    selection: Option<ExecutionShellSelection>,
    options: ApplySessionShellEnvironmentOptions,
) -> Result<(), RuntimeError> {
    runtime.lock().config.bash_shell_selection = selection.clone();
    refresh_branch_aware_built_in_tools(runtime);

    if options.refresh_pre_conversation_context != Some(false) {
        refresh_pre_conversation_shell_context(runtime, selection.as_ref())?;
    }
    Ok(())
}

/// `resolveSessionShellCandidate(candidate)` (private in the original; `pub` so that it compiles
/// and is tested before its gated caller does).
pub fn resolve_session_shell_candidate(
    candidate: SessionShellEnvironmentCandidate,
) -> ExecutionShellSelection {
    match candidate {
        ShellSelectionArg::Lazy(resolve) => resolve(),
        ShellSelectionArg::Value(selection) => selection,
    }
}

/// `applySessionShellToEnvInfo(envInfo, selection)`: the env info with the selection's display
/// name as its shell, or the env info unchanged when there is none or the name is empty.
pub fn apply_session_shell_to_env_info(
    env_info: Option<&EnvInfo>,
    selection: Option<&ExecutionShellSelection>,
) -> Option<EnvInfo> {
    let env_info = env_info?;
    let Some(name) = selection
        .map(|selection| &selection.display.name)
        .filter(|name| !name.is_empty())
    else {
        return Some(env_info.clone());
    };
    Some(EnvInfo {
        shell: name.clone(),
        ..env_info.clone()
    })
}

/// `persistSessionShellEnvironmentSnapshot(runtime, traceContext)`: a failed write is logged,
/// not thrown (persistBashShellSelectionSnapshot).
pub fn persist_session_shell_environment_snapshot(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) {
    let selection = get_session_shell_selection(runtime);
    let (logger, session_id, session_store) = {
        let internal = runtime.lock();
        (
            internal.logger.clone(),
            internal.session_id.clone(),
            internal.session_store.clone(),
        )
    };
    persist_bash_shell_selection_snapshot(PersistBashShellSelectionSnapshotOptions {
        logger: logger.as_deref(),
        selection: selection.as_ref(),
        session_id: &session_id,
        session_store: session_store.as_deref(),
        trace_context,
    });
}

/// The `options` of `restoreSessionShellEnvironmentSelectionForResume`.
#[derive(Debug, Clone, PartialEq)]
pub struct RestoreSessionShellEnvironmentSelectionForResumeOptions {
    /// `currentSelection`.
    pub current_selection: Option<ExecutionShellSelection>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `restoreSessionShellEnvironmentSelectionForResume(runtime, options)`.
pub fn restore_session_shell_environment_selection_for_resume(
    runtime: &AgentRuntime,
    options: RestoreSessionShellEnvironmentSelectionForResumeOptions,
) -> Result<BashShellSnapshotRestore, RuntimeError> {
    let (logger, session_id, session_store) = {
        let internal = runtime.lock();
        (
            internal.logger.clone(),
            internal.session_id.clone(),
            internal.session_store.clone(),
        )
    };
    let persisted = read_persisted_bash_shell_selection_snapshot(
        ReadPersistedBashShellSelectionSnapshotOptions {
            logger: logger.as_deref(),
            session_id: &session_id,
            session_store: session_store.as_deref(),
            trace_context: &options.trace_context,
        },
    );
    let restore =
        resolve_bash_shell_snapshot_for_resume(ResolveBashShellSnapshotForResumeOptions {
            current_selection: options.current_selection.as_ref(),
            logger: logger.as_deref(),
            restore: persisted,
            trace_context: &options.trace_context,
        });

    match &restore {
        BashShellSnapshotRestore::Restored { selection }
        | BashShellSnapshotRestore::Fallback { selection, .. } => {
            apply_session_shell_environment(
                runtime,
                Some(selection.clone()),
                ApplySessionShellEnvironmentOptions {
                    refresh_pre_conversation_context: Some(false),
                },
            )?;
        }
        _ => {}
    }

    Ok(restore)
}

/// The `options` of `announceSessionShellEnvironmentNoticeAfterResume`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnounceSessionShellEnvironmentNoticeAfterResumeOptions<'a> {
    /// `persistedEnvInfo`.
    pub persisted_env_info: Option<&'a EnvInfo>,
    /// `restore`.
    pub restore: &'a BashShellSnapshotRestore,
}

/// `announceSessionShellEnvironmentNoticeAfterResume(runtime, options)`.
pub fn announce_session_shell_environment_notice_after_resume(
    runtime: &AgentRuntime,
    options: AnnounceSessionShellEnvironmentNoticeAfterResumeOptions<'_>,
) {
    let selection = get_session_shell_selection(runtime);
    let notice_kind =
        get_shell_environment_resume_notice_kind(ShellEnvironmentResumeNoticeKindOptions {
            persisted_shell: options.persisted_env_info.map(|info| info.shell.as_str()),
            restore_status: options.restore.status(),
            selection: selection.as_ref(),
        });
    let (Some(selection), Some(notice_kind)) = (selection, notice_kind) else {
        return;
    };

    let notice = build_shell_environment_resume_notice(notice_kind, &selection);
    if has_shell_environment_change_attachment(runtime, &notice) {
        return;
    }

    // An old Windows session without a usable shell snapshot may, after the upgrade, have its
    // Bash execution taken over by the auto Git Bash. The history may still lead the model to
    // keep its old shell habits, so a provider-visible shell reminder must be added after the
    // resume; when a usable snapshot is restored nothing is inserted, so as not to break the
    // contract "a shell setting change applies only to new sessions".
    runtime
        .lock()
        .message_history
        .add_attachment(SystemReminderSource::ShellEnvironmentChange, notice);
}

/// `hasShellEnvironmentChangeAttachment(runtime, content)`.
fn has_shell_environment_change_attachment(runtime: &AgentRuntime, content: &str) -> bool {
    runtime
        .lock()
        .message_history
        .borrow_read_only_runtime_entries()
        .iter()
        .any(|entry| match entry {
            RuntimeMessageEntry::Attachment(entry) => {
                entry.metadata.source
                    == RuntimeMessageSource::SystemReminder(
                        SystemReminderSource::ShellEnvironmentChange,
                    )
                    && entry.content == content
            }
            RuntimeMessageEntry::Message(_) => false,
        })
}

/// `refreshPreConversationShellContext(runtime, selection)`.
fn refresh_pre_conversation_shell_context(
    runtime: &AgentRuntime,
    selection: Option<&ExecutionShellSelection>,
) -> Result<(), RuntimeError> {
    let Some(selection) = selection else {
        return Ok(());
    };
    {
        let mut internal = runtime.lock();
        if internal.context_builder.is_none()
            || !internal.context_initialized
            || internal.context_source_snapshot.is_none()
            || internal.session_persisted
        {
            return Ok(());
        }
        let active_entries: Vec<MessageHistoryInput> = internal
            .message_history
            .borrow_read_only_runtime_entries()
            .iter()
            .map(|entry| MessageHistoryInput::Entry(Box::new(entry.clone())))
            .collect();
        if active_entries.len() != count_context_prefix_messages(&active_entries) {
            return Ok(());
        }

        // A deferred draft is a hidden warm-up state: when the shell is refreshed before the
        // first send there is no real conversation message yet. The session-start
        // # Environment is then refreshed too, so that the Shell the model sees and the shell
        // Bash really runs in agree.
        internal.config.env_info =
            apply_session_shell_to_env_info(internal.config.env_info.as_ref(), Some(selection));
        if let Some(snapshot) = internal.context_source_snapshot.as_mut()
            && let Some(env_info) =
                apply_session_shell_to_env_info(Some(&snapshot.env_info), Some(selection))
        {
            snapshot.env_info = env_info;
        }
    }
    rebuild_context_prefix(runtime, RebuildContextPrefixOptions::default())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: &str =
        r#"{"cwd":"/w","platform":"linux","shell":"bash","osVersion":"6","nodeVersion":"v1"}"#;

    fn selection(name: &str) -> ExecutionShellSelection {
        serde_json::from_value(serde_json::json!({
            "dialect": "posix",
            "source": "user-config",
            "display": { "name": name },
        }))
        .expect("probe selection parses")
    }

    /// Rows "env ..." of `lanes/t5/run5_probe.ts`.
    #[test]
    fn apply_session_shell_to_env_info_matches_the_original() {
        let env: EnvInfo = serde_json::from_str(ENV).expect("probe env parses");
        let zsh = selection("zsh");
        let empty = selection("");
        let cases = [
            ("no info", None, Some(&zsh), "null"),
            ("no selection", Some(&env), None, ENV),
            ("empty name", Some(&env), Some(&empty), ENV),
            (
                "zsh",
                Some(&env),
                Some(&zsh),
                r#"{"cwd":"/w","platform":"linux","shell":"zsh","osVersion":"6","nodeVersion":"v1"}"#,
            ),
        ];
        for (name, env_info, selection, expected) in cases {
            let applied = apply_session_shell_to_env_info(env_info, selection);
            assert_eq!(
                serde_json::to_string(&applied).expect("serializes"),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn the_candidate_resolves_lazily_or_by_value() {
        let by_value = resolve_session_shell_candidate(ShellSelectionArg::Value(selection("zsh")));
        let lazy = resolve_session_shell_candidate(ShellSelectionArg::Lazy(Box::new(|| {
            selection("fish")
        })));
        assert_eq!(by_value.display.name, "zsh");
        assert_eq!(lazy.display.name, "fish");
    }
}
