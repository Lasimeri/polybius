//! `streamText` of `ai` 6.0.193 (`src/generate-text/stream-text.ts` with
//! `run-tools-transformation.ts`): the `fullStream` of `TextStreamPart`s and the aggregated
//! results (`text`, `reasoning`, `toolCalls`, `usage`, `totalUsage`, `finishReason`, `request`,
//! `response`, ...).
//!
//! Threads instead of streams: [`stream_text`] starts one worker thread (through
//! `zc_rt::registry`) that runs the step: it sends the request (under the SDK's retries), reads
//! the provider stream, applies the tool transformation and the step transform, records the
//! step like the SDK's event processor, and posts every part into a `zc_rt` mailbox. The caller
//! pulls parts with [`StreamTextResult::next`] (or [`StreamTextResult::next_timeout`]); once the
//! stream ended, [`StreamTextResult::outcome`] holds the aggregates.
//!
//! Abort and errors, as in the SDK:
//! - the abort signal (`StreamTextOptions::abort`) stops the HTTP read at once; the next part is
//!   replaced by `abort` (with the reason's message) and the stream ends; the aggregates then
//!   reject with the abort reason (or resolve, when a step had already finished);
//! - a failure before the provider stream exists (HTTP error, retries exhausted, bad prompt)
//!   becomes one `error` part and a normal end; the aggregates reject with
//!   `NoOutputGeneratedError`;
//! - a failure of the provider stream itself (`ReadableStream` error) ends `next` with `Err`; the
//!   aggregates stay pending forever in TypeScript, `Settled::Pending` here;
//! - dropping the result stops the worker and its HTTP read without an `abort` part.
//!
//! Differences: one step only (`stepCountIs(1)`, the default ZCodium relies on); tool execution
//! runs inline right after the `tool-call` part (the SDK runs it concurrently and merges the
//! results into the stream as they settle); `onError` defaults to no output instead of
//! `console.error`; `onChunk`, `onFinish`, `onStepFinish`, `onAbort`, `experimental_transform`,
//! `prepareStep`, `experimental_output`, timeouts and telemetry are not ported (no caller).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use zc_rt::registry::{self, Handle};
use zc_rt::{CancelReason, CancelToken, Clock, Mailbox, RtError, Sender, SystemClock, mailbox};

use crate::error::AiError;
use crate::generate_text::{
    CallInput, Include, StepContent, StepResponse, StepResult, WarningLogger, prepare_call,
    request_json,
};
use crate::prompt::{CallSettings, ModelMessage, PromptInput, SystemPrompt, prepare_call_settings};
use crate::retry::{prepare_retries, retry_with_exponential_backoff};
use crate::tools::{
    ToolKind, ToolSet, TypedToolCall, TypedToolOutput, execute_tool_call, find_tool,
    invalid_tool_call_error, is_approval_needed, parse_tool_call,
};
use crate::types::{
    FileData, HeaderList, LanguageModel, ProviderMetadata, ProviderOptions, RequestInfo, Source,
    StreamPart, ToolChoice, UnifiedFinishReason, Warning,
};
use crate::usage::{
    LanguageModelUsage, add_language_model_usage, as_language_model_usage,
    create_null_language_model_usage,
};
use crate::util::{IdGenerator, create_id_generator};

/// A part of `fullStream` (`TextStreamPart<ToolSet>`).
#[derive(Debug, Clone)]
pub enum TextStreamPart {
    /// The stream started.
    Start,
    /// A step started (before its first provider part).
    StartStep {
        /// The request of the step.
        request: RequestInfo,
        /// The provider's warnings.
        warnings: Vec<Warning>,
    },
    /// A text block starts.
    TextStart {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Text (never empty).
    TextDelta {
        /// The block id.
        id: String,
        /// The text.
        text: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A text block ends.
    TextEnd {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A reasoning block starts.
    ReasoningStart {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Reasoning text.
    ReasoningDelta {
        /// The block id.
        id: String,
        /// The text.
        text: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A reasoning block ends.
    ReasoningEnd {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Tool input starts streaming.
    ToolInputStart {
        /// The tool call id.
        id: String,
        /// The tool name.
        tool_name: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
        /// Provider-executed.
        provider_executed: Option<bool>,
        /// Dynamic tool (`false` for tool-set tools and unknown tools).
        dynamic: bool,
        /// The tool's title.
        title: Option<String>,
    },
    /// A piece of tool input JSON.
    ToolInputDelta {
        /// The tool call id.
        id: String,
        /// The JSON piece.
        delta: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Tool input complete.
    ToolInputEnd {
        /// The tool call id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A parsed tool call.
    ToolCall(Box<TypedToolCall>),
    /// A tool result.
    ToolResult(Box<TypedToolOutput>),
    /// A tool error.
    ToolError(Box<TypedToolOutput>),
    /// A tool approval request.
    ToolApprovalRequest {
        /// The approval id.
        approval_id: String,
        /// The call.
        tool_call: Box<TypedToolCall>,
    },
    /// A source.
    Source(Source),
    /// A generated file.
    File {
        /// The media type.
        media_type: String,
        /// The data.
        data: FileData,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A step finished.
    FinishStep {
        /// The unified finish reason.
        finish_reason: UnifiedFinishReason,
        /// The provider's raw finish reason.
        raw_finish_reason: Option<String>,
        /// The step's usage.
        usage: Box<LanguageModelUsage>,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
        /// The step's response metadata and headers.
        response: Box<StepResponse>,
    },
    /// The stream finished.
    Finish {
        /// The unified finish reason.
        finish_reason: UnifiedFinishReason,
        /// The raw finish reason.
        raw_finish_reason: Option<String>,
        /// The usage of all steps.
        total_usage: Box<LanguageModelUsage>,
    },
    /// The stream was aborted (last part).
    Abort {
        /// The abort reason's message.
        reason: Option<String>,
    },
    /// An error (the stream may continue).
    Error {
        /// The error.
        error: AiError,
    },
    /// A raw provider chunk.
    Raw {
        /// The chunk.
        raw_value: Option<Value>,
    },
}

fn usage_json(usage: &LanguageModelUsage) -> Value {
    crate::types::to_value(usage)
}

fn with_meta(out: &mut Map<String, Value>, meta: &Option<ProviderMetadata>) {
    if let Some(meta) = meta {
        out.insert("providerMetadata".into(), Value::Object(meta.clone()));
    }
}

impl TextStreamPart {
    /// The `type` of the part.
    pub fn kind(&self) -> &'static str {
        match self {
            TextStreamPart::Start => "start",
            TextStreamPart::StartStep { .. } => "start-step",
            TextStreamPart::TextStart { .. } => "text-start",
            TextStreamPart::TextDelta { .. } => "text-delta",
            TextStreamPart::TextEnd { .. } => "text-end",
            TextStreamPart::ReasoningStart { .. } => "reasoning-start",
            TextStreamPart::ReasoningDelta { .. } => "reasoning-delta",
            TextStreamPart::ReasoningEnd { .. } => "reasoning-end",
            TextStreamPart::ToolInputStart { .. } => "tool-input-start",
            TextStreamPart::ToolInputDelta { .. } => "tool-input-delta",
            TextStreamPart::ToolInputEnd { .. } => "tool-input-end",
            TextStreamPart::ToolCall(_) => "tool-call",
            TextStreamPart::ToolResult(_) => "tool-result",
            TextStreamPart::ToolError(_) => "tool-error",
            TextStreamPart::ToolApprovalRequest { .. } => "tool-approval-request",
            TextStreamPart::Source(_) => "source",
            TextStreamPart::File { .. } => "file",
            TextStreamPart::FinishStep { .. } => "finish-step",
            TextStreamPart::Finish { .. } => "finish",
            TextStreamPart::Abort { .. } => "abort",
            TextStreamPart::Error { .. } => "error",
            TextStreamPart::Raw { .. } => "raw",
        }
    }

    /// The JSON of the TypeScript part object (the differential tests compare it).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("type".into(), self.kind().into());
        match self {
            TextStreamPart::Start => {}
            TextStreamPart::StartStep { request, warnings } => {
                out.insert("request".into(), request_json(request));
                out.insert("warnings".into(), crate::types::to_value(warnings));
            }
            TextStreamPart::TextStart {
                id,
                provider_metadata,
            }
            | TextStreamPart::TextEnd {
                id,
                provider_metadata,
            }
            | TextStreamPart::ReasoningStart {
                id,
                provider_metadata,
            }
            | TextStreamPart::ReasoningEnd {
                id,
                provider_metadata,
            }
            | TextStreamPart::ToolInputEnd {
                id,
                provider_metadata,
            } => {
                out.insert("id".into(), Value::String(id.clone()));
                with_meta(&mut out, provider_metadata);
            }
            TextStreamPart::TextDelta {
                id,
                text,
                provider_metadata,
            }
            | TextStreamPart::ReasoningDelta {
                id,
                text,
                provider_metadata,
            } => {
                out.insert("id".into(), Value::String(id.clone()));
                out.insert("text".into(), Value::String(text.clone()));
                with_meta(&mut out, provider_metadata);
            }
            TextStreamPart::ToolInputStart {
                id,
                tool_name,
                provider_metadata,
                provider_executed,
                dynamic,
                title,
            } => {
                out.insert("id".into(), Value::String(id.clone()));
                out.insert("toolName".into(), Value::String(tool_name.clone()));
                with_meta(&mut out, provider_metadata);
                if let Some(flag) = provider_executed {
                    out.insert("providerExecuted".into(), (*flag).into());
                }
                out.insert("dynamic".into(), (*dynamic).into());
                if let Some(title) = title {
                    out.insert("title".into(), Value::String(title.clone()));
                }
            }
            TextStreamPart::ToolInputDelta {
                id,
                delta,
                provider_metadata,
            } => {
                out.insert("id".into(), Value::String(id.clone()));
                out.insert("delta".into(), Value::String(delta.clone()));
                with_meta(&mut out, provider_metadata);
            }
            TextStreamPart::ToolCall(call) => return call.to_json(),
            TextStreamPart::ToolResult(output) | TextStreamPart::ToolError(output) => {
                return output.to_json();
            }
            TextStreamPart::ToolApprovalRequest {
                approval_id,
                tool_call,
            } => {
                out.insert("approvalId".into(), Value::String(approval_id.clone()));
                out.insert("toolCall".into(), tool_call.to_json());
            }
            TextStreamPart::Source(source) => {
                if let Value::Object(map) = crate::types::to_value(source) {
                    out.extend(map);
                }
            }
            TextStreamPart::File {
                media_type,
                data,
                provider_metadata,
            } => {
                out.insert(
                    "file".into(),
                    serde_json::json!({ "mediaType": media_type, "data": crate::types::to_value(data) }),
                );
                with_meta(&mut out, provider_metadata);
            }
            TextStreamPart::FinishStep {
                finish_reason,
                raw_finish_reason,
                usage,
                provider_metadata,
                response,
            } => {
                out.insert("finishReason".into(), finish_reason.as_str().into());
                if let Some(raw) = raw_finish_reason {
                    out.insert("rawFinishReason".into(), Value::String(raw.clone()));
                }
                out.insert("usage".into(), usage_json(usage));
                with_meta(&mut out, provider_metadata);
                out.insert("response".into(), response.to_json());
            }
            TextStreamPart::Finish {
                finish_reason,
                raw_finish_reason,
                total_usage,
            } => {
                out.insert("finishReason".into(), finish_reason.as_str().into());
                if let Some(raw) = raw_finish_reason {
                    out.insert("rawFinishReason".into(), Value::String(raw.clone()));
                }
                out.insert("totalUsage".into(), usage_json(total_usage));
            }
            TextStreamPart::Abort { reason } => {
                if let Some(reason) = reason {
                    out.insert("reason".into(), Value::String(reason.clone()));
                }
            }
            TextStreamPart::Error { error } => {
                out.insert("error".into(), error.to_json());
            }
            TextStreamPart::Raw { raw_value } => {
                if let Some(raw) = raw_value {
                    out.insert("rawValue".into(), raw.clone());
                }
            }
        }
        Value::Object(out)
    }
}

/// The state of a promise of the TypeScript result after the stream ended.
#[derive(Debug, Clone)]
pub enum Settled<T> {
    /// Resolved.
    Resolved(T),
    /// Rejected.
    Rejected(AiError),
    /// Never settles (the stream failed before its step finished).
    Pending,
}

impl<T> Settled<T> {
    /// Maps the resolved value.
    pub fn map<U>(&self, f: impl FnOnce(&T) -> U) -> Settled<U> {
        match self {
            Settled::Resolved(value) => Settled::Resolved(f(value)),
            Settled::Rejected(error) => Settled::Rejected(error.clone()),
            Settled::Pending => Settled::Pending,
        }
    }

    /// The value as a `Result`; `Pending` is `None`.
    pub fn result(&self) -> Option<Result<&T, &AiError>> {
        match self {
            Settled::Resolved(value) => Some(Ok(value)),
            Settled::Rejected(error) => Some(Err(error)),
            Settled::Pending => None,
        }
    }
}

/// The aggregates of a finished stream (the promises of `StreamTextResult`).
#[derive(Debug, Clone)]
pub struct StreamTextOutcome {
    /// `steps`.
    pub steps: Settled<Vec<StepResult>>,
    /// `totalUsage`.
    pub total_usage: Settled<LanguageModelUsage>,
    /// `finishReason`.
    pub finish_reason: Settled<UnifiedFinishReason>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Settled<Option<String>>,
}

impl StreamTextOutcome {
    fn pending() -> Self {
        StreamTextOutcome {
            steps: Settled::Pending,
            total_usage: Settled::Pending,
            finish_reason: Settled::Pending,
            raw_finish_reason: Settled::Pending,
        }
    }

    fn rejected(error: AiError) -> Self {
        StreamTextOutcome {
            steps: Settled::Rejected(error.clone()),
            total_usage: Settled::Rejected(error.clone()),
            finish_reason: Settled::Rejected(error.clone()),
            raw_finish_reason: Settled::Rejected(error),
        }
    }

    /// The last step (`finalStep`).
    pub fn final_step(&self) -> Settled<StepResult> {
        match &self.steps {
            Settled::Resolved(steps) => match steps.last() {
                Some(step) => Settled::Resolved(step.clone()),
                None => Settled::Pending,
            },
            Settled::Rejected(error) => Settled::Rejected(error.clone()),
            Settled::Pending => Settled::Pending,
        }
    }

    /// `text`.
    pub fn text(&self) -> Settled<String> {
        self.final_step().map(StepResult::text)
    }

    /// `usage` (of the last step).
    pub fn usage(&self) -> Settled<LanguageModelUsage> {
        self.final_step().map(|s| s.usage.clone())
    }

    /// `providerMetadata`.
    pub fn provider_metadata(&self) -> Settled<Option<ProviderMetadata>> {
        self.final_step().map(|s| s.provider_metadata.clone())
    }

    /// `response`.
    pub fn response(&self) -> Settled<StepResponse> {
        self.final_step().map(|s| s.response.clone())
    }

    /// `request`.
    pub fn request(&self) -> Settled<RequestInfo> {
        self.final_step().map(|s| s.request.clone())
    }
}

/// `onError`: receives every error part.
pub type ErrorCallback = Arc<dyn Fn(&AiError) + Send + Sync>;

/// The options of [`stream_text`] (the subset ZCodium passes, plus test hooks).
#[derive(Clone)]
pub struct StreamTextOptions {
    /// The model.
    pub model: Arc<dyn LanguageModel>,
    /// The `system` option.
    pub system: Option<SystemPrompt>,
    /// The `prompt` option.
    pub prompt: Option<PromptInput>,
    /// The `messages` option.
    pub messages: Option<Vec<ModelMessage>>,
    /// `allowSystemInMessages`.
    pub allow_system_in_messages: Option<bool>,
    /// The tools.
    pub tools: Option<ToolSet>,
    /// The tool choice.
    pub tool_choice: Option<ToolChoice>,
    /// `activeTools`.
    pub active_tools: Option<Vec<String>>,
    /// Sampling settings.
    pub settings: CallSettings,
    /// `maxRetries` (default 2).
    pub max_retries: Option<f64>,
    /// The abort signal.
    pub abort: CancelToken,
    /// Extra headers (passed to the provider as they are).
    pub headers: Option<HeaderList>,
    /// Provider options.
    pub provider_options: Option<ProviderOptions>,
    /// `includeRawChunks`.
    pub include_raw_chunks: bool,
    /// `experimental_include`.
    pub include: Include,
    /// The clock of retry delays and default timestamps.
    pub clock: Arc<dyn Clock>,
    /// The id generator (`_internal.generateId`).
    pub generate_id: Option<IdGenerator>,
    /// `onError`, called for every `error` part.
    pub on_error: Option<ErrorCallback>,
    /// Receives the warnings of each step.
    pub on_warnings: Option<WarningLogger>,
}

impl StreamTextOptions {
    /// Options with these messages and every other option at its default.
    pub fn new(model: Arc<dyn LanguageModel>, messages: Vec<ModelMessage>) -> Self {
        StreamTextOptions {
            model,
            system: None,
            prompt: None,
            messages: Some(messages),
            allow_system_in_messages: None,
            tools: None,
            tool_choice: None,
            active_tools: None,
            settings: CallSettings::default(),
            max_retries: None,
            abort: CancelToken::new(),
            headers: None,
            provider_options: None,
            include_raw_chunks: false,
            include: Include::default(),
            clock: Arc::new(SystemClock::new()),
            generate_id: None,
            on_error: None,
            on_warnings: None,
        }
    }
}

/// What the worker posts.
enum Item {
    Part(TextStreamPart),
    Failed(AiError),
    End,
}

/// The result of [`stream_text`]: the parts, then the aggregates.
///
/// The abort check of the SDK's `pull` and its event processor run here, on the parts the caller
/// takes: a part taken after the abort signal fired becomes the `abort` part, and the aggregates
/// record exactly the parts the caller saw (the worker may have read ahead).
pub struct StreamTextResult {
    mailbox: Mailbox<Item>,
    stop: CancelToken,
    abort: CancelToken,
    processor: Processor,
    queued: VecDeque<TextStreamPart>,
    outcome: Option<StreamTextOutcome>,
    worker: Option<Handle<()>>,
}

/// What [`StreamTextResult::next_timeout`] observed.
#[derive(Debug)]
pub enum NextPart {
    /// A part.
    Part(TextStreamPart),
    /// The stream ended normally.
    End,
    /// No part within the timeout.
    TimedOut,
}

impl StreamTextResult {
    /// `pull` plus the event processor for one item of the worker.
    fn take(&mut self, item: Item) -> Result<Option<TextStreamPart>, AiError> {
        match item {
            Item::Part(_) if self.abort.is_cancelled() => Ok(Some(self.close_aborted())),
            Item::Part(part) => {
                if let Some(error) = self.processor.process(&part) {
                    self.queued.push_back(TextStreamPart::Error { error });
                }
                Ok(Some(part))
            }
            Item::Failed(error) if error.is_abort() && self.abort.is_cancelled() => {
                Ok(Some(self.close_aborted()))
            }
            Item::Failed(error) => {
                self.stop.cancel(CancelReason::Superseded);
                self.outcome = Some(StreamTextOutcome::pending());
                Err(error)
            }
            Item::End => {
                self.outcome = Some(self.processor.outcome(&self.abort));
                Ok(None)
            }
        }
    }

    /// The `abort` part (the reason's message) and the end of the stream.
    fn close_aborted(&mut self) -> TextStreamPart {
        self.stop.cancel(CancelReason::Superseded);
        self.outcome = Some(self.processor.outcome(&self.abort));
        TextStreamPart::Abort {
            reason: self.abort.reason().map(|reason| reason.to_string()),
        }
    }

    /// The next part of `fullStream`; `Ok(None)` at the end; `Err` when the stream failed
    /// (the iterator throws). `cancel` only stops this wait (use the abort signal to abort).
    pub fn next(&mut self, cancel: &CancelToken) -> Result<Option<TextStreamPart>, AiError> {
        if let Some(part) = self.queued.pop_front() {
            return Ok(Some(part));
        }
        if self.outcome.is_some() {
            return Ok(None);
        }
        match self.mailbox.recv(cancel) {
            Ok(item) => self.take(item),
            Err(RtError::Cancelled(reason)) => Err(AiError::Cancelled(reason)),
            Err(_) => self.worker_gone(),
        }
    }

    /// Like [`StreamTextResult::next`], giving up after `timeout` (the stream idle timeout).
    pub fn next_timeout(
        &mut self,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<NextPart, AiError> {
        if let Some(part) = self.queued.pop_front() {
            return Ok(NextPart::Part(part));
        }
        if self.outcome.is_some() {
            return Ok(NextPart::End);
        }
        match self.mailbox.recv_timeout(timeout, cancel) {
            Ok(Some(item)) => Ok(match self.take(item)? {
                Some(part) => NextPart::Part(part),
                None => NextPart::End,
            }),
            Ok(None) => Ok(NextPart::TimedOut),
            Err(RtError::Cancelled(reason)) => Err(AiError::Cancelled(reason)),
            Err(_) => self.worker_gone(),
        }
    }

    fn worker_gone<T>(&mut self) -> Result<T, AiError> {
        self.outcome = Some(StreamTextOutcome::pending());
        let message = match self.worker.take().map(Handle::join) {
            Some(Err(_)) => "the stream_text worker panicked",
            _ => "the stream_text worker ended without a result",
        };
        Err(AiError::Message(message.into()))
    }

    /// Reads the stream to its end (`consumeStream`), ignoring a stream failure.
    pub fn consume_stream(&mut self) {
        let cancel = CancelToken::new();
        while let Ok(Some(_)) = self.next(&cancel) {}
    }

    /// The aggregates, once the stream ended (`None` before).
    pub fn outcome(&self) -> Option<&StreamTextOutcome> {
        self.outcome.as_ref()
    }
}

impl Drop for StreamTextResult {
    fn drop(&mut self) {
        self.stop.cancel(CancelReason::Superseded);
    }
}

/// `streamText(options)`: validates the retry and sampling settings (those errors are returned
/// at once, as the SDK throws them synchronously) and starts the worker.
pub fn stream_text(options: StreamTextOptions) -> Result<StreamTextResult, AiError> {
    let max_retries = prepare_retries(options.max_retries)?;
    prepare_call_settings(&options.settings)?;
    let (sender, mailbox) = mailbox();
    let stop = CancelToken::new();
    let cancel = CancelToken::any(&[options.abort.clone(), stop.clone()]);
    let processor = Processor::new(&options);
    let abort = options.abort.clone();
    let worker = registry::spawn("zc-aisdk-stream-text", move || {
        let run = Run::new(options, sender, cancel);
        run.execute(max_retries);
    });
    Ok(StreamTextResult {
        mailbox,
        stop,
        abort,
        processor,
        queued: VecDeque::new(),
        outcome: None,
        worker: Some(worker),
    })
}

/// The event processor of the SDK (`eventProcessor` of `DefaultStreamTextResult`): records the
/// content of the current step, the finished steps and the totals of `finish`.
struct Processor {
    on_error: Option<ErrorCallback>,
    on_warnings: Option<WarningLogger>,
    provider: String,
    model_id: String,
    content: Vec<StepContent>,
    open_text: Vec<(String, usize)>,
    open_reasoning: Vec<(String, usize)>,
    request: RequestInfo,
    warnings: Vec<Warning>,
    steps: Vec<StepResult>,
    recorded_total: Option<RecordedTotal>,
}

/// The worker: sends the request and turns provider parts into stream parts.
struct Run {
    options: StreamTextOptions,
    sender: Sender<Item>,
    cancel: CancelToken,
    generate_id: IdGenerator,
}

/// What the `finish` part recorded.
#[derive(Clone)]
struct RecordedTotal {
    finish_reason: UnifiedFinishReason,
    raw_finish_reason: Option<String>,
    total_usage: LanguageModelUsage,
}

/// How the worker's step ended early.
enum Stop {
    /// The provider stream failed (or was cancelled).
    Failed(AiError),
    /// The result was dropped.
    Dropped,
}

impl Processor {
    fn new(options: &StreamTextOptions) -> Self {
        Processor {
            on_error: options.on_error.clone(),
            on_warnings: options.on_warnings.clone(),
            provider: options.model.provider().to_string(),
            model_id: options.model.model_id().to_string(),
            content: Vec::new(),
            open_text: Vec::new(),
            open_reasoning: Vec::new(),
            request: RequestInfo::default(),
            warnings: Vec::new(),
            steps: Vec::new(),
            recorded_total: None,
        }
    }

    /// Records one part; returns the `... part X not found` error the SDK injects after a delta
    /// or end whose start it never saw.
    fn process(&mut self, part: &TextStreamPart) -> Option<AiError> {
        match part {
            TextStreamPart::Error { error } => {
                if let Some(on_error) = &self.on_error {
                    on_error(error);
                }
            }
            TextStreamPart::TextStart {
                id,
                provider_metadata,
            } => {
                self.content.push(StepContent::Text {
                    text: String::new(),
                    provider_metadata: provider_metadata.clone(),
                });
                self.open_text.push((id.clone(), self.content.len() - 1));
            }
            TextStreamPart::TextDelta {
                id,
                provider_metadata,
                ..
            }
            | TextStreamPart::TextEnd {
                id,
                provider_metadata,
            } => {
                return self.update_open(id, part, provider_metadata, false);
            }
            TextStreamPart::ReasoningStart {
                id,
                provider_metadata,
            } => {
                self.content.push(StepContent::Reasoning {
                    text: String::new(),
                    provider_metadata: provider_metadata.clone(),
                });
                self.open_reasoning
                    .push((id.clone(), self.content.len() - 1));
            }
            TextStreamPart::ReasoningDelta {
                id,
                provider_metadata,
                ..
            }
            | TextStreamPart::ReasoningEnd {
                id,
                provider_metadata,
            } => {
                return self.update_open(id, part, provider_metadata, true);
            }
            TextStreamPart::File {
                media_type,
                data,
                provider_metadata,
            } => self.content.push(StepContent::File {
                media_type: media_type.clone(),
                data: data.clone(),
                provider_metadata: provider_metadata.clone(),
            }),
            TextStreamPart::Source(source) => {
                self.content.push(StepContent::Source(source.clone()))
            }
            TextStreamPart::ToolCall(call) => {
                self.content.push(StepContent::ToolCall(call.clone()))
            }
            TextStreamPart::ToolResult(output) | TextStreamPart::ToolError(output) => {
                self.content.push(StepContent::ToolOutput(output.clone()))
            }
            TextStreamPart::ToolApprovalRequest {
                approval_id,
                tool_call,
            } => self.content.push(StepContent::ToolApprovalRequest {
                approval_id: approval_id.clone(),
                tool_call: tool_call.clone(),
            }),
            TextStreamPart::StartStep { request, warnings } => {
                self.content.clear();
                self.open_text.clear();
                self.open_reasoning.clear();
                self.request = request.clone();
                self.warnings = warnings.clone();
            }
            TextStreamPart::FinishStep {
                finish_reason,
                raw_finish_reason,
                usage,
                provider_metadata,
                response,
            } => {
                if let Some(logger) = &self.on_warnings
                    && !self.warnings.is_empty()
                {
                    logger(&self.warnings, &self.provider, &self.model_id);
                }
                self.steps.push(StepResult {
                    step_number: self.steps.len(),
                    content: std::mem::take(&mut self.content),
                    finish_reason: *finish_reason,
                    raw_finish_reason: raw_finish_reason.clone(),
                    usage: (**usage).clone(),
                    warnings: self.warnings.clone(),
                    request: self.request.clone(),
                    response: (**response).clone(),
                    provider_metadata: provider_metadata.clone(),
                });
            }
            TextStreamPart::Finish {
                finish_reason,
                raw_finish_reason,
                total_usage,
            } => {
                self.recorded_total = Some(RecordedTotal {
                    finish_reason: *finish_reason,
                    raw_finish_reason: raw_finish_reason.clone(),
                    total_usage: (**total_usage).clone(),
                });
            }
            _ => {}
        }
        None
    }

    fn update_open(
        &mut self,
        id: &str,
        part: &TextStreamPart,
        provider_metadata: &Option<ProviderMetadata>,
        reasoning: bool,
    ) -> Option<AiError> {
        let open = if reasoning {
            &mut self.open_reasoning
        } else {
            &mut self.open_text
        };
        let Some(position) = open.iter().position(|(open_id, _)| open_id == id) else {
            let kind = if reasoning { "reasoning" } else { "text" };
            return Some(AiError::Value(Value::String(format!(
                "{kind} part {id} not found"
            ))));
        };
        let index = open[position].1;
        let ends = matches!(
            part,
            TextStreamPart::TextEnd { .. } | TextStreamPart::ReasoningEnd { .. }
        );
        if ends {
            open.remove(position);
        }
        let delta = match part {
            TextStreamPart::TextDelta { text, .. }
            | TextStreamPart::ReasoningDelta { text, .. } => Some(text.as_str()),
            _ => None,
        };
        if let Some(
            StepContent::Text {
                text,
                provider_metadata: meta,
            }
            | StepContent::Reasoning {
                text,
                provider_metadata: meta,
            },
        ) = self.content.get_mut(index)
        {
            if let Some(delta) = delta {
                text.push_str(delta);
            }
            if provider_metadata.is_some() {
                *meta = provider_metadata.clone();
            }
        }
        None
    }

    /// The event processor's `flush`: the aggregates of a stream that closed.
    fn outcome(&self, abort: &CancelToken) -> StreamTextOutcome {
        if self.steps.is_empty() {
            let error = match abort.reason() {
                Some(reason) => AiError::Cancelled(reason),
                None => AiError::NoOutputGenerated {
                    message: "No output generated. Check the stream for errors.".into(),
                },
            };
            return StreamTextOutcome::rejected(error);
        }
        let recorded = self.recorded_total.clone().unwrap_or(RecordedTotal {
            finish_reason: UnifiedFinishReason::Other,
            raw_finish_reason: None,
            total_usage: create_null_language_model_usage(),
        });
        StreamTextOutcome {
            steps: Settled::Resolved(self.steps.clone()),
            total_usage: Settled::Resolved(recorded.total_usage),
            finish_reason: Settled::Resolved(recorded.finish_reason),
            raw_finish_reason: Settled::Resolved(recorded.raw_finish_reason),
        }
    }
}

impl Run {
    fn new(options: StreamTextOptions, sender: Sender<Item>, cancel: CancelToken) -> Self {
        let generate_id = options
            .generate_id
            .clone()
            .unwrap_or_else(|| create_id_generator(Some("aitxt"), 24));
        Run {
            options,
            sender,
            cancel,
            generate_id,
        }
    }

    fn emit(&self, part: TextStreamPart) -> Result<(), Stop> {
        self.sender
            .send(Item::Part(part))
            .map_err(|_| Stop::Dropped)
    }

    fn execute(&self, max_retries: u32) {
        if self.emit(TextStreamPart::Start).is_err() {
            return;
        }
        let _ = match self.step(max_retries) {
            Ok(()) => self.sender.send(Item::End),
            Err(Stop::Failed(error)) => self.sender.send(Item::Failed(error)),
            Err(Stop::Dropped) => Ok(()),
        };
    }

    /// An error before the provider stream exists: one `error` part, then a normal end (the
    /// `.catch` of the SDK's `recordSpan`).
    fn fail_early(&self, error: AiError) -> Result<(), Stop> {
        self.emit(TextStreamPart::Error { error })
    }

    fn step(&self, max_retries: u32) -> Result<(), Stop> {
        let tools = self.options.tools.clone();
        let prepared = prepare_call(CallInput {
            system: self.options.system.clone(),
            prompt: self.options.prompt.clone(),
            messages: self.options.messages.clone(),
            allow_system_in_messages: self.options.allow_system_in_messages,
            tools: tools.as_ref(),
            tool_choice: self.options.tool_choice.as_ref(),
            active_tools: self.options.active_tools.as_deref(),
            settings: &self.options.settings,
        });
        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.fail_early(error),
        };
        prepared.options.provider_options = self.options.provider_options.clone();
        prepared.options.headers = self.options.headers.clone();
        prepared.options.include_raw_chunks = Some(self.options.include_raw_chunks);
        let model = self.options.model.clone();
        let cancel = self.cancel.clone();
        let started = retry_with_exponential_backoff(
            max_retries,
            self.options.clock.as_ref(),
            &cancel,
            || model.do_stream(prepared.options.clone(), &cancel),
        );
        let mut result = match started {
            Ok(result) => result,
            Err(error) => return self.fail_early(error),
        };
        let request = if self.options.include.request_body.unwrap_or(true) {
            result.request.clone()
        } else {
            RequestInfo { body: None }
        };
        let mut response = StepResponse {
            id: (self.generate_id)(),
            timestamp: self.options.clock.wall_ms(),
            model_id: model.model_id().to_string(),
            headers: result.response.headers.clone(),
            body: None,
        };
        let mut warnings: Option<Vec<Warning>> = None;
        let mut first = true;
        let mut finish_reason = UnifiedFinishReason::Other;
        let mut raw_finish_reason: Option<String> = None;
        let mut usage = create_null_language_model_usage();
        let mut provider_metadata: Option<ProviderMetadata> = None;
        let mut tool_inputs: Vec<(String, Value)> = Vec::new();
        let mut step_calls: Vec<Box<TypedToolCall>> = Vec::new();
        loop {
            let part = match result.stream.next(&cancel) {
                Ok(Some(part)) => part,
                Ok(None) => break,
                Err(error) => return Err(Stop::Failed(error)),
            };
            if let StreamPart::StreamStart { warnings: list } = &part {
                warnings = Some(list.clone());
                continue;
            }
            if first {
                first = false;
                self.emit(TextStreamPart::StartStep {
                    request: request.clone(),
                    warnings: warnings.clone().unwrap_or_default(),
                })?;
            }
            match part {
                StreamPart::StreamStart { .. } => {}
                StreamPart::TextStart {
                    id,
                    provider_metadata,
                } => self.emit(TextStreamPart::TextStart {
                    id,
                    provider_metadata,
                })?,
                StreamPart::TextEnd {
                    id,
                    provider_metadata,
                } => self.emit(TextStreamPart::TextEnd {
                    id,
                    provider_metadata,
                })?,
                StreamPart::TextDelta {
                    id,
                    delta,
                    provider_metadata,
                } => {
                    if !delta.is_empty() {
                        self.emit(TextStreamPart::TextDelta {
                            id,
                            text: delta,
                            provider_metadata,
                        })?;
                    }
                }
                StreamPart::ReasoningStart {
                    id,
                    provider_metadata,
                } => self.emit(TextStreamPart::ReasoningStart {
                    id,
                    provider_metadata,
                })?,
                StreamPart::ReasoningEnd {
                    id,
                    provider_metadata,
                } => self.emit(TextStreamPart::ReasoningEnd {
                    id,
                    provider_metadata,
                })?,
                StreamPart::ReasoningDelta {
                    id,
                    delta,
                    provider_metadata,
                } => self.emit(TextStreamPart::ReasoningDelta {
                    id,
                    text: delta,
                    provider_metadata,
                })?,
                StreamPart::ToolInputStart {
                    id,
                    tool_name,
                    provider_metadata,
                    provider_executed,
                    dynamic,
                    title: _,
                } => {
                    let tool = find_tool(tools.as_ref(), &tool_name);
                    let dynamic = dynamic
                        .unwrap_or_else(|| tool.is_some_and(|t| t.kind == ToolKind::Dynamic));
                    self.emit(TextStreamPart::ToolInputStart {
                        id,
                        tool_name,
                        provider_metadata,
                        provider_executed,
                        dynamic,
                        title: tool.and_then(|t| t.title.clone()),
                    })?;
                }
                StreamPart::ToolInputDelta {
                    id,
                    delta,
                    provider_metadata,
                } => self.emit(TextStreamPart::ToolInputDelta {
                    id,
                    delta,
                    provider_metadata,
                })?,
                StreamPart::ToolInputEnd {
                    id,
                    provider_metadata,
                } => {
                    self.emit(TextStreamPart::ToolInputEnd {
                        id,
                        provider_metadata,
                    })?;
                }
                StreamPart::ToolApprovalRequest(request) => {
                    let call = step_calls
                        .iter()
                        .find(|c| c.tool_call_id == request.tool_call_id);
                    match call {
                        Some(tool_call) => self.emit(TextStreamPart::ToolApprovalRequest {
                            approval_id: request.approval_id,
                            tool_call: tool_call.clone(),
                        })?,
                        None => self.emit(TextStreamPart::Error {
                            error: AiError::Message(format!(
                                "Tool call {} not found for approval request {}.",
                                request.tool_call_id, request.approval_id
                            )),
                        })?,
                    }
                }
                StreamPart::ToolCall(call) => {
                    let parsed = Box::new(parse_tool_call(&call, tools.as_ref()));
                    step_calls.push(parsed.clone());
                    self.emit(TextStreamPart::ToolCall(parsed.clone()))?;
                    if parsed.invalid == Some(true) {
                        self.emit(TextStreamPart::ToolError(Box::new(
                            invalid_tool_call_error(&parsed),
                        )))?;
                        continue;
                    }
                    let Some(tool) = find_tool(tools.as_ref(), &parsed.tool_name) else {
                        continue;
                    };
                    if is_approval_needed(tool) {
                        let approval_id = (self.generate_id)();
                        self.emit(TextStreamPart::ToolApprovalRequest {
                            approval_id,
                            tool_call: parsed,
                        })?;
                        continue;
                    }
                    tool_inputs.push((parsed.tool_call_id.clone(), parsed.input.clone()));
                    if tool.execute.is_some() && parsed.provider_executed != Some(true) {
                        let _execution_id = (self.generate_id)();
                        if let Some(output) =
                            execute_tool_call(&parsed, tools.as_ref(), &prepared.messages, &cancel)
                        {
                            let part = if output.is_error {
                                TextStreamPart::ToolError(Box::new(output))
                            } else {
                                TextStreamPart::ToolResult(Box::new(output))
                            };
                            self.emit(part)?;
                        }
                    }
                }
                StreamPart::ToolResult(provider_result) => {
                    let input = tool_inputs
                        .iter()
                        .find(|(id, _)| *id == provider_result.tool_call_id)
                        .map(|(_, input)| input.clone())
                        .unwrap_or(Value::Null);
                    let is_error = provider_result.is_error == Some(true);
                    let output = TypedToolOutput {
                        is_error,
                        tool_call_id: provider_result.tool_call_id,
                        tool_name: provider_result.tool_name,
                        input,
                        output: (!is_error).then(|| provider_result.result.clone()),
                        error: is_error.then(|| AiError::Value(provider_result.result)),
                        provider_executed: Some(true),
                        dynamic: provider_result.dynamic,
                        provider_metadata: provider_result.provider_metadata,
                    };
                    let output = Box::new(output);
                    self.emit(if is_error {
                        TextStreamPart::ToolError(output)
                    } else {
                        TextStreamPart::ToolResult(output)
                    })?;
                }
                StreamPart::ResponseMetadata(meta) => {
                    if let Some(id) = meta.id {
                        response.id = id;
                    }
                    if let Some(timestamp) = meta.timestamp {
                        response.timestamp = timestamp;
                    }
                    if let Some(model_id) = meta.model_id {
                        response.model_id = model_id;
                    }
                }
                StreamPart::Finish {
                    usage: step_usage,
                    finish_reason: reason,
                    provider_metadata: meta,
                } => {
                    usage = as_language_model_usage(&step_usage);
                    finish_reason = reason.unified;
                    raw_finish_reason = reason.raw;
                    provider_metadata = meta;
                }
                StreamPart::File {
                    media_type,
                    data,
                    provider_metadata,
                } => self.emit(TextStreamPart::File {
                    media_type,
                    data,
                    provider_metadata,
                })?,
                StreamPart::Source(source) => self.emit(TextStreamPart::Source(source))?,
                StreamPart::Error { error } => {
                    finish_reason = UnifiedFinishReason::Error;
                    self.emit(TextStreamPart::Error { error })?;
                }
                StreamPart::Raw { raw_value } => {
                    if self.options.include_raw_chunks {
                        self.emit(TextStreamPart::Raw { raw_value })?;
                    }
                }
            }
        }
        let total = add_language_model_usage(&create_null_language_model_usage(), &usage);
        self.emit(TextStreamPart::FinishStep {
            finish_reason,
            raw_finish_reason: raw_finish_reason.clone(),
            usage: Box::new(usage),
            provider_metadata,
            response: Box::new(response),
        })?;
        self.emit(TextStreamPart::Finish {
            finish_reason,
            raw_finish_reason,
            total_usage: Box::new(total),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parts_print_like_the_typescript_objects() {
        let part = TextStreamPart::TextDelta {
            id: "txt-0".into(),
            text: "hi".into(),
            provider_metadata: None,
        };
        assert_eq!(
            part.to_json(),
            json!({"type": "text-delta", "id": "txt-0", "text": "hi"})
        );
        let abort = TextStreamPart::Abort {
            reason: Some("This operation was aborted".into()),
        };
        assert_eq!(
            abort.to_json(),
            json!({"type": "abort", "reason": "This operation was aborted"})
        );
        let finish = TextStreamPart::Finish {
            finish_reason: UnifiedFinishReason::Stop,
            raw_finish_reason: Some("stop".into()),
            total_usage: Box::new(create_null_language_model_usage()),
        };
        assert_eq!(
            finish.to_json(),
            json!({"type": "finish", "finishReason": "stop", "rawFinishReason": "stop",
                "totalUsage": {"inputTokenDetails": {}, "outputTokenDetails": {}}})
        );
    }

    #[test]
    fn settled_maps() {
        let value: Settled<u32> = Settled::Resolved(2);
        assert!(matches!(value.map(|v| v * 2), Settled::Resolved(4)));
        let pending: Settled<u32> = Settled::Pending;
        assert!(pending.result().is_none());
    }
}
