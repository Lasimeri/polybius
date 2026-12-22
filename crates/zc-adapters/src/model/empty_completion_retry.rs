//! Port of `apps/zcode-cli/packages/adapters/src/model/empty-completion-retry.ts` (113 lines):
//! one retry of a completion that produced no text, no tool calls and no usage.
//!
//! Differences from the TypeScript: the sleep takes the clock; `calculateRetryDelay` takes the
//! jitter's random value; header records are sanitized JSON maps; `new Date(completedAt)` is
//! the ISO form of the wall time in milliseconds.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_aisdk::error::AiError;
use zc_contracts::Logger;
use zc_contracts::model::index::{
    ModelErrorCode, ModelFailureReason, ModelNetworkStatusEvent, ModelRequestFailedStatusEvent,
    ModelRetryReason, ModelRetryScheduledStatusEvent, ModelStatusSink,
};
use zc_contracts::telemetry::index::ModelApiErrorPhase;
use zc_rt::{CancelToken, Clock};

use super::failure_classifier::ClassifiedModelFailure;
use super::retry_policy::ResolvedAiSdkModelRetryOptions;
use super::runner_retry::{
    LogRetryDelayDecisionInput, calculate_retry_delay, log_retry_delay_decision, random_unit, sleep,
};
use super::runner_status::{
    ModelStatusContext, PublishModelStatusOptions, publish_model_status, status_event_base,
};

/// `EMPTY_COMPLETION_MAX_RETRIES`.
pub const EMPTY_COMPLETION_MAX_RETRIES: u32 = 1;
/// `EMPTY_COMPLETION_MESSAGE`.
pub const EMPTY_COMPLETION_MESSAGE: &str =
    "Model returned no text, no tool calls, and no usage before completing the turn.";

/// `createEmptyCompletionFailure`.
pub fn create_empty_completion_failure() -> ClassifiedModelFailure {
    ClassifiedModelFailure {
        code: ModelErrorCode::InvalidModelResponse,
        message: EMPTY_COMPLETION_MESSAGE.into(),
        reason: ModelFailureReason::Unknown,
        retry_reason: ModelRetryReason::ServerError,
        retryable: true,
        retry_after_ms: None,
        status_code: None,
    }
}

/// `canRetryEmptyCompletion`.
pub fn can_retry_empty_completion(
    abort_signal_aborted: bool,
    attempt: f64,
    max_attempts: f64,
    retry_count: u32,
) -> bool {
    !abort_signal_aborted && retry_count < EMPTY_COMPLETION_MAX_RETRIES && attempt < max_attempts
}

/// The input of [`schedule_empty_completion_retry`].
pub struct ScheduleEmptyCompletionRetryInput<'a> {
    /// `abortSignal`.
    pub cancel: Option<&'a CancelToken>,
    /// `attempt`.
    pub attempt: i64,
    /// `completedAt` (wall milliseconds).
    pub completed_at: i64,
    /// `errorPhase` (`response` or `stream`).
    pub error_phase: ModelApiErrorPhase,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `requestHeaders`.
    pub request_headers: &'a Map<String, Value>,
    /// `requestStatusSink`.
    pub request_status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// `responseHeaders`.
    pub response_headers: &'a Map<String, Value>,
    /// `retry`.
    pub retry: &'a ResolvedAiSdkModelRetryOptions,
    /// `retryBudgetAttempt`.
    pub retry_budget_attempt: f64,
    /// `startedAt` (wall milliseconds).
    pub started_at: i64,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
    /// `statusSink`.
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// `streamOutputCommitted`.
    pub stream_output_committed: Option<bool>,
    /// The clock of the backoff sleep.
    pub clock: &'a dyn Clock,
}

/// `scheduleEmptyCompletionRetry`.
pub fn schedule_empty_completion_retry(
    input: ScheduleEmptyCompletionRetryInput<'_>,
) -> Result<(), AiError> {
    let failure = create_empty_completion_failure();
    let options = PublishModelStatusOptions {
        logger: input.logger.clone(),
        request_status_sink: input.request_status_sink.clone(),
        status_sink: input.status_sink.clone(),
        ..PublishModelStatusOptions::default()
    };
    let with_headers = |mut base: zc_contracts::model::index::ModelNetworkStatusBase| {
        base.request_header_count = Some(input.request_headers.len() as i64);
        base.request_headers = Some(input.request_headers.clone());
        base.response_header_count = Some(input.response_headers.len() as i64);
        base.response_headers = Some(input.response_headers.clone());
        base
    };
    let mut failed_base = with_headers(status_event_base(input.status_context, input.attempt));
    failed_base.timestamp = zc_json::date::to_iso(input.completed_at);
    publish_model_status(
        &ModelNetworkStatusEvent::ModelRequestFailed(ModelRequestFailedStatusEvent {
            base: failed_base,
            usage: None,
            duration_ms: Some(input.completed_at - input.started_at),
            reason: failure.reason,
            retryable: true,
            message: failure.message.clone(),
            status_code: None,
            error_code: Some(failure.code),
            provider_error_code: None,
            provider_error_message: None,
            provider_request_id: None,
            retry_after_ms: None,
            error_phase: Some(input.error_phase),
            exception_type: None,
            stream_output_committed: input.stream_output_committed,
        }),
        &options,
    );

    let delay_ms =
        calculate_retry_delay(input.retry, input.retry_budget_attempt, None, random_unit());
    let response_headers: Vec<(String, String)> = input
        .response_headers
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
        .collect();
    log_retry_delay_decision(LogRetryDelayDecisionInput {
        attempt: input.attempt,
        can_retry: true,
        delay_ms: Some(delay_ms),
        failure: &failure,
        logger: input.logger.as_deref(),
        response_headers: &response_headers,
        status_context: input.status_context,
    });
    publish_model_status(
        &ModelNetworkStatusEvent::ModelRetryScheduled(ModelRetryScheduledStatusEvent {
            base: with_headers(status_event_base(input.status_context, input.attempt)),
            delay_ms: delay_ms as i64,
            next_attempt: input.attempt + 1,
            reason: failure.retry_reason,
            message: failure.message.clone(),
            status_code: None,
            error_code: Some(failure.code),
            provider_error_code: None,
            provider_error_message: None,
            provider_request_id: None,
            retry_after_ms: None,
        }),
        &options,
    );
    sleep(input.clock, delay_ms, input.cancel)
}
