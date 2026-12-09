//! Port of `apps/zcode-cli/packages/core/src/system-reminder/source.ts`: the sources of a system
//! reminder (request prefix, persisted, per request), the descriptor of each (delivery channel,
//! lifecycle, meta flag, provider visibility, evidence label), the mid-conversation membership,
//! the wrapper of a reminder (`wrapSystemReminder`, `wrapSystemReminderForSource`) and the
//! sanitizer of its body (`sanitizeSystemReminderBody`), which neutralizes a nested
//! `<system-reminder` or `</system-reminder` tag (any case, followed by a word boundary) by writing
//! its `<` as `&lt;`.
//!
//! Differences from the original:
//! - `SystemReminderPrefixSource`, `SystemReminderPersistedSource` and
//!   `SystemReminderPerRequestSource` are aliases of [`SystemReminderSource`]: Rust has no subset
//!   types of a literal union; the three source arrays name the members of each.
//! - The sets of the original (`SYSTEM_REMINDER_TRAILING_NEWLINE_SOURCES`,
//!   `NON_MID_CONVERSATION_SYSTEM_SOURCES`, `MID_CONVERSATION_SYSTEM_SOURCES`) are 32-bit sets
//!   over the source discriminants, built at compile time from the same member lists; the
//!   descriptor record is the original's table in its order plus a compile-time index by source
//!   that a constant assertion proves total (the original's `Record` type proves the same).
//! - `body: string | readonly string[]`: the functions take the text; a caller with lines joins
//!   them with `"\n"` first, which is what the original does itself.
//! - A thrown `Error` is an `Err` with the same text. The two tag patterns are one scanner
//!   (`nested_tag_starts`).
//!
//! Every expected value in the tests is pinned by lanes/t3/message_texts_probe.ts and
//! lanes/t8/step1_probe.ts.

use serde::{Deserialize, Serialize};

/// `SystemReminderDeliveryChannel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SystemReminderDeliveryChannel {
    /// `"request_prefix"`
    #[serde(rename = "request_prefix")]
    RequestPrefix,
    /// `"current_turn"`
    #[serde(rename = "current_turn")]
    CurrentTurn,
    /// `"tool_result"`
    #[serde(rename = "tool_result")]
    ToolResult,
    /// `"history_continuity"`
    #[serde(rename = "history_continuity")]
    HistoryContinuity,
    /// `"mid_turn_event"`
    #[serde(rename = "mid_turn_event")]
    MidTurnEvent,
    /// `"real_user"`
    #[serde(rename = "real_user")]
    RealUser,
}

/// `SystemReminderLifecycle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SystemReminderLifecycle {
    /// `"request_prefix"`
    #[serde(rename = "request_prefix")]
    RequestPrefix,
    /// `"per_current_turn"`
    #[serde(rename = "per_current_turn")]
    PerCurrentTurn,
    /// `"runtime_local"`
    #[serde(rename = "runtime_local")]
    RuntimeLocal,
    /// `"tool_result"`
    #[serde(rename = "tool_result")]
    ToolResult,
    /// `"resume_history"`
    #[serde(rename = "resume_history")]
    ResumeHistory,
    /// `"mid_turn_event"`
    #[serde(rename = "mid_turn_event")]
    MidTurnEvent,
    /// `"real_user"`
    #[serde(rename = "real_user")]
    RealUser,
}

/// `SystemReminderProviderVisibility`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SystemReminderProviderVisibility {
    /// `"provider_visible"`
    #[serde(rename = "provider_visible")]
    ProviderVisible,
    /// `"provider_hidden"`
    #[serde(rename = "provider_hidden")]
    ProviderHidden,
}

/// `SYSTEM_REMINDER_PREFIX_SOURCES`.
pub const SYSTEM_REMINDER_PREFIX_SOURCES: [SystemReminderSource; 2] = [
    SystemReminderSource::ContextPrefix,
    SystemReminderSource::SkillsListing,
];

/// `SYSTEM_REMINDER_PERSISTED_SOURCES`.
pub const SYSTEM_REMINDER_PERSISTED_SOURCES: [SystemReminderSource; 18] = [
    SystemReminderSource::ToolSearchAnnouncement,
    SystemReminderSource::AgentListingDelta,
    SystemReminderSource::TodoReminder,
    SystemReminderSource::TaskStatus,
    SystemReminderSource::ToolResultWarning,
    SystemReminderSource::ResumeReferencedSessionContext,
    SystemReminderSource::PlanFileReference,
    SystemReminderSource::ResumeGoalState,
    SystemReminderSource::GoalStateChange,
    SystemReminderSource::PluginReference,
    SystemReminderSource::BotTopicContext,
    SystemReminderSource::TargetContinuation,
    SystemReminderSource::GoalCompletionVerification,
    SystemReminderSource::RewindNotice,
    SystemReminderSource::ConversationFork,
    SystemReminderSource::SelectionSideChat,
    SystemReminderSource::QueuedSystemNotification,
    SystemReminderSource::ShellEnvironmentChange,
];

/// `SYSTEM_REMINDER_PER_REQUEST_SOURCES`.
pub const SYSTEM_REMINDER_PER_REQUEST_SOURCES: [SystemReminderSource; 12] = [
    SystemReminderSource::IncomingMessage,
    SystemReminderSource::HookContext,
    SystemReminderSource::MemoryUpdate,
    SystemReminderSource::RelevantMemory,
    SystemReminderSource::RuntimeMode,
    SystemReminderSource::PlanModeExit,
    SystemReminderSource::OutputStyle,
    SystemReminderSource::DateChange,
    SystemReminderSource::ReferencedSessionContext,
    SystemReminderSource::ModelAnomaly,
    SystemReminderSource::PromptAttachment,
    SystemReminderSource::Diagnostics,
];

/// `SystemReminderPrefixSource`: a member of [`SYSTEM_REMINDER_PREFIX_SOURCES`].
pub type SystemReminderPrefixSource = SystemReminderSource;

/// `SystemReminderPersistedSource`: a member of [`SYSTEM_REMINDER_PERSISTED_SOURCES`].
pub type SystemReminderPersistedSource = SystemReminderSource;

/// `SystemReminderPerRequestSource`: a member of [`SYSTEM_REMINDER_PER_REQUEST_SOURCES`].
pub type SystemReminderPerRequestSource = SystemReminderSource;

/// `SystemReminderSource`: the union of the prefix, persisted and per-request sources. The
/// discriminant of a variant is its index in [`SYSTEM_REMINDER_SOURCES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum SystemReminderSource {
    /// `"context_prefix"`
    #[serde(rename = "context_prefix")]
    ContextPrefix,
    /// `"skills_listing"`
    #[serde(rename = "skills_listing")]
    SkillsListing,
    /// `"tool_search_announcement"`
    #[serde(rename = "tool_search_announcement")]
    ToolSearchAnnouncement,
    /// `"agent_listing_delta"`
    #[serde(rename = "agent_listing_delta")]
    AgentListingDelta,
    /// `"todo_reminder"`
    #[serde(rename = "todo_reminder")]
    TodoReminder,
    /// `"task_status"`
    #[serde(rename = "task_status")]
    TaskStatus,
    /// `"tool_result_warning"`
    #[serde(rename = "tool_result_warning")]
    ToolResultWarning,
    /// `"resume_referenced_session_context"`
    #[serde(rename = "resume_referenced_session_context")]
    ResumeReferencedSessionContext,
    /// `"plan_file_reference"`
    #[serde(rename = "plan_file_reference")]
    PlanFileReference,
    /// `"resume_goal_state"`
    #[serde(rename = "resume_goal_state")]
    ResumeGoalState,
    /// `"goal_state_change"`
    #[serde(rename = "goal_state_change")]
    GoalStateChange,
    /// `"plugin_reference"`
    #[serde(rename = "plugin_reference")]
    PluginReference,
    /// `"bot_topic_context"`
    #[serde(rename = "bot_topic_context")]
    BotTopicContext,
    /// `"target_continuation"`
    #[serde(rename = "target_continuation")]
    TargetContinuation,
    /// `"goal_completion_verification"`
    #[serde(rename = "goal_completion_verification")]
    GoalCompletionVerification,
    /// `"rewind_notice"`
    #[serde(rename = "rewind_notice")]
    RewindNotice,
    /// `"conversation_fork"`
    #[serde(rename = "conversation_fork")]
    ConversationFork,
    /// `"selection_side_chat"`
    #[serde(rename = "selection_side_chat")]
    SelectionSideChat,
    /// `"queued_system_notification"`
    #[serde(rename = "queued_system_notification")]
    QueuedSystemNotification,
    /// `"shell_environment_change"`
    #[serde(rename = "shell_environment_change")]
    ShellEnvironmentChange,
    /// `"incoming_message"`
    #[serde(rename = "incoming_message")]
    IncomingMessage,
    /// `"hook_context"`
    #[serde(rename = "hook_context")]
    HookContext,
    /// `"memory_update"`
    #[serde(rename = "memory_update")]
    MemoryUpdate,
    /// `"relevant_memory"`
    #[serde(rename = "relevant_memory")]
    RelevantMemory,
    /// `"runtime_mode"`
    #[serde(rename = "runtime_mode")]
    RuntimeMode,
    /// `"plan_mode_exit"`
    #[serde(rename = "plan_mode_exit")]
    PlanModeExit,
    /// `"output_style"`
    #[serde(rename = "output_style")]
    OutputStyle,
    /// `"date_change"`
    #[serde(rename = "date_change")]
    DateChange,
    /// `"referenced_session_context"`
    #[serde(rename = "referenced_session_context")]
    ReferencedSessionContext,
    /// `"model_anomaly"`
    #[serde(rename = "model_anomaly")]
    ModelAnomaly,
    /// `"prompt_attachment"`
    #[serde(rename = "prompt_attachment")]
    PromptAttachment,
    /// `"diagnostics"`
    #[serde(rename = "diagnostics")]
    Diagnostics,
}

impl SystemReminderSource {
    /// The source's string, as the original's union member spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            SystemReminderSource::ContextPrefix => "context_prefix",
            SystemReminderSource::SkillsListing => "skills_listing",
            SystemReminderSource::ToolSearchAnnouncement => "tool_search_announcement",
            SystemReminderSource::AgentListingDelta => "agent_listing_delta",
            SystemReminderSource::TodoReminder => "todo_reminder",
            SystemReminderSource::TaskStatus => "task_status",
            SystemReminderSource::ToolResultWarning => "tool_result_warning",
            SystemReminderSource::ResumeReferencedSessionContext => {
                "resume_referenced_session_context"
            }
            SystemReminderSource::PlanFileReference => "plan_file_reference",
            SystemReminderSource::ResumeGoalState => "resume_goal_state",
            SystemReminderSource::GoalStateChange => "goal_state_change",
            SystemReminderSource::PluginReference => "plugin_reference",
            SystemReminderSource::BotTopicContext => "bot_topic_context",
            SystemReminderSource::TargetContinuation => "target_continuation",
            SystemReminderSource::GoalCompletionVerification => "goal_completion_verification",
            SystemReminderSource::RewindNotice => "rewind_notice",
            SystemReminderSource::ConversationFork => "conversation_fork",
            SystemReminderSource::SelectionSideChat => "selection_side_chat",
            SystemReminderSource::QueuedSystemNotification => "queued_system_notification",
            SystemReminderSource::ShellEnvironmentChange => "shell_environment_change",
            SystemReminderSource::IncomingMessage => "incoming_message",
            SystemReminderSource::HookContext => "hook_context",
            SystemReminderSource::MemoryUpdate => "memory_update",
            SystemReminderSource::RelevantMemory => "relevant_memory",
            SystemReminderSource::RuntimeMode => "runtime_mode",
            SystemReminderSource::PlanModeExit => "plan_mode_exit",
            SystemReminderSource::OutputStyle => "output_style",
            SystemReminderSource::DateChange => "date_change",
            SystemReminderSource::ReferencedSessionContext => "referenced_session_context",
            SystemReminderSource::ModelAnomaly => "model_anomaly",
            SystemReminderSource::PromptAttachment => "prompt_attachment",
            SystemReminderSource::Diagnostics => "diagnostics",
        }
    }
}

/// `SystemReminderSourceDescriptor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemReminderSourceDescriptor {
    /// `source`
    pub source: SystemReminderSource,
    /// `channel`
    pub channel: SystemReminderDeliveryChannel,
    /// `lifecycle`
    pub lifecycle: SystemReminderLifecycle,
    /// `isMeta`
    pub is_meta: bool,
    /// `providerVisibility`
    pub provider_visibility: SystemReminderProviderVisibility,
    /// `evidenceLabel`
    pub evidence_label: &'static str,
}

/// `DescriptorShape`: a descriptor without its source.
#[derive(Debug, Clone, Copy)]
struct DescriptorShape {
    channel: SystemReminderDeliveryChannel,
    lifecycle: SystemReminderLifecycle,
    is_meta: bool,
    provider_visibility: SystemReminderProviderVisibility,
    evidence_label: &'static str,
}

/// `wrapSystemReminder`'s refusal of an empty body.
pub const EMPTY_SYSTEM_REMINDER_BODY: &str = "System reminder body cannot be empty";

/// `wrapSystemReminder`'s refusal of a body with a nested tag.
pub const NESTED_SYSTEM_REMINDER_TAG: &str =
    "System reminder body must not include nested system-reminder tags";

/// The tag name both patterns of the original look for (`/<\/?system-reminder\b/i`).
const TAG: &[u8] = b"system-reminder";

/// A set of sources: bit `n` stands for the source with discriminant `n`.
type SourceSet = u32;

const _: () = assert!(
    SYSTEM_REMINDER_SOURCES.len() <= SourceSet::BITS as usize,
    "every source has a bit in a SourceSet"
);

/// The set of the sources in `list`, built at compile time.
const fn source_set(list: &[SystemReminderSource]) -> SourceSet {
    let mut set = 0;
    let mut index = 0;
    while index < list.len() {
        set |= 1 << (list[index] as u32);
        index += 1;
    }
    set
}

/// Whether `set` holds `source`.
const fn source_set_has(set: SourceSet, source: SystemReminderSource) -> bool {
    (set >> (source as u32)) & 1 == 1
}

/// `SYSTEM_REMINDER_TRAILING_NEWLINE_SOURCES`.
const SYSTEM_REMINDER_TRAILING_NEWLINE_SOURCES: SourceSet =
    source_set(&[SystemReminderSource::ContextPrefix]);

/// `NON_MID_CONVERSATION_SYSTEM_SOURCES`.
const NON_MID_CONVERSATION_SYSTEM_SOURCES: SourceSet = source_set(&[
    SystemReminderSource::ContextPrefix,
    SystemReminderSource::ResumeReferencedSessionContext,
    // A fork or side-chat boundary must stand before the new question; sent as a
    // mid-conversation system message it would move after the question and change the order of
    // the context.
    SystemReminderSource::ConversationFork,
    SystemReminderSource::SelectionSideChat,
    SystemReminderSource::PlanFileReference,
    SystemReminderSource::TargetContinuation,
    SystemReminderSource::ToolResultWarning,
    SystemReminderSource::GoalCompletionVerification,
]);

/// `SYSTEM_REMINDER_DESCRIPTORS`, in the original's order.
const SYSTEM_REMINDER_DESCRIPTORS: [(SystemReminderSource, DescriptorShape); 32] = {
    use SystemReminderDeliveryChannel as C;
    use SystemReminderLifecycle as L;
    use SystemReminderSource as S;
    [
        (
            S::ToolSearchAnnouncement,
            descriptor(
                C::CurrentTurn,
                L::ResumeHistory,
                true,
                "sr.tool_search_announcement",
            ),
        ),
        (
            S::AgentListingDelta,
            descriptor(
                C::CurrentTurn,
                L::ResumeHistory,
                true,
                "sr.agent_listing_delta",
            ),
        ),
        (
            S::IncomingMessage,
            descriptor(
                C::MidTurnEvent,
                L::MidTurnEvent,
                true,
                "sr.incoming_message",
            ),
        ),
        (
            S::BotTopicContext,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.bot_topic_context",
            ),
        ),
        (
            S::ContextPrefix,
            descriptor(
                C::RequestPrefix,
                L::RequestPrefix,
                true,
                "sr.context_prefix",
            ),
        ),
        (
            S::SkillsListing,
            descriptor(
                C::RequestPrefix,
                L::RequestPrefix,
                true,
                "sr.skills_listing",
            ),
        ),
        (
            S::HookContext,
            descriptor(C::CurrentTurn, L::PerCurrentTurn, true, "sr.hook_context"),
        ),
        (
            S::MemoryUpdate,
            descriptor(C::CurrentTurn, L::PerCurrentTurn, true, "sr.memory_update"),
        ),
        (
            S::RelevantMemory,
            descriptor(
                C::CurrentTurn,
                L::PerCurrentTurn,
                true,
                "sr.relevant_memory",
            ),
        ),
        (
            S::RuntimeMode,
            descriptor(C::CurrentTurn, L::PerCurrentTurn, true, "sr.runtime_mode"),
        ),
        (
            S::PlanModeExit,
            descriptor(C::CurrentTurn, L::RuntimeLocal, true, "sr.plan_mode_exit"),
        ),
        (
            S::OutputStyle,
            descriptor(C::CurrentTurn, L::PerCurrentTurn, true, "sr.output_style"),
        ),
        (
            S::DateChange,
            descriptor(C::CurrentTurn, L::RuntimeLocal, true, "sr.date_change"),
        ),
        (
            S::ReferencedSessionContext,
            descriptor(
                C::CurrentTurn,
                L::PerCurrentTurn,
                true,
                "sr.referenced_session_context",
            ),
        ),
        // A plugin conversation reference: fixed as a model-only synthetic notice once its turn
        // produced it, afterwards only appended to, never rewritten; a cold resume rebuilds it
        // from the original text so that the cached prefix holds.
        (
            S::PluginReference,
            descriptor(
                C::CurrentTurn,
                L::PerCurrentTurn,
                true,
                "sr.plugin_reference",
            ),
        ),
        (
            S::TodoReminder,
            descriptor(C::CurrentTurn, L::PerCurrentTurn, true, "sr.todo_reminder"),
        ),
        (
            S::TaskStatus,
            descriptor(C::MidTurnEvent, L::MidTurnEvent, true, "sr.task_status"),
        ),
        // Only for warnings inlined into a tool result's content (Read and the like); never
        // persisted as a synthetic user notice.
        (
            S::ToolResultWarning,
            descriptor(C::ToolResult, L::ToolResult, true, "sr.tool_result_warning"),
        ),
        (
            S::ResumeReferencedSessionContext,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.resume_referenced_session_context",
            ),
        ),
        (
            S::PlanFileReference,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.plan_file_reference",
            ),
        ),
        (
            S::ResumeGoalState,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.resume_goal_state",
            ),
        ),
        (
            S::GoalStateChange,
            descriptor(
                C::MidTurnEvent,
                L::MidTurnEvent,
                true,
                "sr.goal_state_change",
            ),
        ),
        (
            S::TargetContinuation,
            descriptor(C::RealUser, L::RealUser, false, "sr.target_continuation"),
        ),
        (
            S::GoalCompletionVerification,
            descriptor(
                C::ToolResult,
                L::ToolResult,
                true,
                "sr.goal_completion_verification",
            ),
        ),
        (
            S::ModelAnomaly,
            descriptor(C::MidTurnEvent, L::MidTurnEvent, true, "sr.model_anomaly"),
        ),
        (
            S::RewindNotice,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.rewind_notice",
            ),
        ),
        (
            S::ConversationFork,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.conversation_fork",
            ),
        ),
        (
            S::SelectionSideChat,
            descriptor(
                C::HistoryContinuity,
                L::ResumeHistory,
                true,
                "sr.selection_side_chat",
            ),
        ),
        (
            S::PromptAttachment,
            descriptor(
                C::CurrentTurn,
                L::PerCurrentTurn,
                true,
                "sr.prompt_attachment",
            ),
        ),
        (
            S::QueuedSystemNotification,
            descriptor(
                C::MidTurnEvent,
                L::MidTurnEvent,
                true,
                "sr.queued_system_notification",
            ),
        ),
        (
            S::ShellEnvironmentChange,
            descriptor(
                C::MidTurnEvent,
                L::MidTurnEvent,
                true,
                "sr.shell_environment_change",
            ),
        ),
        (
            S::Diagnostics,
            descriptor(C::MidTurnEvent, L::MidTurnEvent, true, "sr.diagnostics"),
        ),
        // Batch 4a-0 (2026-09-12): the former plugin_ui_state source was removed; what a plugin
        // tells the model goes through ui/update-model-context.
    ]
};

/// [`SYSTEM_REMINDER_DESCRIPTORS`] indexed by source discriminant, built at compile time; the
/// build fails unless every source has exactly one descriptor.
const DESCRIPTOR_BY_SOURCE: [DescriptorShape; 32] = {
    let mut by_source = [SYSTEM_REMINDER_DESCRIPTORS[0].1; 32];
    let mut seen: SourceSet = 0;
    let mut index = 0;
    while index < SYSTEM_REMINDER_DESCRIPTORS.len() {
        let (source, shape) = SYSTEM_REMINDER_DESCRIPTORS[index];
        assert!(
            !source_set_has(seen, source),
            "a reminder source has two descriptors"
        );
        seen |= 1 << (source as u32);
        by_source[source as usize] = shape;
        index += 1;
    }
    assert!(
        seen == source_set(&SYSTEM_REMINDER_SOURCES),
        "every reminder source has a descriptor"
    );
    by_source
};

/// `SYSTEM_REMINDER_SOURCES`: the prefix, persisted and per-request sources, in that order.
pub const SYSTEM_REMINDER_SOURCES: [SystemReminderSource; 32] = {
    let mut all = [SystemReminderSource::ContextPrefix; 32];
    let mut at = 0;
    let mut index = 0;
    while index < SYSTEM_REMINDER_PREFIX_SOURCES.len() {
        all[at] = SYSTEM_REMINDER_PREFIX_SOURCES[index];
        at += 1;
        index += 1;
    }
    index = 0;
    while index < SYSTEM_REMINDER_PERSISTED_SOURCES.len() {
        all[at] = SYSTEM_REMINDER_PERSISTED_SOURCES[index];
        at += 1;
        index += 1;
    }
    index = 0;
    while index < SYSTEM_REMINDER_PER_REQUEST_SOURCES.len() {
        all[at] = SYSTEM_REMINDER_PER_REQUEST_SOURCES[index];
        at += 1;
        index += 1;
    }
    assert!(
        at == 32,
        "the three source lists fill SYSTEM_REMINDER_SOURCES"
    );
    // The discriminant of a source is its index here (`#[repr(u8)]` declaration order).
    index = 0;
    while index < 32 {
        assert!(
            all[index] as usize == index,
            "discriminants follow SYSTEM_REMINDER_SOURCES"
        );
        index += 1;
    }
    all
};

/// `MID_CONVERSATION_SYSTEM_SOURCES`: every source outside
/// [`NON_MID_CONVERSATION_SYSTEM_SOURCES`].
const MID_CONVERSATION_SYSTEM_SOURCES: SourceSet =
    source_set(&SYSTEM_REMINDER_SOURCES) & !NON_MID_CONVERSATION_SYSTEM_SOURCES;

/// `getSystemReminderDescriptor(source)`.
pub fn get_system_reminder_descriptor(
    source: SystemReminderSource,
) -> SystemReminderSourceDescriptor {
    let descriptor = DESCRIPTOR_BY_SOURCE[source as usize];
    SystemReminderSourceDescriptor {
        source,
        channel: descriptor.channel,
        lifecycle: descriptor.lifecycle,
        is_meta: descriptor.is_meta,
        provider_visibility: descriptor.provider_visibility,
        evidence_label: descriptor.evidence_label,
    }
}

/// `isSystemReminderMetaSource(source)`.
pub fn is_system_reminder_meta_source(source: SystemReminderSource) -> bool {
    get_system_reminder_descriptor(source).is_meta
}

/// `isMidConversationSystemSource(source)`.
pub fn is_mid_conversation_system_source(source: SystemReminderSource) -> bool {
    source_set_has(MID_CONVERSATION_SYSTEM_SOURCES, source)
}

/// `wrapSystemReminderForSource(source, body)`: the sanitized body wrapped in reminder tags, with
/// a trailing newline for `context_prefix`. Refuses a source that is not provider-visible and an
/// empty body (the original throws these texts).
pub fn wrap_system_reminder_for_source(
    source: SystemReminderSource,
    body: &str,
) -> Result<String, String> {
    let source_descriptor = get_system_reminder_descriptor(source);
    if source_descriptor.provider_visibility != SystemReminderProviderVisibility::ProviderVisible {
        return Err(format!(
            "System reminder source {} is not provider-visible",
            source.as_str()
        ));
    }
    let wrapped =
        wrap_system_reminder(&sanitize_system_reminder_body(body)).map_err(str::to_string)?;

    Ok(
        if source_set_has(SYSTEM_REMINDER_TRAILING_NEWLINE_SOURCES, source) {
            format!("{wrapped}\n")
        } else {
            wrapped
        },
    )
}

/// `wrapSystemReminder`: `body` between the reminder tags, each on its own line. Refuses an empty
/// body and one with a nested tag (the original throws these texts).
pub fn wrap_system_reminder(body: &str) -> Result<String, &'static str> {
    if body.is_empty() {
        return Err(EMPTY_SYSTEM_REMINDER_BODY);
    }
    if !nested_tag_starts(body).is_empty() {
        return Err(NESTED_SYSTEM_REMINDER_TAG);
    }
    Ok(format!("<system-reminder>\n{body}\n</system-reminder>"))
}

/// `sanitizeSystemReminderBody`: every nested reminder tag's `<` written as `&lt;`.
pub fn sanitize_system_reminder_body(body: &str) -> String {
    escape_nested_system_reminder_tags(body)
}

/// `descriptor(channel, lifecycle, isMeta, evidenceLabel)`: a provider-visible descriptor.
const fn descriptor(
    channel: SystemReminderDeliveryChannel,
    lifecycle: SystemReminderLifecycle,
    is_meta: bool,
    evidence_label: &'static str,
) -> DescriptorShape {
    DescriptorShape {
        channel,
        lifecycle,
        is_meta,
        provider_visibility: SystemReminderProviderVisibility::ProviderVisible,
        evidence_label,
    }
}

/// `escapeNestedSystemReminderTags(body)`. Like the wrapper's refusal rule, a closing tag in any
/// case only has its leading `<` neutralized.
fn escape_nested_system_reminder_tags(body: &str) -> String {
    let starts = nested_tag_starts(body);
    let mut out = String::with_capacity(body.len() + starts.len() * 3);
    let mut from = 0;
    for start in starts {
        out.push_str(&body[from..start]);
        out.push_str("&lt;");
        from = start + 1;
    }
    out.push_str(&body[from..]);
    out
}

/// Where the nested tags of `content` start (`/<\/?system-reminder\b/gi`: the `<`, an optional
/// `/`, the tag name in any ASCII case, then no word character).
fn nested_tag_starts(content: &str) -> Vec<usize> {
    let bytes = content.as_bytes();
    let mut starts = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'<' {
            let name = at + 1 + usize::from(bytes.get(at + 1) == Some(&b'/'));
            let end = name + TAG.len();
            let matches_name = bytes
                .get(name..end)
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(TAG));
            // `\b` after the name's last character (a word character): the next one must not be
            // `[A-Za-z0-9_]` (JavaScript's ASCII word set without the `u` flag).
            let boundary = bytes
                .get(end)
                .is_none_or(|next| !(next.is_ascii_alphanumeric() || *next == b'_'));
            if matches_name && boundary {
                starts.push(at);
                at = end;
                continue;
            }
        }
        at += 1;
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t3/message_texts_probe.ts `sanitize.*` and `wrap`.
    #[test]
    fn nested_tags_are_neutralized_as_the_original_does_it() {
        let cases = [
            ("a </system-reminder> b", "a &lt;/system-reminder> b"),
            ("<system-reminder>", "&lt;system-reminder>"),
            ("<System-Reminder x>", "&lt;System-Reminder x>"),
            ("<system-reminders>", "<system-reminders>"),
            ("<system-reminder_x>", "<system-reminder_x>"),
            ("<system-reminder-x>", "&lt;system-reminder-x>"),
            ("</ system-reminder>", "</ system-reminder>"),
            ("<<system-reminder>>", "<&lt;system-reminder>>"),
            ("plain & <b>", "plain & <b>"),
        ];
        for (body, sanitized) in cases {
            assert_eq!(sanitize_system_reminder_body(body), sanitized, "{body}");
        }
        assert_eq!(
            wrap_system_reminder("x").as_deref(),
            Ok("<system-reminder>\nx\n</system-reminder>")
        );
        assert_eq!(wrap_system_reminder(""), Err(EMPTY_SYSTEM_REMINDER_BODY));
        assert_eq!(
            wrap_system_reminder("a <SYSTEM-reminder"),
            Err(NESTED_SYSTEM_REMINDER_TAG)
        );
    }

    /// lanes/t8/step1_probe.ts `prefix`, `persisted`, `per_request`, `all`.
    #[test]
    fn the_source_lists_are_the_originals() {
        let json = |list: &[SystemReminderSource]| serde_json::to_string(list).expect("serializes");
        assert_eq!(
            json(&SYSTEM_REMINDER_PREFIX_SOURCES),
            r#"["context_prefix","skills_listing"]"#
        );
        assert_eq!(
            json(&SYSTEM_REMINDER_PERSISTED_SOURCES),
            r#"["tool_search_announcement","agent_listing_delta","todo_reminder","task_status","tool_result_warning","resume_referenced_session_context","plan_file_reference","resume_goal_state","goal_state_change","plugin_reference","bot_topic_context","target_continuation","goal_completion_verification","rewind_notice","conversation_fork","selection_side_chat","queued_system_notification","shell_environment_change"]"#
        );
        assert_eq!(
            json(&SYSTEM_REMINDER_PER_REQUEST_SOURCES),
            r#"["incoming_message","hook_context","memory_update","relevant_memory","runtime_mode","plan_mode_exit","output_style","date_change","referenced_session_context","model_anomaly","prompt_attachment","diagnostics"]"#
        );
        assert_eq!(
            json(&SYSTEM_REMINDER_SOURCES),
            r#"["context_prefix","skills_listing","tool_search_announcement","agent_listing_delta","todo_reminder","task_status","tool_result_warning","resume_referenced_session_context","plan_file_reference","resume_goal_state","goal_state_change","plugin_reference","bot_topic_context","target_continuation","goal_completion_verification","rewind_notice","conversation_fork","selection_side_chat","queued_system_notification","shell_environment_change","incoming_message","hook_context","memory_update","relevant_memory","runtime_mode","plan_mode_exit","output_style","date_change","referenced_session_context","model_anomaly","prompt_attachment","diagnostics"]"#
        );
        for source in SYSTEM_REMINDER_SOURCES {
            assert_eq!(json(&[source]), format!(r#"["{}"]"#, source.as_str()));
        }
    }

    /// lanes/t8/step1_probe.ts `desc`: source, channel, lifecycle, isMeta, evidenceLabel,
    /// isMidConversationSystemSource, isSystemReminderMetaSource; every descriptor is
    /// provider-visible and serializes its keys in the original's order.
    #[test]
    fn the_descriptors_are_the_originals() {
        let cases = [
            (
                "context_prefix",
                "request_prefix",
                "request_prefix",
                true,
                "sr.context_prefix",
                false,
                true,
            ),
            (
                "skills_listing",
                "request_prefix",
                "request_prefix",
                true,
                "sr.skills_listing",
                true,
                true,
            ),
            (
                "tool_search_announcement",
                "current_turn",
                "resume_history",
                true,
                "sr.tool_search_announcement",
                true,
                true,
            ),
            (
                "agent_listing_delta",
                "current_turn",
                "resume_history",
                true,
                "sr.agent_listing_delta",
                true,
                true,
            ),
            (
                "todo_reminder",
                "current_turn",
                "per_current_turn",
                true,
                "sr.todo_reminder",
                true,
                true,
            ),
            (
                "task_status",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.task_status",
                true,
                true,
            ),
            (
                "tool_result_warning",
                "tool_result",
                "tool_result",
                true,
                "sr.tool_result_warning",
                false,
                true,
            ),
            (
                "resume_referenced_session_context",
                "history_continuity",
                "resume_history",
                true,
                "sr.resume_referenced_session_context",
                false,
                true,
            ),
            (
                "plan_file_reference",
                "history_continuity",
                "resume_history",
                true,
                "sr.plan_file_reference",
                false,
                true,
            ),
            (
                "resume_goal_state",
                "history_continuity",
                "resume_history",
                true,
                "sr.resume_goal_state",
                true,
                true,
            ),
            (
                "goal_state_change",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.goal_state_change",
                true,
                true,
            ),
            (
                "plugin_reference",
                "current_turn",
                "per_current_turn",
                true,
                "sr.plugin_reference",
                true,
                true,
            ),
            (
                "bot_topic_context",
                "history_continuity",
                "resume_history",
                true,
                "sr.bot_topic_context",
                true,
                true,
            ),
            (
                "target_continuation",
                "real_user",
                "real_user",
                false,
                "sr.target_continuation",
                false,
                false,
            ),
            (
                "goal_completion_verification",
                "tool_result",
                "tool_result",
                true,
                "sr.goal_completion_verification",
                false,
                true,
            ),
            (
                "rewind_notice",
                "history_continuity",
                "resume_history",
                true,
                "sr.rewind_notice",
                true,
                true,
            ),
            (
                "conversation_fork",
                "history_continuity",
                "resume_history",
                true,
                "sr.conversation_fork",
                false,
                true,
            ),
            (
                "selection_side_chat",
                "history_continuity",
                "resume_history",
                true,
                "sr.selection_side_chat",
                false,
                true,
            ),
            (
                "queued_system_notification",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.queued_system_notification",
                true,
                true,
            ),
            (
                "shell_environment_change",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.shell_environment_change",
                true,
                true,
            ),
            (
                "incoming_message",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.incoming_message",
                true,
                true,
            ),
            (
                "hook_context",
                "current_turn",
                "per_current_turn",
                true,
                "sr.hook_context",
                true,
                true,
            ),
            (
                "memory_update",
                "current_turn",
                "per_current_turn",
                true,
                "sr.memory_update",
                true,
                true,
            ),
            (
                "relevant_memory",
                "current_turn",
                "per_current_turn",
                true,
                "sr.relevant_memory",
                true,
                true,
            ),
            (
                "runtime_mode",
                "current_turn",
                "per_current_turn",
                true,
                "sr.runtime_mode",
                true,
                true,
            ),
            (
                "plan_mode_exit",
                "current_turn",
                "runtime_local",
                true,
                "sr.plan_mode_exit",
                true,
                true,
            ),
            (
                "output_style",
                "current_turn",
                "per_current_turn",
                true,
                "sr.output_style",
                true,
                true,
            ),
            (
                "date_change",
                "current_turn",
                "runtime_local",
                true,
                "sr.date_change",
                true,
                true,
            ),
            (
                "referenced_session_context",
                "current_turn",
                "per_current_turn",
                true,
                "sr.referenced_session_context",
                true,
                true,
            ),
            (
                "model_anomaly",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.model_anomaly",
                true,
                true,
            ),
            (
                "prompt_attachment",
                "current_turn",
                "per_current_turn",
                true,
                "sr.prompt_attachment",
                true,
                true,
            ),
            (
                "diagnostics",
                "mid_turn_event",
                "mid_turn_event",
                true,
                "sr.diagnostics",
                true,
                true,
            ),
        ];
        assert_eq!(cases.len(), SYSTEM_REMINDER_SOURCES.len());
        for (source, case) in SYSTEM_REMINDER_SOURCES.into_iter().zip(cases) {
            let (name, channel, lifecycle, is_meta, label, is_mid, is_meta_source) = case;
            let expected = format!(
                r#"{{"source":"{name}","channel":"{channel}","lifecycle":"{lifecycle}","isMeta":{is_meta},"providerVisibility":"provider_visible","evidenceLabel":"{label}"}}"#
            );
            let descriptor = get_system_reminder_descriptor(source);
            assert_eq!(
                serde_json::to_string(&descriptor).expect("serializes"),
                expected
            );
            assert_eq!(is_mid_conversation_system_source(source), is_mid, "{name}");
            assert_eq!(
                is_system_reminder_meta_source(source),
                is_meta_source,
                "{name}"
            );
        }
    }

    /// lanes/t8/step1_probe.ts `wrap_*` and `sanitize_lines` (lines joined by the caller).
    #[test]
    fn wrapping_for_a_source_is_the_originals() {
        assert_eq!(
            wrap_system_reminder_for_source(SystemReminderSource::ContextPrefix, "x").as_deref(),
            Ok("<system-reminder>\nx\n</system-reminder>\n")
        );
        assert_eq!(
            wrap_system_reminder_for_source(SystemReminderSource::TodoReminder, "a\nb").as_deref(),
            Ok("<system-reminder>\na\nb\n</system-reminder>")
        );
        assert_eq!(
            wrap_system_reminder_for_source(
                SystemReminderSource::TodoReminder,
                "a <System-Reminder> b"
            )
            .as_deref(),
            Ok("<system-reminder>\na &lt;System-Reminder> b\n</system-reminder>")
        );
        assert_eq!(
            wrap_system_reminder_for_source(SystemReminderSource::TodoReminder, ""),
            Err("System reminder body cannot be empty".to_string())
        );
        assert_eq!(
            sanitize_system_reminder_body(&["<system-reminder>", "b"].join("\n")),
            "&lt;system-reminder>\nb"
        );
    }
}
