//! Port of `apps/zcode-cli/packages/bootstrap/src/zcode-protocol/subagent-session-query.ts`: the
//! subagents of a session, running and ended, read from the parent's messages and events, the
//! children's sessions, messages and projections, and the parent's projection; and the pages of
//! the ended ones.
//!
//! Differences: the maps by child session id are `HashMap`s; times are epoch milliseconds;
//! `localeCompare` is `zc_core`'s pinned one (session ids are ASCII).

use std::cmp::Ordering;
use std::collections::HashMap;

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::events::stream_recovery_events::STREAM_RECOVERY_DISCARDED_ERROR_NAME;
use zc_contracts::interfaces::session_port::{
    BackgroundTaskInfo, BackgroundTaskInfoStatus, BackgroundTaskKind, SessionProjection,
    SessionStatus, ToolCallStatus,
};
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageWithParts, SessionInfo, SessionTaskType, ToolPart, ToolState,
};
use zc_contracts::interfaces::shared::create_session_id;
use zc_contracts::rewind::index::{
    ActiveConversationBranchOptions, select_active_conversation_branch,
};
use zc_core::tool::search::exposure::locale_compare;
use zc_shared::zcode_protocol::index::{
    ZCodeSessionEndedSubagent, ZCodeSessionEndedSubagentStatus as Ended,
    ZCodeSessionRunningSubagent, ZCodeSessionRunningSubagentStatus as Running,
    ZCodeSessionSubagent,
};

const SUBAGENT_TOOL_NAMES: [&str; 3] = ["Agent", "Task", "subagent"];

/// `/abort|cancel|interrupt|stop/i`.
fn is_cancellation(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    ["abort", "cancel", "interrupt", "stop"]
        .iter()
        .any(|word| text.contains(word))
}

struct SubagentCandidate<'a> {
    agent_id: String,
    child_session_id: String,
    run_in_background: bool,
    output: Option<Map<String, Value>>,
    part: &'a ToolPart,
    subagent_type: String,
    summary: Option<String>,
    started_at: Option<i64>,
    stopped_at: Option<i64>,
    stopped_status: Option<Ended>,
    title: String,
}

#[derive(Clone, Default)]
struct SubagentEventRelation {
    agent_id: Option<String>,
    child_session_id: Option<String>,
    description: Option<String>,
    started_at: Option<i64>,
    stopped_at: Option<i64>,
    stopped_status: Option<Ended>,
    subagent_type: Option<String>,
    summary: Option<String>,
}

/// `SessionSubagentProjection`: every subagent of a session, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSubagentProjection {
    /// The parent's latest event.
    pub revision: i64,
    /// The running ones.
    pub running: Vec<ZCodeSessionRunningSubagent>,
    /// The ended ones.
    pub ended: Vec<ZCodeSessionEndedSubagent>,
}

/// `ProjectSessionSubagentsInput`.
pub struct ProjectSessionSubagentsInput<'a> {
    /// The parent's latest event.
    pub revision: i64,
    /// The parent.
    pub parent_session: &'a SessionInfo,
    /// Its messages.
    pub messages: &'a [MessageWithParts],
    /// The children's sessions.
    pub child_sessions_by_id: &'a HashMap<String, SessionInfo>,
    /// The children's messages.
    pub child_messages_by_id: &'a HashMap<String, Vec<MessageWithParts>>,
    /// The children's projections, of those with events.
    pub child_projections_by_id: &'a HashMap<String, SessionProjection>,
    /// The parent's projection.
    pub parent_projection: Option<&'a SessionProjection>,
    /// The parent's events.
    pub parent_events: Option<&'a [SessionEvent]>,
}

/// `asRecord` for a value that is kept: an object, else an empty one.
fn as_record(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// `nonEmptyString`: the trimmed text, `None` when nothing is left.
fn non_empty_string(value: Option<&Value>) -> Option<String> {
    non_empty_text(value?.as_str()?)
}

fn non_empty_text(text: &str) -> Option<String> {
    let text = js_trim(text);
    (!text.is_empty()).then(|| text.to_string())
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// `stringField(source, ...keys)`: the first key with a text.
fn string_field(source: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| non_empty_string(source.get(*key)))
}

fn parse_json_object(value: Option<&str>) -> Option<Map<String, Value>> {
    serde_json::from_str::<Value>(value?).ok().map(as_record)
}

/// `/(?:^|\n)agentId:\s*([^\s(]+)/`: the white space after the colon may hold a line break.
fn agent_id_from_launch_acknowledgement(value: Option<&str>) -> Option<String> {
    let value = value?;
    let is_space = zc_json::number::is_js_whitespace;
    std::iter::once(0)
        .chain(value.match_indices('\n').map(|(at, _)| at + 1))
        .find_map(|line_start| {
            let rest = value[line_start..]
                .strip_prefix("agentId:")?
                .trim_start_matches(is_space);
            let end = rest
                .find(|c: char| is_space(c) || c == '(')
                .unwrap_or(rest.len());
            (end > 0).then(|| rest[..end].to_string())
        })
}

fn content_blocks_to_text(value: Option<&Value>) -> Option<String> {
    let text = value?
        .as_array()?
        .iter()
        .filter_map(|block| non_empty_string(block.get("text")))
        .collect::<Vec<_>>()
        .join("\n\n");
    (!text.is_empty()).then_some(text)
}

fn subagent_event_relations(
    events: Option<&[SessionEvent]>,
) -> HashMap<String, SubagentEventRelation> {
    let mut relations: HashMap<String, SubagentEventRelation> = HashMap::new();
    for event in events.unwrap_or(&[]) {
        if !matches!(
            event.type_,
            SessionEventType::SubagentSpawned | SessionEventType::SubagentStopped
        ) {
            continue;
        }
        let empty = Map::new();
        let payload = event.payload.as_object().unwrap_or(&empty);
        let Some(parent_tool_call_id) = string_field(payload, &["parentToolCallId"]) else {
            continue;
        };
        let current = relations.entry(parent_tool_call_id).or_default();
        let replace = |field: &mut Option<String>, value: Option<String>| {
            if value.is_some() {
                *field = value;
            }
        };
        replace(&mut current.agent_id, string_field(payload, &["agentId"]));
        replace(
            &mut current.child_session_id,
            string_field(payload, &["childSessionId"]),
        );
        if event.type_ == SessionEventType::SubagentSpawned {
            replace(
                &mut current.description,
                string_field(payload, &["description", "prompt"]),
            );
            current.started_at = Some(event.timestamp);
            replace(
                &mut current.subagent_type,
                string_field(payload, &["agentType"]),
            );
            continue;
        }
        current.stopped_at = Some(event.timestamp);
        current.stopped_status = Some(match string_field(payload, &["status"]).as_deref() {
            Some("cancelled" | "stopped") => Ended::Cancelled,
            Some("failed" | "error") => Ended::Failed,
            _ => Ended::Success,
        });
        replace(
            &mut current.summary,
            string_field(payload, &["summaryText", "result", "error", "description"]),
        );
    }
    relations
}

fn active_branch_messages(
    session: &SessionInfo,
    messages: &[MessageWithParts],
) -> Vec<MessageWithParts> {
    let revert = session.revert.as_ref();
    select_active_conversation_branch(
        messages,
        &|message: &MessageWithParts| message.info.id().as_str(),
        &ActiveConversationBranchOptions {
            branch_cut_after_message_id: revert
                .and_then(|revert| revert.branch_cut_after_message_id.clone()),
            rewind_created_message_id: revert.and_then(|revert| revert.created_message_id.clone()),
            rewind_kept_message_ids: revert.and_then(|revert| revert.kept_message_ids.clone()),
            rewind_target_message_id: revert.and_then(|revert| revert.target_message_id.clone()),
        },
    )
}

/// The input and the metadata of a tool state.
fn state_facts(state: &ToolState) -> (&Map<String, Value>, Option<&Map<String, Value>>) {
    match state {
        ToolState::Pending(state) => (&state.input, None),
        ToolState::Running(state) => (&state.input, state.metadata.as_ref()),
        ToolState::Completed(state) => (&state.input, Some(&state.metadata)),
        ToolState::Error(state) => (&state.input, state.metadata.as_ref()),
    }
}

fn candidate_from_tool_part<'a>(
    part: &'a ToolPart,
    relation: Option<&SubagentEventRelation>,
) -> Option<SubagentCandidate<'a>> {
    if !SUBAGENT_TOOL_NAMES.contains(&part.tool.as_str()) {
        return None;
    }
    let completed_output = match &part.state {
        ToolState::Completed(state) => non_empty_text(&state.output),
        _ => None,
    };
    let output = parse_json_object(completed_output.as_deref());
    let output_field = |keys: &[&str]| output.as_ref().and_then(|map| string_field(map, keys));
    let (input, state_metadata) = state_facts(&part.state);
    let mut metadata = part.metadata.clone().unwrap_or_default();
    for (key, value) in state_metadata.into_iter().flatten() {
        metadata.insert(key.clone(), value.clone());
    }
    let agent_id = output_field(&["agentId"])
        // The persisted launch acknowledgement of a background Agent is plain text. A cold
        // query without the transient spawn event could not restore the child session id from
        // it, and a really running Agent was skipped whole. The standard acknowledgement
        // carries the agentId: restored from that stable field, by the runtime's own rule for
        // session ids.
        .or_else(|| agent_id_from_launch_acknowledgement(completed_output.as_deref()))
        .or_else(|| string_field(&metadata, &["agentId"]))
        .or_else(|| relation.and_then(|relation| relation.agent_id.clone()));
    let child_session_id = output_field(&["childSessionId"])
        .or_else(|| string_field(&metadata, &["childSessionId"]))
        .or_else(|| relation.and_then(|relation| relation.child_session_id.clone()))
        .or_else(|| {
            agent_id
                .as_ref()
                .map(|agent_id| create_session_id(Some(&format!("subagent_{agent_id}"))))
        })?;
    let title = output_field(&["description"])
        .or_else(|| string_field(input, &["description"]))
        .or_else(|| string_field(&metadata, &["description"]))
        .or_else(|| relation.and_then(|relation| relation.description.clone()))
        .or_else(|| string_field(input, &["prompt"]))
        .unwrap_or_else(|| "Subagent".to_string());
    let subagent_type = output_field(&["agentType"])
        .or_else(|| string_field(&metadata, &["agentType"]))
        .or_else(|| relation.and_then(|relation| relation.subagent_type.clone()))
        .or_else(|| string_field(input, &["subagent_type", "agent", "agentType"]))
        .unwrap_or_else(|| "subagent".to_string());
    let summary = content_blocks_to_text(output.as_ref().and_then(|map| map.get("content")))
        .or_else(|| output_field(&["result", "summary"]))
        .or_else(|| match &part.state {
            ToolState::Error(state) => non_empty_text(&state.error),
            _ => None,
        })
        .or_else(|| relation.and_then(|relation| relation.summary.clone()));
    Some(SubagentCandidate {
        agent_id: agent_id.unwrap_or_else(|| part.call_id.clone()),
        child_session_id,
        run_in_background: input.get("run_in_background") == Some(&Value::Bool(true)),
        part,
        subagent_type,
        title,
        summary,
        started_at: relation.and_then(|relation| relation.started_at),
        stopped_at: relation.and_then(|relation| relation.stopped_at),
        stopped_status: relation.and_then(|relation| relation.stopped_status),
        output,
    })
}

/// The candidates by child session id: the last call of a child, at the place of its first.
fn collect_candidates<'a>(
    active_messages: &'a [MessageWithParts],
    parent_events: Option<&[SessionEvent]>,
) -> Vec<SubagentCandidate<'a>> {
    let mut candidates: Vec<SubagentCandidate<'a>> = Vec::new();
    let relations = subagent_event_relations(parent_events);
    for message in active_messages {
        for part in &message.parts {
            let MessagePart::Tool(part) = part else {
                continue;
            };
            let Some(candidate) = candidate_from_tool_part(part, relations.get(&part.call_id))
            else {
                continue;
            };
            match candidates
                .iter_mut()
                .find(|known| known.child_session_id == candidate.child_session_id)
            {
                Some(known) => *known = candidate,
                None => candidates.push(candidate),
            }
        }
    }
    candidates
}

/// `collectSubagentChildSessionIds`: the child sessions the active branch of `messages` names.
pub fn collect_subagent_child_session_ids(
    session: &SessionInfo,
    messages: &[MessageWithParts],
    parent_events: Option<&[SessionEvent]>,
) -> Vec<String> {
    collect_candidates(&active_branch_messages(session, messages), parent_events)
        .into_iter()
        .map(|candidate| candidate.child_session_id)
        .collect()
}

#[derive(Default)]
struct ChildOutcome {
    ended_at: Option<i64>,
    status: Option<Ended>,
    summary: Option<String>,
}

fn last_child_outcome(messages: Option<&Vec<MessageWithParts>>) -> ChildOutcome {
    let last = messages
        .into_iter()
        .flatten()
        .rev()
        .find_map(|message| match &message.info {
            MessageInfo::Assistant(info) => Some((info, &message.parts)),
            MessageInfo::User(_) => None,
        });
    let Some((info, parts)) = last else {
        return ChildOutcome::default();
    };
    // The half assistant message a stream recovery discards is saved with an error, but the
    // child sends again from the anchor right after: as the last message it only says that the
    // recovery is still going or that the process ended, neither of which is the end "the child
    // failed".
    if info
        .error
        .as_ref()
        .is_some_and(|error| error.name == STREAM_RECOVERY_DISCARDED_ERROR_NAME)
    {
        return ChildOutcome::default();
    }
    let text = parts
        .iter()
        .filter_map(|part| match part {
            MessagePart::Text(part) if part.ignored != Some(true) => Some(js_trim(&part.text)),
            _ => None,
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let error_summary = info.error.as_ref().map(|error| {
        error
            .data
            .as_ref()
            .and_then(|data| string_field(data, &["message", "error", "detail"]))
            .unwrap_or_else(|| error.name.clone())
    });
    let error_name = info
        .error
        .as_ref()
        .map(|error| error.name.as_str())
        .filter(|name| !name.is_empty());
    let has_tool_round = parts
        .iter()
        .any(|part| matches!(part, MessagePart::Tool(_)));
    let completed = info.time.completed.filter(|completed| *completed != 0);
    let finished = info
        .finish
        .as_ref()
        .is_some_and(|finish| !finish.is_empty());
    ChildOutcome {
        ended_at: completed,
        summary: Some(text)
            .filter(|text| !text.is_empty())
            .or(error_summary.filter(|text| !text.is_empty())),
        status: match error_name {
            Some(name) if is_cancellation(name) => Some(Ended::Cancelled),
            Some(_) => Some(Ended::Failed),
            // The cause of an earlier bug: a model step that made a tool call also writes
            // completed and finish, while the child still runs Bash or another tool: "this
            // round ended" is not "the child ended". Only a last assistant message without a
            // tool part can give a successful outcome.
            None => {
                (!has_tool_round && (completed.is_some() || finished)).then_some(Ended::Success)
            }
        },
    }
}

fn find_background_task<'a>(
    projection: Option<&'a SessionProjection>,
    candidate: &SubagentCandidate<'_>,
) -> Option<&'a BackgroundTaskInfo> {
    projection?.background_tasks.iter().find(|task| {
        task.task_kind == Some(BackgroundTaskKind::Subagent)
            && (task.child_session_id.as_ref() == Some(&candidate.child_session_id)
                || task.tool_call_id.as_ref() == Some(&candidate.part.call_id)
                || task.task_id == candidate.agent_id)
    })
}

fn running_status(
    background: Option<&BackgroundTaskInfo>,
    candidate: &SubagentCandidate<'_>,
    child_outcome: &ChildOutcome,
    child_projection: Option<&SessionProjection>,
    parent_projection: Option<&SessionProjection>,
) -> Option<Running> {
    if let Some(task) = background
        && task.status == BackgroundTaskInfoStatus::Running
    {
        return Some(if task.blocked == Some(true) {
            Running::Blocked
        } else {
            Running::Running
        });
    }
    match child_projection.map(|projection| projection.status) {
        Some(SessionStatus::Waiting) => return Some(Running::Waiting),
        Some(SessionStatus::Running) => return Some(Running::Running),
        _ => {}
    }
    // The parent's tool part of an async Agent is marked completed right after the launch
    // acknowledgement, and a partial parent projection may lack the background task that still
    // runs. Judged by the tool part alone the child would count as ended. As long as the child
    // has no final output and the spawn relation no stop, the background input itself is the
    // recoverable fact that it runs; a real end still wins through the background task, the
    // child's projection or its outcome.
    if candidate.run_in_background
        && background.is_none()
        && child_projection.is_none()
        && candidate.stopped_status.is_none()
        && child_outcome.status.is_none()
    {
        return Some(Running::Running);
    }
    let parent_projection = parent_projection?;
    let called = parent_projection.active_tool_calls.iter().any(|tool| {
        tool.tool_call_id == candidate.part.call_id
            && matches!(
                tool.status,
                ToolCallStatus::Pending | ToolCallStatus::Running
            )
    });
    (called
        || matches!(
            candidate.part.state,
            ToolState::Pending(_) | ToolState::Running(_)
        ))
    .then_some(Running::Running)
}

fn terminal_background_status(task: Option<&BackgroundTaskInfo>) -> Option<Ended> {
    match task?.status {
        BackgroundTaskInfoStatus::Completed => Some(Ended::Success),
        BackgroundTaskInfoStatus::Cancelled => Some(Ended::Cancelled),
        BackgroundTaskInfoStatus::Failed
        | BackgroundTaskInfoStatus::TimedOut
        | BackgroundTaskInfoStatus::SpawnError => Some(Ended::Failed),
        BackgroundTaskInfoStatus::Lost => Some(Ended::Lost),
        BackgroundTaskInfoStatus::Running => None,
    }
}

fn ended_status(
    background: Option<&BackgroundTaskInfo>,
    candidate: &SubagentCandidate<'_>,
    child_outcome: &ChildOutcome,
    child_projection: Option<&SessionProjection>,
) -> Ended {
    if let Some(status) = terminal_background_status(background) {
        return status;
    }
    match child_projection.map(|projection| projection.status) {
        Some(SessionStatus::Error) => return Ended::Failed,
        Some(SessionStatus::Completed) => return Ended::Success,
        _ => {}
    }
    if let ToolState::Error(state) = &candidate.part.state {
        return if is_cancellation(&state.error) {
            Ended::Cancelled
        } else {
            Ended::Failed
        };
    }
    if let Some(status) = candidate.stopped_status {
        return status;
    }
    let output_status = candidate
        .output
        .as_ref()
        .and_then(|output| string_field(output, &["status"]));
    match output_status.as_deref() {
        Some("cancelled" | "stopped") => return Ended::Cancelled,
        Some("failed" | "error") => return Ended::Failed,
        Some("async_launched") => return child_outcome.status.unwrap_or(Ended::Lost),
        _ => {}
    }
    if matches!(candidate.part.state, ToolState::Completed(_)) {
        return Ended::Success;
    }
    child_outcome.status.unwrap_or(Ended::Lost)
}

fn started_at(
    candidate: &SubagentCandidate<'_>,
    background: Option<&BackgroundTaskInfo>,
) -> Option<i64> {
    background
        .and_then(|task| task.started_at)
        .or(candidate.started_at)
        .or(match &candidate.part.state {
            ToolState::Pending(_) => None,
            ToolState::Running(state) => Some(state.time.start),
            ToolState::Completed(state) => Some(state.time.start),
            ToolState::Error(state) => Some(state.time.start),
        })
}

/// Newest first by `time`, then the later child session id first.
fn newest_first<S>(
    left: &ZCodeSessionSubagent<S>,
    right: &ZCodeSessionSubagent<S>,
    time: impl Fn(&ZCodeSessionSubagent<S>) -> Option<u64>,
) -> Ordering {
    time(right)
        .unwrap_or(0)
        .cmp(&time(left).unwrap_or(0))
        .then_with(|| locale_compare(&right.child_session_id, &left.child_session_id))
}

/// `projectSessionSubagents`: the subagents of a session. A child that is not stored, or whose
/// session is not a subagent's, is left out.
pub fn project_session_subagents(
    input: &ProjectSessionSubagentsInput<'_>,
) -> SessionSubagentProjection {
    let millis = |time: i64| u64::try_from(time).ok();
    let mut running: Vec<ZCodeSessionRunningSubagent> = Vec::new();
    let mut ended: Vec<ZCodeSessionEndedSubagent> = Vec::new();
    let active_messages = active_branch_messages(input.parent_session, input.messages);
    for candidate in collect_candidates(&active_messages, input.parent_events) {
        let id = candidate.child_session_id.as_str();
        let Some(child_session) = input
            .child_sessions_by_id
            .get(id)
            .filter(|session| session.task_type == SessionTaskType::SubagentChild)
        else {
            continue;
        };
        let child_projection = input.child_projections_by_id.get(id);
        let background = find_background_task(input.parent_projection, &candidate);
        let child_outcome = last_child_outcome(input.child_messages_by_id.get(id));
        let live_status = running_status(
            background,
            &candidate,
            &child_outcome,
            child_projection,
            input.parent_projection,
        );
        let started_at = started_at(&candidate, background).and_then(millis);
        if let Some(status) = live_status {
            running.push(ZCodeSessionSubagent {
                child_session_id: candidate.child_session_id,
                agent_id: Some(candidate.agent_id),
                tool_call_id: Some(candidate.part.call_id.clone()),
                subagent_type: candidate.subagent_type,
                title: candidate.title,
                summary: None,
                started_at,
                ended_at: None,
                status,
            });
            continue;
        }
        let state_ended_at = match &candidate.part.state {
            ToolState::Completed(state) => Some(state.time.end),
            ToolState::Error(state) => Some(state.time.end),
            ToolState::Pending(_) | ToolState::Running(_) => None,
        };
        let ended_at = background
            .and_then(|task| task.completed_at)
            .or(candidate.stopped_at)
            .or(state_ended_at)
            .or(child_outcome.ended_at)
            .unwrap_or(child_session.time.updated);
        ended.push(ZCodeSessionSubagent {
            status: ended_status(background, &candidate, &child_outcome, child_projection),
            child_session_id: candidate.child_session_id,
            agent_id: Some(candidate.agent_id),
            tool_call_id: Some(candidate.part.call_id.clone()),
            subagent_type: candidate.subagent_type,
            title: candidate.title,
            summary: candidate.summary.or(child_outcome.summary),
            started_at,
            ended_at: millis(ended_at),
        });
    }
    running.sort_by(|left, right| newest_first(left, right, |item| item.started_at));
    ended.sort_by(|left, right| newest_first(left, right, |item| item.ended_at));
    SessionSubagentProjection {
        revision: input.revision,
        running,
        ended,
    }
}

fn encode_cursor(item: &ZCodeSessionEndedSubagent) -> String {
    let cursor = json!({
        "childSessionId": item.child_session_id,
        "endedAt": item.ended_at.unwrap_or(0),
    });
    zc_libs::codec::base64url_encode(zc_json::stringify::to_string(&cursor).as_bytes())
}

/// The child session id and the end of a cursor; `None` when it does not read as one.
fn decode_cursor(cursor: Option<&str>) -> Option<(String, f64)> {
    let bytes = zc_libs::codec::base64_decode_lenient(cursor?);
    let value = serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes)).ok()?;
    Some((
        non_empty_string(value.get("childSessionId"))?,
        value.get("endedAt")?.as_f64()?,
    ))
}

/// One page of the ended subagents.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EndedSubagentsPage {
    /// The items.
    pub items: Vec<ZCodeSessionEndedSubagent>,
    /// The cursor of the next page.
    pub next_cursor: Option<String>,
}

/// `paginateEndedSubagents`: `limit` ended subagents after `cursor` (from the first when it is
/// absent or does not read as a cursor).
pub fn paginate_ended_subagents(
    ended: &[ZCodeSessionEndedSubagent],
    cursor: Option<&str>,
    limit: usize,
) -> EndedSubagentsPage {
    let start = match decode_cursor(cursor) {
        None => 0,
        Some((child_session_id, ended_at)) => {
            let after = ended.iter().position(|item| {
                let end = item.ended_at.unwrap_or(0) as f64;
                end < ended_at
                    || (end == ended_at
                        && locale_compare(&item.child_session_id, &child_session_id)
                            == Ordering::Less)
            });
            match after {
                Some(start) => start,
                None => return EndedSubagentsPage::default(),
            }
        }
    };
    let items: Vec<ZCodeSessionEndedSubagent> =
        ended.iter().skip(start).take(limit).cloned().collect();
    let next_cursor = items
        .last()
        .filter(|_| start + items.len() < ended.len())
        .map(encode_cursor);
    EndedSubagentsPage { items, next_cursor }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cases(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/subagent_query_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|case| case["kind"] == kind)
            .collect()
    }

    fn read<T: serde::de::DeserializeOwned>(label: &Value, value: &Value) -> T {
        serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{label}: {error}"))
    }

    /// Every `project` line of lanes/t18/subagent_query_probe.out: the input the original was
    /// given, its child ids and its projection.
    #[test]
    fn the_projection_is_the_originals() {
        let cases = cases("project");
        for case in &cases {
            let label = &case["label"];
            let input = &case["input"];
            let parent: SessionInfo = read(label, &input["parentSession"]);
            let messages: Vec<MessageWithParts> = read(label, &input["messages"]);
            let events: Option<Vec<SessionEvent>> = read(label, &input["parentEvents"]);
            let projection: Option<SessionProjection> = read(label, &input["parentProjection"]);
            let sessions = read(label, &input["childSessionsById"]);
            let child_messages = read(label, &input["childMessagesById"]);
            let projections = read(label, &input["childProjectionsById"]);
            assert_eq!(
                json!(collect_subagent_child_session_ids(
                    &parent,
                    &messages,
                    events.as_deref()
                )),
                case["ids"],
                "{label}"
            );
            let result = project_session_subagents(&ProjectSessionSubagentsInput {
                revision: input["revision"].as_i64().unwrap(),
                parent_session: &parent,
                messages: &messages,
                child_sessions_by_id: &sessions,
                child_messages_by_id: &child_messages,
                child_projections_by_id: &projections,
                parent_projection: projection.as_ref(),
                parent_events: events.as_deref(),
            });
            assert_eq!(
                json!({"revision": result.revision, "running": result.running,
                       "ended": result.ended}),
                case["output"],
                "{label}"
            );
        }
        assert_eq!(cases.len(), 35, "the probe's cases");
    }

    /// Every `page` line: the ended children, the cursor and the limit, and the original's page.
    #[test]
    fn the_pages_are_the_originals() {
        let cases = cases("page");
        for case in &cases {
            let label = &case["label"];
            let ended: Vec<ZCodeSessionEndedSubagent> = read(label, &case["input"]);
            let page = paginate_ended_subagents(
                &ended,
                case["cursor"].as_str(),
                case["limit"].as_u64().unwrap() as usize,
            );
            let ids: Vec<&str> = page
                .items
                .iter()
                .map(|item| item.child_session_id.as_str())
                .collect();
            assert_eq!(json!(ids), case["ids"], "{label}");
            assert_eq!(json!(page.next_cursor), case["nextCursor"], "{label}");
        }
        assert_eq!(cases.len(), 9, "the probe's cases");
    }
}
