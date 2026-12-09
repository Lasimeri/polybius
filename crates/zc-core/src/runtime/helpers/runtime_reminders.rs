//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/runtime-reminders.ts`: the system
//! reminders the turn loop adds to a request: plan mode (full, sparse, the subagent form, the
//! exit notice), the TodoWrite reminder, the date change and the output style.
//!
//! Differences: the runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts)
//! is not ported yet, so the rules read a [`ReminderHistoryEntry`]: what they look at of an
//! entry (attachment or message, its role, its metadata source, the names of its tool calls).
//! `runtimeMetadataForSyntheticUserMessageSource` builds agent/message_history.rs's
//! `RuntimeMessageMetadata` (added by lane t5, ninth run; tested through
//! methods/synthetic_notice_metadata.rs).

use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{SessionTaskType, SyntheticUserMessageSource};
use zc_contracts::tools::ask_user_question::ASK_USER_QUESTION_TOOL_NAME;
use zc_contracts::tools::plan_mode::EXIT_PLAN_MODE_TOOL_NAME;
use zc_contracts::tools::todo::TodoItem;

use crate::agent::message_history::{
    RuntimeMessageMetadata, legacy_synthetic_runtime_metadata, system_reminder_runtime_metadata,
    todo_reminder_runtime_metadata,
};
use crate::context::types::OutputStylePromptConfig;
use crate::system_reminder::source::SystemReminderSource;

/// How often the plan mode reminder is attached (`RUNTIME_MODE_REMINDER_CONFIG`): again after
/// this many real user turns, and in full every this many attachments.
pub const RUNTIME_MODE_REMINDER_TURNS_BETWEEN_ATTACHMENTS: usize = 5;
/// See [`RUNTIME_MODE_REMINDER_TURNS_BETWEEN_ATTACHMENTS`].
pub const RUNTIME_MODE_REMINDER_FULL_REMINDER_EVERY_N_ATTACHMENTS: usize = 5;

/// When the TodoWrite reminder is attached (`TODO_REMINDER_CONFIG`): after this many assistant
/// messages without a TodoWrite call
pub const TODO_REMINDER_TURNS_SINCE_WRITE: usize = 10;
/// and this many since the last reminder.
pub const TODO_REMINDER_TURNS_BETWEEN_REMINDERS: usize = 10;

/// The role of a history message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderHistoryRole {
    /// A user message.
    User,
    /// An assistant message.
    Assistant,
    /// A tool result.
    Tool,
    /// A system message.
    System,
}

/// What the reminder rules read of one entry of the runtime's message history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderHistoryEntry {
    /// A system reminder attachment (`kind: "attachment"`), by its metadata source
    /// (`runtime_mode`, `plan_mode_exit`, `todo_reminder`, ...).
    Attachment {
        /// The metadata source.
        source: String,
    },
    /// A message.
    Message {
        /// Its role.
        role: ReminderHistoryRole,
        /// Its metadata source (`real_user` for what the user typed).
        source: Option<String>,
        /// The names of its tool calls (assistant messages).
        tool_call_names: Vec<String>,
    },
}

impl ReminderHistoryEntry {
    /// A system reminder attachment of `source`.
    pub fn attachment(source: &str) -> ReminderHistoryEntry {
        ReminderHistoryEntry::Attachment {
            source: source.to_string(),
        }
    }

    /// What the user typed (`realUserRuntimeMetadata`).
    pub fn real_user() -> ReminderHistoryEntry {
        ReminderHistoryEntry::Message {
            role: ReminderHistoryRole::User,
            source: Some("real_user".to_string()),
            tool_call_names: Vec::new(),
        }
    }

    /// An assistant message with calls of `tool_call_names`.
    pub fn assistant(tool_call_names: Vec<String>) -> ReminderHistoryEntry {
        ReminderHistoryEntry::Message {
            role: ReminderHistoryRole::Assistant,
            source: None,
            tool_call_names,
        }
    }

    /// A tool result.
    pub fn tool_result() -> ReminderHistoryEntry {
        ReminderHistoryEntry::Message {
            role: ReminderHistoryRole::Tool,
            source: None,
            tool_call_names: Vec::new(),
        }
    }

    fn source(&self) -> Option<&str> {
        match self {
            ReminderHistoryEntry::Attachment { source } => Some(source),
            ReminderHistoryEntry::Message { source, .. } => source.as_deref(),
        }
    }
}

const PLAN_RESEARCH_AGENT_COUNT: usize = 3;
/// `EXPLORE_AGENT_TYPE` (subagent/explore.ts).
const EXPLORE_AGENT_TYPE: &str = "Explore";

fn build_plan_workflow() -> String {
    let explore = EXPLORE_AGENT_TYPE;
    let count = PLAN_RESEARCH_AGENT_COUNT;
    let ask = ASK_USER_QUESTION_TOOL_NAME;
    let exit = EXIT_PLAN_MODE_TOOL_NAME;
    format!(
        "## Plan Workflow

### Phase 1: Initial Understanding
Goal: Gain a comprehensive understanding of the user's request by reading through code and asking them questions. Critical: In this phase you should only use the {explore} subagent type.

1. Focus on understanding the user's request and the code associated with their request. Actively search for existing functions, utilities, and patterns that can be reused \u{2014} avoid proposing new code when suitable implementations already exist.

2. **Launch up to {count} {explore} agents IN PARALLEL** (single message, multiple tool calls) to efficiently explore the codebase.
   - Use 1 agent when the task is isolated to known files, the user provided specific file paths, or you're making a small targeted change.
   - Use multiple agents when: the scope is uncertain, multiple areas of the codebase are involved, or you need to understand existing patterns before planning.
   - Quality over quantity - {count} agents maximum, but you should try to use the minimum number of agents necessary (usually just 1)
   - If using multiple agents: Provide each agent with a specific search focus or area to explore. Example: One agent searches for existing implementations, another explores related components, a third investigating testing patterns

### Phase 2: Design
Goal: Design an implementation approach.

**Guidelines:**
- Use the context gathered in Phase 1, including relevant files and code paths.
- Account for the user's requirements and constraints.
- Produce a concrete implementation plan that is detailed enough to execute.
- Consider useful perspectives for the task type:
  - New feature: simplicity vs performance vs maintainability
  - Bug fix: root cause vs workaround vs prevention
  - Refactoring: minimal change vs clean architecture

### Phase 3: Review
Goal: Review the plan(s) from Phase 2 and ensure alignment with the user's intentions.
1. Read the critical files to deepen your understanding
2. Ensure that the plans align with the user's original request
3. Use {ask} to clarify any remaining questions with the user

### Phase 4: Call {exit}
At the very end of your turn, once you have asked the user questions and are happy with your final plan - you should always call {exit} to indicate to the user that you are done planning.
This is critical - your turn should only end with either using the {ask} tool OR calling {exit}. Do not stop unless it's for these 2 reasons

**Important:** Use {ask} ONLY to clarify requirements or choose between approaches. Use {exit} to request plan approval. Do NOT ask about plan approval in any other way - no text questions, no AskUserQuestion. Phrases like \"Is this plan okay?\", \"Should I proceed?\", \"How does this plan look?\", \"Any changes before we start?\", or similar MUST use {exit}.

NOTE: At any point in time through this workflow you should feel free to ask the user questions or clarifications using the {ask} tool. Don't make large assumptions about user intent. The goal is to present a well researched plan to the user, and tie any loose ends before implementation begins."
    )
}

const PLAN_MODE_ACTIVE: &str = "Plan mode is active. The user indicated that they do not want you to execute yet -- you MUST NOT make any edits, run any non-readonly tools (including changing configs or making commits), or otherwise make any changes to the system. This supercedes any other instructions you have received.";

/// `PLAN_MODE_FULL_REMINDER`.
fn plan_mode_full_reminder() -> [String; 2] {
    [PLAN_MODE_ACTIVE.to_string(), build_plan_workflow()]
}

/// `PLAN_MODE_SPARSE_REMINDER`.
fn plan_mode_sparse_reminder() -> [String; 1] {
    let ask = ASK_USER_QUESTION_TOOL_NAME;
    let exit = EXIT_PLAN_MODE_TOOL_NAME;
    [format!(
        "Plan mode still active (see full instructions earlier in conversation). Read-only. Follow 4-phase workflow. End turns with {ask} (for clarifications) or {exit} (for plan approval). Never ask about plan approval via text or AskUserQuestion."
    )]
}

/// The plan reminder of a subagent: the read-only rule without the main session's workflow.
fn build_subagent_plan_mode_reminder(ask_user_question_available: bool) -> String {
    let mut parts = vec![
        PLAN_MODE_ACTIVE.to_string(),
        "Only take read-only actions, and answer the delegated query comprehensively.".to_string(),
    ];
    if ask_user_question_available {
        parts.push(format!(
            "If you need clarification, use the {ASK_USER_QUESTION_TOOL_NAME} tool and ask all of your clarifying questions before proceeding."
        ));
    }
    parts.join("\n\n")
}

const PLAN_MODE_EXIT_REMINDER: [&str; 3] = [
    "## Exited Plan Mode",
    "",
    "You have exited plan mode. You can now make edits, run tools, and take actions.",
];

/// The turn counts of the TodoWrite reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TodoReminderTurnCounts {
    /// Assistant messages since the last TodoWrite call (all of them when there was none).
    pub turns_since_last_todo_write: usize,
    /// Assistant messages since the last TodoWrite reminder (all of them when there was none).
    pub turns_since_last_reminder: usize,
}

/// The reminder that the date changed during the session.
pub fn build_date_change_reminder_body(_previous_date: &str, current_date: &str) -> String {
    format!(
        "The date has changed. Today's date is now {current_date}. DO NOT mention this to the user explicitly because they are already aware."
    )
}

/// Counts assistant messages back from the newest entry to the last TodoWrite call and the last
/// TodoWrite reminder.
pub fn get_todo_reminder_turn_counts(entries: &[ReminderHistoryEntry]) -> TodoReminderTurnCounts {
    let mut assistant_turns_after_current_entry = 0usize;
    let mut turns_since_last_todo_write: Option<usize> = None;
    let mut turns_since_last_reminder: Option<usize> = None;
    for entry in entries.iter().rev() {
        if turns_since_last_reminder.is_none() && entry.source() == Some("todo_reminder") {
            turns_since_last_reminder = Some(assistant_turns_after_current_entry);
        }
        if turns_since_last_todo_write.is_some() && turns_since_last_reminder.is_some() {
            break;
        }
        let ReminderHistoryEntry::Message {
            role,
            tool_call_names,
            ..
        } = entry
        else {
            continue;
        };
        if *role != ReminderHistoryRole::Assistant {
            continue;
        }
        if turns_since_last_todo_write.is_none()
            && tool_call_names.iter().any(|name| name == "TodoWrite")
        {
            turns_since_last_todo_write = Some(assistant_turns_after_current_entry);
        }
        assistant_turns_after_current_entry += 1;
        if turns_since_last_todo_write.is_some() && turns_since_last_reminder.is_some() {
            break;
        }
    }
    TodoReminderTurnCounts {
        turns_since_last_reminder: turns_since_last_reminder
            .unwrap_or(assistant_turns_after_current_entry),
        turns_since_last_todo_write: turns_since_last_todo_write
            .unwrap_or(assistant_turns_after_current_entry),
    }
}

/// Whether the TodoWrite reminder is due.
pub fn should_build_todo_reminder(entries: &[ReminderHistoryEntry]) -> bool {
    let counts = get_todo_reminder_turn_counts(entries);
    counts.turns_since_last_todo_write >= TODO_REMINDER_TURNS_SINCE_WRITE
        && counts.turns_since_last_reminder >= TODO_REMINDER_TURNS_BETWEEN_REMINDERS
}

/// The TodoWrite reminder, with the current list when there is one.
pub fn build_todo_reminder_body(todos: &[TodoItem]) -> String {
    let mut lines = vec![
        "The TodoWrite tool hasn't been used recently. If you're working on tasks that would benefit from tracking progress, consider using the TodoWrite tool to track progress. Also consider cleaning up the todo list if has become stale and no longer matches what you are working on. Only use it if it's relevant to the current work. This is just a gentle reminder - ignore if not applicable.".to_string(),
    ];
    if !todos.is_empty() {
        let current_todos = format!("[{}]", format_todo_list_for_reminder(todos).join("\n"));
        lines.push(String::new());
        lines.push("Here are the existing contents of your todo list:".to_string());
        lines.push(String::new());
        lines.push(current_todos);
    }
    lines.join("\n")
}

/// What [`build_runtime_mode_reminder_body_for_task`] reads of the session.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeModeReminderTaskInput<'a> {
    /// The collaboration mode.
    pub mode: CollaborationMode,
    /// Plan mode is on.
    pub plan_enabled: bool,
    /// The session's task type.
    pub task_type: Option<SessionTaskType>,
    /// The names of the tools of this turn.
    pub tools: &'a [String],
}

/// The plan reminder for the session's task type: a subagent child gets the short form (with
/// the AskUserQuestion sentence when it sees that tool).
pub fn build_runtime_mode_reminder_body_for_task(
    entries: &[ReminderHistoryEntry],
    input: RuntimeModeReminderTaskInput<'_>,
) -> Option<String> {
    let subagent = (input.task_type == Some(SessionTaskType::SubagentChild)).then(|| {
        input
            .tools
            .iter()
            .any(|tool| tool == ASK_USER_QUESTION_TOOL_NAME)
    });
    build_runtime_mode_reminder_body(entries, input.mode, Some(input.plan_enabled), subagent)
}

/// The plan reminder due before the next request, if any: none outside plan mode, none while
/// one was attached within the last [`RUNTIME_MODE_REMINDER_TURNS_BETWEEN_ATTACHMENTS`] real
/// user turns; otherwise the full text every
/// [`RUNTIME_MODE_REMINDER_FULL_REMINDER_EVERY_N_ATTACHMENTS`]th time (the first included) and
/// the sparse one in between. `plan_enabled` defaults to `mode == plan`; `subagent` carries
/// whether the subagent sees AskUserQuestion.
pub fn build_runtime_mode_reminder_body(
    entries: &[ReminderHistoryEntry],
    mode: CollaborationMode,
    plan_enabled: Option<bool>,
    subagent: Option<bool>,
) -> Option<String> {
    if !plan_enabled.unwrap_or(mode == CollaborationMode::Plan) {
        return None;
    }
    let (found_runtime_mode_reminder, human_turns_since_reminder) =
        get_runtime_mode_reminder_turn_count(entries);
    if found_runtime_mode_reminder
        && human_turns_since_reminder < RUNTIME_MODE_REMINDER_TURNS_BETWEEN_ATTACHMENTS
    {
        return None;
    }
    if let Some(ask_user_question_available) = subagent {
        return Some(build_subagent_plan_mode_reminder(
            ask_user_question_available,
        ));
    }
    let next_reminder_count = count_runtime_mode_reminders(entries) + 1;
    if next_reminder_count % RUNTIME_MODE_REMINDER_FULL_REMINDER_EVERY_N_ATTACHMENTS == 1 {
        Some(plan_mode_full_reminder().join("\n"))
    } else {
        Some(plan_mode_sparse_reminder().join("\n"))
    }
}

/// The notice that plan mode ended.
pub fn build_plan_mode_exit_reminder_body() -> String {
    PLAN_MODE_EXIT_REMINDER.join("\n")
}

/// The reminder that an output style is active (none without a style or with an empty prompt).
pub fn build_runtime_output_style_reminder_body(
    output_style: Option<&OutputStylePromptConfig>,
) -> Option<String> {
    let style = output_style?;
    if style
        .prompt
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return None;
    }
    Some(format!(
        "{} output style is active. Remember to follow the specific guidelines for this style.",
        style.name
    ))
}

fn format_todo_list_for_reminder(todos: &[TodoItem]) -> Vec<String> {
    todos
        .iter()
        .enumerate()
        .map(|(index, todo)| format!("{}. [{}] {}", index + 1, todo.status.as_str(), todo.content))
        .collect()
}

/// Whether a plan reminder is in the history, and how many real user turns came after it.
fn get_runtime_mode_reminder_turn_count(entries: &[ReminderHistoryEntry]) -> (bool, usize) {
    let mut human_turns_since_reminder = 0usize;
    for entry in entries.iter().rev() {
        if entry.source() == Some("runtime_mode") {
            return (true, human_turns_since_reminder);
        }
        if let ReminderHistoryEntry::Message {
            role: ReminderHistoryRole::User,
            source: Some(source),
            ..
        } = entry
            && source == "real_user"
        {
            human_turns_since_reminder += 1;
        }
    }
    (false, human_turns_since_reminder)
}

fn count_runtime_mode_reminders(entries: &[ReminderHistoryEntry]) -> usize {
    entries
        .iter()
        .filter(|entry| entry.source() == Some("runtime_mode"))
        .count()
}

/// `runtimeMetadataForSyntheticUserMessageSource(source)`: the runtime history metadata of a
/// synthetic user message (added in the ninth run of lane t5 beside the screen's code; the
/// builders are agent/message_history.rs's).
pub fn runtime_metadata_for_synthetic_user_message_source(
    source: SyntheticUserMessageSource,
) -> RuntimeMessageMetadata {
    match source {
        SyntheticUserMessageSource::BackgroundTask
        | SyntheticUserMessageSource::SubagentMessage
        | SyntheticUserMessageSource::SharedContext => legacy_synthetic_runtime_metadata(),
        SyntheticUserMessageSource::Subagent => {
            system_reminder_runtime_metadata(SystemReminderSource::QueuedSystemNotification)
        }
        SyntheticUserMessageSource::TodoReminder => todo_reminder_runtime_metadata(),
        SyntheticUserMessageSource::GoalStateChange => {
            system_reminder_runtime_metadata(SystemReminderSource::GoalStateChange)
        }
        SyntheticUserMessageSource::AgentListingDelta => {
            system_reminder_runtime_metadata(SystemReminderSource::AgentListingDelta)
        }
        SyntheticUserMessageSource::PluginReference => {
            system_reminder_runtime_metadata(SystemReminderSource::PluginReference)
        }
        SyntheticUserMessageSource::SelectionSideChat => {
            system_reminder_runtime_metadata(SystemReminderSource::SelectionSideChat)
        }
        SyntheticUserMessageSource::BotTopicContext => {
            system_reminder_runtime_metadata(SystemReminderSource::BotTopicContext)
        }
        SyntheticUserMessageSource::GoalContinuation => {
            system_reminder_runtime_metadata(SystemReminderSource::TargetContinuation)
        }
        SyntheticUserMessageSource::Fork
        | SyntheticUserMessageSource::Rewind
        | SyntheticUserMessageSource::WorkflowLaunch => {
            system_reminder_runtime_metadata(SystemReminderSource::RewindNotice)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::tools::todo::{TodoPriority, TodoStatus};

    /// FNV-1a (32 bits) over the UTF-16 code units, as lanes/t3/block_a_probe.ts prints it.
    fn fnv(text: &str) -> (usize, u32) {
        let units: Vec<u16> = text.encode_utf16().collect();
        let hash = units.iter().fold(0x811c_9dc5u32, |hash, unit| {
            (hash ^ u32::from(*unit)).wrapping_mul(0x0100_0193)
        });
        (units.len(), hash)
    }

    /// The texts the original printed (block_a_probe.ts `reminder` lines: length and FNV-1a of
    /// the full reminder, the others whole).
    #[test]
    fn the_reminder_texts_are_the_originals() {
        let full = build_runtime_mode_reminder_body(
            &[ReminderHistoryEntry::real_user()],
            CollaborationMode::Build,
            Some(true),
            None,
        )
        .unwrap();
        assert_eq!(fnv(&full), FULL_REMINDER_FNV);
        assert_eq!(
            build_plan_mode_exit_reminder_body(),
            "## Exited Plan Mode\n\nYou have exited plan mode. You can now make edits, run tools, and take actions."
        );
        assert_eq!(
            plan_mode_sparse_reminder()[0],
            "Plan mode still active (see full instructions earlier in conversation). Read-only. Follow 4-phase workflow. End turns with AskUserQuestion (for clarifications) or ExitPlanMode (for plan approval). Never ask about plan approval via text or AskUserQuestion."
        );
        assert_eq!(
            build_runtime_mode_reminder_body(
                &[ReminderHistoryEntry::real_user()],
                CollaborationMode::Build,
                Some(false),
                None
            ),
            None
        );
        assert_eq!(
            build_runtime_mode_reminder_body(
                &[ReminderHistoryEntry::real_user()],
                CollaborationMode::Plan,
                None,
                None
            ),
            Some(full)
        );
    }

    /// Twelve turns of two steps in plan mode: a full reminder at the first, sparse ones at the
    /// sixth and eleventh (block_a_probe.ts `reminder schedule`).
    #[test]
    fn the_plan_reminder_comes_every_five_user_turns() {
        let mut entries = Vec::new();
        let mut fired = Vec::new();
        for turn in 1..=12 {
            entries.push(ReminderHistoryEntry::real_user());
            for step in 0..2 {
                if let Some(body) = build_runtime_mode_reminder_body(
                    &entries,
                    CollaborationMode::Build,
                    Some(true),
                    None,
                ) {
                    let kind = if body.starts_with("Plan mode is active.") {
                        "full"
                    } else {
                        "sparse"
                    };
                    fired.push(format!("t{turn}s{step}:{kind}"));
                    entries.push(ReminderHistoryEntry::attachment("runtime_mode"));
                }
                entries.push(ReminderHistoryEntry::assistant(Vec::new()));
            }
        }
        assert_eq!(fired, ["t1s0:full", "t6s0:sparse", "t11s0:sparse"]);
    }

    /// The TodoWrite reminder's schedule and text (block_a_probe.ts `todo reminder` lines).
    #[test]
    fn the_todo_reminder_is_the_originals() {
        let mut entries = vec![ReminderHistoryEntry::real_user()];
        let mut fired = Vec::new();
        for step in 1..=25 {
            if should_build_todo_reminder(&entries) {
                fired.push(step);
                entries.push(ReminderHistoryEntry::attachment("todo_reminder"));
            }
            let calls = if step == 3 {
                vec!["TodoWrite".to_string()]
            } else {
                Vec::new()
            };
            entries.push(ReminderHistoryEntry::assistant(calls));
        }
        assert_eq!(fired, TODO_REMINDER_SCHEDULE);
        let todos = [TodoItem {
            content: "ship".to_string(),
            status: TodoStatus::InProgress,
            priority: TodoPriority::High,
        }];
        assert_eq!(build_todo_reminder_body(&todos), TODO_REMINDER_WITH_LIST);
    }

    const FULL_REMINDER_FNV: (usize, u32) = (3437, 652_840_625);
    const TODO_REMINDER_SCHEDULE: [usize; 2] = [14, 24];
    const TODO_REMINDER_WITH_LIST: &str = "The TodoWrite tool hasn't been used recently. If you're working on tasks that would benefit from tracking progress, consider using the TodoWrite tool to track progress. Also consider cleaning up the todo list if has become stale and no longer matches what you are working on. Only use it if it's relevant to the current work. This is just a gentle reminder - ignore if not applicable.\n\nHere are the existing contents of your todo list:\n\n[1. [in_progress] ship]";

    #[test]
    fn the_todo_reminder_without_a_list_is_the_originals() {
        assert_eq!(fnv(&build_todo_reminder_body(&[])), (384, 3_294_331_522));
    }
}
