//! Port of `apps/zcode-cli/packages/core/src/agent/message-history.ts` (731 lines): the
//! conversation context the runtime keeps across turns, its entries, and the assembly of a real
//! user message with its attachments.
//!
//! Mapping: the input union `ModelInputMessage | RuntimeMessageEntry` is [`MessageHistoryInput`]
//! and the `init` argument `string | Array<...>` is [`MessageHistoryInit`]; the inline object
//! and literal types got names ([`RuntimeMessageCompactBoundary`],
//! [`RuntimeToolSearchAnnouncement`], [`RuntimeMessageQueryScope`], [`MessageModelIdentity`]
//! for `Pick<Model, "providerId" | "modelId">`, [`ResolvedPromptAttachmentInput`]). The clone
//! functions keep their items and their filtering rules (empty `toolCallId`, `providerId`,
//! `modelId` are dropped as falsy); the copy itself is Rust's deep `clone`. Throwing
//! `messageFromEntryInput` is unreachable for its only caller and panics with its message. The
//! type guards `isKnownSystemReminderSource` / `isRuntimeAttachmentEntry` return the narrowed
//! value as an `Option`; the tuple type `[RuntimeMessageMessageEntry,
//! ...RuntimeAttachmentEntry[]]` is `(RuntimeMessageMessageEntry, Vec<RuntimeAttachmentEntry>)`.
//! `RuntimeMessageSource` is a reminder source or a [`RuntimeOwnMessageSource`].

use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_store_port::{
    AttachmentRecoverability, AttachmentStorageKind, AttachmentStorageMetadata, FilePartSource,
    TokenUsageInfo,
};
use zc_contracts::model::index::{
    ModelCacheControl, ModelId, ModelMessageContent, ModelMessageContentBlock, ModelMessageRole,
    ModelProviderId, ModelReasoningContentBlock, ModelTextContentBlock, ModelToolCall,
    model_message_content_to_text,
};
use zc_contracts::tools::deferred_tool_call::ModelCallWrapper;
use zc_regex::JsRegex;

use crate::agent::agent_listing_metadata::{AgentListingDelta, parse_agent_listing_delta};
use crate::system_reminder::prompt_attachment::{
    PromptAttachmentReminderInput, PromptAttachmentReminderKind, PromptAttachmentReminderPreview,
    build_prompt_attachment_reminder_bodies,
};
use crate::system_reminder::source::{SYSTEM_REMINDER_SOURCES, SystemReminderSource};

/// `ToolCallInput`: a tool call of the model (simple type, no brand).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallInput {
    /// The wrapper the call arrived in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_call_wrapper: Option<ModelCallWrapper>,
    /// The call.
    pub id: String,
    /// The target tool.
    pub name: String,
    /// The target input.
    pub input: Value,
}

/// `toModelToolCall(call)`: used only by the model protocol exit and the raw call
/// diagnostics; internal consumers always read the target name and input.
pub fn to_model_tool_call(call: &ToolCallInput) -> ModelToolCall {
    let Some(wrapper) = call.model_call_wrapper else {
        return ModelToolCall {
            id: call.id.clone(),
            name: call.name.clone(),
            input: call.input.clone(),
            provider_executed: None,
        };
    };
    ModelToolCall {
        id: call.id.clone(),
        name: serde_json::to_value(wrapper)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default(),
        input: json!({ "name": call.name, "input": call.input }),
        provider_executed: None,
    }
}

/// `ReasoningContentInput`.
pub type ReasoningContentInput = ModelReasoningContentBlock;

/// `ModelInputMessage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInputMessage {
    /// The role.
    pub role: ModelMessageRole,
    /// The content.
    pub content: ModelMessageContent,
    /// The cache control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<ModelCacheControl>,
    /// The tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallInput>>,
    /// The call a tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool of a tool message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The wrapper of a tool message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_call_wrapper: Option<ModelCallWrapper>,
    /// Whether a tool message is an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// The provider of an assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<ModelProviderId>,
    /// The model of an assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<ModelId>,
}

/// The contracts' `ModelInputMessage` (the context builder's system messages) as this file's:
/// the original's two interfaces are one structural type. A tool call becomes a call without a
/// wrapper; its `providerExecuted` has no field here.
impl From<&zc_contracts::model::index::ModelInputMessage> for ModelInputMessage {
    fn from(message: &zc_contracts::model::index::ModelInputMessage) -> Self {
        ModelInputMessage {
            role: message.role,
            content: message.content.clone(),
            cache_control: message.cache_control,
            tool_calls: message.tool_calls.as_ref().map(|tool_calls| {
                tool_calls
                    .iter()
                    .map(|tool_call| ToolCallInput {
                        model_call_wrapper: None,
                        id: tool_call.id.clone(),
                        name: tool_call.name.clone(),
                        input: tool_call.input.clone(),
                    })
                    .collect()
            }),
            tool_call_id: message.tool_call_id.clone(),
            tool_name: message.tool_name.clone(),
            model_call_wrapper: None,
            is_error: message.is_error,
            provider_id: message.provider_id.clone(),
            model_id: message.model_id.clone(),
        }
    }
}

/// `RuntimeMessageSource`: a system reminder source or one of three runtime sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuntimeMessageSource {
    /// A `SystemReminderSource`.
    SystemReminder(SystemReminderSource),
    /// `"shared_context"`, `"real_user"`, `"legacy_synthetic"`.
    Runtime(RuntimeOwnMessageSource),
}

/// The three sources of [`RuntimeMessageSource`] that are not reminder sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeOwnMessageSource {
    /// `"shared_context"`
    #[serde(rename = "shared_context")]
    SharedContext,
    /// `"real_user"`
    #[serde(rename = "real_user")]
    RealUser,
    /// `"legacy_synthetic"`
    #[serde(rename = "legacy_synthetic")]
    LegacySynthetic,
}

impl RuntimeMessageSource {
    /// Whether the source is `context_prefix` or `skills_listing`.
    fn is_context_prefix(self) -> bool {
        matches!(
            self,
            RuntimeMessageSource::SystemReminder(
                SystemReminderSource::ContextPrefix | SystemReminderSource::SkillsListing
            )
        )
    }
}

/// `RuntimeMessageMetadata.compactBoundary`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMessageCompactBoundary {
    /// The boundary.
    pub boundary_id: String,
    /// The tools discovered before the compaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_compact_discovered_tools: Option<Vec<String>>,
}

/// `RuntimeMessageMetadata.toolSearchAnnouncement`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeToolSearchAnnouncement {
    /// Added names.
    pub added_names: Vec<String>,
    /// Removed names.
    pub removed_names: Vec<String>,
    /// Re-added names.
    pub readded_names: Vec<String>,
}

/// `RuntimeMessageMetadata`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMessageMetadata {
    /// The compaction boundary the entry stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary: Option<RuntimeMessageCompactBoundary>,
    /// The ToolSearch announcement the entry stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_search_announcement: Option<RuntimeToolSearchAnnouncement>,
    /// The source.
    pub source: RuntimeMessageSource,
    /// The agent listing delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_listing_delta: Option<AgentListingDelta>,
    /// The presentation of the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_presentation: Option<RuntimeInputPresentation>,
}

/// `RuntimeMessageMessageEntry.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeMessageEntryKind {
    /// `"message"`
    #[serde(rename = "message")]
    Message,
}

/// `RuntimeMessageMessageEntry.queryScope`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeMessageQueryScope {
    /// `"output_token_continuation"`
    #[serde(rename = "output_token_continuation")]
    OutputTokenContinuation,
}

/// `RuntimeMessageMessageEntry`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMessageMessageEntry {
    /// Always `message` when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<RuntimeMessageEntryKind>,
    /// The message.
    pub message: ModelInputMessage,
    /// The metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<RuntimeMessageMetadata>,
    /// The committed assistant's own provider tokens; never sent to the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenUsageInfo>,
    /// Valid only inside the current query; never enters the canonical history or the
    /// session persistence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_scope: Option<RuntimeMessageQueryScope>,
}

/// `RuntimeAttachmentEntry.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeAttachmentEntryKind {
    /// `"attachment"`
    #[serde(rename = "attachment")]
    Attachment,
}

/// `RuntimeAttachmentEntry`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeAttachmentEntry {
    /// Always `attachment`.
    pub kind: RuntimeAttachmentEntryKind,
    /// The content.
    pub content: String,
    /// The cache control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<ModelCacheControl>,
    /// The metadata.
    pub metadata: RuntimeMessageMetadata,
}

/// `RuntimeMessageEntry`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuntimeMessageEntry {
    /// An attachment entry (tried first: its `kind` is required).
    Attachment(RuntimeAttachmentEntry),
    /// A message entry.
    Message(RuntimeMessageMessageEntry),
}

/// `ModelInputMessage | RuntimeMessageEntry`.
#[derive(Debug, Clone, PartialEq)]
pub enum MessageHistoryInput {
    /// A bare model message.
    Message(ModelInputMessage),
    /// A runtime entry (boxed: clippy large_enum_variant).
    Entry(Box<RuntimeMessageEntry>),
}

/// The argument of `init`: `string | Array<ModelInputMessage | RuntimeMessageEntry>`.
#[derive(Debug, Clone, PartialEq)]
pub enum MessageHistoryInit {
    /// A system prompt.
    SystemPrompt(String),
    /// Context prefix messages.
    Messages(Vec<MessageHistoryInput>),
}

/// `Pick<Model, "providerId" | "modelId">`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageModelIdentity {
    /// The provider.
    pub provider_id: ModelProviderId,
    /// The model.
    pub model_id: ModelId,
}

/// `CacheStats`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    /// The number of messages.
    pub total_messages: usize,
    /// The number of messages that may be cached.
    pub cached_messages: usize,
    /// Whether the last request hit the cache.
    pub last_cache_hit: bool,
    /// The cache read tokens of the last hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<i64>,
}

/// `MessageHistory`.
pub trait MessageHistory: Send {
    /// Initialize with an optional system prompt or context prefix messages.
    fn init(&mut self, system_prompt_or_messages: Option<MessageHistoryInit>);
    /// Add a user message.
    fn add_user(&mut self, content: ModelMessageContent, metadata: Option<RuntimeMessageMetadata>);
    /// Add structured internal context that the provider projection renders at request
    /// time.
    fn add_attachment(&mut self, source: SystemReminderSource, content: String);
    /// Add already-built runtime entries while preserving their source metadata.
    fn add_entries(&mut self, entries: &[RuntimeMessageEntry]);
    /// Add an assistant message (may include tool calls).
    fn add_assistant(
        &mut self,
        content: &str,
        tool_calls: Option<&[ToolCallInput]>,
        reasoning: Option<&[ReasoningContentInput]>,
        model: Option<&MessageModelIdentity>,
        tokens: Option<&TokenUsageInfo>,
    );
    /// Add a tool result (`isError` defaults to `!success`).
    fn add_tool_result(
        &mut self,
        tool_call_id: &str,
        tool_name: &str,
        content: ModelMessageContent,
        success: bool,
        is_error: Option<bool>,
        model_call_wrapper: Option<ModelCallWrapper>,
    );
    /// Borrow the current authoritative entries, read-only and synchronously; a caller that
    /// crosses an asynchronous boundary takes a shallow snapshot of the array.
    fn borrow_read_only_runtime_entries(&self) -> &[RuntimeMessageEntry];
    /// Create a writable defensive copy; ordinary read-only points inside the runtime use
    /// `borrow_read_only_runtime_entries`.
    fn to_runtime_entries(&self) -> Vec<RuntimeMessageEntry>;
    /// Replace the active provider-visible history after compact or rewind.
    fn replace_messages(&mut self, messages: &[MessageHistoryInput]);
    /// The current message count.
    fn get_message_count(&self) -> usize;
    /// Cache management.
    fn get_cache_stats(&self) -> CacheStats;
    /// The last request hit the cache.
    fn set_cache_hit(&mut self, tokens: Option<i64>);
    /// The last request missed the cache.
    fn set_cache_miss(&mut self);
    /// Reset for a new turn.
    fn reset(&mut self);
}

/// `MessageHistoryImpl`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageHistoryImpl {
    entries: Vec<RuntimeMessageEntry>,
    cache_stats: CacheStats,
}

impl MessageHistoryImpl {
    /// `new MessageHistoryImpl()`.
    pub fn new() -> MessageHistoryImpl {
        MessageHistoryImpl::default()
    }
}

impl MessageHistory for MessageHistoryImpl {
    fn init(&mut self, system_prompt_or_messages: Option<MessageHistoryInit>) {
        self.entries = Vec::new();

        match system_prompt_or_messages {
            Some(MessageHistoryInit::SystemPrompt(system_prompt)) if !system_prompt.is_empty() => {
                self.entries
                    .push(RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
                        kind: None,
                        message: ModelInputMessage {
                            role: ModelMessageRole::System,
                            content: ModelMessageContent::Text(system_prompt),
                            ..empty_message(ModelMessageRole::System)
                        },
                        metadata: None,
                        tokens: None,
                        query_scope: None,
                    }));
            }
            Some(MessageHistoryInit::Messages(messages)) => {
                self.entries.extend(messages.iter().map(clone_entry_input));
            }
            _ => {}
        }

        self.cache_stats = CacheStats {
            total_messages: self.entries.len(),
            cached_messages: count_context_prefix_messages(&entries_as_inputs(&self.entries)),
            last_cache_hit: false,
            cache_read_tokens: None,
        };
    }

    fn add_user(&mut self, content: ModelMessageContent, metadata: Option<RuntimeMessageMetadata>) {
        self.entries
            .push(RuntimeMessageEntry::Message(create_runtime_user_entry(
                content,
                metadata.as_ref(),
            )));
        self.cache_stats.total_messages = self.entries.len();
    }

    fn add_attachment(&mut self, source: SystemReminderSource, content: String) {
        self.entries.push(RuntimeMessageEntry::Attachment(
            system_reminder_attachment_entry(source, content),
        ));
        self.cache_stats.total_messages = self.entries.len();
    }

    fn add_entries(&mut self, entries: &[RuntimeMessageEntry]) {
        self.entries
            .extend(entries.iter().map(clone_runtime_message_entry));
        self.cache_stats.total_messages = self.entries.len();
    }

    fn add_assistant(
        &mut self,
        content: &str,
        tool_calls: Option<&[ToolCallInput]>,
        reasoning: Option<&[ReasoningContentInput]>,
        model: Option<&MessageModelIdentity>,
        tokens: Option<&TokenUsageInfo>,
    ) {
        self.entries.push(RuntimeMessageEntry::Message(
            create_runtime_assistant_entry(content, tool_calls, reasoning, model, tokens),
        ));
        self.cache_stats.total_messages = self.entries.len();
    }

    fn add_tool_result(
        &mut self,
        tool_call_id: &str,
        tool_name: &str,
        content: ModelMessageContent,
        success: bool,
        is_error: Option<bool>,
        model_call_wrapper: Option<ModelCallWrapper>,
    ) {
        self.entries.push(RuntimeMessageEntry::Message(
            create_runtime_tool_result_entry(
                tool_call_id,
                tool_name,
                content,
                is_error.unwrap_or(!success),
                model_call_wrapper,
            ),
        ));
        self.cache_stats.total_messages = self.entries.len();
    }

    fn borrow_read_only_runtime_entries(&self) -> &[RuntimeMessageEntry] {
        &self.entries
    }

    fn to_runtime_entries(&self) -> Vec<RuntimeMessageEntry> {
        self.entries
            .iter()
            .map(clone_runtime_message_entry)
            .collect()
    }

    fn replace_messages(&mut self, messages: &[MessageHistoryInput]) {
        self.entries = messages.iter().map(clone_entry_input).collect();
        self.cache_stats = CacheStats {
            total_messages: self.entries.len(),
            cached_messages: count_context_prefix_messages(&entries_as_inputs(&self.entries)),
            last_cache_hit: false,
            cache_read_tokens: None,
        };
    }

    fn get_message_count(&self) -> usize {
        self.entries.len()
    }

    fn get_cache_stats(&self) -> CacheStats {
        self.cache_stats.clone()
    }

    fn set_cache_hit(&mut self, tokens: Option<i64>) {
        self.cache_stats.last_cache_hit = true;
        self.cache_stats.cache_read_tokens = tokens;
        // Mark all messages as potentially cached
        self.cache_stats.cached_messages = self.entries.len();
    }

    fn set_cache_miss(&mut self) {
        self.cache_stats.last_cache_hit = false;
        self.cache_stats.cache_read_tokens = None;
        self.cache_stats.cached_messages =
            count_context_prefix_messages(&entries_as_inputs(&self.entries));
    }

    fn reset(&mut self) {
        let prefix_count = count_context_prefix_messages(&entries_as_inputs(&self.entries));
        let context_prefix_messages: Vec<RuntimeMessageEntry> =
            self.entries[..prefix_count].to_vec();
        self.entries = context_prefix_messages
            .iter()
            .map(clone_runtime_message_entry)
            .collect();
        self.cache_stats = CacheStats {
            total_messages: context_prefix_messages.len(),
            cached_messages: context_prefix_messages.len(),
            last_cache_hit: false,
            cache_read_tokens: None,
        };
    }
}

/// The entries as inputs, for [`count_context_prefix_messages`].
fn entries_as_inputs(entries: &[RuntimeMessageEntry]) -> Vec<MessageHistoryInput> {
    entries
        .iter()
        .map(|entry| MessageHistoryInput::Entry(Box::new(entry.clone())))
        .collect()
}

/// A message of `role` with empty content and no optional field.
fn empty_message(role: ModelMessageRole) -> ModelInputMessage {
    ModelInputMessage {
        role,
        content: ModelMessageContent::Text(String::new()),
        cache_control: None,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        model_call_wrapper: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

/// `countContextPrefixMessages(messagesOrEntries)`: the leading system messages, context
/// prefix and skills listing entries, and meta user contexts.
pub fn count_context_prefix_messages(messages_or_entries: &[MessageHistoryInput]) -> usize {
    let mut count = 0;
    for item in messages_or_entries {
        if let Some(attachment) = is_runtime_attachment_entry(item) {
            if attachment.metadata.source.is_context_prefix() {
                count += 1;
                continue;
            }
            break;
        }
        let message = message_from_entry_input(item);
        let metadata = metadata_from_entry_input(item);
        if message.role == ModelMessageRole::System {
            count += 1;
            continue;
        }
        if message.role != ModelMessageRole::User {
            break;
        }
        if let Some(metadata) = metadata {
            if metadata.source.is_context_prefix() {
                count += 1;
                continue;
            }
            break;
        }
        if is_meta_user_context(&message.content) {
            count += 1;
            continue;
        }
        break;
    }
    count
}

fn is_meta_user_context(content: &ModelMessageContent) -> bool {
    model_message_content_to_text(content)
        .trim_start_matches(zc_json::number::is_js_whitespace)
        .starts_with("<system-reminder>")
}

/// `systemReminderRuntimeMetadata(source)`.
pub fn system_reminder_runtime_metadata(source: SystemReminderSource) -> RuntimeMessageMetadata {
    metadata_with_source(RuntimeMessageSource::SystemReminder(source))
}

fn metadata_with_source(source: RuntimeMessageSource) -> RuntimeMessageMetadata {
    RuntimeMessageMetadata {
        compact_boundary: None,
        tool_search_announcement: None,
        source,
        agent_listing_delta: None,
        input_presentation: None,
    }
}

/// `realUserRuntimeMetadata()`.
pub fn real_user_runtime_metadata() -> RuntimeMessageMetadata {
    metadata_with_source(RuntimeMessageSource::Runtime(
        RuntimeOwnMessageSource::RealUser,
    ))
}

/// `legacySyntheticRuntimeMetadata()`.
pub fn legacy_synthetic_runtime_metadata() -> RuntimeMessageMetadata {
    metadata_with_source(RuntimeMessageSource::Runtime(
        RuntimeOwnMessageSource::LegacySynthetic,
    ))
}

/// `todoReminderRuntimeMetadata()`.
pub fn todo_reminder_runtime_metadata() -> RuntimeMessageMetadata {
    system_reminder_runtime_metadata(SystemReminderSource::TodoReminder)
}

/// `systemReminderAttachmentEntry(source, content)`.
pub fn system_reminder_attachment_entry(
    source: SystemReminderSource,
    content: String,
) -> RuntimeAttachmentEntry {
    RuntimeAttachmentEntry {
        kind: RuntimeAttachmentEntryKind::Attachment,
        content,
        cache_control: None,
        metadata: system_reminder_runtime_metadata(source),
    }
}

/// `createRuntimeUserEntry(content, metadata?)`.
pub fn create_runtime_user_entry(
    content: ModelMessageContent,
    metadata: Option<&RuntimeMessageMetadata>,
) -> RuntimeMessageMessageEntry {
    RuntimeMessageMessageEntry {
        kind: None,
        message: ModelInputMessage {
            content,
            ..empty_message(ModelMessageRole::User)
        },
        metadata: clone_runtime_message_metadata(metadata),
        tokens: None,
        query_scope: None,
    }
}

/// `createRuntimeAssistantEntry(content, toolCalls?, reasoning?, model?, tokens?)`.
pub fn create_runtime_assistant_entry(
    content: &str,
    tool_calls: Option<&[ToolCallInput]>,
    reasoning: Option<&[ReasoningContentInput]>,
    model: Option<&MessageModelIdentity>,
    tokens: Option<&TokenUsageInfo>,
) -> RuntimeMessageMessageEntry {
    let reasoning_blocks: Vec<ReasoningContentInput> = reasoning
        .map(|blocks| blocks.iter().map(clone_reasoning_block).collect())
        .unwrap_or_default();
    let content = if reasoning_blocks.is_empty() {
        ModelMessageContent::Text(content.to_string())
    } else {
        let mut blocks: Vec<ModelMessageContentBlock> = reasoning_blocks
            .into_iter()
            .map(ModelMessageContentBlock::Reasoning)
            .collect();
        if !content.is_empty() {
            blocks.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
                text: content.to_string(),
            }));
        }
        ModelMessageContent::Blocks(blocks)
    };
    RuntimeMessageMessageEntry {
        kind: None,
        message: ModelInputMessage {
            content,
            tool_calls: tool_calls.map(|calls| {
                calls
                    .iter()
                    .map(|tool_call| ToolCallInput {
                        model_call_wrapper: tool_call.model_call_wrapper,
                        id: tool_call.id.clone(),
                        name: tool_call.name.clone(),
                        input: tool_call.input.clone(),
                    })
                    .collect()
            }),
            provider_id: model.map(|model| model.provider_id.clone()),
            model_id: model.map(|model| model.model_id.clone()),
            ..empty_message(ModelMessageRole::Assistant)
        },
        metadata: None,
        tokens: tokens.map(clone_token_usage_info),
        query_scope: None,
    }
}

/// `createRuntimeToolResultEntry(toolCallId, toolName, content, isError, modelCallWrapper?)`.
pub fn create_runtime_tool_result_entry(
    tool_call_id: &str,
    tool_name: &str,
    content: ModelMessageContent,
    is_error: bool,
    model_call_wrapper: Option<ModelCallWrapper>,
) -> RuntimeMessageMessageEntry {
    RuntimeMessageMessageEntry {
        kind: None,
        message: ModelInputMessage {
            content,
            tool_call_id: Some(tool_call_id.to_string()),
            tool_name: Some(tool_name.to_string()),
            model_call_wrapper,
            is_error: Some(is_error),
            ..empty_message(ModelMessageRole::Tool)
        },
        metadata: None,
        tokens: None,
        query_scope: None,
    }
}

/// `isKnownSystemReminderSource(value)`.
pub fn is_known_system_reminder_source(value: &Value) -> Option<SystemReminderSource> {
    let source: SystemReminderSource = serde_json::from_value(value.clone()).ok()?;
    SYSTEM_REMINDER_SOURCES.contains(&source).then_some(source)
}

fn clone_entry_input(input: &MessageHistoryInput) -> RuntimeMessageEntry {
    match input {
        MessageHistoryInput::Entry(entry) => clone_runtime_message_entry(entry),
        MessageHistoryInput::Message(message) => {
            RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
                kind: None,
                message: clone_model_input_message(message),
                metadata: None,
                tokens: None,
                query_scope: None,
            })
        }
    }
}

/// `cloneRuntimeMessageEntry(entry)`.
pub fn clone_runtime_message_entry(entry: &RuntimeMessageEntry) -> RuntimeMessageEntry {
    match entry {
        RuntimeMessageEntry::Attachment(entry) => {
            RuntimeMessageEntry::Attachment(RuntimeAttachmentEntry {
                kind: RuntimeAttachmentEntryKind::Attachment,
                content: entry.content.clone(),
                cache_control: entry.cache_control,
                metadata: clone_runtime_message_metadata(Some(&entry.metadata))
                    .expect("an attachment entry always has metadata"),
            })
        }
        RuntimeMessageEntry::Message(entry) => {
            RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
                kind: None,
                message: clone_model_input_message(&entry.message),
                metadata: clone_runtime_message_metadata(entry.metadata.as_ref()),
                tokens: entry.tokens.as_ref().map(clone_token_usage_info),
                query_scope: entry.query_scope,
            })
        }
    }
}

/// `invalidateRuntimeTokenUsage(tokens)`: after a compaction, the provider usage of a
/// preserved assistant still belongs to the replaced old prefix. Only the projection copy is
/// zeroed; the original tokens in the SessionStore are never rewritten. The original's spread
/// `...tokens` copies nothing here: every field of the contracts' `TokenUsageInfo` is replaced.
pub fn invalidate_runtime_token_usage(_tokens: &TokenUsageInfo) -> TokenUsageInfo {
    TokenUsageInfo {
        total: Some(0),
        input: 0,
        output: 0,
        reasoning: 0,
        cache: zc_contracts::interfaces::session_store_port::CacheTokens { read: 0, write: 0 },
    }
}

fn clone_token_usage_info(tokens: &TokenUsageInfo) -> TokenUsageInfo {
    *tokens
}

/// `cloneRuntimeMessageMetadata(metadata)`: the agent listing delta is parsed again and kept
/// only when valid.
pub fn clone_runtime_message_metadata(
    metadata: Option<&RuntimeMessageMetadata>,
) -> Option<RuntimeMessageMetadata> {
    let metadata = metadata?;
    let delta = metadata
        .agent_listing_delta
        .as_ref()
        .and_then(|delta| serde_json::to_value(delta).ok())
        .and_then(|delta| parse_agent_listing_delta(&delta));
    Some(RuntimeMessageMetadata {
        compact_boundary: metadata.compact_boundary.clone(),
        tool_search_announcement: metadata.tool_search_announcement.clone(),
        source: metadata.source,
        agent_listing_delta: delta,
        input_presentation: metadata.input_presentation,
    })
}

fn message_from_entry_input(input: &MessageHistoryInput) -> &ModelInputMessage {
    match input {
        MessageHistoryInput::Message(message) => message,
        MessageHistoryInput::Entry(entry) => match &**entry {
            RuntimeMessageEntry::Message(entry) => &entry.message,
            RuntimeMessageEntry::Attachment(_) => {
                panic!(
                    "Runtime attachment entries do not have a direct model message representation"
                )
            }
        },
    }
}

fn metadata_from_entry_input(input: &MessageHistoryInput) -> Option<&RuntimeMessageMetadata> {
    match input {
        MessageHistoryInput::Entry(entry) => match &**entry {
            RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
            RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
        },
        MessageHistoryInput::Message(_) => None,
    }
}

/// `isRuntimeAttachmentEntry(input)`: the attachment entry the input is, if it is one.
pub fn is_runtime_attachment_entry(input: &MessageHistoryInput) -> Option<&RuntimeAttachmentEntry> {
    match input {
        MessageHistoryInput::Entry(entry) => match &**entry {
            RuntimeMessageEntry::Attachment(entry) => Some(entry),
            RuntimeMessageEntry::Message(_) => None,
        },
        MessageHistoryInput::Message(_) => None,
    }
}

/// `cloneModelInputMessage(message)`: an empty `toolName` is the provider's original name
/// of a recoverable call and survives the request-local clone; empty `toolCallId`,
/// `providerId` and `modelId` are dropped as falsy.
pub fn clone_model_input_message(message: &ModelInputMessage) -> ModelInputMessage {
    ModelInputMessage {
        role: message.role,
        content: clone_model_message_content(&message.content),
        cache_control: message.cache_control,
        tool_calls: message.tool_calls.clone(),
        tool_call_id: message.tool_call_id.clone().filter(|id| !id.is_empty()),
        tool_name: message.tool_name.clone(),
        model_call_wrapper: message.model_call_wrapper,
        is_error: message.is_error,
        provider_id: message.provider_id.clone().filter(|id| !id.is_empty()),
        model_id: message.model_id.clone().filter(|id| !id.is_empty()),
    }
}

fn clone_reasoning_block(block: &ReasoningContentInput) -> ReasoningContentInput {
    block.clone()
}

/// `cloneModelMessageContent(content)`.
pub fn clone_model_message_content(content: &ModelMessageContent) -> ModelMessageContent {
    match content {
        ModelMessageContent::Text(text) => ModelMessageContent::Text(text.clone()),
        ModelMessageContent::Blocks(blocks) => ModelMessageContent::Blocks(
            blocks
                .iter()
                .map(clone_model_message_content_block)
                .collect(),
        ),
    }
}

fn clone_model_message_content_block(block: &ModelMessageContentBlock) -> ModelMessageContentBlock {
    match block {
        ModelMessageContentBlock::Reasoning(block) => {
            ModelMessageContentBlock::Reasoning(clone_reasoning_block(block))
        }
        other => other.clone(),
    }
}

/// `createMessageHistory()`.
pub fn create_message_history() -> Box<dyn MessageHistory> {
    Box::new(MessageHistoryImpl::new())
}

/// `UserMessageAttachment`: the resolved content of a user attachment and its persisted
/// source; independent of the runtime and of file reads.
#[derive(Debug, Clone, PartialEq)]
pub struct UserMessageAttachment {
    /// The file name.
    pub filename: Option<String>,
    /// The MIME type.
    pub mime: String,
    /// The source.
    pub source: Option<FilePartSource>,
    /// The storage metadata.
    pub metadata: Option<AttachmentStorageMetadata>,
    /// The resolved content block.
    pub content_block: ModelMessageContentBlock,
}

fn content_block_text(block: &ModelMessageContentBlock) -> Option<&str> {
    match block {
        ModelMessageContentBlock::Text(block) => Some(&block.text),
        _ => None,
    }
}

/// `buildUserMessageEntries(input, attachments)`: the real user message, then one
/// prompt-attachment reminder per text attachment. First sends, queue consumption and
/// restoration used to assemble this separately, which let the order of body, PDF and path
/// references and the meaning of text attachments drift; it is assembled once at the
/// message history boundary, and callers only resolve the content.
pub fn build_user_message_entries(
    input: &ModelMessageContent,
    attachments: &[UserMessageAttachment],
) -> (RuntimeMessageMessageEntry, Vec<RuntimeAttachmentEntry>) {
    let mut real_user_blocks: Vec<ModelMessageContentBlock> = Vec::new();
    let mut pasted_image_blocks: Vec<ModelMessageContentBlock> = Vec::new();
    let mut prompt_attachment_entries: Vec<RuntimeAttachmentEntry> = Vec::new();

    for attachment in attachments {
        if is_pasted_inline_image_attachment(attachment) {
            pasted_image_blocks.push(attachment.content_block.clone());
            continue;
        }

        if let Some(prompt_attachment_input) =
            prompt_attachment_input_for_resolved_attachment(attachment)
        {
            let reminder_body =
                build_prompt_attachment_reminder_bodies(&prompt_attachment_input).join("\n");
            prompt_attachment_entries.push(system_reminder_attachment_entry(
                SystemReminderSource::PromptAttachment,
                reminder_body,
            ));
            continue;
        }

        if is_failed_text_attachment_placeholder(attachment) {
            continue;
        }

        real_user_blocks.push(attachment.content_block.clone());
    }

    let mut blocks: Vec<ModelMessageContentBlock> = Vec::new();
    match input {
        ModelMessageContent::Text(text) => {
            if !text.is_empty() {
                blocks.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
                    text: text.clone(),
                }));
            }
        }
        ModelMessageContent::Blocks(input) => {
            blocks.extend(
                input
                    .iter()
                    .filter(|block| content_block_text(block).is_none_or(|text| !text.is_empty()))
                    .cloned(),
            );
        }
    }
    blocks.extend(real_user_blocks);
    blocks.extend(pasted_image_blocks);

    (
        RuntimeMessageMessageEntry {
            kind: None,
            message: ModelInputMessage {
                content: normalize_real_user_content(&blocks),
                ..empty_message(ModelMessageRole::User)
            },
            metadata: Some(real_user_runtime_metadata()),
            tokens: None,
            query_scope: None,
        },
        prompt_attachment_entries,
    )
}

fn normalize_real_user_content(blocks: &[ModelMessageContentBlock]) -> ModelMessageContent {
    if blocks.is_empty() {
        return ModelMessageContent::Text(String::new());
    }
    if blocks.len() == 1
        && let Some(text) = content_block_text(&blocks[0])
    {
        return ModelMessageContent::Text(text.to_string());
    }
    ModelMessageContent::Blocks(blocks.to_vec())
}

/// `isPastedInlineImageAttachment(attachment)`.
pub fn is_pasted_inline_image_attachment(attachment: &UserMessageAttachment) -> bool {
    if let ModelMessageContentBlock::Image(block) = &attachment.content_block {
        // A cold restore rebuilds local media as inline; the grouping must use the persisted
        // source, not treat a local image as a pasted one because of it.
        return attachment.source.is_none()
            && block.source.as_ref().is_some_and(|source| {
                source.kind == zc_contracts::model::index::AttachmentKind::Inline
            });
    }
    static PASTED_IMAGE_PLACEHOLDER: OnceLock<JsRegex> = OnceLock::new();
    let pattern = PASTED_IMAGE_PLACEHOLDER.get_or_init(|| {
        JsRegex::new(r"^\[Attached image\/[^:]+: \[image #\d+\]\]$", "u")
            .expect("the pattern is a valid expression")
    });
    content_block_text(&attachment.content_block)
        .is_some_and(|text| attachment.mime.starts_with("image/") && pattern.is_match(text))
}

fn should_add_read_like_prompt_attachment_reminder(attachment: &UserMessageAttachment) -> bool {
    let Some(text) = content_block_text(&attachment.content_block) else {
        return false;
    };
    if !attachment.mime.starts_with("text/") {
        return false;
    }
    if attachment.source.is_none() {
        return false;
    }
    let metadata = attachment.metadata.as_ref();
    if metadata.and_then(|metadata| metadata.storage_kind) != Some(AttachmentStorageKind::Inline) {
        return false;
    }
    let recoverability = metadata.and_then(|metadata| metadata.recoverability);
    if recoverability != Some(AttachmentRecoverability::ProviderReady)
        && recoverability != Some(AttachmentRecoverability::PreviewOnly)
    {
        return false;
    }
    metadata
        .and_then(|metadata| metadata.preview.as_ref())
        .and_then(|preview| preview.text.as_deref())
        == Some(text)
}

/// The result of `promptAttachmentInputForResolvedAttachment`:
/// `PromptAttachmentReminderInput & { content: string; kind: "file" | "inline_text" }`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPromptAttachmentInput {
    /// The reminder input, with `content` and `kind` always set.
    pub base: PromptAttachmentReminderInput,
}

impl Deref for ResolvedPromptAttachmentInput {
    type Target = PromptAttachmentReminderInput;

    fn deref(&self) -> &PromptAttachmentReminderInput {
        &self.base
    }
}

impl DerefMut for ResolvedPromptAttachmentInput {
    fn deref_mut(&mut self) -> &mut PromptAttachmentReminderInput {
        &mut self.base
    }
}

fn source_text_value(source: &FilePartSource) -> &str {
    match source {
        FilePartSource::File { text, .. }
        | FilePartSource::Symbol { text, .. }
        | FilePartSource::Resource { text, .. } => &text.value,
    }
}

/// `promptAttachmentInputForResolvedAttachment(attachment)`.
pub fn prompt_attachment_input_for_resolved_attachment(
    attachment: &UserMessageAttachment,
) -> Option<ResolvedPromptAttachmentInput> {
    let preview = attachment
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.preview.as_ref())
        .map(PromptAttachmentReminderPreview::from);
    if should_add_read_like_prompt_attachment_reminder(attachment) {
        return Some(ResolvedPromptAttachmentInput {
            base: PromptAttachmentReminderInput {
                content: content_block_text(&attachment.content_block).map(str::to_string),
                kind: Some(PromptAttachmentReminderKind::File),
                // The provider-visible Read input matches the attachment reference the user
                // submitted. A local file's filename is only a display name; it stands in
                // only without a source, so the live and hydrated trajectories cannot
                // drift.
                label: attachment
                    .source
                    .as_ref()
                    .map(|source| source_text_value(source).to_string())
                    .or_else(|| attachment.filename.clone()),
                preview,
                ..PromptAttachmentReminderInput::default()
            },
        });
    }

    if should_add_inline_prompt_attachment_reminder(attachment) {
        return Some(ResolvedPromptAttachmentInput {
            base: PromptAttachmentReminderInput {
                content: content_block_text(&attachment.content_block).map(str::to_string),
                kind: Some(PromptAttachmentReminderKind::InlineText),
                label: attachment.filename.clone(),
                preview,
                ..PromptAttachmentReminderInput::default()
            },
        });
    }

    None
}

fn should_add_inline_prompt_attachment_reminder(attachment: &UserMessageAttachment) -> bool {
    content_block_text(&attachment.content_block).is_some()
        && attachment.mime.starts_with("text/")
        && attachment.source.is_none()
}

/// `isFailedTextAttachmentPlaceholder(attachment)`.
pub fn is_failed_text_attachment_placeholder(attachment: &UserMessageAttachment) -> bool {
    content_block_text(&attachment.content_block).is_some()
        && attachment.mime.starts_with("text/")
        && attachment
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.error_code.as_deref())
            == Some("attachment_read_failed")
}

#[cfg(test)]
mod tests {
    //! Ported from `tests/message-history.test.ts` (the cases that need only this file; the
    //! provider-builder assertions go with `helpers/provider_request_messages.rs`, lane t6, and
    //! the context-history cases with `methods/context_history_entries.rs`).

    use super::*;
    use zc_contracts::interfaces::session_store_port::CacheTokens;

    fn entry(input: Value) -> RuntimeMessageEntry {
        serde_json::from_value(input).expect("the test entry is a valid runtime entry")
    }

    fn input(input: Value) -> MessageHistoryInput {
        if input.get("role").is_some() {
            return MessageHistoryInput::Message(
                serde_json::from_value(input).expect("the test message is a valid model message"),
            );
        }
        MessageHistoryInput::Entry(Box::new(entry(input)))
    }

    fn as_json(entries: &[RuntimeMessageEntry]) -> Value {
        serde_json::to_value(entries).expect("runtime entries serialize")
    }

    #[test]
    fn isolates_announcement_delta_arrays_across_add_read_and_replace() {
        let mut history = MessageHistoryImpl::new();
        let mut source = vec![entry(json!({
            "message": { "role": "user", "content": "Tool availability changed." },
            "metadata": {
                "source": "legacy_synthetic",
                "toolSearchAnnouncement": {
                    "addedNames": ["WebFetch"],
                    "removedNames": ["TodoWrite"],
                    "readdedNames": ["WebFetch"]
                }
            }
        }))];
        history.add_entries(&source);
        let expected = json!({
            "addedNames": ["WebFetch"],
            "removedNames": ["TodoWrite"],
            "readdedNames": ["WebFetch"]
        });
        if let RuntimeMessageEntry::Message(message) = &mut source[0] {
            let announcement = message
                .metadata
                .as_mut()
                .and_then(|metadata| metadata.tool_search_announcement.as_mut())
                .expect("the source entry has an announcement");
            announcement.added_names.push("source mutation".to_string());
        }
        let entries = history.to_runtime_entries();
        assert_eq!(
            as_json(&entries)[0]["metadata"]["toolSearchAnnouncement"],
            expected
        );
        let mut replaced: Vec<MessageHistoryInput> = entries
            .iter()
            .map(|entry| MessageHistoryInput::Entry(Box::new(entry.clone())))
            .collect();
        history.replace_messages(&replaced);
        if let MessageHistoryInput::Entry(entry) = &mut replaced[0]
            && let RuntimeMessageEntry::Message(message) = &mut **entry
            && let Some(announcement) = message
                .metadata
                .as_mut()
                .and_then(|metadata| metadata.tool_search_announcement.as_mut())
        {
            announcement.removed_names.push("copy mutation".to_string());
        }
        assert_eq!(
            as_json(&history.to_runtime_entries())[0]["metadata"]["toolSearchAnnouncement"],
            expected
        );
    }

    #[test]
    fn preserves_assistant_model_provenance_through_request_local_clones() {
        let mut history = MessageHistoryImpl::new();
        let model = MessageModelIdentity {
            provider_id: "provider-a".to_string(),
            model_id: "model-a".to_string(),
        };
        history.add_assistant("answer", None, None, Some(&model), None);
        let mut entries = history.to_runtime_entries();
        let RuntimeMessageEntry::Message(first) = &mut entries[0] else {
            panic!("an assistant entry is a message entry");
        };
        assert_eq!(first.message.provider_id.as_deref(), Some("provider-a"));
        assert_eq!(first.message.model_id.as_deref(), Some("model-a"));
        first.message.provider_id = Some("mutated".to_string());
        let again = as_json(&history.to_runtime_entries());
        assert_eq!(again[0]["message"]["providerId"], json!("provider-a"));
        assert_eq!(again[0]["message"]["modelId"], json!("model-a"));
    }

    #[test]
    fn preserves_assistant_tokens_in_runtime_entries() {
        let mut history = MessageHistoryImpl::new();
        let tokens = TokenUsageInfo {
            total: Some(120),
            input: 100,
            output: 20,
            reasoning: 0,
            cache: CacheTokens { read: 0, write: 0 },
        };
        history.add_assistant("answer", None, None, None, Some(&tokens));
        let entries = history.to_runtime_entries();
        let RuntimeMessageEntry::Message(first) = &entries[0] else {
            panic!("an assistant entry is a message entry");
        };
        assert_eq!(first.tokens, Some(tokens));
    }

    #[test]
    fn borrows_the_current_authoritative_runtime_entries() {
        let mut history = MessageHistoryImpl::new();
        history.add_user(
            ModelMessageContent::Text("first prompt".to_string()),
            Some(real_user_runtime_metadata()),
        );
        let retained_membership = history.borrow_read_only_runtime_entries().to_vec();
        history.add_assistant("second message", None, None, None, None);
        assert_eq!(history.borrow_read_only_runtime_entries().len(), 2);
        assert_eq!(retained_membership.len(), 1);
        history.replace_messages(&[input(json!({
            "message": { "role": "user", "content": "replacement prompt" },
            "metadata": { "source": "real_user" }
        }))]);
        assert_eq!(
            as_json(history.borrow_read_only_runtime_entries()),
            json!([{
                "message": { "role": "user", "content": "replacement prompt" },
                "metadata": { "source": "real_user" }
            }])
        );
    }

    #[test]
    fn counts_metadata_marked_request_prefix_before_legacy_text_detection() {
        let mut history = MessageHistoryImpl::new();
        history.init(Some(MessageHistoryInit::Messages(vec![
            input(json!({ "role": "system", "content": "system prompt" })),
            input(json!({
                "message": { "role": "user", "content": "skill listing" },
                "metadata": { "source": "skills_listing" }
            })),
            input(json!({
                "message": {
                    "role": "user",
                    "content": "<system-reminder>\nthis is a real user badcase\n</system-reminder>"
                },
                "metadata": { "source": "real_user" }
            })),
        ])));
        let entries: Vec<MessageHistoryInput> = history
            .to_runtime_entries()
            .into_iter()
            .map(|entry| MessageHistoryInput::Entry(Box::new(entry)))
            .collect();
        assert_eq!(count_context_prefix_messages(&entries), 2);
        assert_eq!(history.get_cache_stats().cached_messages, 2);
        assert_eq!(
            count_context_prefix_messages(&[
                input(json!({ "role": "system", "content": "system prompt" })),
                input(json!({
                    "role": "user",
                    "content": "<system-reminder>\nlegacy prefix\n</system-reminder>"
                })),
                input(json!({ "role": "user", "content": "real user prompt" })),
            ]),
            2
        );
    }
}
