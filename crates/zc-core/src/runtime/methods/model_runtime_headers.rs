//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model-runtime-headers.ts` (72
//! lines): the hook that refreshes the provider's runtime headers before every physical model
//! request attempt.
//!
//! Mapping: the returned async closure is the contracts' `RefreshRuntimeHeadersBeforeAttempt`
//! (a blocking `Fn`). It holds the runtime weakly (`runtime.weak()`): a closure stored in a
//! model handle must not keep the runtime alive; a call after the runtime is gone fails like a
//! port whose owner is gone. `String(input.model.providerId)` / `modelId` are read once when the
//! closure is made (a model handle is immutable). The `attemptInput` fields the original reads
//! come from `RefreshRuntimeHeadersInput`; its `cancel` is `attemptInput.abortSignal`. A thrown
//! `RuntimeError` becomes the `PortError` of the contracts' closure type with the same name and
//! message.

use std::sync::Arc;

use serde_json::json;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::model::invocation_context::{
    RefreshRuntimeHeadersBeforeAttempt, RefreshRuntimeHeadersInput, RefreshRuntimeHeadersResult,
};
use zc_contracts::model::model::Model;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;
use zc_shared::request_security_edition::verification_policy::RequestVerificationReason;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::types::{
    ProviderRuntimeHeadersRefreshInput, ProviderRuntimeHeadersShouldRefreshInput, RuntimeError,
};

/// The input of [`create_refresh_runtime_headers_before_model_attempt`].
pub struct CreateRefreshRuntimeHeadersInput<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `model`.
    pub model: &'a dyn Model,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `createRefreshRuntimeHeadersBeforeModelAttempt(runtime, input)`.
pub fn create_refresh_runtime_headers_before_model_attempt(
    runtime: &AgentRuntime,
    input: CreateRefreshRuntimeHeadersInput<'_>,
) -> Option<RefreshRuntimeHeadersBeforeAttempt> {
    let runtime_headers_port = runtime.lock().provider_runtime_headers_port.clone()?;
    let provider_id = input.model.provider_id().to_string();
    let model_id = input.model.model_id().to_string();
    let should_refresh = runtime_headers_port
        .should_refresh_before_model_request(&ProviderRuntimeHeadersShouldRefreshInput {
            provider_id: provider_id.clone(),
            model_id: model_id.clone(),
        })
        .unwrap_or(true);
    if !should_refresh {
        return None;
    }
    let runtime = runtime.weak();
    let abort_signal = input.abort_signal;
    let trace_context = input.trace_context;
    Some(Arc::new(
        move |attempt_input: &RefreshRuntimeHeadersInput| {
            let runtime = runtime
                .upgrade()
                .ok_or_else(|| PortError::failed("The runtime of this session is gone"))?;
            // The account authentication material of a Start Plan is refreshed per request: the
            // adapter's internal retries, WebSearch / native tool requests and separate model
            // requests (title, compact) must each refresh before every real request attempt and
            // never reuse the material from before the adapter was entered.
            // Routing identity: the main runtime reports its own session; the port a child runtime
            // gets is derived by the parent (helpers/child-client-ports.ts) and rewrites the
            // sessionId to the root session the client knows.
            let (session_id, logger) = {
                let internal = runtime.lock();
                (internal.session_id.clone(), internal.logger.clone())
            };
            let refresh_result = runtime_headers_port
                .refresh_before_model_request(ProviderRuntimeHeadersRefreshInput {
                    account_access: attempt_input.account_access.clone(),
                    expected_account_scope: attempt_input.expected_account_scope.clone(),
                    rejected_project_token_fingerprint: attempt_input
                        .rejected_project_token_fingerprint
                        .clone(),
                    abort_signal: attempt_input
                        .cancel
                        .clone()
                        .or_else(|| abort_signal.clone()),
                    model_id: model_id.clone(),
                    provider_id: provider_id.clone(),
                    reason: attempt_input
                        .reason
                        .unwrap_or(RequestVerificationReason::ModelRequest),
                    session_id,
                    trace_context: trace_context.clone(),
                    turn_id: trace_context.turn_id.clone(),
                })
                .map_err(port_error)?;
            if !refresh_result.headers_applied {
                return Err(PortError::failed(
                    "Provider runtime headers were not applied before model request attempt.",
                ));
            }
            if let Some(logger) = &logger {
                logger.debug(
                    "Provider runtime headers refreshed before model request attempt",
                    Some(&trace_log_context(
                        &trace_context,
                        json!({
                            "attempt": attempt_input.attempt,
                            "event": "model.request.runtime_headers_refreshed",
                            "headersApplied": refresh_result.headers_applied,
                            "module": "core.runtime",
                            "providerId": provider_id,
                        }),
                    )),
                );
            }
            Ok(RefreshRuntimeHeadersResult {
                headers_applied: refresh_result.headers_applied,
                request_auth: refresh_result.request_auth,
            })
        },
    ))
}

/// The rejection of the port as the contracts' closure reports it (same name and message).
fn port_error(error: RuntimeError) -> PortError {
    match error {
        RuntimeError::Cancelled(reason) => PortError::Cancelled(reason),
        other => PortError::Failed {
            name: other.name().to_string(),
            message: other.message(),
        },
    }
}
