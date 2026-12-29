//! Port of `packages/zcode-cua/pip-session.js` (1 line, which exports nothing) with its
//! `pip-session.d.ts` (32 lines): the events that a picture-in-picture session is told.
//!
//! It does nothing on a machine: it holds types alone.
//!
//! The original's union is flat, told apart by `kind`. Here it has two variants, because its one
//! user (cuaPipSession.ts of the services) cuts it exactly there:
//!
//! | `kind` of the original | here |
//! |---|---|
//! | `focus-changed` | [`PipSessionEvent::FocusChanged`] |
//! | `turn-started` | [`PipSessionLifecycleEvent::TurnStarted`] |
//! | `turn-ended` | `Progress`, [`PipSessionProgressKind::TurnEnded`] |
//! | `turn-completed` | `Progress`, [`PipSessionProgressKind::TurnCompleted`] |
//! | `turn-failed` | `Progress`, [`PipSessionProgressKind::TurnFailed`] |
//! | `tool-scheduled` | `Progress`, [`PipSessionProgressKind::ToolScheduled`] |
//! | `tool-started` | `Progress`, [`PipSessionProgressKind::ToolStarted`] |
//! | `session-closed` | [`PipSessionLifecycleEvent::SessionClosed`] |
//!
//! Types only, proven by the files that use them. None has a serde form, because none crosses a
//! wire in one process.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipSessionEvent {
    FocusChanged(PipSessionFocusEvent),
    Lifecycle(PipSessionLifecycleEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipSessionFocusEvent {
    /// None when no session has the focus (null in the original).
    pub session_id: Option<String>,
    pub revision: u64,
    pub source_window_id: String,
    pub sequence_number: Option<u64>,
    pub event_id: Option<String>,
}

/// Every event but the change of focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipSessionLifecycleEvent {
    TurnStarted {
        session_id: String,
        turn_id: String,
        sequence_number: Option<u64>,
        event_id: Option<String>,
    },
    Progress {
        kind: PipSessionProgressKind,
        session_id: String,
        turn_id: Option<String>,
        sequence_number: Option<u64>,
        event_id: Option<String>,
        outcome: Option<PipSessionOutcome>,
        tool_call_id: Option<String>,
    },
    SessionClosed {
        session_id: String,
        turn_id: Option<String>,
        sequence_number: Option<u64>,
        event_id: Option<String>,
    },
}

/// The kinds that share one shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipSessionProgressKind {
    TurnEnded,
    TurnCompleted,
    TurnFailed,
    ToolScheduled,
    ToolStarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipSessionOutcome {
    Completed,
    Failed,
}
