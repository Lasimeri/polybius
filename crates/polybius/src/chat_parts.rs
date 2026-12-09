//! `chat_parts`: the parts of a reply in the order they happened (ZCodium's `Message.parts`):
//! one thought per model step, the tool calls with their state and result, the answer text.
//!
//! The same part list is the model history of the turn: [`PartList::model_messages`] turns the
//! steps back into the assistant and tool messages that were sent (reasoning, text, tool calls,
//! tool results, the loop's own continuation prompts and system reminders; the reminders of the
//! first step go in front of the prompt, [`PartList::lead_messages`]). The agent loop keeps one list for its
//! next requests and the screen keeps one for drawing and for the next turn; both are fed the
//! same [`PartChange`]s, so what is drawn is what the model saw.
//!
//! The visible part types are the ported TUI model (`zc_tui::app_model`); this module adds what
//! only the screen needs: an id per part (a click folds one thought), the step a part belongs to,
//! the tool input and the model-visible result text.

use serde_json::Value;
use zc_aisdk::prompt::{
    AssistantContentPart, Content, ModelMessage, ToolContentPart, UserContentPart,
};
use zc_aisdk::types::{ReasoningPart, TextPart, ToolCallPart, ToolResultOutput, ToolResultPart};
use zc_core::runtime::helpers::runtime_reminders::{ReminderHistoryEntry, ReminderHistoryRole};
use zc_tui::app_compact_timeline::{
    LOCAL_COMPACT_OPERATION_PREFIX, is_running_compact_timeline_status,
};
use zc_tui::app_model::{
    TextTranscriptPart, ThoughtStatus, ThoughtTranscriptPart, TimelineMessage, ToolPartStatus,
    ToolTranscriptPart,
};
use zc_tui::app_tool_transcript::{ToolPartPatch, apply_patch};

/// What the model read as the result of a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelToolResult {
    /// The text.
    pub content: String,
    /// Sent as an error result.
    pub is_error: bool,
}

/// A tool call: how it is drawn, what the model sent, what it got back.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// The row.
    pub view: ToolTranscriptPart,
    /// The input the model sent.
    pub input: Value,
    /// The result, once there is one.
    pub result: Option<ModelToolResult>,
}

/// One part.
#[derive(Debug, Clone, PartialEq)]
pub enum PartKind {
    /// Reasoning of one step.
    Thought(ThoughtTranscriptPart),
    /// Answer text.
    Text(TextTranscriptPart),
    /// A tool call.
    Tool(Box<ToolCall>),
    /// A user message the loop added (the output-token continuation prompt); not drawn.
    Continuation(String),
    /// A system reminder the loop attached before the step's request (plan mode, plan mode
    /// exit, TodoWrite, a background command's completion notice); not drawn.
    Reminder(ReminderPart),
    /// The user's input a tool result handed to the turn (the plan review's feedback,
    /// `followUpUserInput`): a real user message after the step's tool results, drawn as the
    /// user's prompt is.
    FollowUp(String),
    /// A context compaction inside the turn (automatic before a request, or reactive after an
    /// overflow): drawn as the separator row; once completed, the history the turn goes on
    /// from (what the model saw before it is not sent again).
    Compaction(Box<CompactionEntry>),
}

/// A context compaction as the screen keeps it (the original's `timeline` message and, once it
/// completed, the history after its boundary).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactionEntry {
    /// The separator row's entry (status, attempt, command).
    pub timeline: TimelineMessage,
    /// The history the model continues with, without the context prefix (the summary, the
    /// kept round, the reminders); `None` while it runs, and when it failed or was skipped.
    pub history: Option<Vec<ModelMessage>>,
    /// The estimate of that history (`truePostCompactTokenCount`): the context meter until the
    /// next answer reports its usage.
    pub tokens: Option<i64>,
}

impl CompactionEntry {
    /// True when this entry is an update of `other` (`upsertCompactTimelineMessage`: the same
    /// operation, or a running local entry that a runtime entry replaces).
    pub fn updates(&self, other: &CompactionEntry) -> bool {
        let (next, current) = (&self.timeline, &other.timeline);
        let local = |operation: &str| operation.starts_with(LOCAL_COMPACT_OPERATION_PREFIX);
        next.operation_id == current.operation_id
            || (local(&current.operation_id)
                && is_running_compact_timeline_status(current.status)
                && !local(&next.operation_id))
    }

    /// Takes the update `next`: its timeline (keeping a command it lacks) and its history.
    pub fn merge(&mut self, next: CompactionEntry) {
        let command = next
            .timeline
            .command
            .clone()
            .or_else(|| self.timeline.command.take());
        self.timeline = TimelineMessage {
            command,
            ..next.timeline
        };
        if next.history.is_some() {
            self.history = next.history;
            self.tokens = next.tokens;
        }
    }
}

/// The source of a background command's completion notice (lane t2's
/// `ExecPorts::take_background_task_notices`, ZCodium's `task-notification` runtime command).
pub const TASK_NOTIFICATION_SOURCE: &str = "task_notification";

/// The source of an input steered into a running turn (ZCodium's `incoming_message`
/// attachment: the coordinator's message to a subagent, `coordinator_steer`).
pub const INCOMING_MESSAGE_SOURCE: &str = "incoming_message";

/// The source of a subagent's response read inside the parent's running turn (ZCodium's
/// `subagent-message` runtime command drained by `drainPendingRuntimeCommandsForActiveLoop`,
/// presentation `subagent_reply_steer`).
pub const SUBAGENT_MESSAGE_SOURCE: &str = "subagent_message";

/// A system reminder of one step: an attachment the loop adds (plan mode, plan mode exit,
/// TodoWrite) or a completion notice the loop drained ([`TASK_NOTIFICATION_SOURCE`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderPart {
    /// Its source (`runtime_mode`, `plan_mode_exit`, `todo_reminder`, `task_notification`).
    pub source: String,
    /// The body (without the `<system-reminder>` tags).
    pub body: String,
}

impl ReminderPart {
    /// The user message it is to the model (`wrapSystemReminder`; a notice as the request
    /// builder renders it with mid-conversation system messages off, lanes/t2/notice_probe.ts).
    pub fn message(&self) -> ModelMessage {
        user_text(format!(
            "<system-reminder>\n{}\n</system-reminder>",
            self.body
        ))
    }

    /// What the reminder rules read of it: an attachment of its source, except a completion
    /// notice, which the original records as a user message with `legacy_synthetic` metadata
    /// (`createRuntimeUserEntry(text, runtimeInputMetadata("task_notification_steer"))`,
    /// lanes/t3/notice_probe.ts `notice.metadata.*`): neither a real user turn for the plan
    /// mode reminder nor an assistant turn for the TodoWrite reminder. A subagent's response is
    /// the same kind of message (`runtimeInputMetadata("subagent_reply_steer")`).
    pub fn history_entry(&self) -> ReminderHistoryEntry {
        if self.source == TASK_NOTIFICATION_SOURCE || self.source == SUBAGENT_MESSAGE_SOURCE {
            notice_history_entry()
        } else {
            ReminderHistoryEntry::attachment(&self.source)
        }
    }
}

/// The user message of a notice body (a notice turn's input).
pub fn notice_message(body: &str) -> ModelMessage {
    ReminderPart {
        source: TASK_NOTIFICATION_SOURCE.to_string(),
        body: body.to_string(),
    }
    .message()
}

/// The reminder rules' entry of a completion notice: a synthetic user message.
pub fn notice_history_entry() -> ReminderHistoryEntry {
    ReminderHistoryEntry::Message {
        role: ReminderHistoryRole::User,
        source: Some("legacy_synthetic".to_string()),
        tool_call_names: Vec::new(),
    }
}

/// One part with its identity.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplyPart {
    /// Unique in the conversation (thought rows fold by it).
    pub id: u64,
    /// The model step (1 for the first request of the turn).
    pub step: u32,
    /// The part.
    pub kind: PartKind,
}

/// A change to the part list.
#[derive(Debug, Clone, PartialEq)]
pub enum PartChange {
    /// A new model request starts.
    StepStarted,
    /// A piece of reasoning.
    Reasoning(String),
    /// A piece of answer text.
    Text(String),
    /// The model's stream for this step ended.
    StepFinished,
    /// The model called a tool.
    ToolCall(Box<ToolCall>),
    /// A tool call changed (running, completed, failed).
    ToolUpdate {
        /// The call.
        tool_call_id: String,
        /// The change of its row.
        patch: Box<ToolPartPatch>,
        /// The model-visible result, when it is final.
        result: Option<ModelToolResult>,
    },
    /// The loop added a user message.
    Continuation(String),
    /// The loop attached a system reminder to the step's request.
    Reminder(ReminderPart),
    /// A tool result handed user input to the turn.
    FollowUp(String),
    /// A compaction inside the turn started, changed status or ended (joins the entry it
    /// updates, [`CompactionEntry::updates`]).
    Compaction(Box<CompactionEntry>),
}

/// The parts of one reply.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartList {
    /// The parts, oldest first.
    pub parts: Vec<ReplyPart>,
    /// The current step.
    pub step: u32,
    /// Steps whose request failed: drawn, but not part of the history.
    pub discarded: Vec<u32>,
}

impl PartList {
    /// The empty list of a new reply, in its first step.
    pub fn new() -> PartList {
        PartList {
            parts: Vec::new(),
            step: 1,
            discarded: Vec::new(),
        }
    }

    /// Applies a change; `next_id` hands out part ids.
    pub fn apply(&mut self, change: PartChange, next_id: &mut u64) {
        match change {
            PartChange::StepStarted => {
                self.close_thoughts();
                self.step += 1;
            }
            PartChange::Reasoning(piece) => {
                if let Some(ReplyPart {
                    kind: PartKind::Thought(thought),
                    step,
                    ..
                }) = self.parts.last_mut()
                    && thought.status == ThoughtStatus::Thinking
                    && *step == self.step
                {
                    thought.content_char_count += piece.chars().count();
                    thought.text.push_str(&piece);
                    return;
                }
                let thought = ThoughtTranscriptPart {
                    content_char_count: piece.chars().count(),
                    status: ThoughtStatus::Thinking,
                    stream_projected: Some(true),
                    text: piece,
                };
                self.push(PartKind::Thought(thought), next_id);
            }
            PartChange::Text(piece) => {
                self.close_thoughts();
                if let Some(ReplyPart {
                    kind: PartKind::Text(text),
                    step,
                    ..
                }) = self.parts.last_mut()
                    && *step == self.step
                {
                    text.text.push_str(&piece);
                    return;
                }
                let text = TextTranscriptPart {
                    format: None,
                    stream_projected: Some(true),
                    text: piece,
                };
                self.push(PartKind::Text(text), next_id);
            }
            PartChange::StepFinished => self.close_thoughts(),
            PartChange::ToolCall(call) => {
                self.close_thoughts();
                self.push(PartKind::Tool(call), next_id);
            }
            PartChange::ToolUpdate {
                tool_call_id,
                patch,
                result,
            } => {
                if let Some(call) = self.parts.iter_mut().find_map(|part| match &mut part.kind {
                    PartKind::Tool(call) if call.view.tool_call_id == tool_call_id => Some(call),
                    _ => None,
                }) {
                    let mut patch = *patch;
                    // A progress read that lands after the result does not replace it.
                    if result.is_none() && call.result.is_some() {
                        patch.output = None;
                    }
                    apply_patch(&mut call.view, patch);
                    if let Some(result) = result {
                        show_full_output(call, &result);
                        call.result = Some(result);
                    }
                }
            }
            PartChange::Continuation(text) => self.push(PartKind::Continuation(text), next_id),
            PartChange::Reminder(reminder) => self.push(PartKind::Reminder(reminder), next_id),
            PartChange::FollowUp(text) => self.push(PartKind::FollowUp(text), next_id),
            PartChange::Compaction(entry) => {
                let current = self
                    .parts
                    .iter_mut()
                    .rev()
                    .find_map(|part| match &mut part.kind {
                        PartKind::Compaction(current) if entry.updates(current) => Some(current),
                        _ => None,
                    });
                match current {
                    Some(current) => current.merge(*entry),
                    None => {
                        self.close_thoughts();
                        self.push(PartKind::Compaction(entry), next_id);
                    }
                }
            }
        }
    }

    /// The history of the newest completed compaction of this turn and the parts after it
    /// (without one: nothing and every part).
    pub fn after_compaction(&self) -> (Option<&Vec<ModelMessage>>, &[ReplyPart]) {
        let cut = self.parts.iter().rposition(
            |part| matches!(&part.kind, PartKind::Compaction(entry) if entry.history.is_some()),
        );
        match cut {
            Some(index) => {
                let history = match &self.parts[index].kind {
                    PartKind::Compaction(entry) => entry.history.as_ref(),
                    _ => None,
                };
                (history, &self.parts[index + 1..])
            }
            None => (None, &self.parts),
        }
    }

    /// The reminders attached before the turn's first request. ZCodium's request projection
    /// moves such attachments in front of the prompt they follow (`reorderAttachmentLikeEntries`
    /// in provider-request-messages.ts), so they are sent before the user's message; the
    /// reminders of later steps stay after the tool results they follow
    /// ([`PartList::model_messages`]).
    pub fn lead_messages(&self) -> Vec<ModelMessage> {
        self.parts
            .iter()
            .filter(|part| part.step == 1)
            .filter_map(|part| match &part.kind {
                PartKind::Reminder(reminder) => Some(reminder.message()),
                _ => None,
            })
            .collect()
    }

    /// What the runtime's reminder rules read of this turn, in the order it was committed: per
    /// step its reminders, the assistant message (with its tool call names) and one entry per
    /// answered call; a failed step keeps only its reminders.
    pub fn reminder_entries(&self) -> Vec<ReminderHistoryEntry> {
        let mut out = Vec::new();
        // After a compaction of this turn the rules read only what follows its boundary.
        let (_, tail) = self.after_compaction();
        let last_step = tail.iter().map(|part| part.step).max().unwrap_or(0);
        for step in 1..=last_step {
            let parts: Vec<&ReplyPart> = tail.iter().filter(|part| part.step == step).collect();
            for part in &parts {
                if let PartKind::Reminder(reminder) = &part.kind {
                    out.push(reminder.history_entry());
                }
            }
            if self.discarded.contains(&step) {
                continue;
            }
            let has_assistant = parts.iter().any(|part| {
                matches!(
                    part.kind,
                    PartKind::Thought(_) | PartKind::Text(_) | PartKind::Tool(_)
                )
            });
            let calls: Vec<&ToolCall> = parts
                .iter()
                .filter_map(|part| match &part.kind {
                    PartKind::Tool(call) => Some(call.as_ref()),
                    _ => None,
                })
                .collect();
            if has_assistant {
                out.push(ReminderHistoryEntry::assistant(
                    calls
                        .iter()
                        .map(|call| call.view.tool_name.clone())
                        .collect(),
                ));
            }
            for call in calls {
                if call.result.is_some() {
                    out.push(ReminderHistoryEntry::tool_result());
                }
            }
            for part in &parts {
                match part.kind {
                    PartKind::Continuation(_) => out.push(ReminderHistoryEntry::Message {
                        role: ReminderHistoryRole::User,
                        source: None,
                        tool_call_names: Vec::new(),
                    }),
                    // A steered input is a real user message (`realUserRuntimeMetadata`).
                    PartKind::FollowUp(_) => out.push(ReminderHistoryEntry::real_user()),
                    _ => {}
                }
            }
        }
        out
    }

    fn push(&mut self, kind: PartKind, next_id: &mut u64) {
        *next_id += 1;
        self.parts.push(ReplyPart {
            id: *next_id,
            step: self.step,
            kind,
        });
    }

    /// Leaves the current step out of the history (its request failed; a failed stream's
    /// partial output is not replayed, only a cancelled one's is).
    pub fn discard_step(&mut self) {
        if !self.discarded.contains(&self.step) {
            self.discarded.push(self.step);
        }
    }

    /// Marks streaming thoughts complete.
    pub fn close_thoughts(&mut self) {
        for part in &mut self.parts {
            if let PartKind::Thought(thought) = &mut part.kind {
                thought.status = ThoughtStatus::Thought;
            }
        }
    }

    /// The answer text: every text part, joined by a blank line.
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match &part.kind {
                PartKind::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// All reasoning, joined by a blank line.
    pub fn reasoning(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match &part.kind {
                PartKind::Thought(thought) => Some(thought.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// True while the newest part is a streaming thought.
    pub fn is_thinking(&self) -> bool {
        matches!(
            self.parts.last(),
            Some(ReplyPart { kind: PartKind::Thought(thought), .. }) if thought.status == ThoughtStatus::Thinking
        )
    }

    /// True when the current step has produced answer text.
    pub fn step_has_text(&self) -> bool {
        self.parts
            .iter()
            .any(|part| part.step == self.step && matches!(part.kind, PartKind::Text(_)))
    }

    /// The tool call that is running, if one is.
    pub fn running_tool(&self) -> Option<&ToolCall> {
        self.parts.iter().find_map(|part| match &part.kind {
            PartKind::Tool(call) if call.view.status == ToolPartStatus::Running => {
                Some(call.as_ref())
            }
            _ => None,
        })
    }

    /// The newest part that streams text or reasoning: its id, whether it is reasoning, and its
    /// text.
    pub fn streaming_text(&self) -> Option<(u64, bool, &str)> {
        match self.parts.last()? {
            ReplyPart {
                id,
                kind: PartKind::Thought(thought),
                ..
            } => Some((*id, true, thought.text.as_str())),
            ReplyPart {
                id,
                kind: PartKind::Text(text),
                ..
            } => Some((*id, false, text.text.as_str())),
            _ => None,
        }
    }

    /// The messages these parts were to the model: per step one assistant message (reasoning,
    /// text, tool calls), then a tool message per answered call; continuation prompts as user
    /// messages. A step with nothing to send produces no message.
    pub fn model_messages(&self) -> Vec<ModelMessage> {
        // A compaction of this turn: its history, then only what follows its boundary.
        let (compacted, tail) = self.after_compaction();
        let mut out = compacted.cloned().unwrap_or_default();
        let last_step = tail.iter().map(|part| part.step).max().unwrap_or(0);
        for step in 1..=last_step {
            // The reminders attached before this step's request (the first step's go in front
            // of the prompt: `lead_messages`, unless a compaction replaced what came before).
            if step > 1 || compacted.is_some() {
                out.extend(
                    tail.iter()
                        .filter(|part| part.step == step)
                        .filter_map(|part| match &part.kind {
                            PartKind::Reminder(reminder) => Some(reminder.message()),
                            _ => None,
                        }),
                );
            }
            if self.discarded.contains(&step) {
                continue;
            }
            let mut assistant: Vec<AssistantContentPart> = Vec::new();
            let mut reasoning = String::new();
            let mut text = String::new();
            let mut calls: Vec<&ToolCall> = Vec::new();
            let mut continuations: Vec<&str> = Vec::new();
            for part in tail.iter().filter(|part| part.step == step) {
                match &part.kind {
                    PartKind::Thought(thought) => reasoning.push_str(&thought.text),
                    PartKind::Text(part) => text.push_str(&part.text),
                    PartKind::Tool(call) => calls.push(call),
                    PartKind::Continuation(prompt) | PartKind::FollowUp(prompt) => {
                        continuations.push(prompt);
                    }
                    PartKind::Reminder(_) | PartKind::Compaction(_) => {}
                }
            }
            if !reasoning.is_empty() {
                assistant.push(AssistantContentPart::Reasoning(ReasoningPart {
                    text: reasoning,
                    provider_options: None,
                }));
            }
            if !text.is_empty() {
                assistant.push(AssistantContentPart::Text(TextPart {
                    text,
                    provider_options: None,
                }));
            }
            for call in &calls {
                assistant.push(AssistantContentPart::ToolCall(ToolCallPart {
                    tool_call_id: call.view.tool_call_id.clone(),
                    tool_name: call.view.tool_name.clone(),
                    input: call.input.clone(),
                    provider_executed: None,
                    provider_options: None,
                }));
            }
            if !assistant.is_empty() {
                out.push(ModelMessage::Assistant {
                    content: Content::Parts(assistant),
                    provider_options: None,
                });
            }
            for call in calls {
                let Some(result) = &call.result else {
                    continue;
                };
                let output = if result.is_error {
                    ToolResultOutput::ErrorText {
                        value: result.content.clone(),
                        provider_options: None,
                    }
                } else {
                    ToolResultOutput::Text {
                        value: result.content.clone(),
                        provider_options: None,
                    }
                };
                out.push(ModelMessage::Tool {
                    content: vec![ToolContentPart::ToolResult(Box::new(ToolResultPart {
                        tool_call_id: call.view.tool_call_id.clone(),
                        tool_name: call.view.tool_name.clone(),
                        output,
                        provider_options: None,
                    }))],
                    provider_options: None,
                });
            }
            for prompt in continuations {
                out.push(user_text(prompt.to_string()));
            }
        }
        out
    }
}

/// The user's order (BRIEF-24): the row of a completed Bash or TaskOutput call shows the text
/// the call returned (the model's text: what the original's reopened row and child view show
/// under `output:`, lanes/t3/bash_output_probe.ts R1), in the live turn, in a child's transcript
/// and in a reopened session alike; it replaces the running command's last progress read. The
/// original's main transcript shows no output while the turn runs (probe A1 to A3: only `Tool
/// Bash completed` and `command:`). A failed row keeps its error row and shows no output, as
/// the original's reopened failed row.
fn show_full_output(call: &mut ToolCall, result: &ModelToolResult) {
    if call.view.status == ToolPartStatus::Completed
        && zc_tui::app_tool_components::shows_full_output(&call.view.tool_name)
    {
        call.view.output = Some(result.content.clone());
    }
}

/// A compacted history as the request projection sends it (`reorderAttachmentLikeEntries` in
/// provider-request-messages.ts, the rule [`PartList::lead_messages`] follows): the reminders
/// that close it after a kept prompt (a compaction before a turn's first request keeps that
/// prompt, then adds its reminders) go in front of that prompt.
pub fn project_compacted_history(mut history: Vec<ModelMessage>) -> Vec<ModelMessage> {
    let is_reminder = |message: &ModelMessage| {
        matches!(message, ModelMessage::User { content, .. }
            if user_content_text(content).starts_with("<system-reminder>\n"))
    };
    let reminders = history
        .iter()
        .rev()
        .take_while(|message| is_reminder(message))
        .count();
    let prompt_at = history.len() - reminders;
    if reminders > 0
        && prompt_at > 1
        && matches!(history[prompt_at - 1], ModelMessage::User { .. })
        && !is_reminder(&history[prompt_at - 1])
    {
        let moved: Vec<ModelMessage> = history.drain(prompt_at..).collect();
        history.splice(prompt_at - 1..prompt_at - 1, moved);
    }
    history
}

/// The text of a user message's content.
fn user_content_text(content: &Content<UserContentPart>) -> String {
    match content {
        Content::Text(text) => text.clone(),
        Content::Parts(parts) => parts
            .iter()
            .filter_map(|part| match part {
                UserContentPart::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect(),
    }
}

/// A user message of plain text.
fn user_text(text: String) -> ModelMessage {
    ModelMessage::User {
        content: Content::Parts(vec![UserContentPart::Text(TextPart {
            text,
            provider_options: None,
        })]),
        provider_options: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(id: &str) -> ToolCall {
        ToolCall {
            view: ToolTranscriptPart {
                detail_lines: Vec::new(),
                error: None,
                output: None,
                result_display: None,
                status: ToolPartStatus::Pending,
                title: Some("Read a".to_string()),
                tool_call_id: id.to_string(),
                tool_name: "Read".to_string(),
            },
            input: json!({"file_path": "/a"}),
            result: None,
        }
    }

    #[test]
    fn every_step_gets_its_own_thought_in_order() {
        let mut parts = PartList::new();
        let mut ids = 0;
        for change in [
            PartChange::Reasoning("look".to_string()),
            PartChange::Reasoning(" first".to_string()),
            PartChange::StepFinished,
            PartChange::ToolCall(Box::new(tool("c1"))),
            PartChange::ToolUpdate {
                tool_call_id: "c1".to_string(),
                patch: Box::new(ToolPartPatch {
                    status: Some(ToolPartStatus::Completed),
                    ..ToolPartPatch::default()
                }),
                result: Some(ModelToolResult {
                    content: "1\tx".to_string(),
                    is_error: false,
                }),
            },
            PartChange::StepStarted,
            PartChange::Reasoning("now answer".to_string()),
        ] {
            parts.apply(change, &mut ids);
        }
        assert!(parts.is_thinking());
        parts.apply(PartChange::Text("done".to_string()), &mut ids);
        assert!(!parts.is_thinking());
        let kinds: Vec<(u64, u32, &str)> = parts
            .parts
            .iter()
            .map(|part| {
                let name = match &part.kind {
                    PartKind::Thought(_) => "thought",
                    PartKind::Text(_) => "text",
                    PartKind::Tool(_) => "tool",
                    PartKind::Continuation(_) => "continuation",
                    PartKind::Reminder(_) => "reminder",
                    PartKind::FollowUp(_) => "follow-up",
                    PartKind::Compaction(_) => "compaction",
                };
                (part.id, part.step, name)
            })
            .collect();
        assert_eq!(
            kinds,
            [
                (1, 1, "thought"),
                (2, 1, "tool"),
                (3, 2, "thought"),
                (4, 2, "text")
            ]
        );
        assert_eq!(parts.reasoning(), "look first\n\nnow answer");
        assert_eq!(parts.text(), "done");
        let messages = serde_json::to_value(parts.model_messages()).unwrap();
        assert_eq!(
            messages,
            json!([
                {"role": "assistant", "content": [
                    {"type": "reasoning", "text": "look first"},
                    {"type": "tool-call", "toolCallId": "c1", "toolName": "Read", "input": {"file_path": "/a"}}
                ]},
                {"role": "tool", "content": [
                    {"type": "tool-result", "toolCallId": "c1", "toolName": "Read", "output": {"type": "text", "value": "1\tx"}}
                ]},
                {"role": "assistant", "content": [
                    {"type": "reasoning", "text": "now answer"},
                    {"type": "text", "text": "done"}
                ]}
            ])
        );
    }
}
