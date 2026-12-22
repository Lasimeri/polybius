//! `chat_state`: the conversation behind the chat screen, free of terminal and network code so
//! that it can be tested as plain data.
//!
//! A reply is an ordered list of parts (`chat_parts`): a thought per model step, tool calls with
//! their state and result, the answer text. The live statistics of a reply describe its current
//! model request: a turn with tool calls sends one request per step, and each new step starts its
//! measurements over (the previous request's prompt is what the server already holds).

use std::collections::HashMap;

use zc_aisdk::prompt::ModelMessage;
use zc_contracts::compact::index::CompactTimelineStatus;
use zc_contracts::tools::todo::TodoItem;
use zc_core::tool::types::ExecutableToolCall;
use zc_tui::app_compact_timeline::{
    CONTEXT_COMPACTION, create_local_compact_timeline_message, is_running_compact_timeline_status,
    latest_retryable_compact_command,
};
use zc_tui::app_events::todos_from_tool_result;
use zc_tui::app_model::{Message, MessageRole, TimelineMessage, TimelineStatus, ToolPartStatus};
use zc_tui::app_tool_transcript::ToolPartPatch;

use crate::chat_agent::request_chars;
use crate::chat_client::CompactionEvent;
use crate::chat_client::{Delta, ModelInfo, NetEvent, Progress, Timings, TurnEnd};
use crate::chat_compact::{AUTO_COMPACT_DEFAULT, AutoCompact};
use crate::chat_parts::{
    CompactionEntry, ModelToolResult, PartChange, PartKind, PartList, ReminderPart,
    SUBAGENT_MESSAGE_SOURCE, ToolCall, notice_history_entry, notice_message,
};
use crate::chat_session::user_message;
use crate::chat_store::RestoredCompaction;
use crate::chat_store::{RestoredItem, RestoredPart, RestoredToolState};
use crate::chat_subagent::SubagentChange;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_core::runtime::helpers::runtime_reminders::ReminderHistoryEntry;
use zc_core::system_reminder::incoming_message::format_incoming_message;

/// Where a reply stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The request is out and the stream is open or awaited.
    Streaming,
    /// The stream ended normally.
    Done,
    /// The user stopped it.
    Stopped,
    /// It failed; the text says why.
    Failed(String),
}

/// One answer of the model (one turn).
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// The turn it belongs to.
    pub turn: u64,
    /// The parts in the order they happened.
    pub parts: PartList,
    /// Where it stands.
    pub phase: Phase,
    /// Milliseconds until the response head.
    pub head_ms: Option<u64>,
    /// Milliseconds until the first piece of thinking or answer text.
    pub first_ms: Option<u64>,
    /// Milliseconds until the first piece of answer text.
    pub answer_ms: Option<u64>,
    /// Milliseconds until the end of the request.
    pub total_ms: Option<u64>,
    /// Tokens of the prompt, as the server counted them.
    pub prompt_tokens: Option<u64>,
    /// Tokens generated, as the server counted them.
    pub completion_tokens: Option<u64>,
    /// The server's last word on prompt processing.
    pub progress: Option<Progress>,
    /// The server's own measurements, as of its newest chunk.
    pub timings: Option<Timings>,
    /// Milliseconds until the first stream event of any kind.
    pub first_event_ms: Option<u64>,
    /// Prompt tokens of the previous request: what the server has already processed.
    pub prior_prompt: u64,
    /// Characters of all messages of this request.
    pub sent_chars: u64,
    /// Characters of the messages that are new since the previous request.
    pub fresh_chars: u64,
    /// Text pieces received (about one per token).
    pub pieces: u64,
    /// Milliseconds until the newest text piece.
    pub last_ms: Option<u64>,
    /// The finish reason of the server.
    pub finish: Option<String>,
    /// Earlier turns the built-in memory recalled for this prompt (one dim row above the
    /// answer).
    pub recalled: Option<usize>,
    /// (run 19) Lines the program printed while the reply streamed (the answer of a `/model`),
    /// oldest first; drawn after the step they came in, not part of the history.
    pub notices: Vec<ReplyNotice>,
}

/// A line the program printed while a reply streamed ([`Conversation::notice`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyNotice {
    /// The reply's step it came in.
    pub step: u32,
    /// The text.
    pub text: String,
    /// It reports a failure.
    pub error: bool,
}

impl Reply {
    /// An empty reply of turn `turn`, streaming.
    pub fn new(turn: u64) -> Reply {
        Reply {
            turn,
            parts: PartList::new(),
            phase: Phase::Streaming,
            head_ms: None,
            first_ms: None,
            answer_ms: None,
            total_ms: None,
            prompt_tokens: None,
            completion_tokens: None,
            progress: None,
            timings: None,
            first_event_ms: None,
            prior_prompt: 0,
            sent_chars: 0,
            fresh_chars: 0,
            pieces: 0,
            last_ms: None,
            finish: None,
            recalled: None,
            notices: Vec::new(),
        }
    }

    /// The answer text (every text part).
    pub fn text(&self) -> String {
        self.parts.text()
    }

    /// All reasoning.
    pub fn reasoning(&self) -> String {
        self.parts.reasoning()
    }

    /// The next request starts: the measurements start over, and what the previous request
    /// held is what the server already has.
    fn start_step(&mut self, sent_chars: u64) {
        let prior_prompt = self.prompt_total().map_or(self.prior_prompt, |total| {
            total + self.completion_tokens.unwrap_or(0)
        });
        let prior_chars = self.sent_chars;
        let turn = self.turn;
        let parts = std::mem::take(&mut self.parts);
        let notices = std::mem::take(&mut self.notices);
        *self = Reply::new(turn);
        self.parts = parts;
        self.notices = notices;
        self.prior_prompt = prior_prompt;
        self.sent_chars = sent_chars;
        self.fresh_chars = sent_chars.saturating_sub(prior_chars);
    }

    /// Tokens per second, live while the reply streams: the server's own measurement when it
    /// sends one, then the usage count over the time since the first piece, and as a last
    /// resort the text pieces over that time (an estimate: a piece is about one token).
    pub fn speed(&self) -> Option<Rate> {
        if let Some(timings) = self.timings.filter(|timings| timings.speed > 0.0) {
            return Some(Rate::exact(timings.speed));
        }
        let first = self.first_ms?;
        if let (Some(tokens), Some(total)) = (self.completion_tokens, self.total_ms)
            && tokens > 0
            && total > first
        {
            return Some(Rate::exact(tokens as f64 * 1000.0 / (total - first) as f64));
        }
        let span = self.last_ms?.checked_sub(first)?;
        (self.pieces >= 2 && span > 0).then(|| Rate {
            per_second: (self.pieces - 1) as f64 * 1000.0 / span as f64,
            estimated: true,
        })
    }

    /// Tokens generated so far, and whether the number is an estimate (the piece count).
    pub fn generated(&self) -> Option<(u64, bool)> {
        if let Some(tokens) = self.completion_tokens {
            return Some((tokens, false));
        }
        if let Some(timings) = self.timings.filter(|timings| timings.predicted_tokens > 0) {
            return Some((timings.predicted_tokens, false));
        }
        (self.pieces > 0).then_some((self.pieces, true))
    }

    /// Tokens of the prompt: the usage count, or the total of the progress report.
    pub fn prompt_total(&self) -> Option<u64> {
        self.prompt_tokens
            .or(self.progress.map(|progress| progress.total))
            .filter(|total| *total > 0)
    }

    /// Prompt tokens that are new in this request: the total minus what the previous request
    /// already held. Known once the server has told the total.
    pub fn prompt_fresh(&self) -> Option<u64> {
        Some(self.prompt_total()?.saturating_sub(self.prior_prompt))
    }

    /// The running view of prompt processing while nothing has come back yet: the new
    /// tokens estimated from the new characters, and that count over the time waited so
    /// far. It falls as the wait goes on and ends at the real value when the first event
    /// arrives. `None` once an event has arrived or before a tenth of a second has passed.
    pub fn prompt_live(&self, elapsed_ms: u64, chars_per_token: f64) -> Option<(u64, Rate)> {
        self.prompt_live_work(elapsed_ms, chars_per_token)
            .map(|work| (work.tokens, work.rate))
    }

    /// [`Reply::prompt_live`] as prompt work (an estimate; the time is the wait so far).
    pub fn prompt_live_work(&self, elapsed_ms: u64, chars_per_token: f64) -> Option<PromptWork> {
        if self.first_event_ms.is_some() || elapsed_ms < 100 || self.fresh_chars == 0 {
            return None;
        }
        let tokens = ((self.fresh_chars as f64 / chars_per_token).ceil() as u64).max(1);
        Some(PromptWork::new(tokens, elapsed_ms as f64, true))
    }

    /// True when the server itself reported processing prompt tokens (two or more).
    pub fn server_processed_prompt(&self) -> bool {
        self.progress.is_some_and(|progress| {
            progress.processed.saturating_sub(progress.cache) >= 2 && progress.time_ms > 0
        }) || self
            .timings
            .is_some_and(|timings| timings.prompt_tokens >= 2 && timings.prompt_speed > 0.0)
    }

    /// Prompt tokens per second. Exact when the server reports its own processing: live
    /// from the progress report, then from its timings. Otherwise an estimate from this
    /// side: the prompt tokens that are new since the previous request over the wait until the
    /// first stream event (it includes queueing and any hand-over inside the server).
    pub fn prompt_speed(&self) -> Option<Rate> {
        self.prompt_work().map(|work| work.rate)
    }

    /// The prompt processing of this request, from the same sources as
    /// [`Reply::prompt_speed`]: the server's progress report (new tokens and its time), its
    /// timings (new tokens and its rate; the time is their quotient), else this side's estimate
    /// (the new tokens over the wait until the first stream event).
    ///
    /// The estimate is the work whenever the server reports fewer than two processed prompt
    /// tokens or nothing at all; it is shown as count and time, never as a rate
    /// ([`PromptWork::shows_rate`]): its "new" tokens may have come from the server's cache
    /// (after a reopened session the screen knows no previous request, so the whole history
    /// counted as new: `prompt ~5650.6 tok/s` was seen live), or from another server that
    /// processed them (a prefill server hands its cache over; the wait is then the real cost).
    pub fn prompt_work(&self) -> Option<PromptWork> {
        if let Some(progress) = self.progress {
            let done = progress.processed.saturating_sub(progress.cache);
            if done >= 2 && progress.time_ms > 0 {
                return Some(PromptWork::new(done, progress.time_ms as f64, false));
            }
        }
        if let Some(timings) = self
            .timings
            .filter(|timings| timings.prompt_tokens >= 2 && timings.prompt_speed > 0.0)
        {
            return Some(PromptWork {
                tokens: timings.prompt_tokens,
                ms: timings.prompt_tokens as f64 * 1000.0 / timings.prompt_speed,
                rate: Rate::exact(timings.prompt_speed),
            });
        }
        let fresh = self.prompt_fresh()?;
        let wait = self.first_event_ms?;
        (fresh >= 1 && wait > 0).then(|| PromptWork::new(fresh, wait as f64, true))
    }

    /// True while thinking text of the current step is arriving.
    pub fn is_thinking(&self) -> bool {
        self.phase == Phase::Streaming && self.parts.is_thinking()
    }

    /// The tool call that is running, if one is.
    pub fn running_tool(&self) -> Option<&ToolCall> {
        if self.phase != Phase::Streaming {
            return None;
        }
        self.parts.running_tool()
    }

    /// True while the current step has produced no answer text yet.
    pub fn awaiting_text(&self) -> bool {
        !self.parts.step_has_text()
    }
}

/// One row of the transcript.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// What the user sent.
    User(String),
    /// The completion notices of background commands that started a turn while none ran (the
    /// reminder body, lane t2's `take_background_task_notice_batch`). Model-only: not drawn,
    /// sent as the system reminder user message of source `task_notification`.
    TaskNotice(String),
    /// A subagent's response that started a turn while none ran: the plain user message the
    /// model reads (`format_incoming_message(<subagent-message>, SubagentReply)`). Model-only:
    /// not drawn.
    SubagentMessage(String),
    /// What the model answered.
    Reply(Box<Reply>),
    /// A line from the program itself.
    Notice {
        /// The text.
        text: String,
        /// Shown as an error.
        error: bool,
    },
    /// A context compaction entry (the original's `timeline` message): drawn as the separator
    /// row (`chat_view::compaction_row`), not sent. `/compact` adds one; a completed one (or a
    /// reopened session's boundary) holds the history the model continues with.
    Compaction(Box<CompactionEntry>),
}

/// The whole conversation and what is known about the endpoint.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    /// The transcript, oldest first.
    pub items: Vec<Item>,
    /// The model requests go to.
    pub model: Option<String>,
    /// The models the endpoint lists.
    pub models: Vec<ModelInfo>,
    /// The user's text for the prompt: the instruction file of the home directory (with a
    /// label; sent as the user's default instructions beside ZCodium's system prompt) or a custom
    /// system prompt given on the command line or with `/system <text>` (no label; it replaces
    /// the system prompt's body).
    pub system: Option<String>,
    /// Where the instructions came from, when they came from a file (for example
    /// `~/CLAUDE.md`).
    pub system_label: Option<String>,
    /// The number of the newest turn.
    pub turn: u64,
    /// Why the endpoint could not be reached, when it could not.
    pub offline: Option<String>,
    /// The configuration names models and none can run (R-CFG-5): every turn fails with this
    /// text (`Model creation failed`) and no server is asked.
    pub refusal: Option<String>,
    /// The last part id handed out (thought rows fold by id).
    pub part_ids: u64,
    /// The block the built-in memory recalled for the latest prompt (`/memory last`).
    pub last_recall: Option<String>,
    /// The session's todo list as the last TodoWrite result gave it (the sidebar's list).
    pub todos: Vec<TodoItem>,
    /// The subagents the Agent tool started, oldest first (the sidebar's `Subagents (n)`).
    pub subagents: Vec<crate::chat_subagent::SubagentRow>,
    /// The transcript of every subagent by agent id (BRIEF-19, the read-only child view): its
    /// runs' prompts and replies, built from the events its relay forwards
    /// ([`SubagentChange::Prompt`], [`SubagentChange::Event`]); a child of a reopened session
    /// is loaded from the store when its view opens.
    pub child_transcripts: HashMap<String, Conversation>,
    /// Notices that came while a reply streamed (text, error), shown when it ends.
    pub held_notices: Vec<(String, bool)>,
    /// The context window `--context-window` or `POLYBIUS_CONTEXT_WINDOW` set: it wins over the
    /// server's (the sidebar's window row, the context meter, the compaction check).
    pub context_window_option: Option<u64>,
    /// The estimate of the history after the newest compaction (`truePostCompactTokenCount`):
    /// the context meter until the next answer reports its usage.
    pub post_compact_tokens: Option<u64>,
    /// The automatic compaction setting the sidebar shows (R27; `None`: the default,
    /// `chat_compact::AUTO_COMPACT_DEFAULT`). The session holds the one the check uses.
    pub auto_compact: Option<AutoCompact>,
    /// The turn whose first request the guard stopped (`NetEvent::ContextFull` with
    /// `first_request`): at its end the prompt leaves the conversation.
    guarded_turn: Option<u64>,
    /// A prompt the guard handed back, for the input box (taken by the screen).
    pub returned_prompt: Option<String>,
}

impl Conversation {
    /// An empty conversation.
    pub fn new(model: Option<String>, system: Option<String>) -> Conversation {
        Conversation {
            model,
            system: system.filter(|text| !text.trim().is_empty()),
            ..Conversation::default()
        }
    }

    /// Characters per prompt token, learned from the newest request the server counted
    /// with 500 tokens or more (3.6 until there is one). It turns new characters into an
    /// estimate of new tokens.
    pub fn chars_per_token(&self) -> f64 {
        self.items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::Reply(reply) if reply.sent_chars > 0 => {
                    // Small prompts are mostly template tokens: they say nothing about text.
                    let total = reply.prompt_total().filter(|total| *total >= 500)?;
                    Some(reply.sent_chars as f64 / total as f64)
                }
                _ => None,
            })
            .map_or(3.6, |ratio| ratio.clamp(1.0, 12.0))
    }

    /// What the endpoint said about the current model.
    pub fn model_info(&self) -> Option<&ModelInfo> {
        let current = self.model.as_deref()?;
        self.models.iter().find(|model| model.id == current)
    }

    /// The context window: the option's (`--context-window`), else the current model's when the
    /// endpoint told it.
    pub fn context_window(&self) -> Option<u64> {
        self.context_window_option
            .or_else(|| self.server_context_window())
    }

    /// The context window of the current model as the endpoint told it (`meta.n_ctx`).
    pub fn server_context_window(&self) -> Option<u64> {
        self.model_info()?.context_window
    }

    /// The automatic compaction setting the sidebar shows (R27).
    pub fn auto_compact_setting(&self) -> AutoCompact {
        self.auto_compact.unwrap_or(AUTO_COMPACT_DEFAULT)
    }

    /// The automatic threshold in tokens for the sidebar: the setting's share of the window
    /// the compaction check uses (the option, else the server's, else 200,000), never above
    /// the full limit; `None` when off.
    pub fn auto_compact_threshold(&self) -> Option<u64> {
        let window = crate::chat_compact::context_window(
            self.context_window_option,
            self.server_context_window(),
        );
        crate::chat_compact::auto_compact_threshold(window, self.auto_compact_setting())
            .map(|threshold| threshold.min(crate::chat_compact::context_full_limit(window)))
    }

    /// `/compact` starts (app-submit.ts `submitIdleTurn`): a running local entry with the
    /// command (`createLocalCompactTimelineMessage`), drawn as the separator row.
    pub fn begin_compaction(&mut self, command: &str) {
        let message =
            create_local_compact_timeline_message(Some(command), None, TimelineStatus::Started);
        if let Some(timeline) = message.timeline {
            self.items.push(Item::Compaction(Box::new(CompactionEntry {
                timeline,
                history: None,
                tokens: None,
            })));
        }
    }

    /// A compaction failed (`failLatestStartedCompactTimeline`): the newest running entry fails
    /// with `reason`; without one a failed local entry is added.
    pub fn fail_compaction(&mut self, reason: &str) {
        if let Some(entry) = self.running_compaction() {
            entry.timeline.reason = Some(reason.to_string());
            entry.timeline.status = TimelineStatus::Failed;
            return;
        }
        let message =
            create_local_compact_timeline_message(None, Some(reason), TimelineStatus::Failed);
        if let Some(timeline) = message.timeline {
            self.items.push(Item::Compaction(Box::new(CompactionEntry {
                timeline,
                history: None,
                tokens: None,
            })));
        }
    }

    /// What Ctrl-R sends again (`latestRetryableCompactCommand`): the command of the newest
    /// failed or interrupted compaction entry (a `/compact` command's, or one inside a turn).
    pub fn retry_compact_command(&self) -> Option<String> {
        let entry = |timeline: &TimelineMessage| Message {
            content: String::new(),
            id: None,
            parts: None,
            role: MessageRole::Timeline,
            stream_projected: None,
            streaming: None,
            timeline: Some(timeline.clone()),
        };
        let mut entries: Vec<Message> = Vec::new();
        for item in &self.items {
            match item {
                Item::Compaction(compaction) => entries.push(entry(&compaction.timeline)),
                Item::Reply(reply) => {
                    entries.extend(
                        reply
                            .parts
                            .parts
                            .iter()
                            .filter_map(|part| match &part.kind {
                                PartKind::Compaction(compaction) => {
                                    Some(entry(&compaction.timeline))
                                }
                                _ => None,
                            }),
                    );
                }
                _ => {}
            }
        }
        latest_retryable_compact_command(&entries)
    }

    /// True while a `/compact` command turn runs (its entry is the newest item and runs).
    pub fn is_compacting(&self) -> bool {
        matches!(
            self.items.last(),
            Some(Item::Compaction(entry)) if is_running_compact_timeline_status(entry.timeline.status)
        )
    }

    /// True when requests may carry the llama.cpp fields for live progress and timings.
    pub fn live_stats(&self) -> bool {
        self.model_info().is_some_and(|model| model.llama_cpp)
    }

    /// True while a turn runs: a reply streams, or a `/compact` command turn runs.
    pub fn is_streaming(&self) -> bool {
        self.active_reply().is_some() || self.is_compacting()
    }

    /// The reply that is streaming.
    pub fn active_reply(&self) -> Option<&Reply> {
        match self.items.last() {
            Some(Item::Reply(reply)) if reply.phase == Phase::Streaming => Some(reply.as_ref()),
            _ => None,
        }
    }

    /// The newest reply that has answer text.
    pub fn last_answer(&self) -> Option<&Reply> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Reply(reply) if !reply.text().is_empty() => Some(reply.as_ref()),
            _ => None,
        })
    }

    /// The prompt and completion tokens of the newest reply that reported them: the size of the
    /// context after that request.
    pub fn context_tokens(&self) -> Option<u64> {
        if self.post_compact_tokens.is_some() {
            return self.post_compact_tokens;
        }
        self.items.iter().rev().find_map(|item| match item {
            Item::Reply(reply) => Some(reply.prompt_tokens? + reply.completion_tokens.unwrap_or(0)),
            _ => None,
        })
    }

    /// Adds a line from the program. What runs has to stay the newest item (a turn is running as
    /// long as its reply or its compaction is that item), so a line that comes meanwhile joins
    /// the streaming reply after its current step, where the original shows a command's answer
    /// (lanes/t18/busy_command_probe.out, BUSY model), or stands before the running compaction.
    pub fn notice(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        if self.is_compacting() {
            let at = self.items.len() - 1;
            self.items.insert(at, Item::Notice { text, error });
            return;
        }
        match self.items.last_mut() {
            Some(Item::Reply(reply)) if reply.phase == Phase::Streaming => {
                let step = reply.parts.step;
                reply.notices.push(ReplyNotice { step, text, error });
            }
            _ => self.items.push(Item::Notice { text, error }),
        }
    }

    /// (run 14) Adds a line from the program that must be seen while a turn runs: the streaming
    /// reply has to stay the last item, so the line goes before the turn's input.
    pub fn notice_before_turn(&mut self, text: impl Into<String>) {
        let at = if self.active_reply().is_some() {
            self.items.len().saturating_sub(2)
        } else {
            self.items.len()
        };
        self.items.insert(
            at,
            Item::Notice {
                text: text.into(),
                error: false,
            },
        );
    }

    /// Removes the transcript; the model and the system prompt stay (and the held notices, now
    /// that no reply streams).
    pub fn clear(&mut self) {
        self.items.clear();
        self.todos.clear();
        self.subagents.clear();
        self.child_transcripts.clear();
        self.post_compact_tokens = None;
        self.release_notices();
    }

    /// A reopened session's conversation (REQUESTS R15 G2): its prompts, idle notices and
    /// replies, each reply rebuilt from its saved parts as the live turn built it, so that the
    /// transcript paints its thought rows, answers and tool rows and the next request carries
    /// the same history. `row` makes a tool call's row (`ChatTools::new_call`).
    ///
    /// `compactions` (lane t2's `LoadedSession::compactions`, R23b part B item 8) are drawn as
    /// separator rows before the item they precede; the newest one with a summary is the
    /// boundary of the model's history: the summary as a user message, its kept round, its
    /// reminders, then the items after it ([`Conversation::history_messages`]).
    pub fn restore(
        &mut self,
        items: &[RestoredItem],
        compactions: &[RestoredCompaction],
        row: impl Fn(&ExecutableToolCall) -> ToolCall,
    ) {
        self.restore_with(items, compactions, &row);
    }

    fn restore_with(
        &mut self,
        items: &[RestoredItem],
        compactions: &[RestoredCompaction],
        row: &dyn Fn(&ExecutableToolCall) -> ToolCall,
    ) {
        let boundary = compactions
            .iter()
            .rposition(|compaction| compaction.summary.is_some());
        for index in 0..=items.len() {
            for (number, compaction) in compactions.iter().enumerate() {
                if compaction.item_index == index {
                    let history = (Some(number) == boundary)
                        .then(|| compacted_history(compaction, row))
                        .flatten();
                    self.items.push(Item::Compaction(Box::new(CompactionEntry {
                        timeline: restored_timeline(compaction),
                        history,
                        tokens: compaction.true_post_compact_token_count,
                    })));
                }
            }
            let Some(item) = items.get(index) else {
                break;
            };
            match item {
                RestoredItem::User(text) => self.items.push(Item::User(text.clone())),
                RestoredItem::TaskNotice(body) => self.items.push(Item::TaskNotice(body.clone())),
                RestoredItem::Reply(saved) => {
                    // A subagent's response that opened an idle turn is saved as the reply's
                    // first part (lane t2's answer to R21): it is the turn's input again, the
                    // plain user message `format_incoming_message(block, SubagentReply)`.
                    let mut parts = saved.parts.as_slice();
                    if let Some((RestoredPart::Reminder { source, body }, rest)) =
                        parts.split_first()
                        && source == SUBAGENT_MESSAGE_SOURCE
                    {
                        self.items
                            .push(Item::SubagentMessage(format_incoming_message(
                                body,
                                RuntimeInputPresentation::SubagentReply,
                            )));
                        parts = rest;
                    }
                    self.turn += 1;
                    let mut reply = Reply::new(self.turn);
                    restore_parts(&mut reply.parts, parts, row, &mut self.part_ids);
                    reply.parts.close_thoughts();
                    reply.phase = match saved.error.as_deref() {
                        None => Phase::Done,
                        Some(TURN_CANCELLED) => Phase::Stopped,
                        Some(message) => Phase::Failed(message.to_string()),
                    };
                    self.items.push(Item::Reply(Box::new(reply)));
                }
            }
        }
    }

    /// Shows the notices held while a reply streamed, once none streams.
    fn release_notices(&mut self) {
        if self.is_streaming() {
            return;
        }
        for (text, error) in std::mem::take(&mut self.held_notices) {
            self.notice(text, error);
        }
    }

    /// What the reminder rules read of the conversation's turns: a real user entry per prompt, a
    /// synthetic one per idle notice or subagent response, each reply's own entries (a reopened
    /// session's history, `chat::reopen_session`, and a child reopened from the store).
    pub fn reminder_entries(&self) -> Vec<ReminderHistoryEntry> {
        let mut entries = Vec::new();
        for item in &self.items {
            match item {
                Item::User(_) => entries.push(ReminderHistoryEntry::real_user()),
                Item::TaskNotice(_) | Item::SubagentMessage(_) => {
                    entries.push(notice_history_entry());
                }
                Item::Reply(reply) => {
                    // A compaction inside the turn: the rules read only what follows it.
                    if reply.parts.after_compaction().0.is_some() {
                        entries.clear();
                    }
                    entries.extend(reply.parts.reminder_entries());
                }
                Item::Compaction(entry) if entry.history.is_some() => entries.clear(),
                Item::Notice { .. } | Item::Compaction(_) => {}
            }
        }
        entries
    }

    /// The conversation as model messages: every user message (after the reminders its reply
    /// attached before its first request) and every reply's steps (reasoning, text, tool calls,
    /// tool results, later reminders). Notices are not sent.
    pub fn history_messages(&self) -> Vec<ModelMessage> {
        let mut out = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            match item {
                Item::User(text) => {
                    if let Some(Item::Reply(reply)) = self.items.get(index + 1) {
                        out.extend(reply.parts.lead_messages());
                    }
                    out.push(user_message(text));
                }
                // The first reminders of a notice turn follow the notice (see
                // `chat_agent::TurnInput::TaskNotice`).
                Item::TaskNotice(body) => {
                    out.push(notice_message(body));
                    if let Some(Item::Reply(reply)) = self.items.get(index + 1) {
                        out.extend(reply.parts.lead_messages());
                    }
                }
                // Also a presented input: its turn's first reminders follow it.
                Item::SubagentMessage(text) => {
                    out.push(user_message(text));
                    if let Some(Item::Reply(reply)) = self.items.get(index + 1) {
                        out.extend(reply.parts.lead_messages());
                    }
                }
                // A reply with a completed compaction starts the history again from its
                // boundary (its `model_messages` begin with the compacted history).
                Item::Reply(reply) => {
                    if reply.parts.after_compaction().0.is_some() {
                        out.clear();
                    }
                    out.extend(reply.parts.model_messages());
                }
                // A completed `/compact` (or a reopened session's boundary): the model gets
                // its history and what follows, nothing before.
                Item::Compaction(entry) => {
                    if let Some(history) = &entry.history {
                        out.clone_from(history);
                    }
                }
                Item::Notice { .. } => {}
            }
        }
        out
    }

    /// Starts a turn: appends the user's message and an empty streaming reply. Returns the
    /// turn number and the messages of its first request (`prefix`, then the history with the
    /// new message).
    pub fn begin_turn(&mut self, text: &str, prefix: &[ModelMessage]) -> (u64, Vec<ModelMessage>) {
        self.items.push(Item::User(text.to_string()));
        self.open_reply(prefix)
    }

    /// Starts a notice turn (`chat_agent::run_notice_turn`): appends the hidden notice item and
    /// an empty streaming reply. Returns the turn number and the messages of its first request
    /// (`prefix`, then the history ending with the notice message).
    pub fn begin_notice_turn(
        &mut self,
        body: &str,
        prefix: &[ModelMessage],
    ) -> (u64, Vec<ModelMessage>) {
        self.items.push(Item::TaskNotice(body.to_string()));
        self.open_reply(prefix)
    }

    /// Starts a subagent response turn (`chat_agent::run_subagent_message_turn`): appends the
    /// hidden response item (`text`: the user message the model reads) and an empty streaming
    /// reply. Returns the turn number and the messages of its first request.
    pub fn begin_subagent_message_turn(
        &mut self,
        text: &str,
        prefix: &[ModelMessage],
    ) -> (u64, Vec<ModelMessage>) {
        self.items.push(Item::SubagentMessage(text.to_string()));
        self.open_reply(prefix)
    }

    /// A model-only notice a control turn saved (the rewind notice of `/rewind`): it joins the
    /// newest reply after that reply's last step, where a reopened session restores it (lane
    /// t2's load files a synthetic message into the reply it follows), so the next request
    /// carries it as a `<system-reminder>` user message after that reply and before the next
    /// prompt (lanes/t3/checkpoint_screen_probe.ts P4). Not drawn. False when no reply exists.
    pub fn model_notice(&mut self, reminder: ReminderPart) -> bool {
        let Some(reply) = self.items.iter_mut().rev().find_map(|item| match item {
            Item::Reply(reply) => Some(reply),
            _ => None,
        }) else {
            return false;
        };
        let after_reminder = matches!(
            reply.parts.parts.last(),
            Some(part) if matches!(part.kind, PartKind::Reminder(_))
        );
        if !after_reminder {
            reply
                .parts
                .apply(PartChange::StepStarted, &mut self.part_ids);
        }
        reply
            .parts
            .apply(PartChange::Reminder(reminder), &mut self.part_ids);
        true
    }

    fn open_reply(&mut self, prefix: &[ModelMessage]) -> (u64, Vec<ModelMessage>) {
        self.turn += 1;
        let mut messages = prefix.to_vec();
        messages.extend(self.history_messages());
        let mut reply = Reply::new(self.turn);
        reply.sent_chars = request_chars(&messages);
        // The newest earlier request the server counted: its tokens are done already, and
        // only the characters added since are new.
        let earlier = self.items.iter().rev().find_map(|item| match item {
            Item::Reply(reply) => Some((reply.prompt_total()?, reply.sent_chars)),
            _ => None,
        });
        let (prior_prompt, prior_chars) = earlier.unwrap_or((0, 0));
        reply.prior_prompt = prior_prompt;
        reply.fresh_chars = reply.sent_chars.saturating_sub(prior_chars);
        self.items.push(Item::Reply(Box::new(reply)));
        (self.turn, messages)
    }

    /// Applies one event. Events of turns that are no longer streaming are dropped.
    /// Returns true when something visible changed.
    pub fn apply(&mut self, event: NetEvent) -> bool {
        match event {
            NetEvent::Models(Ok(models)) => {
                self.offline = None;
                if self.model.is_none() {
                    self.model = models.first().map(|model| model.id.clone());
                }
                self.models = models;
                true
            }
            NetEvent::Models(Err(message)) => {
                self.offline = Some(message.clone());
                self.notice(message, true);
                true
            }
            NetEvent::Head { turn, millis } => self.with_reply(turn, |reply, _| {
                reply.head_ms = Some(millis);
            }),
            NetEvent::Delta {
                turn,
                millis,
                delta,
            } => {
                if matches!(delta, Delta::Usage { .. }) {
                    self.post_compact_tokens = None;
                }
                self.delta(turn, millis, delta)
            }
            NetEvent::Compaction(event) => self.compaction_event(event),
            NetEvent::StepStarted { turn, sent_chars } => self.with_reply(turn, |reply, ids| {
                reply.parts.apply(PartChange::StepStarted, ids);
                reply.start_step(sent_chars);
            }),
            NetEvent::Part { turn, change } => self.part(turn, change),
            NetEvent::ContextFull {
                turn,
                first_request,
                ..
            } => {
                if first_request {
                    self.guarded_turn = Some(turn);
                }
                false
            }
            NetEvent::Ended { turn, millis, end } => self.ended(turn, millis, end),
            // The approval queue and the idle delivery of notices are the screen's (`chat::App`),
            // not the conversation's.
            NetEvent::Approval { .. } | NetEvent::TaskNotice => false,
            NetEvent::Recalled { turn, block } => {
                let count = block.lines().count().saturating_sub(1);
                self.last_recall = Some(block);
                self.with_reply(turn, |reply, _| reply.recalled = Some(count))
            }
            // The streaming reply must stay the last item (its events find it there): a notice
            // that comes meanwhile waits until the reply ends.
            NetEvent::Notice { text, error } => {
                if self.is_streaming() {
                    self.held_notices.push((text, error));
                    false
                } else {
                    self.notice(text, error);
                    true
                }
            }
            NetEvent::Subagent { change, .. } => self.subagent(change),
            // A runtime turn's event is folded by `chat_runtime_events::RuntimeView`, which
            // holds the reducer's state; the conversation alone does nothing with it.
            NetEvent::Session { .. } => false,
            // The admission's answer to a prompt sent during a runtime turn: the screen's
            // queue and status handle it (`chat.rs`).
            NetEvent::RuntimeInput { .. } => false,
            NetEvent::RuntimeOwnTurn { .. } => false,
            // The runtime path's subagents are the port's own state (`App::subagents`).
            NetEvent::RuntimeSessionEvent { .. } | NetEvent::SubagentRead(_) => false,
        }
    }

    /// A stream piece of the turn's reply.
    fn delta(&mut self, turn: u64, millis: u64, delta: Delta) -> bool {
        self.with_reply(turn, |reply, ids| {
            reply.first_event_ms.get_or_insert(millis);
            match delta {
                Delta::Reasoning(piece) => {
                    reply.first_ms.get_or_insert(millis);
                    reply.pieces += 1;
                    reply.last_ms = Some(millis);
                    reply.parts.apply(PartChange::Reasoning(piece), ids);
                }
                Delta::Text(piece) => {
                    reply.first_ms.get_or_insert(millis);
                    reply.answer_ms.get_or_insert(millis);
                    reply.pieces += 1;
                    reply.last_ms = Some(millis);
                    reply.parts.apply(PartChange::Text(piece), ids);
                }
                Delta::Usage {
                    prompt_tokens,
                    completion_tokens,
                } => {
                    reply.prompt_tokens = Some(prompt_tokens);
                    reply.completion_tokens = Some(completion_tokens);
                    reply.total_ms = Some(millis);
                }
                Delta::Progress(progress) => reply.progress = Some(progress),
                Delta::Timings(timings) => reply.timings = Some(timings),
                Delta::Finish(reason) => reply.finish = Some(reason),
                Delta::ServerError(message) => reply.phase = Phase::Failed(message),
            }
        })
    }

    /// A change of the turn's parts.
    fn part(&mut self, turn: u64, change: PartChange) -> bool {
        // A finished TodoWrite call sets the sidebar's list, as the TUI's tool result event
        // does (`applyToolResultEvent`).
        let todo_result = match &change {
            PartChange::ToolUpdate {
                tool_call_id,
                result: Some(result),
                ..
            } => Some((tool_call_id.clone(), result.content.clone())),
            _ => None,
        };
        // A completed compaction of the turn: its estimate is the meter until the next answer.
        if let PartChange::Compaction(entry) = &change
            && entry.history.is_some()
        {
            self.post_compact_tokens = entry.tokens.and_then(|tokens| u64::try_from(tokens).ok());
        }
        let changed = self.with_reply(turn, |reply, ids| reply.parts.apply(change, ids));
        if let Some((tool_call_id, content)) = todo_result
            && let Some(tool_name) = self.tool_name(turn, &tool_call_id)
            && let Some(todos) = todos_from_tool_result(&tool_name, &content)
        {
            self.todos = todos;
        }
        changed
    }

    /// The end of a turn.
    fn ended(&mut self, turn: u64, millis: u64, end: TurnEnd) -> bool {
        // R27's guard stopped the turn's first request: the prompt was never sent; it leaves
        // the conversation (and goes back into the input box), the guard's line stays.
        if self.guarded_turn.take() == Some(turn)
            && let TurnEnd::Failed(text) = &end
            && let [.., Item::User(_), Item::Reply(reply)] = self.items.as_slice()
            && reply.turn == turn
        {
            let taken = self.items.pop();
            if let Some(Item::User(prompt)) = self.items.pop() {
                self.returned_prompt = Some(prompt);
            }
            if let Some(Item::Reply(reply)) = taken {
                for line in reply.notices {
                    self.notice(line.text, line.error);
                }
            }
            self.notice(text.clone(), true);
            self.offline = None;
            self.release_notices();
            return true;
        }
        let changed = self.with_reply(turn, |reply, _| {
            reply.total_ms = Some(millis);
            reply.parts.close_thoughts();
            reply.phase = match end {
                TurnEnd::Complete => Phase::Done,
                TurnEnd::Stopped => Phase::Stopped,
                TurnEnd::Failed(message) => {
                    // A failed request's partial output is not part of the history (only a
                    // cancelled stream keeps what it produced).
                    reply.parts.discard_step();
                    Phase::Failed(message)
                }
            };
        });
        if changed {
            self.offline = None;
        }
        self.release_notices();
        changed
    }

    /// A subagent row started or ended.
    fn subagent(&mut self, change: SubagentChange) -> bool {
        match change {
            // A child resumed by SendMessage starts again under its id: its row runs again, in
            // its place, with the new description.
            SubagentChange::Started(row) => match self
                .subagents
                .iter_mut()
                .find(|known| known.agent_id == row.agent_id)
            {
                Some(known) => *known = row,
                None => self.subagents.push(row),
            },
            SubagentChange::Ended { agent_id, status } => {
                if let Some(row) = self
                    .subagents
                    .iter_mut()
                    .find(|row| row.agent_id == agent_id)
                {
                    row.status = status;
                }
            }
            // A run of the child begins: its prompt and a streaming reply in its transcript (a
            // resumed child's go after its earlier runs).
            SubagentChange::Prompt { agent_id, prompt } => {
                let model = self.model.clone();
                self.child_transcripts
                    .entry(agent_id)
                    .or_insert_with(|| Conversation::new(model, None))
                    .begin_turn(&prompt, &[]);
            }
            // An event of the child's turn, for the child's newest turn.
            SubagentChange::Event { agent_id, event } => {
                return match self.child_transcripts.get_mut(&agent_id) {
                    Some(child) => {
                        let turn = child.turn;
                        child.apply(child_event(*event, turn))
                    }
                    None => false,
                };
            }
        }
        true
    }

    /// A `/compact` command turn's event: its entry joins the newest one it updates
    /// (`upsertCompactTimelineMessage`); at the end the answer line, a failure the entry has not
    /// shown yet (`failLatestStartedCompactTimeline`), an interrupted entry after Escape.
    fn compaction_event(&mut self, event: CompactionEvent) -> bool {
        match event {
            CompactionEvent::Progress(entry) => {
                if entry.history.is_some() {
                    self.post_compact_tokens =
                        entry.tokens.and_then(|tokens| u64::try_from(tokens).ok());
                }
                let current = self.items.iter_mut().rev().find_map(|item| match item {
                    Item::Compaction(current) if entry.updates(current) => Some(current),
                    _ => None,
                });
                match current {
                    Some(current) => current.merge(*entry),
                    None => self.items.push(Item::Compaction(entry)),
                }
            }
            CompactionEvent::Ended {
                answer,
                notice,
                end,
            } => {
                // The entry shows the end its last status gave it; one still running takes the
                // turn's end.
                if let Some(entry) = self.running_compaction() {
                    match &end {
                        TurnEnd::Failed(reason) => {
                            entry.timeline.status = TimelineStatus::Failed;
                            entry.timeline.reason = Some(reason.clone());
                        }
                        TurnEnd::Stopped => entry.timeline.status = TimelineStatus::Interrupted,
                        TurnEnd::Complete => entry.timeline.status = TimelineStatus::Completed,
                    }
                }
                if let Some(answer) = answer {
                    self.notice(answer, matches!(end, TurnEnd::Failed(_)));
                }
                if let Some(notice) = notice {
                    self.notice(notice, true);
                }
                self.release_notices();
            }
        }
        true
    }

    /// The newest compaction entry that still runs (started or retrying).
    fn running_compaction(&mut self) -> Option<&mut CompactionEntry> {
        self.items.iter_mut().rev().find_map(|item| match item {
            Item::Compaction(entry)
                if is_running_compact_timeline_status(entry.timeline.status) =>
            {
                Some(entry.as_mut())
            }
            _ => None,
        })
    }

    /// The tool name of the call `tool_call_id` in the reply of `turn`.
    fn tool_name(&self, turn: u64, tool_call_id: &str) -> Option<String> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Reply(reply) if reply.turn == turn => {
                reply.parts.parts.iter().find_map(|part| match &part.kind {
                    PartKind::Tool(call) if call.view.tool_call_id == tool_call_id => {
                        Some(call.view.tool_name.clone())
                    }
                    _ => None,
                })
            }
            _ => None,
        })
    }

    fn with_reply(&mut self, turn: u64, change: impl FnOnce(&mut Reply, &mut u64)) -> bool {
        let ids = &mut self.part_ids;
        match self.items.last_mut() {
            Some(Item::Reply(reply)) if reply.turn == turn && reply.phase == Phase::Streaming => {
                change(reply, ids);
                true
            }
            _ => false,
        }
    }
}

/// A child's event for its transcript on the screen: renumbered for the child's `turn`, and a
/// tool row's final result shown as the row's output, as the original's child transcript does
/// (app-subagent-transcript.ts `applySubagentTranscriptEvent`: a `tool_call_*` event's string
/// `result.content` becomes the part's `output`; lanes/t3/child_view_probe.ts A7: `output:` /
/// `(Bash completed with no output)`).
fn child_event(event: NetEvent, turn: u64) -> NetEvent {
    match renumbered(event, turn) {
        NetEvent::Part {
            turn,
            change:
                PartChange::ToolUpdate {
                    tool_call_id,
                    mut patch,
                    result: Some(result),
                },
        } => {
            if !result.content.is_empty() {
                patch.output = Some(result.content.clone());
            }
            NetEvent::Part {
                turn,
                change: PartChange::ToolUpdate {
                    tool_call_id,
                    patch,
                    result: Some(result),
                },
            }
        }
        other => other,
    }
}

/// A restored child transcript as the original's child view hydrates it
/// (`hydrateSubagentTranscript` replays the `tool_call_*` events): every tool row with a final
/// result shows it as its output.
pub fn show_child_results(child: &mut Conversation) {
    for item in &mut child.items {
        let Item::Reply(reply) = item else {
            continue;
        };
        for part in &mut reply.parts.parts {
            if let PartKind::Tool(call) = &mut part.kind
                && let Some(result) = &call.result
                && !result.content.is_empty()
            {
                call.view.output = Some(result.content.clone());
            }
        }
    }
}

/// `event` as an event of `turn`: a child's turn loop numbers its events with the parent's turn,
/// its transcript on the screen ([`Conversation::child_transcripts`]) counts its own runs.
fn renumbered(event: NetEvent, turn: u64) -> NetEvent {
    match event {
        NetEvent::Head { millis, .. } => NetEvent::Head { turn, millis },
        NetEvent::Delta { millis, delta, .. } => NetEvent::Delta {
            turn,
            millis,
            delta,
        },
        NetEvent::StepStarted { sent_chars, .. } => NetEvent::StepStarted { turn, sent_chars },
        NetEvent::Part { change, .. } => NetEvent::Part { turn, change },
        NetEvent::ContextFull {
            text,
            first_request,
            ..
        } => NetEvent::ContextFull {
            turn,
            text,
            first_request,
        },
        NetEvent::Ended { millis, end, .. } => NetEvent::Ended { turn, millis, end },
        NetEvent::Recalled { block, .. } => NetEvent::Recalled { turn, block },
        NetEvent::Approval { event, .. } => NetEvent::Approval { turn, event },
        NetEvent::Subagent { change, .. } => NetEvent::Subagent { turn, change },
        NetEvent::Session { event, .. } => NetEvent::Session { turn, event },
        NetEvent::RuntimeInput { text, outcome, .. } => NetEvent::RuntimeInput {
            turn,
            text,
            outcome,
        },
        other @ (NetEvent::Models(_)
        | NetEvent::Compaction(_)
        | NetEvent::Notice { .. }
        | NetEvent::TaskNotice
        | NetEvent::RuntimeOwnTurn { .. }
        | NetEvent::RuntimeSessionEvent { .. }
        | NetEvent::SubagentRead(_)) => other,
    }
}

/// The saved error of a turn the user stopped (the runtime's `TURN_CANCELLED` message).
const TURN_CANCELLED: &str = "Turn was cancelled.";

/// A saved compaction's separator row entry (the timeline row's fields).
fn restored_timeline(compaction: &RestoredCompaction) -> TimelineMessage {
    let count = |value: Option<i64>| value.and_then(|value| u32::try_from(value).ok());
    TimelineMessage {
        attempt: count(compaction.attempt),
        command: None,
        max_attempts: count(compaction.max_attempts),
        message_id: None,
        operation_id: compaction.operation_id.clone(),
        reason: compaction.reason.clone(),
        status: match compaction.status {
            CompactTimelineStatus::Started => TimelineStatus::Started,
            CompactTimelineStatus::Retrying => TimelineStatus::Retrying,
            CompactTimelineStatus::Skipped => TimelineStatus::Skipped,
            CompactTimelineStatus::Completed => TimelineStatus::Completed,
            CompactTimelineStatus::Failed => TimelineStatus::Failed,
            CompactTimelineStatus::Interrupted => TimelineStatus::Interrupted,
        },
        trigger: serde_json::to_value(compaction.trigger)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string)),
        type_: CONTEXT_COMPACTION.to_string(),
    }
}

/// The model's history at a saved compaction's boundary (R23b part B item 8): the summary as a
/// user message, the messages of the kept round, each reminder after it.
fn compacted_history(
    compaction: &RestoredCompaction,
    row: &dyn Fn(&ExecutableToolCall) -> ToolCall,
) -> Option<Vec<ModelMessage>> {
    let summary = compaction.summary.as_ref()?;
    let mut kept = Conversation::default();
    kept.restore_with(&summary.kept, &[], row);
    // The shapes of the live compaction's history (`chat_compact::compact`: plain text user
    // messages), so that a reopened session sends what the live one sent.
    let text = |text: String| ModelMessage::User {
        content: zc_aisdk::prompt::Content::Text(text),
        provider_options: None,
    };
    let mut history = vec![text(summary.content.clone())];
    history.extend(kept.history_messages());
    history.extend(
        summary
            .reminders
            .iter()
            .map(|(_, body)| text(format!("<system-reminder>\n{body}\n</system-reminder>"))),
    );
    Some(crate::chat_parts::project_compacted_history(history))
}

/// Applies a reply's saved parts to `parts` in the live turn's step order. A part list begins
/// in step 1, so the first saved step start opens nothing; the live loop starts the next step
/// right after a step's follow-ups, before that step's reminders, so after a step's finish the
/// next reminder or step start (whichever comes first) opens the next step. A saved tool call
/// is its row (`row`) with its end state; a completed one that read nothing gets the text the
/// screen sends for an empty result.
fn restore_parts(
    parts: &mut PartList,
    saved: &[RestoredPart],
    row: &dyn Fn(&ExecutableToolCall) -> ToolCall,
    ids: &mut u64,
) {
    let mut started = false;
    let mut advance = false;
    for part in saved {
        match part {
            RestoredPart::StepStarted => {
                if started && advance {
                    parts.apply(PartChange::StepStarted, ids);
                }
                started = true;
                advance = false;
            }
            RestoredPart::Reminder { source, body } => {
                if advance {
                    parts.apply(PartChange::StepStarted, ids);
                    advance = false;
                }
                // A subagent's response read inside the turn is saved as its block; the model
                // read it as `format_incoming_message(block, SubagentReplySteer)`.
                let body = if source == SUBAGENT_MESSAGE_SOURCE {
                    format_incoming_message(body, RuntimeInputPresentation::SubagentReplySteer)
                } else {
                    body.clone()
                };
                let reminder = ReminderPart {
                    source: source.clone(),
                    body,
                };
                parts.apply(PartChange::Reminder(reminder), ids);
            }
            RestoredPart::FollowUp(text) => parts.apply(PartChange::FollowUp(text.clone()), ids),
            RestoredPart::Reasoning(text) => parts.apply(PartChange::Reasoning(text.clone()), ids),
            RestoredPart::Text(text) => parts.apply(PartChange::Text(text.clone()), ids),
            RestoredPart::Tool(tool) => {
                let call = ExecutableToolCall {
                    model_call_wrapper: None,
                    id: tool.call_id.clone(),
                    name: tool.tool.clone(),
                    input: tool.input.clone(),
                };
                parts.apply(PartChange::ToolCall(Box::new(row(&call))), ids);
                let completed = matches!(tool.state, RestoredToolState::Completed { .. });
                let mut content = tool.state.model_text();
                if completed && content.is_empty() {
                    content = format!("({} completed with no output)", tool.tool);
                }
                let (status, error) = match &tool.state {
                    RestoredToolState::Completed { .. } => (ToolPartStatus::Completed, None),
                    RestoredToolState::Error { error, .. } => {
                        (ToolPartStatus::Failed, Some(error.clone()))
                    }
                    RestoredToolState::Interrupted => (ToolPartStatus::Failed, None),
                };
                // R20 item 8: a saved `display` of a file diff (Write, Edit) is the reopened
                // row's diff box, as the live row drew it.
                let result_display = tool
                    .display
                    .as_ref()
                    .and_then(serde_json::Value::as_object)
                    .filter(|display| {
                        display.get("kind").and_then(serde_json::Value::as_str) == Some("file_diff")
                    })
                    .map(zc_tui::app_tool_diff_display::format_file_diff_display);
                parts.apply(
                    PartChange::ToolUpdate {
                        tool_call_id: tool.call_id.clone(),
                        patch: Box::new(ToolPartPatch {
                            status: Some(status),
                            error,
                            result_display,
                            ..ToolPartPatch::default()
                        }),
                        result: Some(ModelToolResult {
                            content,
                            is_error: !completed,
                        }),
                    },
                    ids,
                );
            }
            RestoredPart::StepFinished { .. } => {
                parts.apply(PartChange::StepFinished, ids);
                advance = true;
            }
        }
    }
}

/// A rate and whether it is an estimate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    /// Tokens per second.
    pub per_second: f64,
    /// True when it was counted from text pieces, not reported by the server.
    pub estimated: bool,
}

impl Rate {
    fn exact(per_second: f64) -> Rate {
        Rate {
            per_second,
            estimated: false,
        }
    }

    /// `25.2 tok/s`, with a leading `~` on an estimate.
    pub fn label(&self) -> String {
        let mark = if self.estimated { "~" } else { "" };
        format!("{mark}{:.1} tok/s", self.per_second)
    }
}

/// THE COORDINATOR'S DECISION FOR THIS SCREEN (2026-12-01, not a port): below this many new
/// prompt tokens a request's prompt time is mostly its fixed cost (about 1.1 s a request on the
/// rack's server: 59 new tokens read 52 tok/s while the same server does 564.72 tok/s on an
/// 8,848-token prompt), so the screen shows the count and the time instead of a rate.
pub const PROMPT_RATE_MIN_TOKENS: u64 = 512;

/// The prompt processing of one request: the new tokens, the time they took and the rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PromptWork {
    /// New prompt tokens processed.
    pub tokens: u64,
    /// Milliseconds the processing took (while it runs: the wait so far).
    pub ms: f64,
    /// Tokens per second; `estimated` when it was measured on this side, not by the server.
    pub rate: Rate,
}

impl PromptWork {
    fn new(tokens: u64, ms: f64, estimated: bool) -> PromptWork {
        PromptWork {
            tokens,
            ms,
            rate: Rate {
                per_second: tokens as f64 * 1000.0 / ms,
                estimated,
            },
        }
    }

    /// True when the rate means something: [`PROMPT_RATE_MIN_TOKENS`] or more new tokens that
    /// the server reported processing (BRIEF-8 2b: a rate from this side's estimate alone, the
    /// new tokens over the wait, also counts tokens the server's cache answered, so it shows
    /// the count and the time like a small prompt).
    pub fn shows_rate(&self) -> bool {
        self.tokens >= PROMPT_RATE_MIN_TOKENS && !self.rate.estimated
    }

    /// `2.4 s`.
    pub fn time(&self) -> String {
        format!("{:.1} s", self.ms / 1000.0)
    }

    /// The pace where the count is shown beside it: the time under the threshold, else the rate.
    pub fn pace(&self) -> String {
        if self.shows_rate() {
            self.rate.label()
        } else {
            self.time()
        }
    }

    /// `136 new in 2.4 s` under the threshold, else `564.7 tok/s`; a leading `~` marks an
    /// estimate made on this side.
    pub fn value(&self) -> String {
        if self.shows_rate() {
            return self.rate.label();
        }
        let mark = if self.rate.estimated { "~" } else { "" };
        format!("{mark}{} new in {}", self.tokens, self.time())
    }
}

/// A token count the way the original status row prints it: `950`, `12.3K`, `1.2M`.
pub fn compact_count(value: u64) -> String {
    let trim = |text: String| text.strip_suffix(".0").map_or(text.clone(), str::to_string);
    if value < 1_000 {
        value.to_string()
    } else if value < 1_000_000 {
        format!("{}K", trim(format!("{:.1}", value as f64 / 1_000.0)))
    } else {
        format!("{}M", trim(format!("{:.1}", value as f64 / 1_000_000.0)))
    }
}

/// Milliseconds as seconds with one decimal: `1.4 s`.
pub fn seconds(millis: u64) -> String {
    format!("{:.1} s", millis as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_client::{ModelInfo, Progress, Timings};
    use crate::chat_parts::{ModelToolResult, PartKind};
    use serde_json::json;
    use zc_aisdk::prompt::Content;
    use zc_tui::app_model::{ToolPartStatus, ToolTranscriptPart};
    use zc_tui::app_tool_transcript::ToolPartPatch;

    fn info(id: &str, llama_cpp: bool, context_window: Option<u64>) -> ModelInfo {
        ModelInfo {
            id: id.to_string(),
            llama_cpp,
            context_window,
        }
    }

    fn delta(turn: u64, millis: u64, delta: Delta) -> NetEvent {
        NetEvent::Delta {
            turn,
            millis,
            delta,
        }
    }

    fn system(text: &str) -> ModelMessage {
        ModelMessage::System {
            content: text.to_string(),
            provider_options: None,
        }
    }

    /// The (role, visible text) of every message.
    fn flat(messages: &[ModelMessage]) -> Vec<(String, String)> {
        serde_json::to_value(messages)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|message| {
                let role = message["role"].as_str().unwrap().to_string();
                let text = match &message["content"] {
                    serde_json::Value::String(text) => text.clone(),
                    serde_json::Value::Array(parts) => parts
                        .iter()
                        .filter(|part| part["type"] == "text")
                        .filter_map(|part| part["text"].as_str())
                        .collect::<Vec<_>>()
                        .join(""),
                    _ => String::new(),
                };
                (role, text)
            })
            .collect()
    }

    #[test]
    fn a_turn_collects_thinking_text_and_statistics() {
        let mut chat = Conversation::new(Some("m".to_string()), Some("be brief".to_string()));
        let (turn, messages) = chat.begin_turn("hi", &[system("be brief")]);
        assert_eq!(turn, 1);
        assert_eq!(
            flat(&messages),
            [
                ("system".to_string(), "be brief".to_string()),
                ("user".to_string(), "hi".to_string())
            ]
        );
        assert!(chat.is_streaming());
        assert!(chat.apply(NetEvent::Head { turn, millis: 40 }));
        assert!(chat.apply(delta(
            turn,
            100,
            Delta::Reasoning("let me think".to_string())
        )));
        assert!(chat.active_reply().unwrap().is_thinking());
        assert!(chat.apply(delta(turn, 600, Delta::Text("Hel".to_string()))));
        assert!(chat.apply(delta(turn, 700, Delta::Text("lo".to_string()))));
        assert!(!chat.active_reply().unwrap().is_thinking());
        assert!(chat.apply(delta(
            turn,
            1100,
            Delta::Usage {
                prompt_tokens: 20,
                completion_tokens: 50
            }
        )));
        assert!(chat.apply(delta(turn, 1100, Delta::Finish("stop".to_string()))));
        assert!(chat.apply(NetEvent::Ended {
            turn,
            millis: 1100,
            end: TurnEnd::Complete
        }));
        assert!(!chat.is_streaming());
        let Some(Item::Reply(reply)) = chat.items.last() else {
            panic!("the last item is the reply");
        };
        assert_eq!(reply.text(), "Hello");
        assert_eq!(reply.reasoning(), "let me think");
        assert_eq!(reply.phase, Phase::Done);
        assert_eq!(
            (
                reply.head_ms,
                reply.first_ms,
                reply.answer_ms,
                reply.total_ms
            ),
            (Some(40), Some(100), Some(600), Some(1100))
        );
        // 50 tokens over the 1,000 ms between the first piece and the end.
        assert_eq!(
            reply.speed(),
            Some(Rate {
                per_second: 50.0,
                estimated: false
            })
        );
        assert_eq!(chat.context_tokens(), Some(70));
        assert_eq!(
            chat.last_answer().map(|reply| reply.text()),
            Some("Hello".to_string())
        );
    }

    #[test]
    fn the_server_speed_wins_over_the_computed_one() {
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("hi", &[]);
        chat.apply(delta(turn, 10, Delta::Text("x".to_string())));
        chat.apply(delta(
            turn,
            20,
            Delta::Usage {
                prompt_tokens: 1,
                completion_tokens: 9,
            },
        ));
        chat.apply(delta(
            turn,
            20,
            Delta::Timings(Timings {
                prompt_tokens: 1,
                prompt_speed: 10.7,
                predicted_tokens: 9,
                speed: 48.25,
                draft: Some((10, 6)),
            }),
        ));
        chat.apply(NetEvent::Ended {
            turn,
            millis: 20,
            end: TurnEnd::Complete,
        });
        let reply = chat.last_answer().unwrap();
        assert_eq!(
            reply.speed(),
            Some(Rate {
                per_second: 48.25,
                estimated: false
            })
        );
        assert_eq!(reply.speed().unwrap().label(), "48.2 tok/s");
        // The server's own figure covers one token (the rest came from its cache), so it
        // is not taken as the prompt speed; the one new token over the 10 ms waited is.
        assert_eq!(
            reply.prompt_speed(),
            Some(Rate {
                per_second: 100.0,
                estimated: true
            })
        );
    }

    #[test]
    fn later_requests_carry_answers_and_reasoning_but_not_notices() {
        let mut chat = Conversation::new(Some("m".to_string()), Some("   ".to_string()));
        assert_eq!(chat.system, None);
        let (first, _) = chat.begin_turn("one", &[]);
        chat.apply(delta(first, 5, Delta::Reasoning("secret".to_string())));
        chat.apply(delta(first, 6, Delta::Text("1".to_string())));
        chat.apply(NetEvent::Ended {
            turn: first,
            millis: 9,
            end: TurnEnd::Stopped,
        });
        chat.notice("a note", false);
        let (second, messages) = chat.begin_turn("two", &[]);
        assert_eq!(second, 2);
        let pairs = flat(&messages);
        let pairs: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(r, t)| (r.as_str(), t.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [("user", "one"), ("assistant", "1"), ("user", "two")]
        );
        // The reasoning goes back as the reasoning of its assistant message, never as text.
        let ModelMessage::Assistant {
            content: Content::Parts(parts),
            ..
        } = &messages[1]
        else {
            panic!("the second message is the stopped answer");
        };
        assert_eq!(
            serde_json::to_value(&parts[0]).unwrap(),
            json!({"type": "reasoning", "text": "secret"})
        );
    }

    #[test]
    fn events_of_other_turns_and_finished_turns_are_dropped() {
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("hi", &[]);
        assert!(!chat.apply(delta(turn + 1, 1, Delta::Text("x".to_string()))));
        assert!(chat.apply(NetEvent::Ended {
            turn,
            millis: 5,
            end: TurnEnd::Failed("HTTP 500: boom".to_string())
        }));
        assert!(!chat.apply(delta(turn, 6, Delta::Text("late".to_string()))));
        let Some(Item::Reply(reply)) = chat.items.last() else {
            panic!("the last item is the reply");
        };
        assert_eq!(reply.phase, Phase::Failed("HTTP 500: boom".to_string()));
        assert_eq!(reply.text(), "");
        // An empty failed reply is not sent back to the model.
        assert_eq!(chat.history_messages().len(), 1);
    }

    #[test]
    fn the_model_list_sets_the_model_only_when_none_was_chosen() {
        let mut chat = Conversation::new(None, None);
        assert!(chat.apply(NetEvent::Models(Ok(vec![
            info("a", true, Some(4096)),
            info("b", false, None)
        ]))));
        assert_eq!(chat.model.as_deref(), Some("a"));
        assert!(chat.live_stats());
        assert_eq!(chat.context_window(), Some(4096));
        let mut chosen = Conversation::new(Some("mine".to_string()), None);
        chosen.apply(NetEvent::Models(Ok(vec![info("a", true, None)])));
        assert_eq!(chosen.model.as_deref(), Some("mine"));
        assert_eq!(chosen.models.len(), 1);
        // The chosen model is not in the list: nothing is known about it.
        assert!(!chosen.live_stats() && chosen.context_window().is_none());
        let mut offline = Conversation::new(None, None);
        offline.apply(NetEvent::Models(Err("cannot reach x".to_string())));
        assert_eq!(offline.offline.as_deref(), Some("cannot reach x"));
        assert_eq!(
            offline.items,
            [Item::Notice {
                text: "cannot reach x".to_string(),
                error: true
            }]
        );
    }

    #[test]
    fn counts_and_durations_print_compactly() {
        assert_eq!(compact_count(0), "0");
        assert_eq!(compact_count(950), "950");
        assert_eq!(compact_count(1_000), "1K");
        assert_eq!(compact_count(12_340), "12.3K");
        assert_eq!(compact_count(1_200_000), "1.2M");
        assert_eq!(seconds(1_449), "1.4 s");
        assert_eq!(seconds(0), "0.0 s");
    }

    #[test]
    fn speeds_are_live_while_the_reply_streams() {
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("hi", &[]);
        let progress = |processed, time_ms| {
            Delta::Progress(Progress {
                total: 4000,
                cache: 1000,
                processed,
                time_ms,
            })
        };
        // Prompt processing: 1,500 new tokens in 5,000 ms.
        chat.apply(delta(turn, 5000, progress(2500, 5000)));
        let reply = chat.active_reply().unwrap();
        assert_eq!(reply.prompt_total(), Some(4000));
        assert_eq!(
            reply.prompt_speed(),
            Some(Rate {
                per_second: 300.0,
                estimated: false
            })
        );
        assert!(reply.server_processed_prompt());
        assert_eq!(reply.speed(), None);
        assert_eq!(reply.generated(), None);
        // No server timings: the text pieces give an estimate. Three pieces, the first at
        // 10,000 ms and the newest at 10,100 ms: two intervals in 100 ms.
        chat.apply(delta(turn, 10_000, Delta::Reasoning("a".to_string())));
        assert_eq!(chat.active_reply().unwrap().speed(), None);
        chat.apply(delta(turn, 10_050, Delta::Reasoning("b".to_string())));
        chat.apply(delta(turn, 10_100, Delta::Text("c".to_string())));
        let reply = chat.active_reply().unwrap();
        assert_eq!(
            reply.speed(),
            Some(Rate {
                per_second: 20.0,
                estimated: true
            })
        );
        assert_eq!(reply.speed().unwrap().label(), "~20.0 tok/s");
        assert_eq!(reply.generated(), Some((3, true)));
        // Server timings replace the estimate at once.
        chat.apply(delta(
            turn,
            10_150,
            Delta::Timings(Timings {
                prompt_tokens: 3000,
                prompt_speed: 310.5,
                predicted_tokens: 4,
                speed: 26.0,
                draft: None,
            }),
        ));
        let reply = chat.active_reply().unwrap();
        assert_eq!(reply.speed().unwrap().label(), "26.0 tok/s");
        assert_eq!(reply.generated(), Some((4, false)));
        // The progress report still describes the prompt (3,000 of 4,000 were new).
        chat.apply(delta(turn, 10_150, progress(4000, 9600)));
        assert_eq!(
            chat.active_reply().unwrap().prompt_speed().unwrap().label(),
            "312.5 tok/s"
        );
    }

    #[test]
    fn a_server_that_reports_the_prompt_as_cached_gets_a_wait_based_estimate() {
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let cached = |total, time_ms| {
            Delta::Progress(Progress {
                total,
                cache: total - 1,
                processed: total,
                time_ms,
            })
        };
        // First turn: 5,300 prompt tokens, first stream event after 9,500 ms.
        let (turn, _) = chat.begin_turn("long prompt", &[]);
        chat.apply(delta(turn, 9500, cached(5300, 92)));
        let reply = chat.active_reply().unwrap();
        assert!(!reply.server_processed_prompt());
        let speed = reply.prompt_speed().unwrap();
        assert!(speed.estimated);
        assert_eq!(speed.label(), "~557.9 tok/s");
        chat.apply(delta(turn, 9600, Delta::Text("ok".to_string())));
        chat.apply(delta(
            turn,
            9700,
            Delta::Usage {
                prompt_tokens: 5300,
                completion_tokens: 100,
            },
        ));
        chat.apply(NetEvent::Ended {
            turn,
            millis: 9700,
            end: TurnEnd::Complete,
        });
        // Second turn: the conversation held 5,400 tokens; 5,450 arrive, so 50 are new.
        let (turn, _) = chat.begin_turn("short follow-up", &[]);
        let reply = chat.active_reply().unwrap();
        // The first request held 11 characters for 5,300 tokens; this one adds the answer
        // and the follow-up: 2 + 15 characters.
        assert_eq!(
            (reply.prior_prompt, reply.sent_chars, reply.fresh_chars),
            (5300, 28, 17)
        );
        // While nothing has come back: the estimate from the new characters over the wait.
        let ratio = chat.chars_per_token();
        assert!((ratio - 1.0).abs() < 1e-9, "{ratio}");
        let (tokens, speed) = reply.prompt_live(200, 3.6).unwrap();
        assert_eq!((tokens, speed.label().as_str()), (5, "~25.0 tok/s"));
        assert_eq!(reply.prompt_live(50, 3.6), None);
        chat.apply(delta(turn, 250, cached(5450, 40)));
        // The server told the total: 150 tokens are new, and they took 250 ms.
        let reply = chat.active_reply().unwrap();
        assert_eq!(reply.prompt_fresh(), Some(150));
        assert_eq!(reply.prompt_speed().unwrap().label(), "~600.0 tok/s");
        assert_eq!(reply.prompt_live(300, 3.6), None);
    }

    #[test]
    fn a_tool_step_starts_the_measurements_over_and_stages_the_thoughts() {
        let mut chat = Conversation::new(Some("m".to_string()), None);
        let (turn, _) = chat.begin_turn("read it", &[]);
        chat.apply(delta(
            turn,
            100,
            Delta::Reasoning("I should read".to_string()),
        ));
        let call = ToolCall {
            view: ToolTranscriptPart {
                detail_lines: Vec::new(),
                error: None,
                output: None,
                result_display: None,
                status: ToolPartStatus::Pending,
                title: Some("Read a.txt".to_string()),
                tool_call_id: "c1".to_string(),
                tool_name: "Read".to_string(),
            },
            input: json!({"file_path": "/w/a.txt"}),
            result: None,
        };
        chat.apply(NetEvent::Part {
            turn,
            change: PartChange::ToolCall(Box::new(call)),
        });
        chat.apply(delta(
            turn,
            900,
            Delta::Usage {
                prompt_tokens: 1000,
                completion_tokens: 30,
            },
        ));
        chat.apply(NetEvent::Part {
            turn,
            change: PartChange::ToolUpdate {
                tool_call_id: "c1".to_string(),
                patch: Box::new(ToolPartPatch {
                    status: Some(ToolPartStatus::Completed),
                    ..ToolPartPatch::default()
                }),
                result: Some(ModelToolResult {
                    content: "1\thello".to_string(),
                    is_error: false,
                }),
            },
        });
        let sent_before = chat.active_reply().unwrap().sent_chars;
        chat.apply(NetEvent::StepStarted {
            turn,
            sent_chars: sent_before + 60,
        });
        let reply = chat.active_reply().unwrap();
        assert_eq!((reply.prior_prompt, reply.fresh_chars), (1030, 60));
        assert_eq!((reply.first_ms, reply.prompt_tokens), (None, None));
        chat.apply(delta(
            turn,
            50,
            Delta::Reasoning("it says hello".to_string()),
        ));
        chat.apply(delta(turn, 80, Delta::Text("It says hello.".to_string())));
        let reply = chat.active_reply().unwrap();
        let kinds: Vec<&str> = reply
            .parts
            .parts
            .iter()
            .map(|part| match part.kind {
                PartKind::Thought(_) => "thought",
                PartKind::Tool(_) => "tool",
                PartKind::Text(_) => "text",
                PartKind::Continuation(_) => "continuation",
                PartKind::Reminder(_) => "reminder",
                PartKind::FollowUp(_) => "follow-up",
                PartKind::Compaction(_) => "compaction",
            })
            .collect();
        assert_eq!(kinds, ["thought", "tool", "thought", "text"]);
        assert_eq!(reply.first_ms, Some(50));
    }
}
