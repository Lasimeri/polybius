//! Port of `packages/shared/src/workspaceSessionRestore.ts`: which persisted workspace session
//! the main process prewarms at start-up.

use crate::protocol::PersistedWorkspaceSessionEntry;

fn is_local(entry: &PersistedWorkspaceSessionEntry) -> bool {
    matches!(entry, PersistedWorkspaceSessionEntry::Local(_))
}

fn find_local_workspace_session_index(
    persisted_sessions: &[PersistedWorkspaceSessionEntry],
    start_index: usize,
    end_index_exclusive: usize,
) -> Option<usize> {
    (start_index..end_index_exclusive)
        .find(|index| persisted_sessions.get(*index).is_some_and(is_local))
}

/// `resolveStartupLocalWorkspaceSessionIndex`.
pub fn resolve_startup_local_workspace_session_index(
    persisted_sessions: &[PersistedWorkspaceSessionEntry],
    last_active_tab_index: Option<i64>,
) -> Option<usize> {
    if persisted_sessions.is_empty() {
        return None;
    }

    let last = persisted_sessions.len() - 1;
    let start_index = (last_active_tab_index.unwrap_or(0).max(0) as usize).min(last);
    let next_local_index = find_local_workspace_session_index(
        persisted_sessions,
        start_index,
        persisted_sessions.len(),
    );
    if next_local_index.is_some() {
        return next_local_index;
    }

    // Bugfix: at start-up a remote workspace is only restored as a disconnected tab, and the local
    // host must not treat it as a prewarm target. When no local entry is found from the last
    // active position it wraps around; only the Main local prewarm target is chosen here, the
    // Renderer restores navigation from the persisted index separately.
    find_local_workspace_session_index(persisted_sessions, 0, start_index)
}
