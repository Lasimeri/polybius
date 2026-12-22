//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-stream.ts` (1,718 lines): the
//! streaming runner. One logical request runs as up to `maxAttempts` physical requests; events
//! before the first retry boundary are held so that a failed attempt can be replayed unseen.
//!
//! Differences from the TypeScript:
//! - The async generator is a worker thread (spawned through `zc_rt::registry`) that hands each
//!   event to the consumer through a mailbox and then waits for the next demand, so it runs
//!   exactly as far as the consumer has pulled (a JavaScript generator only runs inside
//!   `next()`). [`RunStreamText::next`] is the generator's `next`; dropping the stream is
//!   `return()`: the worker's next yield fails and the attempt's `finally` runs.
//! - A thrown value is its JSON record (see the error model in `lanes/t15/STATUS.md`); the
//!   generator's own errors are `AiSdkModelAdapterError`.
//! - `Date.now()` is the input's clock (`wall_ms`); `Math.random()` of the retry delay is
//!   `runner_retry::random_unit`.
//! - Account features (docs/PORTING.md section 7) are not ported: `AccountRequestRetry` never
//!   claims a failure (no project-token refresh, no extra attempts), there is no off-peak queue
//!   decision, and `RuntimeHeadersRefreshError` never arises; every attempt uses the configured
//!   headers and key.
//! - `closeStreamIteratorBestEffort`: dropping the SDK stream is `iterator.return()` (its drop
//!   stops the SDK worker); the awaited form drains `consumeStream` on a thread for at most
//!   `STREAM_ATTEMPT_CLEANUP_TIMEOUT_MS`.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::stream_text::{Settled, TextStreamPart};
use zc_contracts::Logger;
use zc_contracts::model::index::{
    CompactStreamBoundary, ModelErrorCode, ModelFailureReason, ModelInputMessage,
    ModelNetworkStatusBase, ModelNetworkStatusEvent, ModelRequestBaseStatusEvent,
    ModelRequestCompletedStatusEvent, ModelRequestFailedStatusEvent, ModelRequestTarget,
    ModelRetryReason, ModelRetryScheduledStatusEvent, ModelStatusSink, ModelStreamEvent,
    ModelStreamStalledStatusEvent, ModelTelemetryMilestoneStatusEvent, ModelTransportKind,
    ModelUsage,
};
use zc_contracts::telemetry::index::ModelApiErrorPhase;
use zc_rt::mailbox::{Mailbox, Sender, mailbox};
use zc_rt::{CancelReason, CancelToken, Clock};

use super::anthropic_request_metadata::resolve_anthropic_request_metadata_user_id;
use super::empty_completion_retry::{
    ScheduleEmptyCompletionRetryInput, can_retry_empty_completion, schedule_empty_completion_retry,
};
use super::errors::AiSdkModelAdapterError;
use super::failure_classifier::{
    ClassifiedModelFailure, classify_model_failure, find_provider_business_error,
    inspect_provider_failure, is_model_stream_idle_timeout_record,
};
use super::failure_inspection::{
    HeaderRecord, get_error_code, get_http_response_status, get_response_headers,
    unwrap_retry_error,
};
use super::model_execution::{AiSdkProviderKind, EnvRecord, thrown_error_record};
use super::provider_finish_business_error::{
    DetectProviderBusinessFinishErrorOptions, detect_provider_business_finish_error,
};
use super::reasoning_history_normalization::repair_reasoning_history_after_signature_rejection;
use super::request_admission::{AdmitAttemptInput, AttemptAdmission, admit_attempt};
use super::request_security::ModelRequestObservationSource;
use super::request_security_edition::recovery::{
    RequestVerificationEmptyStreamInput, create_request_verification_empty_stream_error,
    is_request_verification_rejection,
};
use super::retry_budget::{
    retry_attempt_loop_continues, retry_budget_allows, retry_budget_max_attempts,
};
use super::retry_policy::ResolvedAiSdkModelRetryOptions;
use super::runner_debug::{
    RecordStreamTextDebugInput, is_development_model_io_env, record_stream_text_debug,
    should_record_model_io,
};
use super::runner_diagnostics::{
    CreateEmptyContextExceededErrorInput, IsZeroOutputModelCompletionInput,
    LogIgnoredStreamChunkInput, LogStreamDiagnosticsInput, LogStreamFailureDiagnosticsInput,
    StreamDiagnostics, create_empty_context_exceeded_error, create_stream_diagnostics,
    is_suspicious_stream_diagnostics, is_zero_output_model_completion, log_ignored_stream_chunk,
    log_stream_diagnostics, log_stream_failure_diagnostics, record_stream_chunk_diagnostic,
    synthetic_finish_source,
};
use super::runner_network_headers::{sanitize_header_record, sanitize_model_network_headers};
use super::runner_normalization::to_model_stream_event;
use super::runner_options::{CreateTextOptionsInput, create_stream_text_options};
use super::runner_retry::{
    LogRetryDelayDecisionInput, TerminalStreamChunkError, calculate_retry_delay,
    log_retry_delay_decision, random_unit, sleep, to_adapter_error,
};
use super::runner_runtime::{
    AiSdkModelRuntime, AiSdkModelTextRequest, AiSdkStreamTextOptions, AiSdkStreamTextResult,
    ResolvedAiSdkModel,
};
use super::runner_runtime_headers::{ResolveModelForAttemptInput, resolve_model_for_attempt};
use super::runner_status::{
    CreateStatusContextInput, ModelStatusContext, PublishModelStatusOptions,
    create_attempt_status_context, create_status_context, publish_admission_admitted,
    publish_admission_queued, publish_model_status, publish_model_telemetry_milestone,
    to_log_context,
};
use super::runner_telemetry::{
    model_failure_status_fields, provider_request_id_from_headers, read_model_failure_error_phase,
};
use super::stream_idle_timeout::{
    LinkedAbortController, ModelStreamIdleTimeoutError, ReadNextOptions,
    ResolveModelStreamIdleTimeoutOptions, StreamReadError, create_linked_abort_controller,
    read_next_with_stream_idle_timeout, resolve_model_stream_idle_timeout_ms,
};
use super::streaming_tool_call_assembler::{
    StreamingToolCallAssembler, StreamingToolCallAssemblerOptions,
};
use super::workflow_model_failure_policy::retry_allowed_by_failure_policy;

/// `StreamFailurePhase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamFailurePhase {
    RequestSetup,
    ResponseBody,
}

impl StreamFailurePhase {
    fn as_str(self) -> &'static str {
        match self {
            StreamFailurePhase::RequestSetup => "request_setup",
            StreamFailurePhase::ResponseBody => "response_body",
        }
    }
}

const STREAM_ATTEMPT_CLEANUP_TIMEOUT_MS: u64 = 1_000;

/// The resolver of the model for each attempt (`resolveModel`).
pub type ResolveModel = Arc<dyn Fn() -> Result<ResolvedAiSdkModel, AiError> + Send + Sync>;

/// The input of [`run_stream_text`].
#[derive(Clone)]
pub struct RunStreamTextInput {
    /// `debugDir`.
    pub debug_dir: Option<String>,
    /// `env`.
    pub env: EnvRecord,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `request`.
    pub request: AiSdkModelTextRequest,
    /// `resolveModel`.
    pub resolve_model: ResolveModel,
    /// `resolved`.
    pub resolved: ResolvedAiSdkModel,
    /// `retry`.
    pub retry: ResolvedAiSdkModelRetryOptions,
    /// `runtime`.
    pub runtime: Arc<dyn AiSdkModelRuntime>,
    /// `statusSink`.
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// `streamIdleTimeoutMs`.
    pub stream_idle_timeout_ms: f64,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: bool,
    /// The clock (`Date.now()`, timers and the backoff sleep).
    pub clock: Arc<dyn Clock>,
}

enum Item {
    Event(Box<ModelStreamEvent>),
    Failed(Box<AiSdkModelAdapterError>),
}

/// The generator of [`run_stream_text`] (`AsyncGenerator<ModelStreamEvent>`).
pub struct RunStreamText {
    events: Mailbox<Item>,
    demand: Option<Sender<()>>,
    done: bool,
}

impl RunStreamText {
    /// The next event; `Ok(None)` once the generator has returned. An error ends the stream.
    /// When `cancel` fires first, the wait ends with a cancelled adapter error.
    pub fn next(
        &mut self,
        cancel: &CancelToken,
    ) -> Result<Option<ModelStreamEvent>, Box<AiSdkModelAdapterError>> {
        if self.done {
            return Ok(None);
        }
        if let Some(demand) = &self.demand
            && demand.send(()).is_err()
        {
            self.done = true;
        }
        match self.events.recv(cancel) {
            Ok(Item::Event(event)) => Ok(Some(*event)),
            Ok(Item::Failed(error)) => {
                self.done = true;
                self.demand = None;
                Err(error)
            }
            Err(zc_rt::RtError::Cancelled(reason)) => Err(Box::new(AiSdkModelAdapterError::new(
                ModelErrorCode::ModelRequestCancelled,
                reason.to_string(),
                None,
            ))),
            Err(_) => {
                self.done = true;
                self.demand = None;
                Ok(None)
            }
        }
    }
}

/// The consumer has closed the generator (`return()` at a `yield`).
struct Closed;

struct Yielder {
    events: Sender<Item>,
    demand: Mailbox<()>,
}

impl Yielder {
    fn wait_demand(&self) -> Result<(), Closed> {
        self.demand.recv(&CancelToken::new()).map_err(|_| Closed)
    }

    fn emit(&self, event: ModelStreamEvent) -> Result<(), Closed> {
        self.events
            .send(Item::Event(Box::new(event)))
            .map_err(|_| Closed)?;
        self.wait_demand()
    }
}

/// `runStreamText`: starts the generator; it runs as the consumer pulls.
pub fn run_stream_text(input: RunStreamTextInput) -> RunStreamText {
    let (event_sender, events) = mailbox();
    let (demand_sender, demand) = mailbox();
    let yielder = Yielder {
        events: event_sender,
        demand,
    };
    let worker = zc_rt::registry::spawn("zc-adapters-run-stream-text", move || {
        if yielder.wait_demand().is_err() {
            return;
        }
        let mut runner = Runner::new(input, &yielder);
        if let Err(error) = runner.run() {
            let _ = yielder.events.send(Item::Failed(error));
        }
    });
    drop(worker);
    RunStreamText {
        events,
        demand: Some(demand_sender),
        done: false,
    }
}

/// A thrown value inside an attempt.
enum Thrown {
    /// An SDK error.
    Ai(Box<AiError>),
    /// An `AiSdkModelAdapterError`.
    Adapter(Box<AiSdkModelAdapterError>),
    /// A `TerminalStreamChunkError`.
    Terminal(Box<TerminalStreamChunkError>),
    /// Any other thrown record.
    Record(Value),
}

impl Thrown {
    fn ai(error: AiError) -> Thrown {
        Thrown::Ai(Box::new(error))
    }

    fn adapter(error: AiSdkModelAdapterError) -> Thrown {
        Thrown::Adapter(Box::new(error))
    }

    fn terminal(adapter_error: AiSdkModelAdapterError) -> Thrown {
        Thrown::Terminal(Box::new(TerminalStreamChunkError { adapter_error }))
    }

    fn record(&self) -> Value {
        match self {
            Thrown::Ai(error) => thrown_error_record(error),
            Thrown::Adapter(error) => adapter_error_record(error),
            Thrown::Terminal(error) => adapter_error_record(&error.adapter_error),
            Thrown::Record(record) => record.clone(),
        }
    }

    fn ai_error(&self) -> Option<&AiError> {
        match self {
            Thrown::Ai(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// The JSON record of an `AiSdkModelAdapterError` (its own fields, as the TypeScript object).
pub(crate) fn adapter_error_record(error: &AiSdkModelAdapterError) -> Value {
    let mut record = Map::new();
    record.insert("name".into(), json!(AiSdkModelAdapterError::NAME));
    record.insert("message".into(), json!(error.message));
    record.insert("code".into(), json!(error.code.as_str()));
    if let Some(cause) = &error.cause {
        record.insert("cause".into(), cause.clone());
    }
    if let Some(context) = &error.context {
        record.insert("context".into(), Value::Object(context.clone()));
    }
    if let Some(usage) = &error.usage {
        record.insert(
            "usage".into(),
            serde_json::to_value(usage).unwrap_or(Value::Null),
        );
    }
    Value::Object(record)
}

fn idle_timeout_record(error: &ModelStreamIdleTimeoutError) -> Value {
    json!({
        "name": ModelStreamIdleTimeoutError::NAME,
        "message": error.to_string(),
        "code": ModelStreamIdleTimeoutError::CODE,
        "idleMs": error.idle_ms,
        "timeoutMs": error.timeout_ms,
    })
}

/// How an attempt body left.
enum BodyExit {
    Thrown(Thrown),
    Closed,
}

impl From<Thrown> for BodyExit {
    fn from(thrown: Thrown) -> Self {
        BodyExit::Thrown(thrown)
    }
}

impl From<Closed> for BodyExit {
    fn from(_: Closed) -> Self {
        BodyExit::Closed
    }
}

/// How an attempt body ended without a throw.
enum BodyEnd {
    Return,
    Continue,
}

#[derive(Default)]
struct StreamChunkResult {
    emitted_error: bool,
    emitted_event: bool,
    emitted_retry_boundary_event: bool,
    retry_scheduled: bool,
    off_peak_queue_hold: bool,
    terminal_error: Option<TerminalStreamChunkError>,
    visible_events: Vec<ModelStreamEvent>,
}

struct Attempt {
    attempt: i64,
    retry_budget_attempt: i64,
    started_at: i64,
    stream_idle_timeout_ms: f64,
    emitted_event: bool,
    emitted_retry_boundary_event: bool,
    emitted_error: bool,
    retry_scheduled_from_stream_chunk: bool,
    off_peak_queue_hold_from_stream_chunk: bool,
    pending_retry_safe_events: Vec<ModelStreamEvent>,
    diagnostics: StreamDiagnostics,
    attempt_abort_controller: LinkedAbortController,
    attempt_request: AiSdkModelTextRequest,
    status_context: ModelStatusContext,
    tool_call_assembler: StreamingToolCallAssembler,
    stream: Option<AiSdkStreamTextResult>,
    stream_iterator_created: bool,
    stream_reached_natural_end: bool,
    attempt_failed: bool,
    await_iterator_close: bool,
    terminal_status_published: bool,
    options_created: bool,
    options: Option<AiSdkStreamTextOptions>,
    request_headers: Map<String, Value>,
    request_header_count: i64,
    resolved: ResolvedAiSdkModel,
    time_to_first_provider_event_ms: Option<i64>,
    time_to_first_content_ms: Option<i64>,
    time_to_first_text_ms: Option<i64>,
    stream_max_idle_ms: i64,
    stream_stall_count: i64,
    stream_output_committed: bool,
    admission: AttemptAdmission,
}

struct Runner<'y> {
    input: RunStreamTextInput,
    yielder: &'y Yielder,
    base_status_context: ModelStatusContext,
    record_model_io: bool,
    request_messages: Vec<ModelInputMessage>,
    signature_repair_attempted: bool,
    empty_completion_retry_count: u32,
}

impl<'y> Runner<'y> {
    fn new(input: RunStreamTextInput, yielder: &'y Yielder) -> Self {
        // Retry budget tiers only relax the give-up condition of transient failures; no retry
        // after `emittedRetryBoundaryEvent` still holds. Status events show 0 as unbounded.
        let base_status_context = create_status_context(CreateStatusContextInput {
            max_attempts: retry_budget_max_attempts(
                input.request.model_retry_budget,
                input.retry.max_attempts,
            ) as i64,
            request: &input.request,
            resolved: &input.resolved,
            transport: ModelTransportKind::Sse,
        });
        let record_model_io = should_record_model_io(&input.env);
        let request_messages = input.request.messages.clone();
        Runner {
            input,
            yielder,
            base_status_context,
            record_model_io,
            request_messages,
            signature_repair_attempted: false,
            empty_completion_retry_count: 0,
        }
    }

    fn now(&self) -> i64 {
        self.input.clock.wall_ms()
    }

    fn aborted(&self) -> bool {
        self.input
            .request
            .cancel
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
    }

    fn preserve(&self) -> bool {
        self.input.request.preserve_provider_stream_boundaries == Some(true)
    }

    fn status_max_attempts(&self, extra_attempts: i64) -> i64 {
        retry_budget_max_attempts(
            self.input.request.model_retry_budget,
            self.input.retry.max_attempts + extra_attempts as f64,
        ) as i64
    }

    fn status_publish_options(
        &self,
        admission: Option<&AttemptAdmission>,
    ) -> PublishModelStatusOptions<'static> {
        PublishModelStatusOptions {
            admission_ticket: admission
                .and_then(|a| a.ticket.clone())
                .map(|ticket| ticket as Arc<dyn ModelStatusSink>),
            request_observations: self
                .input
                .resolved
                .request_observations
                .clone()
                .map(|port| port as Arc<dyn ModelRequestObservationSource>),
            failure_error: None,
            logger: self.input.logger.clone(),
            request_status_sink: self.input.request.status_sink.clone(),
            status_sink: self.input.status_sink.clone(),
        }
    }

    fn run(&mut self) -> Result<(), Box<AiSdkModelAdapterError>> {
        // The account request retry is not ported: it never adds attempts.
        let auth_extra_attempts = 0i64;
        let mut attempt: i64 = 1;
        while retry_attempt_loop_continues(
            self.input.request.model_retry_budget,
            attempt as f64,
            self.input.retry.max_attempts
                + f64::from(u8::from(self.signature_repair_attempted))
                + auth_extra_attempts as f64,
        ) {
            match self.run_attempt(attempt)? {
                AttemptOutcome::Return => return Ok(()),
                AttemptOutcome::Continue { hold_attempt } => {
                    if hold_attempt {
                        attempt -= 1;
                    }
                }
            }
            attempt += 1;
        }
        Ok(())
    }

    fn run_attempt(&mut self, attempt: i64) -> Result<AttemptOutcome, Box<AiSdkModelAdapterError>> {
        let retry_budget_attempt = attempt - i64::from(self.signature_repair_attempted);
        let started_at = self.now();
        // A retry after an SSE idle timeout with the first request's window is interrupted
        // again by the same silent provider window; core recovery and the adapter's own retry
        // both add 30s per retry.
        let stream_idle_timeout_ms =
            resolve_model_stream_idle_timeout_ms(ResolveModelStreamIdleTimeoutOptions {
                base_timeout_ms: Some(self.input.stream_idle_timeout_ms),
                retry_number: Some(
                    (self
                        .input
                        .request
                        .stream_idle_timeout_retry_number
                        .unwrap_or(0)
                        + retry_budget_attempt
                        - 1) as f64,
                ),
            });
        let attempt_abort_controller =
            create_linked_abort_controller(self.input.request.cancel.as_ref());
        let mut attempt_request = self.input.request.clone();
        attempt_request.request.cancel = Some(attempt_abort_controller.controller.clone());
        attempt_request.request.messages = self.request_messages.clone();
        let mut attempt_status_base = self.base_status_context.clone();
        attempt_status_base.max_attempts =
            self.status_max_attempts(i64::from(self.signature_repair_attempted));
        let status_context = create_attempt_status_context(&attempt_status_base, attempt);
        let mut at = Attempt {
            attempt,
            retry_budget_attempt,
            started_at,
            stream_idle_timeout_ms,
            emitted_event: false,
            emitted_retry_boundary_event: false,
            emitted_error: false,
            retry_scheduled_from_stream_chunk: false,
            off_peak_queue_hold_from_stream_chunk: false,
            pending_retry_safe_events: Vec::new(),
            diagnostics: create_stream_diagnostics(),
            attempt_abort_controller,
            attempt_request,
            status_context,
            tool_call_assembler: StreamingToolCallAssembler::new(
                StreamingToolCallAssemblerOptions {
                    logger: self.input.logger.clone(),
                },
            ),
            stream: None,
            stream_iterator_created: false,
            stream_reached_natural_end: false,
            attempt_failed: false,
            await_iterator_close: false,
            terminal_status_published: false,
            options_created: false,
            options: None,
            request_headers: Map::new(),
            request_header_count: 0,
            resolved: self.input.resolved.clone(),
            time_to_first_provider_event_ms: None,
            time_to_first_content_ms: None,
            time_to_first_text_ms: None,
            stream_max_idle_ms: 0,
            stream_stall_count: 0,
            stream_output_committed: false,
            admission: AttemptAdmission::default(),
        };

        // Process-wide admission: every attempt waits for a slot before it is sent; the ticket
        // is returned when the attempt ends (success, failure, throw or an abandoned stream all
        // pass the finally; before the backoff sleep it is returned first). A cancel while
        // waiting takes the same path as a cancelled sleep: a connect-phase cancelled failure.
        let admission = {
            let options = self.status_publish_options(None);
            let queued_context = at.status_context.clone();
            let admitted_context = at.status_context.clone();
            let admitted_options = options.clone();
            admit_attempt(AdmitAttemptInput {
                admission: self.input.request.model_request_admission.as_ref(),
                model: ModelRequestTarget {
                    provider_id: at.resolved.provider_id.to_string(),
                    model_id: at.resolved.model_id.to_string(),
                },
                cancel: self.input.request.cancel.as_ref(),
                on_queued: Some(Box::new(move || {
                    publish_admission_queued(&queued_context, attempt, &options)
                })),
                on_admitted: Some(Box::new(move |queued_ms| {
                    publish_admission_admitted(
                        &admitted_context,
                        attempt,
                        queued_ms,
                        &admitted_options,
                    )
                })),
            })
        };
        at.admission = match admission {
            Ok(admission) => admission,
            Err(admit_error) => {
                at.attempt_abort_controller.cleanup();
                let record = thrown_error_record(&admit_error);
                let admit_failure = classify_model_failure(&record, self.aborted());
                let event = self.failed_event(
                    &at,
                    self.now(),
                    &admit_failure,
                    false,
                    &record,
                    ModelApiErrorPhase::Connect,
                    None,
                    None,
                );
                let options = PublishModelStatusOptions {
                    failure_error: Some(&admit_error),
                    ..self.status_publish_options(None)
                };
                publish_model_status(&event, &options);
                return Err(Box::new(to_adapter_error(
                    &record,
                    None,
                    &admit_failure,
                    &at.status_context,
                    attempt,
                    Some(&error_phase_context(None, ModelApiErrorPhase::Connect)),
                )));
            }
        };

        let outcome = match self.attempt_body(&mut at) {
            Ok(BodyEnd::Return) => Ok(AttemptOutcome::Return),
            Ok(BodyEnd::Continue) => Ok(AttemptOutcome::Continue {
                hold_attempt: at.off_peak_queue_hold_from_stream_chunk,
            }),
            Err(BodyExit::Closed) => Ok(AttemptOutcome::Return),
            Err(BodyExit::Thrown(thrown)) => self.attempt_catch(&mut at, thrown),
        };
        self.attempt_finally(&mut at);
        outcome
    }

    #[allow(clippy::too_many_arguments)]
    fn failed_event(
        &self,
        at: &Attempt,
        completed_at: i64,
        failure: &ClassifiedModelFailure,
        retryable: bool,
        error: &Value,
        error_phase: ModelApiErrorPhase,
        response_headers: Option<&Map<String, Value>>,
        usage: Option<ModelUsage>,
    ) -> ModelNetworkStatusEvent {
        let fields = model_failure_status_fields(error, failure, error_phase);
        ModelNetworkStatusEvent::ModelRequestFailed(ModelRequestFailedStatusEvent {
            base: status_base(
                &at.status_context,
                at.attempt,
                completed_at,
                Some(&at.request_headers),
                response_headers,
            ),
            usage,
            duration_ms: Some(completed_at - at.started_at),
            reason: failure.reason,
            retryable,
            message: failure.message.clone(),
            status_code: failure.status_code.map(|s| s as i64),
            error_code: Some(fields.error_code),
            provider_error_code: fields.provider_error_code,
            provider_error_message: fields.provider_error_message,
            provider_request_id: fields.provider_request_id,
            retry_after_ms: fields.retry_after_ms.map(|v| v as i64),
            error_phase: Some(fields.error_phase),
            exception_type: fields.exception_type,
            stream_output_committed: Some(at.stream_output_committed),
        })
    }

    fn publish_milestone(&self, at: &Attempt, elapsed_ms: i64, kind: MilestoneKind) {
        let milestone = ModelTelemetryMilestoneStatusEvent {
            base: status_base(
                &at.status_context,
                at.attempt,
                at.started_at + elapsed_ms,
                None,
                None,
            ),
            elapsed_ms,
        };
        let event = match kind {
            MilestoneKind::ProviderEvent => {
                ModelNetworkStatusEvent::ModelFirstProviderEvent(milestone)
            }
            MilestoneKind::Content => ModelNetworkStatusEvent::ModelFirstContent(milestone),
            MilestoneKind::Text => ModelNetworkStatusEvent::ModelFirstText(milestone),
        };
        publish_model_telemetry_milestone(
            &event,
            self.input.logger.as_deref(),
            self.input.status_sink.as_ref(),
        );
    }

    fn publish_visible_milestones(&self, at: &mut Attempt, observation: &VisibleObservation) {
        if at.time_to_first_content_ms.is_none()
            && let Some(content_ms) = observation.content_ms
        {
            at.time_to_first_content_ms = Some(content_ms);
            self.publish_milestone(at, content_ms, MilestoneKind::Content);
        }
        if at.time_to_first_text_ms.is_none()
            && let Some(text_ms) = observation.text_ms
        {
            at.time_to_first_text_ms = Some(text_ms);
            self.publish_milestone(at, text_ms, MilestoneKind::Text);
        }
    }

    /// Yields one visible event after its milestones.
    fn yield_visible(&self, at: &mut Attempt, event: ModelStreamEvent) -> Result<(), Closed> {
        let observation = observe_visible_stream_event(&event, self.now() - at.started_at);
        self.publish_visible_milestones(at, &observation);
        at.stream_output_committed = at.stream_output_committed || observation.output_committed;
        self.yielder.emit(event)
    }

    /// `repairThinkingSignatureRejection`.
    fn repair_thinking_signature_rejection(&mut self, at: &Attempt, error: &Value) -> bool {
        if self.signature_repair_attempted
            || at.resolved.provider_kind != AiSdkProviderKind::Anthropic
        {
            return false;
        }
        let Some(repaired_messages) =
            repair_reasoning_history_after_signature_rejection(&self.request_messages, error)
        else {
            return false;
        };
        // A signature is valid only for the thinking block that produced it. While the stream
        // has committed no output, only this request's copy is replaced and one physical
        // request with a new requestId is granted outside the ordinary retry budget; the
        // repaired history is never written back to the canonical history.
        self.signature_repair_attempted = true;
        self.request_messages = repaired_messages;
        if let Some(logger) = &self.input.logger {
            let mut fields = Map::new();
            fields.insert("attempt".into(), json!(at.attempt));
            fields.insert(
                "event".into(),
                json!("model.reasoning_signature_repair.retry"),
            );
            fields.insert(
                "maxAttempts".into(),
                number(self.input.retry.max_attempts + 1.0),
            );
            fields.insert("nextAttempt".into(), json!(at.attempt + 1));
            fields.insert("requestId".into(), json!(at.status_context.request_id));
            fields.insert("status".into(), json!("waiting"));
            logger.warn(
                "Retrying model stream after thinking signature rejection",
                Some(&to_log_context(fields)),
            );
        }
        true
    }

    fn attempt_body(&mut self, at: &mut Attempt) -> Result<BodyEnd, BodyExit> {
        at.resolved = resolve_model_for_attempt(ResolveModelForAttemptInput {
            attempt: at.attempt as u32,
            request: &at.attempt_request,
            resolve_model: self.input.resolve_model.as_ref(),
        })
        .map_err(Thrown::ai)?;
        let anthropic_metadata_user_id = resolve_anthropic_request_metadata_user_id(
            &self.input.env,
            Some(at.resolved.provider_kind.as_str()),
            at.status_context.session_id.as_deref(),
        );
        let options = create_stream_text_options(CreateTextOptionsInput {
            anthropic_metadata_user_id,
            include_model_io: self.record_model_io,
            request: &at.attempt_request,
            resolved: &at.resolved,
            status_context: &at.status_context,
        })
        .map_err(Thrown::Adapter)?;
        at.options_created = true;
        if self.record_model_io {
            at.options = Some(options.clone());
        }
        at.request_headers = sanitize_model_network_headers(Some(&header_list_value(
            options.headers.as_deref().unwrap_or_default(),
        )));
        at.request_header_count = at.request_headers.len() as i64;
        publish_model_status(
            &ModelNetworkStatusEvent::ModelRequestStarted(ModelRequestBaseStatusEvent {
                base: status_base(
                    &at.status_context,
                    at.attempt,
                    at.started_at,
                    Some(&at.request_headers),
                    None,
                ),
            }),
            &self.status_publish_options(Some(&at.admission)),
        );
        let stream = self
            .input
            .runtime
            .stream_text(options)
            .map_err(Thrown::ai)?;
        at.stream = Some(stream);
        at.stream_iterator_created = true;

        loop {
            let next = self.read_next(at)?;
            let Some(chunk) = next else {
                at.stream_reached_natural_end = true;
                break;
            };
            if at.time_to_first_provider_event_ms.is_none() {
                let elapsed = self.now() - at.started_at;
                at.time_to_first_provider_event_ms = Some(elapsed);
                self.publish_milestone(at, elapsed, MilestoneKind::ProviderEvent);
            }

            let mut event = match self.handle_stream_chunk(at, &chunk) {
                Ok(event) => event,
                Err(error) => {
                    if let Some(direct_tool_commit) =
                        compact_direct_tool_call_commit_event(&self.input.request, &chunk)
                    {
                        // A complete direct tool call is already a provider event; even when
                        // its name or input check throws, the adapter must not replay the SSE
                        // as a failure before the first event.
                        at.emitted_retry_boundary_event = true;
                        for pending_event in std::mem::take(&mut at.pending_retry_safe_events) {
                            at.emitted_event = true;
                            self.yielder.emit(pending_event)?;
                        }
                        // A provider without raw message-block provenance may send a whole tool
                        // call. The inferred block stop goes to the hidden collector first,
                        // then the check error propagates, so no HTTP replay happens.
                        at.emitted_event = true;
                        self.yielder.emit(direct_tool_commit)?;
                    }
                    return Err(error.into());
                }
            };
            let has_finish = event
                .visible_events
                .iter()
                .any(|e| matches!(e, ModelStreamEvent::Finish { .. }));
            if has_finish
                && let Some(context_error) =
                    create_empty_context_exceeded_error(CreateEmptyContextExceededErrorInput {
                        finish_reason: at.diagnostics.finish_reason.as_deref(),
                        raw_finish_reason: at.diagnostics.raw_finish_reason.as_ref(),
                        has_assistant_content: at.diagnostics.text_delta_chars > 0
                            || at.diagnostics.has_reasoning_content,
                        tool_call_count: at
                            .tool_call_assembler
                            .snapshot_normalized_tool_calls()
                            .len() as i64,
                        usage: at.diagnostics.usage.as_ref(),
                    })
            {
                // Before the finish is yielded the existing catch runs, so each request
                // publishes one failed terminal state.
                return Err(Thrown::adapter(context_error).into());
            }
            let should_hold_empty_completion_events = !event.emitted_error
                && has_finish
                && !self.preserve()
                && is_zero_output_model_completion(zero_output_input(&at.diagnostics))
                && can_retry_empty_completion(
                    self.aborted(),
                    at.attempt as f64,
                    self.input.retry.max_attempts,
                    self.empty_completion_retry_count,
                );
            if should_hold_empty_completion_events {
                // The finish flushes the held start to the core; it waits for the natural EOF,
                // and only a generic empty result is retried, so the first attempt's
                // finish/start never leaks to the UI.
                event.visible_events.clear();
            }
            at.emitted_error = at.emitted_error || event.emitted_error;
            at.emitted_event = at.emitted_event || event.emitted_event;
            at.emitted_retry_boundary_event =
                at.emitted_retry_boundary_event || event.emitted_retry_boundary_event;

            if event.retry_scheduled {
                // The retry of an SSE error chunk is normal control flow and does not reach the
                // catch; without an explicit failure mark the finally would skip the old
                // attempt's stream cleanup. The next physical request waits for this abort and
                // the bounded cleanup.
                at.attempt_failed = true;
                at.await_iterator_close = true;
                at.retry_scheduled_from_stream_chunk = true;
                at.off_peak_queue_hold_from_stream_chunk = event.off_peak_queue_hold;
                break;
            }
            if let Some(terminal_error) = event.terminal_error.take() {
                return Err(Thrown::Terminal(Box::new(terminal_error)).into());
            }
            for visible_event in std::mem::take(&mut event.visible_events) {
                self.yield_visible(at, visible_event)?;
            }
        }

        if at.retry_scheduled_from_stream_chunk {
            return Ok(BodyEnd::Continue);
        }

        let flushed = at.tool_call_assembler.flush();
        let flushed_events = apply_stream_events_to_retry_boundary(
            at.emitted_retry_boundary_event,
            flushed,
            &mut at.pending_retry_safe_events,
            false,
            self.input.request.preserve_provider_stream_boundaries,
        );
        at.emitted_event = at.emitted_event || flushed_events.emitted_event;
        at.emitted_retry_boundary_event =
            at.emitted_retry_boundary_event || flushed_events.emitted_retry_boundary_event;
        for visible_event in flushed_events.visible_events {
            self.yield_visible(at, visible_event)?;
        }

        for pending_event in std::mem::take(&mut at.pending_retry_safe_events) {
            at.emitted_event = true;
            self.yield_visible(at, pending_event)?;
        }

        if !at.emitted_error {
            // A business error synthesized after the natural EOF leaves the outer catch through
            // TerminalStreamChunkError; the compact context is empty on the main path, so the
            // stream phase is kept explicitly here. The provider business error is recognised
            // before the generic empty result, or an HTTP 200 empty stream of a quota error
            // would be taken for a retryable transient empty response.
            let finish_source = at
                .diagnostics
                .last_finish_chunk
                .clone()
                .unwrap_or_else(|| synthetic_finish_source(&at.diagnostics));
            let hidden_provider_business_error =
                detect_provider_business_finish_error(DetectProviderBusinessFinishErrorOptions {
                    provider_id: &at.status_context.provider_id,
                    provider_kind: at.status_context.provider_kind.as_deref(),
                    source: &finish_source,
                });
            if let Some(hidden) = hidden_provider_business_error {
                let record = hidden.to_json();
                if is_request_verification_rejection(&record) {
                    return Err(Thrown::Record(record).into());
                }
                let failure = classify_model_failure(&record, self.aborted());
                return Err(Thrown::terminal(to_adapter_error(
                    &record,
                    None,
                    &failure,
                    &at.status_context,
                    at.attempt,
                    Some(&error_phase_context(
                        compact_stream_failure_context(
                            self.input.request.preserve_provider_stream_boundaries,
                            Some(StreamFailurePhase::ResponseBody),
                            None,
                        ),
                        ModelApiErrorPhase::Stream,
                    )),
                ))
                .into());
            }

            if is_suspicious_stream_diagnostics(&at.diagnostics) {
                // Business errors such as a 403 JSON sometimes do not make the SDK throw an
                // error chunk; the stream ends with an empty completion. Unless the adapter
                // ends it here, the core reports "Model returned no text...".
                let source = at
                    .diagnostics
                    .last_error_chunk
                    .clone()
                    .or_else(|| at.diagnostics.last_finish_chunk.clone())
                    .unwrap_or(Value::Null);
                let stream_ended_without_output_error = detect_provider_business_finish_error(
                    DetectProviderBusinessFinishErrorOptions {
                        provider_id: &at.status_context.provider_id,
                        provider_kind: at.status_context.provider_kind.as_deref(),
                        source: &source,
                    },
                )
                .or_else(|| {
                    create_request_verification_empty_stream_error(
                        RequestVerificationEmptyStreamInput {
                            account_mode: None,
                            headers: at.resolved.headers.as_ref(),
                            provider_id: &at.status_context.provider_id,
                            provider_kind: at.resolved.provider_kind,
                        },
                    )
                });
                if let Some(empty_error) = stream_ended_without_output_error {
                    let record = empty_error.to_json();
                    if is_request_verification_rejection(&record) {
                        return Err(Thrown::Record(record).into());
                    }
                    let failure = classify_model_failure(&record, self.aborted());
                    return Err(Thrown::terminal(to_adapter_error(
                        &record,
                        None,
                        &failure,
                        &at.status_context,
                        at.attempt,
                        Some(&error_phase_context(
                            compact_stream_failure_context(
                                self.input.request.preserve_provider_stream_boundaries,
                                Some(StreamFailurePhase::ResponseBody),
                                None,
                            ),
                            ModelApiErrorPhase::Stream,
                        )),
                    ))
                    .into());
                }

                if !self.preserve()
                    && is_zero_output_model_completion(zero_output_input(&at.diagnostics))
                    && can_retry_empty_completion(
                        self.aborted(),
                        at.attempt as f64,
                        self.input.retry.max_attempts,
                        self.empty_completion_retry_count,
                    )
                {
                    let response_headers = resolve_stream_response_headers(at.stream.as_ref());
                    let completed_at = self.now();
                    // The finish flushes the retry-safe prelude as visible events; an empty
                    // completion enters one adapter retry before the flush, so the core never
                    // takes the first attempt as completed.
                    let outbound = at.resolved.headers.as_ref().map(header_record_map);
                    log_stream_diagnostics(LogStreamDiagnosticsInput {
                        attempt: at.attempt,
                        diagnostics: &at.diagnostics,
                        duration_ms: completed_at - at.started_at,
                        emitted_error: at.emitted_error,
                        emitted_event: at.emitted_event,
                        logger: self.input.logger.as_deref(),
                        outbound_headers: outbound.as_ref(),
                        status_context: &at.status_context,
                    });
                    self.empty_completion_retry_count += 1;
                    schedule_empty_completion_retry(ScheduleEmptyCompletionRetryInput {
                        cancel: self.input.request.cancel.as_ref(),
                        attempt: at.attempt,
                        completed_at,
                        error_phase: ModelApiErrorPhase::Stream,
                        logger: self.input.logger.clone(),
                        request_headers: &at.request_headers,
                        request_status_sink: self.input.request.status_sink.clone(),
                        response_headers: &response_headers,
                        retry: &self.input.retry,
                        retry_budget_attempt: at.retry_budget_attempt as f64,
                        started_at: at.started_at,
                        status_context: &at.status_context,
                        status_sink: self.input.status_sink.clone(),
                        stream_output_committed: Some(false),
                        clock: self.input.clock.as_ref(),
                    })
                    .map_err(Thrown::ai)?;
                    return Ok(BodyEnd::Continue);
                }
            }
        }

        let outbound = at.resolved.headers.as_ref().map(header_record_map);
        log_stream_diagnostics(LogStreamDiagnosticsInput {
            attempt: at.attempt,
            diagnostics: &at.diagnostics,
            duration_ms: self.now() - at.started_at,
            emitted_error: at.emitted_error,
            emitted_event: at.emitted_event,
            logger: self.input.logger.as_deref(),
            outbound_headers: outbound.as_ref(),
            status_context: &at.status_context,
        });
        if !at.emitted_error {
            let completed_at = self.now();
            let response_headers = resolve_stream_response_headers(at.stream.as_ref());
            let header_record = header_map_record(&response_headers);
            publish_model_status(
                &ModelNetworkStatusEvent::ModelRequestCompleted(ModelRequestCompletedStatusEvent {
                    base: status_base(
                        &at.status_context,
                        at.attempt,
                        completed_at,
                        Some(&at.request_headers),
                        Some(&response_headers),
                    ),
                    duration_ms: completed_at - at.started_at,
                    finish_reason: at.diagnostics.finish_reason.clone(),
                    usage: at.diagnostics.usage,
                    provider_request_id: provider_request_id_from_headers(&header_record),
                    time_to_first_provider_event_ms: at.time_to_first_provider_event_ms,
                    time_to_first_content_ms: at.time_to_first_content_ms,
                    time_to_first_text_ms: at.time_to_first_text_ms,
                    stream_max_idle_ms: (at.stream_max_idle_ms != 0)
                        .then_some(at.stream_max_idle_ms),
                    stream_stall_count: Some(at.stream_stall_count),
                    stream_output_committed: Some(at.stream_output_committed),
                }),
                &self.status_publish_options(Some(&at.admission)),
            );
            at.terminal_status_published = true;
        }
        self.record_debug(at, None);
        Ok(BodyEnd::Return)
    }

    /// One read of the SDK stream under the idle timeout.
    fn read_next(&self, at: &mut Attempt) -> Result<Option<TextStreamPart>, Thrown> {
        let Some(stream) = at.stream.as_mut() else {
            return Ok(None);
        };
        let mut stalls: Vec<ModelStreamIdleTimeoutError> = Vec::new();
        let mut on_timeout = |error: &ModelStreamIdleTimeoutError| stalls.push(error.clone());
        let result = read_next_with_stream_idle_timeout(
            |cancel: &CancelToken| stream.next(cancel),
            ReadNextOptions {
                abort_controller: &at.attempt_abort_controller.controller,
                on_timeout: Some(&mut on_timeout),
                timeout_ms: at.stream_idle_timeout_ms,
                clock: self.input.clock.as_ref(),
            },
        );
        for error in stalls {
            at.stream_stall_count += 1;
            at.stream_max_idle_ms = at.stream_max_idle_ms.max(error.idle_ms as i64);
            publish_model_status(
                &ModelNetworkStatusEvent::ModelStreamStalled(ModelStreamStalledStatusEvent {
                    base: status_base(
                        &at.status_context,
                        at.attempt,
                        self.now(),
                        Some(&at.request_headers),
                        None,
                    ),
                    idle_ms: error.idle_ms as i64,
                    timeout_ms: error.timeout_ms as i64,
                    message: error.to_string(),
                }),
                &self.status_publish_options(Some(&at.admission)),
            );
        }
        match result {
            Ok(part) => Ok(part),
            Err(StreamReadError::Read(error)) => Err(Thrown::ai(error)),
            Err(StreamReadError::IdleTimeout(error)) => {
                Err(Thrown::Record(idle_timeout_record(&error)))
            }
            Err(StreamReadError::Aborted(reason)) => Err(Thrown::ai(AiError::Cancelled(reason))),
        }
    }

    /// `if (recordModelIO && options) await recordStreamTextDebug({...})`.
    fn record_debug(&self, at: &Attempt, error: Option<&Value>) {
        let Some(options) = at.options.as_ref().filter(|_| self.record_model_io) else {
            return;
        };
        let normalized_tool_calls = at.tool_call_assembler.snapshot_normalized_tool_calls();
        record_stream_text_debug(RecordStreamTextDebugInput {
            model_io_full_retention_enabled: self.input.model_io_full_retention_enabled,
            attempt: at.attempt,
            debug_dir: self.input.debug_dir.as_deref(),
            error,
            is_dev: is_development_model_io_env(&self.input.env),
            normalized_tool_calls: Some(&normalized_tool_calls),
            options,
            record_model_io: self.record_model_io,
            request: &at.attempt_request,
            request_id: &at.status_context.request_id,
            resolved: &at.resolved,
            result: at.stream.as_ref(),
            started_at: at.started_at,
            clock: self.input.clock.as_ref(),
        });
    }

    /// The `catch` of an attempt.
    fn attempt_catch(
        &mut self,
        at: &mut Attempt,
        thrown: Thrown,
    ) -> Result<AttemptOutcome, Box<AiSdkModelAdapterError>> {
        at.attempt_failed = true;
        self.record_debug(at, Some(&thrown.record()));
        if let Thrown::Terminal(terminal) = thrown {
            at.await_iterator_close = true;
            return Err(Box::new(terminal.adapter_error));
        }
        // A typed `ModelProtocolError` with `ModelRequestAuthMissing` comes only from the
        // account request auth refresh, which is not ported; no such value reaches here.

        let error = thrown.record();
        let completed_at = self.now();
        let retry_with_repaired_history = !at.emitted_retry_boundary_event
            && self.repair_thinking_signature_rejection(at, &error);
        if retry_with_repaired_history {
            at.status_context.max_attempts = self.status_max_attempts(1);
        }
        // `RuntimeHeadersRefreshError` and the off-peak decision belong to the account
        // features, which are not ported: the classification stands as it is.
        let failure = classify_model_failure(&error, self.aborted());
        let error_phase =
            read_model_failure_error_phase(&error).unwrap_or(if at.stream_iterator_created {
                ModelApiErrorPhase::Stream
            } else {
                ModelApiErrorPhase::Prepare
            });
        at.await_iterator_close = failure.reason != ModelFailureReason::Cancelled;
        let unwrapped = unwrap_retry_error(&error);
        let response_headers = get_response_headers(unwrapped)
            .map(|headers| sanitize_header_record(&headers))
            .unwrap_or_default();
        let mut failure_decision = resolve_stream_failure_decision(StreamFailureDecisionInput {
            attempt: at.retry_budget_attempt,
            emitted_retry_boundary_event: at.emitted_retry_boundary_event,
            error: &error,
            failure: &failure,
            max_attempts: self.input.retry.max_attempts,
            preserve_provider_stream_boundaries: self
                .input
                .request
                .preserve_provider_stream_boundaries,
            response_headers: &response_headers,
            retry_budget: self.input.request.model_retry_budget,
            stream_error_chunk_observed: Some(
                at.diagnostics.last_error_chunk.is_some()
                    || at.diagnostics.last_finish_chunk.is_some(),
            ),
            stream_iterator_created: Some(at.stream_iterator_created),
        });
        // The account request retry is not ported: it never claims a failure.
        if retry_with_repaired_history {
            failure_decision.can_retry = true;
        }

        log_stream_failure_diagnostics(LogStreamFailureDiagnosticsInput {
            attempt: at.attempt,
            can_retry: failure_decision.can_retry,
            diagnostics: &at.diagnostics,
            duration_ms: completed_at - at.started_at,
            emitted_error: at.emitted_error,
            emitted_event: at.emitted_event,
            emitted_retry_boundary_event: at.emitted_retry_boundary_event,
            error: &error,
            failure: &failure,
            logger: self.input.logger.as_deref(),
            status_context: &at.status_context,
        });
        let usage = match &thrown {
            Thrown::Adapter(adapter_error) => adapter_error.usage,
            _ => None,
        };
        let event = self.failed_event(
            at,
            completed_at,
            &failure,
            failure_decision.can_retry,
            &error,
            error_phase,
            Some(&response_headers),
            usage,
        );
        publish_model_status(
            &event,
            &PublishModelStatusOptions {
                failure_error: thrown.ai_error(),
                ..self.status_publish_options(Some(&at.admission))
            },
        );
        at.terminal_status_published = true;

        if retry_with_repaired_history {
            let mut repair_failure = failure.clone();
            repair_failure.retry_reason = ModelRetryReason::ReasoningSignatureRepair;
            self.publish_retry_scheduled_status(
                at,
                0.0,
                &repair_failure,
                &response_headers,
                Some(&at.admission),
            );
            return Ok(AttemptOutcome::Continue {
                hold_attempt: false,
            });
        }

        let existing = match &thrown {
            Thrown::Adapter(adapter_error) => Some(adapter_error.as_ref().clone()),
            _ => None,
        };
        let header_record = header_map_record(&response_headers);
        if !failure_decision.can_retry {
            log_retry_delay_decision(LogRetryDelayDecisionInput {
                attempt: at.attempt,
                can_retry: failure_decision.can_retry,
                delay_ms: None,
                failure: &failure,
                logger: self.input.logger.as_deref(),
                response_headers: &header_record,
                status_context: &at.status_context,
            });
            return Err(Box::new(to_adapter_error(
                &error,
                existing,
                &failure,
                &at.status_context,
                at.attempt,
                Some(&error_phase_context(failure_decision.context, error_phase)),
            )));
        }

        let delay_ms = calculate_retry_delay(
            &self.input.retry,
            at.retry_budget_attempt as f64,
            failure.retry_after_ms,
            random_unit(),
        );
        log_retry_delay_decision(LogRetryDelayDecisionInput {
            attempt: at.attempt,
            can_retry: failure_decision.can_retry,
            delay_ms: Some(delay_ms),
            failure: &failure,
            logger: self.input.logger.as_deref(),
            response_headers: &header_record,
            status_context: &at.status_context,
        });
        self.publish_retry_scheduled_status(
            at,
            delay_ms,
            &failure,
            &response_headers,
            Some(&at.admission),
        );
        // No ticket is held during the backoff: the slot goes to others, the retry is admitted
        // again.
        at.admission.release();
        if let Err(sleep_error) = sleep(
            self.input.clock.as_ref(),
            delay_ms,
            self.input.request.cancel.as_ref(),
        ) {
            let sleep_record = thrown_error_record(&sleep_error);
            let sleep_failure = classify_model_failure(&sleep_record, self.aborted());
            let mut event = self.failed_event(
                at,
                self.now(),
                &sleep_failure,
                false,
                &sleep_record,
                ModelApiErrorPhase::Connect,
                None,
                None,
            );
            if let ModelNetworkStatusEvent::ModelRequestFailed(failed) = &mut event {
                failed.duration_ms = Some(self.now() - at.started_at);
            }
            // The ticket was returned for the backoff: this cancel belongs to no attempt and is
            // not forwarded to the ticket.
            publish_model_status(
                &event,
                &PublishModelStatusOptions {
                    failure_error: Some(&sleep_error),
                    ..self.status_publish_options(None)
                },
            );
            at.terminal_status_published = true;
            return Err(Box::new(to_adapter_error(
                &sleep_record,
                None,
                &sleep_failure,
                &at.status_context,
                at.attempt,
                Some(&error_phase_context(None, ModelApiErrorPhase::Connect)),
            )));
        }
        Ok(AttemptOutcome::Continue {
            hold_attempt: false,
        })
    }

    /// The `finally` of an attempt.
    fn attempt_finally(&mut self, at: &mut Attempt) {
        let controller = &at.attempt_abort_controller.controller;
        if !at.stream_reached_natural_end && (at.attempt_failed || self.preserve()) {
            // An ordinary stream's failed 429 retry that skips this cleanup leaves the SDK
            // holding the old provider request, and consecutive retries stall before sending.
            // A failed attempt is always aborted and released; an ordinary consumer ending
            // early keeps its original meaning.
            if !controller.is_cancelled() {
                controller.cancel(CancelReason::Other(
                    "Model stream attempt ended before natural EOF.".into(),
                ));
            }
            if !at.attempt_failed && !at.terminal_status_published && !at.emitted_error {
                // A consumer-side check failure only closes the iterator and never reaches the
                // catch above; the started physical request is closed as cancelled, so no
                // dangling started state remains before a fallback.
                let completed_at = self.now();
                publish_model_status(
                    &ModelNetworkStatusEvent::ModelRequestFailed(ModelRequestFailedStatusEvent {
                        base: status_base(
                            &at.status_context,
                            at.attempt,
                            completed_at,
                            Some(&at.request_headers),
                            None,
                        ),
                        usage: None,
                        duration_ms: Some(completed_at - at.started_at),
                        reason: ModelFailureReason::Cancelled,
                        retryable: false,
                        message: "Model stream consumer closed before natural EOF.".into(),
                        status_code: None,
                        error_code: Some(ModelErrorCode::ModelRequestCancelled),
                        provider_error_code: None,
                        provider_error_message: None,
                        provider_request_id: None,
                        retry_after_ms: None,
                        error_phase: Some(ModelApiErrorPhase::Stream),
                        exception_type: Some("AbortError".into()),
                        stream_output_committed: Some(at.stream_output_committed),
                    }),
                    &self.status_publish_options(Some(&at.admission)),
                );
            }
            let awaited = at.attempt_failed && at.await_iterator_close;
            close_stream_iterator_best_effort(
                at.stream.take(),
                at.attempt,
                self.input.logger.clone(),
                awaited,
            );
        } else if controller.is_cancelled() {
            // An ordinary main stream keeps its lifecycle: the iterator is closed best effort
            // only when the caller or the idle timer has aborted.
            close_stream_iterator_best_effort(
                at.stream.take(),
                at.attempt,
                self.input.logger.clone(),
                false,
            );
        }
        at.attempt_abort_controller.cleanup();
        // The last return of the ticket (success, throw or an early consumer return all reach
        // here); the ordinary failure path returned it before the sleep, and release is
        // idempotent.
        at.admission.release();
    }

    /// `handleStreamChunk`.
    fn handle_stream_chunk(
        &mut self,
        at: &mut Attempt,
        chunk: &TextStreamPart,
    ) -> Result<StreamChunkResult, Thrown> {
        record_stream_chunk_diagnostic(&mut at.diagnostics, chunk);
        let preserve = self.input.request.preserve_provider_stream_boundaries;
        let provider_event_observed =
            preserve == Some(true) && is_raw_provider_retry_boundary_event(chunk);
        let provider_boundary_event = if preserve == Some(true) {
            to_provider_stream_boundary_event(chunk)
        } else {
            None
        };
        let emitted_retry_boundary_event =
            at.emitted_retry_boundary_event || provider_event_observed;
        let chunk_record = chunk.to_json();
        let provider_business_finish_error =
            detect_provider_business_finish_error(DetectProviderBusinessFinishErrorOptions {
                provider_id: &at.status_context.provider_id,
                provider_kind: at.status_context.provider_kind.as_deref(),
                source: &chunk_record,
            });
        if let Some(business_error) = provider_business_finish_error {
            return self.handle_stream_error_event(
                at,
                emitted_retry_boundary_event,
                business_error.to_json(),
                None,
            );
        }
        let event = to_model_stream_event(chunk).map_err(Thrown::Adapter)?;
        if let Some(ModelStreamEvent::Error { error }) = event {
            let ai_error = match chunk {
                TextStreamPart::Error { error } => Some(error),
                _ => None,
            };
            return self.handle_stream_error_event(
                at,
                emitted_retry_boundary_event,
                error,
                ai_error,
            );
        }
        let Some(event) = event else {
            if provider_event_observed {
                // A raw provider event only ends the compact SSE retry; it is not visible text.
                // Only the response/block/stop boundaries are projected, and the held synthetic
                // start is flushed at once.
                return Ok(apply_stream_events_to_retry_boundary(
                    at.emitted_retry_boundary_event,
                    provider_boundary_event.into_iter().collect(),
                    &mut at.pending_retry_safe_events,
                    true,
                    Some(true),
                ));
            }
            log_ignored_stream_chunk(LogIgnoredStreamChunkInput {
                attempt: at.attempt,
                chunk,
                logger: self.input.logger.as_deref(),
                status_context: &at.status_context,
            });
            return Ok(StreamChunkResult::default());
        };

        let events = at
            .tool_call_assembler
            .handle(event)
            .map_err(Thrown::Adapter)?;
        Ok(apply_stream_events_to_retry_boundary(
            at.emitted_retry_boundary_event,
            events,
            &mut at.pending_retry_safe_events,
            provider_event_observed,
            preserve,
        ))
    }

    /// `handleStreamErrorEvent`.
    fn handle_stream_error_event(
        &mut self,
        at: &mut Attempt,
        emitted_retry_boundary_event: bool,
        error: Value,
        ai_error: Option<&AiError>,
    ) -> Result<StreamChunkResult, Thrown> {
        // The account project-token recovery is not ported: it never claims an error.
        if is_request_verification_rejection(&error) {
            return Err(match ai_error {
                Some(ai_error) => Thrown::ai(ai_error.clone()),
                None => Thrown::Record(error),
            });
        }
        let retry_with_repaired_history =
            !emitted_retry_boundary_event && self.repair_thinking_signature_rejection(at, &error);
        let mut status_context = at.status_context.clone();
        if retry_with_repaired_history {
            status_context.max_attempts = retry_budget_max_attempts(
                self.input.request.model_retry_budget,
                self.input.retry.max_attempts + 1.0,
            ) as i64;
        }
        // The off-peak decision belongs to the account features, which are not ported.
        let failure = classify_model_failure(&error, self.aborted());
        let unwrapped = unwrap_retry_error(&error);
        let response_headers = get_response_headers(unwrapped)
            .map(|headers| sanitize_header_record(&headers))
            .unwrap_or_default();
        let mut failure_decision = resolve_stream_failure_decision(StreamFailureDecisionInput {
            attempt: at.retry_budget_attempt,
            emitted_retry_boundary_event,
            error: &error,
            failure: &failure,
            max_attempts: self.input.retry.max_attempts,
            preserve_provider_stream_boundaries: self
                .input
                .request
                .preserve_provider_stream_boundaries,
            response_headers: &response_headers,
            retry_budget: self.input.request.model_retry_budget,
            stream_error_chunk_observed: Some(true),
            stream_iterator_created: None,
        });
        if retry_with_repaired_history {
            failure_decision.can_retry = true;
        }
        let fields = model_failure_status_fields(&error, &failure, ModelApiErrorPhase::Stream);
        let now = self.now();
        publish_model_status(
            &ModelNetworkStatusEvent::ModelRequestFailed(ModelRequestFailedStatusEvent {
                base: status_base(
                    &status_context,
                    at.attempt,
                    now,
                    Some(&at.request_headers),
                    Some(&response_headers),
                ),
                usage: None,
                duration_ms: Some(now - at.started_at),
                reason: failure.reason,
                retryable: failure_decision.can_retry,
                message: failure.message.clone(),
                status_code: failure.status_code.map(|s| s as i64),
                error_code: Some(fields.error_code),
                provider_error_code: fields.provider_error_code,
                provider_error_message: fields.provider_error_message,
                provider_request_id: fields.provider_request_id,
                retry_after_ms: fields.retry_after_ms.map(|v| v as i64),
                error_phase: Some(fields.error_phase),
                exception_type: fields.exception_type,
                stream_output_committed: Some(emitted_retry_boundary_event),
            }),
            &PublishModelStatusOptions {
                failure_error: ai_error,
                ..self.status_publish_options(Some(&at.admission))
            },
        );

        if retry_with_repaired_history {
            let mut repair_failure = failure.clone();
            repair_failure.retry_reason = ModelRetryReason::ReasoningSignatureRepair;
            let saved = std::mem::replace(&mut at.status_context, status_context);
            self.publish_retry_scheduled_status(
                at,
                0.0,
                &repair_failure,
                &response_headers,
                Some(&at.admission),
            );
            at.status_context = saved;
            return Ok(StreamChunkResult {
                emitted_error: true,
                retry_scheduled: true,
                ..StreamChunkResult::default()
            });
        }

        let header_record = header_map_record(&response_headers);
        if !failure_decision.can_retry {
            log_retry_delay_decision(LogRetryDelayDecisionInput {
                attempt: at.attempt,
                can_retry: failure_decision.can_retry,
                delay_ms: None,
                failure: &failure,
                logger: self.input.logger.as_deref(),
                response_headers: &header_record,
                status_context: &status_context,
            });
            return Ok(StreamChunkResult {
                emitted_error: true,
                terminal_error: Some(TerminalStreamChunkError {
                    adapter_error: to_adapter_error(
                        &error,
                        None,
                        &failure,
                        &status_context,
                        at.attempt,
                        Some(&error_phase_context(
                            failure_decision.context,
                            ModelApiErrorPhase::Stream,
                        )),
                    ),
                }),
                ..StreamChunkResult::default()
            });
        }

        let delay_ms = calculate_retry_delay(
            &self.input.retry,
            at.retry_budget_attempt as f64,
            failure.retry_after_ms,
            random_unit(),
        );
        log_retry_delay_decision(LogRetryDelayDecisionInput {
            attempt: at.attempt,
            can_retry: failure_decision.can_retry,
            delay_ms: Some(delay_ms),
            failure: &failure,
            logger: self.input.logger.as_deref(),
            response_headers: &header_record,
            status_context: &status_context,
        });
        let saved = std::mem::replace(&mut at.status_context, status_context);
        self.publish_retry_scheduled_status(
            at,
            delay_ms,
            &failure,
            &response_headers,
            Some(&at.admission),
        );
        let status_context = std::mem::replace(&mut at.status_context, saved);
        // No ticket during the backoff: this attempt ends here and its slot goes to others.
        at.admission.release();
        // Note: the AI SDK can surface a pre-output APICallError as an error chunk; it is
        // retried here so protocol clients still receive the normal apiRetry status updates.
        if let Err(sleep_error) = sleep(
            self.input.clock.as_ref(),
            delay_ms,
            self.input.request.cancel.as_ref(),
        ) {
            let sleep_record = thrown_error_record(&sleep_error);
            let sleep_failure = classify_model_failure(&sleep_record, self.aborted());
            // The SSE error chunk waits for its retry inside this helper; a cancel here finds
            // the iterator alive and the outer catch would record the stream phase, so the
            // connect phase is written at the real wait boundary.
            return Err(Thrown::adapter(to_adapter_error(
                &sleep_record,
                None,
                &sleep_failure,
                &status_context,
                at.attempt,
                Some(&error_phase_context(None, ModelApiErrorPhase::Connect)),
            )));
        }
        Ok(StreamChunkResult {
            emitted_error: true,
            retry_scheduled: true,
            off_peak_queue_hold: false,
            ..StreamChunkResult::default()
        })
    }

    /// `publishRetryScheduledStatus` (with the attempt's status context).
    fn publish_retry_scheduled_status(
        &self,
        at: &Attempt,
        delay_ms: f64,
        failure: &ClassifiedModelFailure,
        response_headers: &Map<String, Value>,
        admission: Option<&AttemptAdmission>,
    ) {
        publish_model_status(
            &ModelNetworkStatusEvent::ModelRetryScheduled(ModelRetryScheduledStatusEvent {
                base: status_base(
                    &at.status_context,
                    at.attempt,
                    self.now(),
                    Some(&at.request_headers),
                    Some(response_headers),
                ),
                delay_ms: delay_ms as i64,
                next_attempt: at.attempt + 1,
                reason: failure.retry_reason,
                message: failure.message.clone(),
                status_code: failure.status_code.map(|s| s as i64),
                error_code: Some(failure.code),
                provider_error_code: None,
                provider_error_message: None,
                provider_request_id: None,
                retry_after_ms: failure.retry_after_ms.map(|v| v as i64),
            }),
            &self.status_publish_options(admission),
        );
    }
}

enum AttemptOutcome {
    Return,
    Continue { hold_attempt: bool },
}

#[derive(Clone, Copy)]
enum MilestoneKind {
    /// `model_first_provider_event`.
    ProviderEvent,
    /// `model_first_content`.
    Content,
    /// `model_first_text`.
    Text,
}

fn number(value: f64) -> Value {
    zc_json::number::canonical(value).map_or(Value::Null, Value::Number)
}

fn zero_output_input(diagnostics: &StreamDiagnostics) -> IsZeroOutputModelCompletionInput<'_> {
    IsZeroOutputModelCompletionInput {
        finish_reason: diagnostics.finish_reason.as_deref(),
        raw_finish_reason: diagnostics.raw_finish_reason.as_ref(),
        reasoning_length: diagnostics.reasoning_delta_chars,
        text_length: diagnostics.text_delta_chars,
        tool_call_count: diagnostics.tool_call_count,
        usage: diagnostics.usage.as_ref(),
    }
}

/// `{ ...context, errorPhase }`.
pub(crate) fn error_phase_context(
    context: Option<Map<String, Value>>,
    error_phase: ModelApiErrorPhase,
) -> Map<String, Value> {
    let mut out = context.unwrap_or_default();
    out.insert(
        "errorPhase".into(),
        serde_json::to_value(error_phase).unwrap_or(Value::Null),
    );
    out
}

/// A status base with the event's own timestamp and headers.
pub(crate) fn status_base(
    status_context: &ModelStatusContext,
    attempt: i64,
    timestamp_ms: i64,
    request_headers: Option<&Map<String, Value>>,
    response_headers: Option<&Map<String, Value>>,
) -> ModelNetworkStatusBase {
    let mut base = super::runner_status::status_event_base(status_context, attempt);
    base.timestamp = zc_json::date::to_iso(timestamp_ms);
    if let Some(headers) = request_headers {
        base.request_header_count = Some(headers.len() as i64);
        base.request_headers = Some(headers.clone());
    }
    if let Some(headers) = response_headers {
        base.response_header_count = Some(headers.len() as i64);
        base.response_headers = Some(headers.clone());
    }
    base
}

/// The SDK header list as the record `sanitizeModelNetworkHeaders` reads (absent values are
/// left out, as `fetch` drops them).
pub(crate) fn header_list_value(headers: &[(String, Option<String>)]) -> Value {
    let mut record = Map::new();
    for (name, value) in headers {
        if let Some(value) = value {
            record.insert(name.clone(), json!(value));
        }
    }
    Value::Object(record)
}

fn header_record_map(headers: &HeaderRecord) -> Map<String, Value> {
    headers
        .iter()
        .map(|(name, value)| (name.clone(), json!(value)))
        .collect()
}

pub(crate) fn header_map_record(headers: &Map<String, Value>) -> HeaderRecord {
    headers
        .iter()
        .filter_map(|(name, value)| value.as_str().map(|v| (name.clone(), v.to_string())))
        .collect()
}

/// `closeStreamIteratorBestEffort`.
fn close_stream_iterator_best_effort(
    stream: Option<AiSdkStreamTextResult>,
    attempt: i64,
    logger: Option<Arc<dyn Logger>>,
    awaited: bool,
) {
    let Some(mut stream) = stream else {
        return;
    };
    if !awaited {
        // `iterator.return()` without waiting: the drop stops the SDK worker.
        drop(stream);
        return;
    }
    // The SDK keeps the other branch of the full stream; waiting only for the outer return
    // could keep the underlying reader and connection slot, so the stream is drained.
    let (sender, done) = mailbox::<()>();
    let _drain = zc_rt::registry::spawn("zc-adapters-stream-attempt-cleanup", move || {
        stream.consume_stream();
        let _ = sender.send(());
    });
    let timed_out = !matches!(
        done.recv_timeout(
            Duration::from_millis(STREAM_ATTEMPT_CLEANUP_TIMEOUT_MS),
            &CancelToken::new(),
        ),
        Ok(Some(()))
    );
    if timed_out && let Some(logger) = logger {
        // A failed or timed-out asynchronous cleanup only warns; it never replaces the
        // original provider or retry error.
        let mut fields = Map::new();
        fields.insert("attempt".into(), json!(attempt));
        fields.insert(
            "cleanupOperations".into(),
            json!(["iterator.return", "result.consumeStream"]),
        );
        fields.insert(
            "event".into(),
            json!("model.stream_attempt_cleanup.timeout"),
        );
        fields.insert("status".into(), json!("waiting"));
        fields.insert("timeoutMs".into(), json!(STREAM_ATTEMPT_CLEANUP_TIMEOUT_MS));
        logger.warn(
            "Model stream attempt cleanup timed out",
            Some(&to_log_context(fields)),
        );
    }
}

/// `applyStreamEventsToRetryBoundary`.
fn apply_stream_events_to_retry_boundary(
    emitted_retry_boundary_event: bool,
    events: Vec<ModelStreamEvent>,
    pending_retry_safe_events: &mut Vec<ModelStreamEvent>,
    provider_event_observed: bool,
    preserve_provider_stream_boundaries: Option<bool>,
) -> StreamChunkResult {
    let mut emitted_event = false;
    let mut emitted_retry_boundary_event = emitted_retry_boundary_event;
    let mut visible_events = Vec::new();

    if provider_event_observed && !emitted_retry_boundary_event {
        visible_events.append(pending_retry_safe_events);
        emitted_retry_boundary_event = true;
    }

    for event in events {
        emitted_event = true;
        // The SDK's start is synthesized locally before the provider stream is read and must
        // not pose as the first provider event; compact stops the SSE retry at any other real
        // event, and the core's block commit decides whether an HTTP fallback is possible.
        let retry_safe_prelude =
            super::stream_retry_boundary::is_retry_safe_prelude_stream_event(&event)
                && (preserve_provider_stream_boundaries != Some(true)
                    || matches!(event, ModelStreamEvent::Start));
        if retry_safe_prelude && !emitted_retry_boundary_event {
            pending_retry_safe_events.push(event);
            continue;
        }
        if !emitted_retry_boundary_event {
            visible_events.append(pending_retry_safe_events);
        }
        visible_events.push(event);
        emitted_retry_boundary_event = true;
    }

    StreamChunkResult {
        emitted_event,
        emitted_retry_boundary_event,
        visible_events,
        ..StreamChunkResult::default()
    }
}

fn raw_value(chunk: &TextStreamPart) -> Option<&Value> {
    match chunk {
        TextStreamPart::Raw { raw_value } => Some(raw_value.as_ref().unwrap_or(&Value::Null)),
        _ => None,
    }
}

/// `isRawProviderRetryBoundaryEvent`.
fn is_raw_provider_retry_boundary_event(chunk: &TextStreamPart) -> bool {
    let Some(raw) = raw_value(chunk) else {
        return false;
    };
    !(raw.is_object() && raw.get("type").and_then(Value::as_str) == Some("ping"))
}

/// `toProviderStreamBoundaryEvent`.
fn to_provider_stream_boundary_event(chunk: &TextStreamPart) -> Option<ModelStreamEvent> {
    let raw = raw_value(chunk).filter(|v| v.is_object() || v.is_array())?;
    let index = || raw.get("index").and_then(Value::as_f64).map(|n| n as i64);
    let boundary = match raw.get("type").and_then(Value::as_str) {
        Some("message_start") => CompactStreamBoundary::ProviderResponseStart,
        Some("content_block_start") => CompactStreamBoundary::ProviderContentBlockStart {
            block_type: raw
                .get("content_block")
                .and_then(|b| b.get("type"))
                .and_then(Value::as_str)
                .map(str::to_string),
            index: index(),
        },
        Some("content_block_delta") => CompactStreamBoundary::ProviderContentBlockDelta {
            delta_type: raw
                .get("delta")
                .and_then(|d| d.get("type"))
                .and_then(Value::as_str)
                .map(str::to_string),
            index: index(),
        },
        Some("content_block_stop") => {
            CompactStreamBoundary::ProviderContentBlockStop { index: index() }
        }
        Some("message_delta") => CompactStreamBoundary::ProviderStopReason {
            present: raw
                .get("delta")
                .and_then(|d| d.get("stop_reason"))
                .is_some_and(js_truthy),
        },
        _ => return None,
    };
    Some(ModelStreamEvent::CompactStreamBoundary(boundary))
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `compactDirectToolCallCommitEvent`.
fn compact_direct_tool_call_commit_event(
    request: &AiSdkModelTextRequest,
    chunk: &TextStreamPart,
) -> Option<ModelStreamEvent> {
    if request.preserve_provider_stream_boundaries != Some(true)
        || !matches!(chunk, TextStreamPart::ToolCall(_))
    {
        return None;
    }
    Some(ModelStreamEvent::CompactStreamBoundary(
        CompactStreamBoundary::InferredContentBlockStop,
    ))
}

/// `classifyStreamFailurePhase`.
fn classify_stream_failure_phase(
    emitted_retry_boundary_event: bool,
    http_response_status: Option<f64>,
    response_headers: &Map<String, Value>,
    stream_error_chunk_observed: Option<bool>,
    stream_iterator_created: Option<bool>,
) -> Option<StreamFailurePhase> {
    if stream_iterator_created == Some(false) {
        return Some(StreamFailurePhase::RequestSetup);
    }
    if emitted_retry_boundary_event {
        return Some(StreamFailurePhase::ResponseBody);
    }
    if let Some(status) = http_response_status {
        if (200.0..300.0).contains(&status) {
            return Some(StreamFailurePhase::ResponseBody);
        }
        if (300.0..600.0).contains(&status) {
            return Some(StreamFailurePhase::RequestSetup);
        }
    }
    if stream_error_chunk_observed == Some(true) {
        // An error chunk proves the stream body has started; the statusCode of a
        // ProviderBusinessError inside it may be only a business category and cannot be read
        // back as an HTTP request setup. An explicit transport status above still wins.
        return Some(StreamFailurePhase::ResponseBody);
    }
    let content_type = read_header(response_headers, "content-type").map(|v| v.to_lowercase());
    if content_type.is_some_and(|v| v.contains("text/event-stream")) {
        return Some(StreamFailurePhase::ResponseBody);
    }
    None
}

/// `compactStreamFailureContext`.
fn compact_stream_failure_context(
    preserve_provider_stream_boundaries: Option<bool>,
    stream_failure_phase: Option<StreamFailurePhase>,
    http_response_status: Option<f64>,
) -> Option<Map<String, Value>> {
    let phase =
        stream_failure_phase.filter(|_| preserve_provider_stream_boundaries == Some(true))?;
    let mut context = Map::new();
    if let Some(status) = http_response_status {
        context.insert("httpResponseStatus".into(), number(status));
    }
    context.insert("streamFailurePhase".into(), json!(phase.as_str()));
    Some(context)
}

struct StreamFailureDecisionInput<'a> {
    attempt: i64,
    emitted_retry_boundary_event: bool,
    error: &'a Value,
    failure: &'a ClassifiedModelFailure,
    max_attempts: f64,
    preserve_provider_stream_boundaries: Option<bool>,
    response_headers: &'a Map<String, Value>,
    retry_budget: Option<zc_contracts::model::index::ModelRetryBudget>,
    stream_error_chunk_observed: Option<bool>,
    stream_iterator_created: Option<bool>,
}

struct StreamFailureDecision {
    can_retry: bool,
    context: Option<Map<String, Value>>,
}

/// `resolveStreamFailureDecision`.
fn resolve_stream_failure_decision(input: StreamFailureDecisionInput<'_>) -> StreamFailureDecision {
    let preserve = input.preserve_provider_stream_boundaries == Some(true);
    let http_response_status = if preserve {
        resolve_compact_http_response_status(input.error)
    } else {
        None
    };
    let stream_failure_phase = if preserve {
        classify_stream_failure_phase(
            input.emitted_retry_boundary_event,
            http_response_status,
            input.response_headers,
            input.stream_error_chunk_observed,
            input.stream_iterator_created,
        )
    } else {
        None
    };
    StreamFailureDecision {
        can_retry: can_retry_stream_failure(&input, http_response_status, stream_failure_phase),
        context: compact_stream_failure_context(
            input.preserve_provider_stream_boundaries,
            stream_failure_phase,
            http_response_status,
        ),
    }
}

/// `canRetryStreamFailure`.
fn can_retry_stream_failure(
    input: &StreamFailureDecisionInput<'_>,
    http_response_status: Option<f64>,
    stream_failure_phase: Option<StreamFailurePhase>,
) -> bool {
    // Workflow traffic (unbounded budget) reads the policy table, not the classifier's
    // retryable: only deterministic model-side errors stop; concurrency limits such as
    // 3008/3009/3010 retry here.
    let provider_code = inspect_provider_failure(input.error).provider_error_code;
    // Visible output is never replayed (the core's stream recovery takes it); the budget gate
    // is always open when unbounded.
    if input.emitted_retry_boundary_event
        || !retry_budget_allows(input.retry_budget, input.attempt as f64, input.max_attempts)
    {
        return false;
    }
    if input.failure.reason == ModelFailureReason::Cancelled {
        return false;
    }
    if input.preserve_provider_stream_boundaries == Some(true)
        && is_compact_stale_stream_failure(input.error, http_response_status)
    {
        // A compact request may retry EPIPE/ConnectionClosed; they are not in the generic
        // retryable set and are decided before the generic gate.
        return true;
    }
    if !retry_allowed_by_failure_policy(input.failure, input.retry_budget, provider_code.as_deref())
    {
        return false;
    }
    // A setup failure keeps the adapter/API retry; a compact SSE protocol or business body
    // error is not replayed, the core's non-stream fallback after exhaustion follows the commit
    // boundary.
    input.preserve_provider_stream_boundaries != Some(true)
        || stream_failure_phase != Some(StreamFailurePhase::ResponseBody)
}

/// `resolveCompactHttpResponseStatus`.
fn resolve_compact_http_response_status(error: &Value) -> Option<f64> {
    let unwrapped = unwrap_retry_error(error);
    // ProviderBusinessError.responseStatus is the transport status the fetch layer kept; the
    // outer APICallError statusCode may have been overwritten by the business code, so this
    // hard evidence comes first.
    find_provider_business_error(unwrapped)
        .and_then(|business| business.response_status)
        .map(f64::from)
        .or_else(|| get_http_response_status(unwrapped))
}

/// `isCompactStaleStreamFailure`.
fn is_compact_stale_stream_failure(error: &Value, http_response_status: Option<f64>) -> bool {
    let unwrapped = unwrap_retry_error(error);
    if is_model_stream_idle_timeout_record(unwrapped) {
        return true;
    }
    if is_compact_stale_code(get_error_code(unwrapped).as_deref()) {
        return true;
    }
    if http_response_status.is_some() {
        return false;
    }
    let provider_code = find_provider_business_error(unwrapped)
        .and_then(|business| business.provider_code)
        .map(|code| match code.to_json() {
            Value::String(text) => text,
            other => zc_json::stringify::to_string(&other),
        });
    is_compact_stale_code(provider_code.as_deref())
}

fn is_compact_stale_code(value: Option<&str>) -> bool {
    let normalized = value.map(|v| v.trim().to_uppercase());
    matches!(
        normalized.as_deref(),
        Some("ECONNRESET") | Some("EPIPE") | Some("CONNECTIONCLOSED")
    )
}

fn read_header<'a>(headers: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    let normalized_name = name.to_lowercase();
    headers
        .iter()
        .find(|(key, _)| key.to_lowercase() == normalized_name)
        .and_then(|(_, value)| value.as_str())
}

struct VisibleObservation {
    content_ms: Option<i64>,
    text_ms: Option<i64>,
    output_committed: bool,
}

/// `observeVisibleStreamEvent`.
fn observe_visible_stream_event(event: &ModelStreamEvent, elapsed: i64) -> VisibleObservation {
    let observation = |content_ms, text_ms, output_committed| VisibleObservation {
        content_ms,
        text_ms,
        output_committed,
    };
    match event {
        ModelStreamEvent::TextDelta { text, .. } => {
            observation(Some(elapsed), (!text.is_empty()).then_some(elapsed), true)
        }
        ModelStreamEvent::ReasoningDelta { .. }
        | ModelStreamEvent::ToolInputDelta { .. }
        | ModelStreamEvent::ToolCall { .. } => observation(Some(elapsed), None, true),
        ModelStreamEvent::TextStart { .. }
        | ModelStreamEvent::ReasoningStart { .. }
        | ModelStreamEvent::ToolInputStart { .. } => observation(Some(elapsed), None, false),
        ModelStreamEvent::CompactStreamBoundary(boundary) => observation(
            matches!(
                boundary,
                CompactStreamBoundary::ProviderContentBlockStart { .. }
            )
            .then_some(elapsed),
            None,
            matches!(
                boundary,
                CompactStreamBoundary::ProviderContentBlockStop { .. }
                    | CompactStreamBoundary::InferredContentBlockStop
            ),
        ),
        _ => observation(None, None, false),
    }
}

/// `resolveStreamResponseHeaders`: the sanitized headers of the settled response, or none.
fn resolve_stream_response_headers(result: Option<&AiSdkStreamTextResult>) -> Map<String, Value> {
    let Some(outcome) = result.and_then(AiSdkStreamTextResult::outcome) else {
        return Map::new();
    };
    match outcome.response() {
        Settled::Resolved(response) => response
            .headers
            .as_ref()
            .map(|headers| sanitize_header_record(headers))
            .unwrap_or_default(),
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_boundary_holds_the_prelude_until_a_real_event() {
        let mut pending = Vec::new();
        let held = apply_stream_events_to_retry_boundary(
            false,
            vec![ModelStreamEvent::Start],
            &mut pending,
            false,
            None,
        );
        assert!(held.visible_events.is_empty());
        assert_eq!(pending, vec![ModelStreamEvent::Start]);
        let delta = ModelStreamEvent::TextDelta {
            id: Some("t".into()),
            text: "a".into(),
        };
        let flushed = apply_stream_events_to_retry_boundary(
            false,
            vec![delta.clone()],
            &mut pending,
            false,
            None,
        );
        assert_eq!(flushed.visible_events, vec![ModelStreamEvent::Start, delta]);
        assert!(flushed.emitted_retry_boundary_event);
        assert!(pending.is_empty());
    }

    #[test]
    fn stream_failure_phase_follows_the_evidence() {
        let headers = Map::new();
        assert_eq!(
            classify_stream_failure_phase(false, Some(500.0), &headers, None, Some(true)),
            Some(StreamFailurePhase::RequestSetup)
        );
        assert_eq!(
            classify_stream_failure_phase(false, None, &headers, Some(true), Some(true)),
            Some(StreamFailurePhase::ResponseBody)
        );
        assert_eq!(
            classify_stream_failure_phase(false, None, &headers, None, Some(false)),
            Some(StreamFailurePhase::RequestSetup)
        );
        assert!(is_compact_stale_code(Some(" epipe ")));
        assert!(!is_compact_stale_code(Some("ETIMEDOUT")));
    }
}
