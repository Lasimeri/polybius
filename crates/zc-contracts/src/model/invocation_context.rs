//! Port of `apps/zcode-cli/packages/contracts/src/model/invocation-context.ts`: call-level
//! execution information between the runtime and the adapters.
//!
//! It is not part of the business `ModelRequest`, and ordinary callers may not use it to change
//! the provider or the model identity. The runtime sets it only at the unified model call
//! boundary; the adapter reads it within the same call chain.
//!
//! Differences from the TypeScript: the `AsyncLocalStorage` (`getCurrentModelInvocationContext`
//! / `runWithModelInvocationContext`) is an explicit parameter (docs/PORTING.md section 5,
//! lanes/q3/API.md decision C1): `Model::generate_text` / `stream_text` take the context, and a
//! wrapper that added its part with `{ ...current, ...own }` uses
//! [`ModelInvocationContext::merged`] and passes the result to the model it wraps. A thread-local
//! stack would silently lose the context on every thread hop (parallel tools, sidecars, stream
//! consumers on other threads), which an `AsyncLocalStorage` never does.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_rt::CancelToken;
use zc_shared::request_security_edition::verification_policy::RequestVerificationReason;
use zc_shared::zcode_protocol::index::ZCodeProviderAccountAccess;

use super::index::{
    ModelRequestAdmission, ModelRequestSessionType, ModelRetryBudget, ModelStatusSink,
    ModelStreamRecoveryStatus,
};
use crate::interfaces::session_port::PortError;
use crate::telemetry::index::ModelApiCallObservation;
use crate::tracing::tracer::TraceContext;

/// The input of `refreshRuntimeHeadersBeforeAttempt`.
#[derive(Debug, Clone)]
pub struct RefreshRuntimeHeadersInput {
    /// The account access of the request (Z.ai account feature; plain data).
    pub account_access: Option<ZCodeProviderAccountAccess>,
    /// The account scope the request expects.
    pub expected_account_scope: Option<String>,
    /// The fingerprint of a project token the provider rejected.
    pub rejected_project_token_fingerprint: Option<String>,
    /// The attempt.
    pub attempt: i64,
    /// Why verification is needed.
    pub reason: Option<RequestVerificationReason>,
    /// Stops the refresh (`abortSignal`).
    pub cancel: Option<CancelToken>,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The trace context.
    pub trace_context: Option<TraceContext>,
}

/// The answer of `refreshRuntimeHeadersBeforeAttempt`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RefreshRuntimeHeadersResult {
    /// Whether headers were applied.
    pub headers_applied: bool,
    /// The request authentication to use.
    pub request_auth: Option<ModelRequestAuth>,
}

/// Refreshes runtime headers before a physical request attempt.
pub type RefreshRuntimeHeadersBeforeAttempt = Arc<
    dyn Fn(&RefreshRuntimeHeadersInput) -> Result<RefreshRuntimeHeadersResult, PortError>
        + Send
        + Sync,
>;

/// Call-level execution information (`ModelInvocationContext`).
#[derive(Clone, Default)]
pub struct ModelInvocationContext {
    /// Metadata.
    pub metadata: Option<Map<String, Value>>,
    /// The model API call classification.
    pub model_call: Option<ModelApiCallObservation>,
    /// The coarse host session class.
    pub model_request_session_type: Option<ModelRequestSessionType>,
    /// The retry budget class; the runtime picks it by taskType, the adapter relaxes the give-up
    /// condition of transient failures accordingly.
    pub model_retry_budget: Option<ModelRetryBudget>,
    /// The admission port; the runtime brings it from its dependencies, the adapter acquires
    /// before every attempt.
    pub model_request_admission: Option<Arc<dyn ModelRequestAdmission>>,
    /// The status sink.
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// The trace context.
    pub trace_context: Option<TraceContext>,
    /// The SSE idle timeout escalation number.
    pub stream_idle_timeout_retry_number: Option<i64>,
    /// The stream recovery attribution.
    pub stream_recovery: Option<ModelStreamRecoveryStatus>,
    /// Keeps provider stream boundaries.
    pub preserve_provider_stream_boundaries: Option<bool>,
    /// Refreshes runtime headers before each attempt.
    pub refresh_runtime_headers_before_attempt: Option<RefreshRuntimeHeadersBeforeAttempt>,
}

impl fmt::Debug for ModelInvocationContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelInvocationContext")
            .field("metadata", &self.metadata)
            .field("model_call", &self.model_call)
            .field(
                "model_request_session_type",
                &self.model_request_session_type,
            )
            .field("model_retry_budget", &self.model_retry_budget)
            .field(
                "model_request_admission",
                &self.model_request_admission.is_some(),
            )
            .field("status_sink", &self.status_sink.is_some())
            .field("trace_context", &self.trace_context)
            .field(
                "stream_idle_timeout_retry_number",
                &self.stream_idle_timeout_retry_number,
            )
            .field("stream_recovery", &self.stream_recovery)
            .field(
                "preserve_provider_stream_boundaries",
                &self.preserve_provider_stream_boundaries,
            )
            .field(
                "refresh_runtime_headers_before_attempt",
                &self.refresh_runtime_headers_before_attempt.is_some(),
            )
            .finish()
    }
}

/// Dynamic authentication material an adapter uses for one physical request attempt
/// (`ModelRequestAuth`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelRequestAuth {
    /// The account scope.
    pub account_scope: Option<String>,
    /// The API key.
    pub api_key: Option<String>,
    /// The API key id.
    pub api_key_id: Option<String>,
    /// Extra headers, in insertion order.
    pub headers: Option<Vec<(String, String)>>,
}

/// The input of [`ModelRequestAuthSource::resolve`] (`ModelRequestAuthSourceInput`).
#[derive(Debug, Clone)]
pub struct ModelRequestAuthSourceInput {
    /// The attempt.
    pub attempt: i64,
    /// Stops the resolution (`abortSignal`).
    pub cancel: Option<CancelToken>,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The trace context.
    pub trace_context: Option<TraceContext>,
}

/// An execution-scoped authentication source bound when the model is created and resolved before
/// every physical request attempt (`ModelRequestAuthSource`).
pub trait ModelRequestAuthSource: Send + Sync {
    /// The authentication of one attempt, or `None`.
    fn resolve(
        &self,
        input: &ModelRequestAuthSourceInput,
    ) -> Result<Option<ModelRequestAuth>, PortError>;
}

/// `ModelRequestDependencies.requestAuth`.
#[derive(Clone, Default)]
pub struct ModelRequestAuthDependency {
    /// The source.
    pub source: Option<Arc<dyn ModelRequestAuthSource>>,
}

/// Dependencies of a model's requests (`ModelRequestDependencies`).
#[derive(Clone, Default)]
pub struct ModelRequestDependencies {
    /// When present the model must obtain request-level authentication; a missing source is
    /// equally fail-closed.
    pub request_auth: Option<ModelRequestAuthDependency>,
}

impl fmt::Debug for ModelRequestDependencies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelRequestDependencies")
            .field(
                "request_auth",
                &self.request_auth.as_ref().map(|auth| auth.source.is_some()),
            )
            .finish()
    }
}

impl ModelInvocationContext {
    /// `{ ...self, ...overlay }`: every field `overlay` sets replaces the one of `self`; the
    /// fields it leaves unset keep `self`'s. This is how a wrapper adds its part to the context
    /// it received (`runWithModelInvocationContext({ ...getCurrentModelInvocationContext(),
    /// ...createContext(request) }, ...)`) before passing it on to the model it wraps.
    pub fn merged(&self, overlay: &ModelInvocationContext) -> ModelInvocationContext {
        fn pick<T: Clone>(base: &Option<T>, next: &Option<T>) -> Option<T> {
            next.clone().or_else(|| base.clone())
        }
        ModelInvocationContext {
            metadata: pick(&self.metadata, &overlay.metadata),
            model_call: pick(&self.model_call, &overlay.model_call),
            model_request_session_type: pick(
                &self.model_request_session_type,
                &overlay.model_request_session_type,
            ),
            model_retry_budget: pick(&self.model_retry_budget, &overlay.model_retry_budget),
            model_request_admission: pick(
                &self.model_request_admission,
                &overlay.model_request_admission,
            ),
            status_sink: pick(&self.status_sink, &overlay.status_sink),
            trace_context: pick(&self.trace_context, &overlay.trace_context),
            stream_idle_timeout_retry_number: pick(
                &self.stream_idle_timeout_retry_number,
                &overlay.stream_idle_timeout_retry_number,
            ),
            stream_recovery: pick(&self.stream_recovery, &overlay.stream_recovery),
            preserve_provider_stream_boundaries: pick(
                &self.preserve_provider_stream_boundaries,
                &overlay.preserve_provider_stream_boundaries,
            ),
            refresh_runtime_headers_before_attempt: pick(
                &self.refresh_runtime_headers_before_attempt,
                &overlay.refresh_runtime_headers_before_attempt,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(number: i64) -> ModelInvocationContext {
        ModelInvocationContext {
            stream_idle_timeout_retry_number: Some(number),
            ..ModelInvocationContext::default()
        }
    }

    #[test]
    fn nested_layers_override_only_what_they_set() {
        // The nesting that the TypeScript scopes give: an inner layer sees its own value where
        // it sets one and the outer value everywhere else; the outer context is unchanged.
        let outer = ModelInvocationContext {
            preserve_provider_stream_boundaries: Some(true),
            ..context(1)
        };
        let inner = outer.merged(&context(2));
        assert_eq!(inner.stream_idle_timeout_retry_number, Some(2));
        assert_eq!(inner.preserve_provider_stream_boundaries, Some(true));
        assert_eq!(outer.stream_idle_timeout_retry_number, Some(1));
        let unchanged = outer.merged(&ModelInvocationContext::default());
        assert_eq!(unchanged.stream_idle_timeout_retry_number, Some(1));
    }
}
