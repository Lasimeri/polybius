//! Port of `apps/zcode-cli/packages/tui/src/app-subagent-events.ts`: which session events are a
//! subagent's tool mirrors, and which ones change the subagent directory.

use zc_contracts::events::session_events::{SessionEvent, SessionEventType};

const TOOL_EVENTS: [SessionEventType; 5] = [
    SessionEventType::ToolCallScheduled,
    SessionEventType::ToolCallStarted,
    SessionEventType::ToolCallProgress,
    SessionEventType::ToolCallResult,
    SessionEventType::ToolCallError,
];

/// A tool event whose payload says `source: "subagent"`.
pub fn is_subagent_tool_mirror(event: &SessionEvent) -> bool {
    TOOL_EVENTS.contains(&event.type_)
        && event
            .payload
            .get("source")
            .and_then(|source| source.as_str())
            == Some("subagent")
}

/// Directory refreshes follow lifecycle boundaries, never individual tokens.
pub fn changes_subagent_directory(event: &SessionEvent) -> bool {
    !is_subagent_tool_mirror(event) && DIRECTORY_EVENTS.contains(&event.type_)
}

const DIRECTORY_EVENTS: [SessionEventType; 13] = [
    SessionEventType::SubagentSpawned,
    SessionEventType::SubagentStopped,
    SessionEventType::BackgroundTaskStarted,
    SessionEventType::BackgroundTaskUpdated,
    SessionEventType::BackgroundTaskCompleted,
    SessionEventType::ToolCallResult,
    SessionEventType::TurnStarted,
    SessionEventType::TurnComplete,
    SessionEventType::TurnError,
    SessionEventType::PermissionRequested,
    SessionEventType::PermissionResolved,
    SessionEventType::PermissionDenied,
    SessionEventType::SessionResumed,
];
