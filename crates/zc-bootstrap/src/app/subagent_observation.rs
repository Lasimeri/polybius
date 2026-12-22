//! Port of `apps/zcode-cli/packages/bootstrap/src/app/subagent-observation.ts`: what the
//! terminal interface reads of the main session's subagents: their directory and the stored
//! transcript of one of them. The application owns storage and what a lifecycle means; the
//! interface receives a read model.
//!
//! The dependencies ([`ObservationDeps`]) are the original's three: `sessionId` (the main
//! session), `sessionStore` (the session store port) and `runtime` (the agent runtime, for
//! `getSessionEventStore()` and `getProjection()`). `session-facade.ts` line 351 spreads
//! `createSubagentObservation(deps)` into the application object with its own deps, which
//! contain these three; the chat screen builds the observation from the same three.
//!
//! Differences: the reads block (the children one after the other, not with `Promise.all`), and
//! every failure is a [`PortError`] with the original's message.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_contracts::events::event_reducer::EventReducer;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::session_port::{PortError, SessionEventStorePort, SessionProjection};
use zc_contracts::interfaces::session_store_port::{
    SessionInfo, SessionStorePort, SessionTaskType,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::methods::config::on_runtime::{get_projection, get_session_event_store};
use zc_core::runtime::types::RuntimeError;
use zc_shared::zcode_protocol::index::{ZCodeSessionEndedSubagents, ZCodeSessionSubagentsResult};

use crate::session_transcript::{
    SessionTranscriptMessage, SessionTranscriptRole, project_session_transcript,
};
use crate::zcode_protocol::subagent_session_query::{
    ProjectSessionSubagentsInput, collect_subagent_child_session_ids, paginate_ended_subagents,
    project_session_subagents,
};

const DEFAULT_ENDED_LIMIT: i64 = 20;
const MAX_ENDED_LIMIT: i64 = 100;

/// A message of [`SubagentTranscriptSnapshot`]: a transcript message with its id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentTranscriptMessage {
    /// The message.
    #[serde(flatten)]
    pub message: SessionTranscriptMessage,
    /// The id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// `SubagentTranscriptSnapshot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentTranscriptSnapshot {
    /// The child session.
    pub session_id: String,
    /// The last event in `events` (0 without one).
    pub sequence_number: i64,
    /// The saved messages; one whose whole stream is in `events` is empty here.
    pub messages: Vec<SubagentTranscriptMessage>,
    /// The retained events.
    pub events: Vec<SessionEvent>,
    /// The messages whose stream is in `events` from its start.
    pub replay_message_ids: Vec<String>,
}

/// `ObservationDeps`.
#[derive(Clone)]
pub struct ObservationDeps {
    /// The main session.
    pub session_id: SessionId,
    /// The session store.
    pub session_store: Arc<dyn SessionStorePort>,
    /// The runtime of the main session.
    pub runtime: Arc<AgentRuntime>,
}

/// What `createSubagentObservation(deps)` returns.
#[derive(Clone)]
pub struct SubagentObservation {
    deps: ObservationDeps,
}

/// `createSubagentObservation`.
pub fn create_subagent_observation(deps: ObservationDeps) -> SubagentObservation {
    SubagentObservation { deps }
}

impl SubagentObservation {
    /// `readSubagents`: the running subagents and one page of the ended ones (`ended_limit`
    /// from 1 to 100, 20 when absent).
    pub fn read_subagents(
        &self,
        ended_cursor: Option<&str>,
        ended_limit: Option<i64>,
    ) -> Result<ZCodeSessionSubagentsResult, PortError> {
        read_subagents_of(
            &self.deps.session_id,
            self.deps.session_store.as_ref(),
            get_session_event_store(&self.deps.runtime).as_ref(),
            &|| {
                get_projection(&self.deps.runtime).map_err(|error| match error {
                    RuntimeError::Cancelled(reason) => PortError::Cancelled(reason),
                    RuntimeError::Thrown(thrown) => PortError::named(thrown.name, thrown.message),
                })
            },
            ended_cursor,
            ended_limit,
        )
    }

    /// `readSubagentTranscript`: the stored transcript of `child_session_id`; an error when it
    /// is no subagent of the main session.
    pub fn read_subagent_transcript(
        &self,
        child_session_id: &str,
    ) -> Result<SubagentTranscriptSnapshot, PortError> {
        read_transcript_of(
            &self.deps.session_id,
            self.deps.session_store.as_ref(),
            get_session_event_store(&self.deps.runtime).as_ref(),
            child_session_id,
        )
    }
}

/// The child session, when it is a subagent of `parent`.
fn child_of(
    parent: &SessionId,
    store: &dyn SessionStorePort,
    child: &SessionId,
) -> Result<Option<SessionInfo>, PortError> {
    Ok(store.get_session(child)?.filter(|session| {
        session.parent_id.as_ref() == Some(parent)
            && session.task_type == SessionTaskType::SubagentChild
    }))
}

fn read_subagents_of(
    session_id: &SessionId,
    store: &dyn SessionStorePort,
    event_store: &dyn SessionEventStorePort,
    projection_of_parent: &dyn Fn() -> Result<SessionProjection, PortError>,
    ended_cursor: Option<&str>,
    ended_limit: Option<i64>,
) -> Result<ZCodeSessionSubagentsResult, PortError> {
    let Some(parent_session) = store.get_session(session_id)? else {
        return Ok(ZCodeSessionSubagentsResult {
            revision: 0,
            child_session_ids: Vec::new(),
            running: Vec::new(),
            ended: ZCodeSessionEndedSubagents {
                total: 0,
                items: Vec::new(),
                next_cursor: None,
            },
        });
    };
    let messages = store.messages(session_id)?;
    let parent_events = event_store.get_events(session_id)?;
    let mut child_session_ids = Vec::new();
    let mut sessions = HashMap::new();
    let mut child_messages = HashMap::new();
    let mut projections = HashMap::new();
    for id in collect_subagent_child_session_ids(&parent_session, &messages, Some(&parent_events)) {
        let child_id = SessionId::from(id.clone());
        let Some(session) = child_of(session_id, store, &child_id)? else {
            continue;
        };
        child_messages.insert(id.clone(), store.messages(&child_id)?);
        let events = event_store.get_events(&child_id)?;
        if !events.is_empty() {
            let projection = EventReducer::new()
                .reduce(&events)
                .map_err(|error| PortError::failed(error.to_string()))?;
            projections.insert(id.clone(), projection);
        }
        sessions.insert(id.clone(), session);
        child_session_ids.push(id);
    }
    let projection = project_session_subagents(&ProjectSessionSubagentsInput {
        revision: event_store.get_latest_sequence_number(session_id)?,
        parent_session: &parent_session,
        messages: &messages,
        child_sessions_by_id: &sessions,
        child_messages_by_id: &child_messages,
        child_projections_by_id: &projections,
        parent_projection: Some(&projection_of_parent()?),
        parent_events: Some(&parent_events),
    });
    let limit = ended_limit
        .unwrap_or(DEFAULT_ENDED_LIMIT)
        .clamp(1, MAX_ENDED_LIMIT);
    let page = paginate_ended_subagents(
        &projection.ended,
        ended_cursor,
        usize::try_from(limit).unwrap_or(1),
    );
    Ok(ZCodeSessionSubagentsResult {
        revision: u64::try_from(projection.revision).unwrap_or(0),
        child_session_ids,
        running: projection.running,
        ended: ZCodeSessionEndedSubagents {
            total: projection.ended.len() as u64,
            items: page.items,
            next_cursor: page.next_cursor,
        },
    })
}

fn read_transcript_of(
    parent: &SessionId,
    store: &dyn SessionStorePort,
    event_store: &dyn SessionEventStorePort,
    child_session_id: &str,
) -> Result<SubagentTranscriptSnapshot, PortError> {
    let session_id = SessionId::from(child_session_id.to_string());
    if child_of(parent, store, &session_id)?.is_none() {
        return Err(PortError::failed(
            "Subagent does not belong to the current session.",
        ));
    }
    // Read the saved history first, then the event tail. For messages with a complete live
    // stream, the replay replaces the saved text instead of appending it twice. Later events
    // are admitted strictly after this watermark.
    let persisted = store.messages(&session_id)?;
    let events = event_store.get_events(&session_id)?;
    let mut replay_message_ids: Vec<String> = Vec::new();
    let mut replayed: HashSet<String> = HashSet::new();
    for event in &events {
        if event.type_ == SessionEventType::ModelStreaming
            && event.payload.get("kind").and_then(Value::as_str) == Some("start")
            && let Some(id) = event
                .payload
                .get("assistantMessageId")
                .and_then(Value::as_str)
            && replayed.insert(id.to_string())
        {
            replay_message_ids.push(id.to_string());
        }
    }
    let mut messages = Vec::new();
    for message in &persisted {
        let id = message.info.id().to_string();
        if replayed.contains(&id) {
            messages.push(SubagentTranscriptMessage {
                message: SessionTranscriptMessage {
                    content: String::new(),
                    parts: None,
                    role: SessionTranscriptRole::Agent,
                },
                id: Some(id),
            });
            continue;
        }
        messages.extend(
            project_session_transcript(std::slice::from_ref(message))
                .into_iter()
                .map(|projected| SubagentTranscriptMessage {
                    message: projected,
                    id: Some(id.clone()),
                }),
        );
    }
    Ok(SubagentTranscriptSnapshot {
        session_id: child_session_id.to_string(),
        sequence_number: events.last().map_or(0, |event| event.sequence_number),
        messages,
        events,
        replay_message_ids,
    })
}
