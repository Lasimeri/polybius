//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-generate.ts` (689 lines): the
//! non-streaming runner. One logical request runs as up to `maxAttempts` physical requests.
//!
//! Differences from the TypeScript:
//! - A thrown value is its JSON record (see the error model in `lanes/t15/STATUS.md`); the
//!   runner's own errors are `AiSdkModelAdapterError`.
//! - `Date.now()` is the input's clock (`wall_ms`); `Math.random()` of the retry delay is
//!   `runner_retry::random_unit`.
//! - `waitForGenerateTextOrAbort`: the blocking SDK call runs on a registry thread and the
//!   runner waits for its result or the request's cancel token, whichever comes first; a late
//!   provider result is dropped. The cancel reason becomes the SDK's cancelled error (the
//!   TypeScript rejects with `signal.reason` or `Error("Model request was cancelled.")`).
//! - Account features (docs/PORTING.md section 7) are not ported: `AccountRequestRetry` never
//!   claims a failure (no project-token refresh, no extra attempts), there is no off-peak
//!   decision (`resolveOffPeakFailureDecision`), `RuntimeHeadersRefreshError` never arises, and
//!   the `ModelRequestAuthMissing` pass-through has no source (only the account request auth
//!   raises it).

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_contracts::Logger;
use zc_contracts::model::index::{
    ModelErrorCode, ModelInputMessage, ModelNetworkStatusEvent, ModelReasoningContentBlock,
    ModelRequestBaseStatusEvent, ModelRequestCompletedStatusEvent, ModelRequestFailedStatusEvent,
    ModelRequestTarget, ModelRetryReason, ModelRetryScheduledStatusEvent, ModelStatusSink,
    ModelTextResult, ModelTransportKind, ModelUsage,
};
use zc_contracts::telemetry::index::ModelApiErrorPhase;
use zc_rt::{CancelToken, Clock};

use super::anthropic_request_metadata::resolve_anthropic_request_metadata_user_id;
use super::empty_completion_retry::{
    ScheduleEmptyCompletionRetryInput, can_retry_empty_completion, schedule_empty_completion_retry,
};
use super::errors::{AiSdkModelAdapterError, AiSdkModelAdapterErrorOptions};
use super::failure_classifier::{
    ClassifiedModelFailure, classify_model_failure, inspect_provider_failure,
};
use super::failure_inspection::{get_response_headers, unwrap_retry_error};
use super::model_execution::{AiSdkProviderKind, EnvRecord, thrown_error_record};
use super::provider_finish_business_error::{
    DetectProviderBusinessFinishErrorOptions, detect_provider_business_finish_error,
};
use super::reasoning_history_normalization::repair_reasoning_history_after_signature_rejection;
use super::request_admission::{AdmitAttemptInput, AttemptAdmission, admit_attempt};
use super::request_security::ModelRequestObservationSource;
use super::retry_budget::{
    retry_attempt_loop_continues, retry_budget_allows, retry_budget_max_attempts,
};
use super::retry_policy::ResolvedAiSdkModelRetryOptions;
use super::runner_debug::{
    RecordGenerateTextDebugInput, is_development_model_io_env, record_generate_text_debug,
    should_record_model_io,
};
use super::runner_diagnostics::{
    CreateEmptyContextExceededErrorInput, IsZeroOutputModelCompletionInput,
    LogGenerateTextDiagnosticsInput, create_empty_context_exceeded_error,
    get_generate_text_result_metadata, is_zero_output_model_completion,
    log_generate_text_diagnostics,
};
use super::runner_network_headers::{sanitize_header_record, sanitize_model_network_headers};
use super::runner_normalization::{
    normalize_reasoning, normalize_sources, normalize_tool_calls, normalize_tool_results,
    normalize_usage,
};
use super::runner_options::{CreateTextOptionsInput, create_generate_text_options};
use super::runner_retry::{
    LogRetryDelayDecisionInput, calculate_retry_delay, log_retry_delay_decision, random_unit,
    sleep, to_adapter_error,
};
use super::runner_runtime::{
    AiSdkGenerateTextOptions, AiSdkGenerateTextResult, AiSdkModelRuntime, AiSdkModelTextRequest,
    ResolvedAiSdkModel,
};
use super::runner_runtime_headers::{ResolveModelForAttemptInput, resolve_model_for_attempt};
use super::runner_status::{
    CreateStatusContextInput, ModelStatusContext, PublishModelStatusOptions,
    create_attempt_status_context, create_status_context, publish_admission_admitted,
    publish_admission_queued, publish_model_status, to_log_context,
};
use super::runner_stream::{
    ResolveModel, adapter_error_record, error_phase_context, header_list_value, header_map_record,
    status_base,
};
use super::runner_telemetry::{model_failure_status_fields, provider_request_id_from_headers};
use super::workflow_model_failure_policy::retry_allowed_by_failure_policy;

/// The input of [`run_generate_text`].
#[derive(Clone)]
pub struct RunGenerateTextInput {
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
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: bool,
    /// The clock (`Date.now()` and the backoff sleep).
    pub clock: Arc<dyn Clock>,
}

/// A thrown value inside an attempt.
enum Thrown {
    /// An SDK error.
    Ai(Box<AiError>),
    /// An `AiSdkModelAdapterError`.
    Adapter(Box<AiSdkModelAdapterError>),
    /// Any other thrown record (a provider business error, a plain `Error`).
    Record(Value),
}

impl Thrown {
    fn record(&self) -> Value {
        match self {
            Thrown::Ai(error) => thrown_error_record(error),
            Thrown::Adapter(error) => adapter_error_record(error),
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

fn thrown_ai(error: AiError) -> Thrown {
    Thrown::Ai(Box::new(error))
}

/// The record of a plain JavaScript `Error`.
fn plain_error_record(message: &str) -> Value {
    json!({ "name": "Error", "message": message })
}

/// How an attempt ended without a throw.
enum AttemptEnd {
    Return(Box<ModelTextResult>),
    Continue,
}

struct Attempt {
    attempt: i64,
    retry_budget_attempt: i64,
    started_at: i64,
    attempt_request: AiSdkModelTextRequest,
    resolved: ResolvedAiSdkModel,
    status_context: ModelStatusContext,
    options: Option<AiSdkGenerateTextOptions>,
    request_invocation_completed: bool,
    request_headers: Map<String, Value>,
    admission: AttemptAdmission,
}

struct Runner {
    input: RunGenerateTextInput,
    base_status_context: ModelStatusContext,
    record_model_io: bool,
    is_dev: bool,
    request_messages: Vec<ModelInputMessage>,
    signature_repair_attempted: bool,
    empty_completion_retry_count: u32,
}

/// `runGenerateText`.
pub fn run_generate_text(
    input: RunGenerateTextInput,
) -> Result<ModelTextResult, Box<AiSdkModelAdapterError>> {
    let mut runner = Runner::new(input);
    runner.run()
}

impl Runner {
    fn new(input: RunGenerateTextInput) -> Self {
        // Retry budget tiers: a workflow actor's requests carry unbounded, which only relaxes
        // the give-up condition of transient failures; maxAttempts 0 in status events means no
        // limit.
        let base_status_context = create_status_context(CreateStatusContextInput {
            max_attempts: retry_budget_max_attempts(
                input.request.model_retry_budget,
                input.retry.max_attempts,
            ) as i64,
            request: &input.request,
            resolved: &input.resolved,
            transport: ModelTransportKind::Http,
        });
        let skip_transcript = input
            .request
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.get("skipTranscript"))
            == Some(&Value::Bool(true));
        let record_model_io = !skip_transcript && should_record_model_io(&input.env);
        let is_dev = is_development_model_io_env(&input.env);
        let request_messages = input.request.messages.clone();
        Runner {
            input,
            base_status_context,
            record_model_io,
            is_dev,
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

    fn status_max_attempts(&self, extra_attempts: i64) -> i64 {
        retry_budget_max_attempts(
            self.input.request.model_retry_budget,
            self.input.retry.max_attempts + extra_attempts as f64,
        ) as i64
    }

    /// `statusPublishOptions`.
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

    fn run(&mut self) -> Result<ModelTextResult, Box<AiSdkModelAdapterError>> {
        let retry_budget = self.input.request.model_retry_budget;
        // The account request retry is not ported: it never adds attempts.
        let auth_extra_attempts = 0i64;
        let mut attempt: i64 = 1;
        while retry_attempt_loop_continues(
            retry_budget,
            attempt as f64,
            self.input.retry.max_attempts
                + f64::from(u8::from(self.signature_repair_attempted))
                + auth_extra_attempts as f64,
        ) {
            if let AttemptEnd::Return(result) = self.run_attempt(attempt)? {
                return Ok(*result);
            }
            attempt += 1;
        }
        let mut context = Map::new();
        context.insert(
            "requestId".into(),
            json!(self.base_status_context.request_id),
        );
        Err(Box::new(AiSdkModelAdapterError::new(
            ModelErrorCode::ModelRequestFailed,
            "Model request failed before an attempt could complete",
            Some(AiSdkModelAdapterErrorOptions {
                context: Some(context),
                ..AiSdkModelAdapterErrorOptions::default()
            }),
        )))
    }

    fn run_attempt(&mut self, attempt: i64) -> Result<AttemptEnd, Box<AiSdkModelAdapterError>> {
        let retry_budget_attempt = attempt - i64::from(self.signature_repair_attempted);
        let mut attempt_request = self.input.request.clone();
        attempt_request.request.messages = self.request_messages.clone();
        let started_at = self.now();
        let mut attempt_status_base = self.base_status_context.clone();
        attempt_status_base.max_attempts =
            self.status_max_attempts(i64::from(self.signature_repair_attempted));
        let status_context = create_attempt_status_context(&attempt_status_base, attempt);
        let mut at = Attempt {
            attempt,
            retry_budget_attempt,
            started_at,
            attempt_request,
            resolved: self.input.resolved.clone(),
            status_context,
            options: None,
            request_invocation_completed: false,
            request_headers: Map::new(),
            admission: AttemptAdmission::default(),
        };

        // Process-wide admission: every attempt waits for a slot before it is sent; the ticket is
        // returned when the attempt ends (success, failure or throw all pass the finally; before
        // the backoff sleep it is returned first). A cancel while waiting takes the same path as
        // a cancelled sleep: a connect-phase cancelled failure, thrown.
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
                let record = thrown_error_record(&admit_error);
                let admit_failure = classify_model_failure(&record, self.aborted());
                let event = self.failed_event(
                    &at,
                    self.now(),
                    None,
                    &admit_failure,
                    false,
                    &record,
                    ModelApiErrorPhase::Connect,
                    None,
                    None,
                );
                publish_model_status(
                    &event,
                    &PublishModelStatusOptions {
                        failure_error: Some(&admit_error),
                        ..self.status_publish_options(None)
                    },
                );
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
            Ok(end) => Ok(end),
            Err(thrown) => self.attempt_catch(&mut at, thrown),
        };
        // finally
        at.admission.release();
        outcome
    }

    #[allow(clippy::too_many_arguments)]
    fn failed_event(
        &self,
        at: &Attempt,
        completed_at: i64,
        duration_ms: Option<i64>,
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
            duration_ms,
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
            stream_output_committed: None,
        })
    }

    /// The `try` of an attempt.
    fn attempt_body(&mut self, at: &mut Attempt) -> Result<AttemptEnd, Thrown> {
        at.resolved = resolve_model_for_attempt(ResolveModelForAttemptInput {
            attempt: at.attempt as u32,
            request: &at.attempt_request,
            resolve_model: self.input.resolve_model.as_ref(),
        })
        .map_err(thrown_ai)?;
        let anthropic_metadata_user_id = resolve_anthropic_request_metadata_user_id(
            &self.input.env,
            Some(at.resolved.provider_kind.as_str()),
            at.status_context.session_id.as_deref(),
        );
        let options = create_generate_text_options(CreateTextOptionsInput {
            anthropic_metadata_user_id,
            include_model_io: self.record_model_io,
            request: &at.attempt_request,
            resolved: &at.resolved,
            status_context: &at.status_context,
        })
        .map_err(Thrown::Adapter)?;
        at.request_headers = sanitize_model_network_headers(Some(&header_list_value(
            options.headers.as_deref().unwrap_or_default(),
        )));
        at.options = Some(options.clone());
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

        // Some non-streaming provider/fetch layers do not settle the generateText promise in
        // time after an abort, so the runtime has stopped while the goal verifier still waits
        // for the upstream. The adapter is the local cancel boundary: once the signal aborts the
        // call is rejected at once and a late provider result is dropped.
        let pending = spawn_generate_text(Arc::clone(&self.input.runtime), options);
        // Options built does not mean the runtime accepted the request; only once the call is
        // pending does the response attribution boundary start, so a local setup failure is not
        // taken for the provider's.
        at.request_invocation_completed = true;
        let result = wait_for_generate_text_or_abort(pending, self.input.request.cancel.as_ref())
            .map_err(thrown_ai)?;
        let step = result.final_step();
        let response_headers = sanitize_header_record(
            get_generate_text_result_metadata(Some(&result))
                .and_then(|r| r.final_step().response.headers.as_deref())
                .unwrap_or_default(),
        );
        let provider_metadata = step.provider_metadata.clone();
        let mut source = Map::new();
        source.insert(
            "finishReason".into(),
            json!(result.finish_reason().as_str()),
        );
        if let Some(metadata) = &provider_metadata {
            source.insert("providerMetadata".into(), Value::Object(metadata.clone()));
            if let Some(raw) = metadata.get("rawFinishReason") {
                source.insert("rawFinishReason".into(), raw.clone());
            }
        }
        source.insert("response".into(), step.response.to_json());
        if let Some(business_error) =
            detect_provider_business_finish_error(DetectProviderBusinessFinishErrorOptions {
                provider_id: &at.resolved.provider_id.to_string(),
                provider_kind: Some(at.resolved.provider_kind.as_str()),
                source: &Value::Object(source),
            })
        {
            return Err(Thrown::Record(business_error.to_json()));
        }
        let usage = normalize_usage(Some(&result.total_usage));
        let tool_calls =
            normalize_tool_calls(&result, self.input.logger.clone()).map_err(Thrown::Adapter)?;
        let tool_results = normalize_tool_results(&result, Some(&tool_calls));
        let sources = normalize_sources(&result);
        let text = if self.input.request.response_json_schema.is_some() {
            serialize_structured_output(&result)?
        } else {
            result.text()
        };
        let reasoning_parts: Vec<Value> = step.reasoning().iter().map(|p| p.to_json()).collect();
        let reasoning = normalize_reasoning(Some(&reasoning_parts));
        let raw_finish_reason: Option<Value> = step
            .raw_finish_reason
            .as_ref()
            .map(|raw| json!(raw))
            .or_else(|| {
                provider_metadata
                    .as_ref()
                    .and_then(|m| m.get("rawFinishReason"))
                    .cloned()
            });
        let finish_reason = result.finish_reason().as_str();
        let reasoning_blocks = reasoning.as_deref().unwrap_or_default();
        let has_assistant_content = !text.is_empty()
            || reasoning_blocks.iter().any(|block| {
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|t| !t.is_empty())
                    || block
                        .get("providerOptions")
                        .and_then(Value::as_object)
                        .is_some_and(|o| !o.is_empty())
            });
        let tool_call_count = tool_calls.len() as i64;
        if let Some(context_error) =
            create_empty_context_exceeded_error(CreateEmptyContextExceededErrorInput {
                finish_reason: Some(finish_reason),
                raw_finish_reason: raw_finish_reason.as_ref(),
                has_assistant_content,
                tool_call_count,
                usage: Some(&usage),
            })
        {
            return Err(Thrown::Adapter(Box::new(context_error)));
        }
        let reasoning_length: i64 = reasoning_blocks
            .iter()
            .map(|block| {
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .map_or(0, |t| zc_json::utf16::len(t) as i64)
            })
            .sum();
        if self.input.request.preserve_provider_stream_boundaries != Some(true)
            && is_zero_output_model_completion(IsZeroOutputModelCompletionInput {
                finish_reason: Some(finish_reason),
                raw_finish_reason: raw_finish_reason.as_ref(),
                reasoning_length,
                text_length: zc_json::utf16::len(&text) as i64,
                tool_call_count,
                usage: Some(&usage),
            })
            && can_retry_empty_completion(
                self.aborted(),
                at.attempt as f64,
                self.input.retry.max_attempts,
                self.empty_completion_retry_count,
            )
        {
            let completed_at = self.now();
            // An empty completion is a provider promise that resolved normally and never enters
            // the retry catch; it must be recognised and retried once before the adapter
            // returns, or the core only receives the final empty-response error.
            log_generate_text_diagnostics(LogGenerateTextDiagnosticsInput {
                attempt: at.attempt,
                completed_at,
                logger: self.input.logger.as_deref(),
                result: &result,
                started_at: at.started_at,
                status_context: &at.status_context,
                tool_call_count,
                usage: &usage,
            });
            self.empty_completion_retry_count += 1;
            schedule_empty_completion_retry(ScheduleEmptyCompletionRetryInput {
                cancel: self.input.request.cancel.as_ref(),
                attempt: at.attempt,
                completed_at,
                error_phase: ModelApiErrorPhase::Response,
                logger: self.input.logger.clone(),
                request_headers: &at.request_headers,
                request_status_sink: self.input.request.status_sink.clone(),
                response_headers: &response_headers,
                retry: &self.input.retry,
                retry_budget_attempt: at.retry_budget_attempt as f64,
                started_at: at.started_at,
                status_context: &at.status_context,
                status_sink: self.input.status_sink.clone(),
                stream_output_committed: None,
                clock: self.input.clock.as_ref(),
            })
            .map_err(thrown_ai)?;
            return Ok(AttemptEnd::Continue);
        }
        let completed_at = self.now();

        if let Some(options) = &at.options {
            record_generate_text_debug(RecordGenerateTextDebugInput {
                model_io_full_retention_enabled: self.input.model_io_full_retention_enabled,
                attempt: at.attempt,
                debug_dir: self.input.debug_dir.as_deref(),
                error: None,
                is_dev: self.is_dev,
                normalized_tool_calls: Some(&tool_calls),
                options,
                record_model_io: self.record_model_io,
                request: &at.attempt_request,
                request_id: &at.status_context.request_id,
                resolved: &at.resolved,
                result: Some(&result),
                started_at: at.started_at,
                clock: self.input.clock.as_ref(),
            });
        }
        log_generate_text_diagnostics(LogGenerateTextDiagnosticsInput {
            attempt: at.attempt,
            completed_at,
            logger: self.input.logger.as_deref(),
            result: &result,
            started_at: at.started_at,
            status_context: &at.status_context,
            tool_call_count,
            usage: &usage,
        });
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
                finish_reason: Some(finish_reason.to_string()),
                usage: Some(usage),
                provider_request_id: provider_request_id_from_headers(&header_map_record(
                    &response_headers,
                )),
                time_to_first_provider_event_ms: None,
                time_to_first_content_ms: None,
                time_to_first_text_ms: None,
                stream_max_idle_ms: None,
                stream_stall_count: None,
                stream_output_committed: None,
            }),
            &self.status_publish_options(Some(&at.admission)),
        );

        let reasoning = reasoning.map(|blocks| {
            blocks
                .into_iter()
                .filter_map(|block| {
                    serde_json::from_value::<ModelReasoningContentBlock>(block).ok()
                })
                .collect()
        });
        Ok(AttemptEnd::Return(Box::new(ModelTextResult {
            text,
            finish_reason: finish_reason.to_string(),
            usage,
            reasoning,
            tool_calls: Some(tool_calls),
            tool_results,
            sources,
            provider_metadata,
        })))
    }

    /// The `catch` of an attempt.
    fn attempt_catch(
        &mut self,
        at: &mut Attempt,
        thrown: Thrown,
    ) -> Result<AttemptEnd, Box<AiSdkModelAdapterError>> {
        // The typed `ModelProtocolError` with `ModelRequestAuthMissing` comes only from the
        // account request auth, which is not ported; no such value reaches here.
        let error = thrown.record();
        let completed_at = self.now();
        // `RuntimeHeadersRefreshError` and the off-peak decision belong to the account
        // features, which are not ported: the classification stands as it is.
        let failure = classify_model_failure(&error, self.aborted());
        let response_headers = get_response_headers(unwrap_retry_error(&error))
            .map(|headers| sanitize_header_record(&headers))
            .unwrap_or_default();
        let repaired_messages = if !self.signature_repair_attempted
            && at.resolved.provider_kind == AiSdkProviderKind::Anthropic
        {
            repair_reasoning_history_after_signature_rejection(&self.request_messages, &error)
        } else {
            None
        };
        let retry_with_repaired_history = repaired_messages.is_some();
        if let Some(repaired_messages) = repaired_messages {
            // A signature is valid only for the thinking block that produced it. On an explicit
            // signature check 400 only this request's copy is replaced and one physical request
            // is granted outside the ordinary retry budget; the attempt is not rolled back to
            // reuse the requestId and the canonical history is never rewritten.
            self.signature_repair_attempted = true;
            self.request_messages = repaired_messages;
            at.status_context.max_attempts = self.status_max_attempts(1);
        }
        let provider_error_code = inspect_provider_failure(&error).provider_error_code;
        let retry_budget = self.input.request.model_retry_budget;
        let can_retry_with_failure_policy = retry_budget_allows(
            retry_budget,
            at.retry_budget_attempt as f64,
            self.input.retry.max_attempts,
        )
            // Workflow traffic (unbounded budget) reads the policy table instead of the
            // classifier's retryable; a bounded budget is unchanged.
            && retry_allowed_by_failure_policy(&failure, retry_budget, provider_error_code.as_deref());
        // The account request retry is not ported: it never claims a failure.
        let can_retry = retry_with_repaired_history || can_retry_with_failure_policy;

        if let Some(options) = &at.options {
            record_generate_text_debug(RecordGenerateTextDebugInput {
                model_io_full_retention_enabled: self.input.model_io_full_retention_enabled,
                attempt: at.attempt,
                debug_dir: self.input.debug_dir.as_deref(),
                error: Some(&error),
                is_dev: self.is_dev,
                normalized_tool_calls: None,
                options,
                record_model_io: self.record_model_io,
                request: &at.attempt_request,
                request_id: &at.status_context.request_id,
                resolved: &at.resolved,
                result: None,
                started_at: at.started_at,
                clock: self.input.clock.as_ref(),
            });
        }
        let usage = match &thrown {
            Thrown::Adapter(adapter_error) => adapter_error.usage,
            _ => None,
        };
        let event = self.failed_event(
            at,
            completed_at,
            Some(completed_at - at.started_at),
            &failure,
            can_retry,
            &error,
            if at.options.is_some() {
                ModelApiErrorPhase::Response
            } else {
                ModelApiErrorPhase::Prepare
            },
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

        let header_record = header_map_record(&response_headers);
        if !can_retry {
            log_retry_delay_decision(LogRetryDelayDecisionInput {
                attempt: at.attempt,
                can_retry,
                delay_ms: None,
                failure: &failure,
                logger: self.input.logger.as_deref(),
                response_headers: &header_record,
                status_context: &at.status_context,
            });
            let existing = match &thrown {
                Thrown::Adapter(adapter_error) => Some(adapter_error.as_ref().clone()),
                _ => None,
            };
            return Err(Box::new(to_adapter_error(
                &error,
                existing,
                &failure,
                &at.status_context,
                at.attempt,
                Some(&error_phase_context(
                    None,
                    if at.request_invocation_completed {
                        ModelApiErrorPhase::Response
                    } else {
                        ModelApiErrorPhase::Prepare
                    },
                )),
            )));
        }

        if retry_with_repaired_history {
            if let Some(logger) = &self.input.logger {
                let mut fields = Map::new();
                fields.insert("attempt".into(), json!(at.attempt));
                fields.insert(
                    "event".into(),
                    json!("model.reasoning_signature_repair.retry"),
                );
                fields.insert("maxAttempts".into(), json!(at.status_context.max_attempts));
                fields.insert("nextAttempt".into(), json!(at.attempt + 1));
                fields.insert("requestId".into(), json!(at.status_context.request_id));
                fields.insert("status".into(), json!("waiting"));
                logger.warn(
                    "Retrying model request after thinking signature rejection",
                    Some(&to_log_context(fields)),
                );
            }
            let mut repair_failure = failure.clone();
            repair_failure.retry_reason = ModelRetryReason::ReasoningSignatureRepair;
            self.publish_retry_scheduled_status(
                at,
                0.0,
                &repair_failure,
                &response_headers,
                Some(&at.admission),
            );
            return Ok(AttemptEnd::Continue);
        }

        let delay_ms = calculate_retry_delay(
            &self.input.retry,
            at.retry_budget_attempt as f64,
            failure.retry_after_ms,
            random_unit(),
        );
        log_retry_delay_decision(LogRetryDelayDecisionInput {
            attempt: at.attempt,
            can_retry,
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
            let sleep_response_headers = get_response_headers(unwrap_retry_error(&sleep_record))
                .map(|headers| sanitize_header_record(&headers))
                .unwrap_or_default();
            let event = self.failed_event(
                at,
                self.now(),
                None,
                &sleep_failure,
                false,
                &sleep_record,
                ModelApiErrorPhase::Connect,
                Some(&sleep_response_headers),
                None,
            );
            // The ticket was returned for the backoff: this cancel belongs to no attempt and is
            // not forwarded to the ticket.
            publish_model_status(
                &event,
                &PublishModelStatusOptions {
                    failure_error: Some(&sleep_error),
                    ..self.status_publish_options(None)
                },
            );
            return Err(Box::new(to_adapter_error(
                &sleep_record,
                None,
                &sleep_failure,
                &at.status_context,
                at.attempt,
                Some(&error_phase_context(None, ModelApiErrorPhase::Connect)),
            )));
        }
        Ok(AttemptEnd::Continue)
    }

    /// `publishRetryScheduledStatus`.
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

/// `serializeStructuredOutput`.
fn serialize_structured_output(result: &AiSdkGenerateTextResult) -> Result<String, Thrown> {
    match &result.output {
        Some(output) => Ok(zc_json::stringify::to_string(output)),
        None => Err(Thrown::Record(plain_error_record(
            "Structured output is unavailable",
        ))),
    }
}

/// The pending `generateText` call: its result arrives in the mailbox.
type PendingGenerateText = zc_rt::mailbox::Mailbox<Result<AiSdkGenerateTextResult, AiError>>;

fn spawn_generate_text(
    runtime: Arc<dyn AiSdkModelRuntime>,
    options: AiSdkGenerateTextOptions,
) -> PendingGenerateText {
    let (sender, pending) = zc_rt::mailbox::mailbox();
    let worker = zc_rt::registry::spawn("zc-adapters-generate-text", move || {
        let _ = sender.send(runtime.generate_text(options));
    });
    drop(worker);
    pending
}

/// `waitForGenerateTextOrAbort`.
fn wait_for_generate_text_or_abort(
    pending: PendingGenerateText,
    cancel: Option<&CancelToken>,
) -> Result<AiSdkGenerateTextResult, AiError> {
    let never = CancelToken::new();
    match pending.recv(cancel.unwrap_or(&never)) {
        Ok(result) => result,
        Err(zc_rt::RtError::Cancelled(reason)) => Err(AiError::Cancelled(reason)),
        Err(error) => Err(AiError::Cancelled(zc_rt::CancelReason::Other(format!(
            "Model request was cancelled. ({error})"
        )))),
    }
}
