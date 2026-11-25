//! Port of `apps/zcode-cli/packages/contracts/src/model/invocation-context.ts`: call-level
//! execution information between the runtime and the adapters.
//!
//! It is not part of the business `ModelRequest`, and ordinary callers may not use it to change
//! the provider or the model identity. The runtime sets it only at the unified model call
//! boundary; the adapter reads it within the same call chain.
//!
//! Differences from the TypeScript: `AsyncLocalStorage` becomes a thread-local stack (the port's
//! call chains are threads, docs/PORTING.md section 5). `run_with_model_invocation_context` makes
//! the context current while its closure runs on this thread; a stream returned from such a call
//! is wrapped with [`ModelInvocationContextStream`], which re-enters the context around every
//! `next`, as the TS wrapper re-enters the store around every iterator step. New code should pass
//! the context explicitly where it can.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_rt::CancelToken;
use zc_shared::request_security_edition::verification_policy::RequestVerificationReason;
use zc_shared::zcode_protocol::index::ZCodeProviderAccountAccess;

use super::index::{
    ModelProtocolError, ModelRequestAdmission, ModelRequestSessionType, ModelRetryBudget,
    ModelStatusSink, ModelStreamRecoveryStatus,
};
use super::model::{ModelEvent, ModelEventStream};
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

thread_local! {
    static MODEL_INVOCATION_STORAGE: RefCell<Vec<Arc<ModelInvocationContext>>> =
        const { RefCell::new(Vec::new()) };
}

/// Pops the context pushed by `enter` when dropped, also when the closure panics.
struct StorageScope;

impl StorageScope {
    fn enter(context: Arc<ModelInvocationContext>) -> StorageScope {
        MODEL_INVOCATION_STORAGE.with(|stack| stack.borrow_mut().push(context));
        StorageScope
    }
}

impl Drop for StorageScope {
    fn drop(&mut self) {
        MODEL_INVOCATION_STORAGE.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

/// The context of the innermost `run_with_model_invocation_context` on this thread
/// (`getCurrentModelInvocationContext`).
pub fn get_current_model_invocation_context() -> Option<Arc<ModelInvocationContext>> {
    MODEL_INVOCATION_STORAGE.with(|stack| stack.borrow().last().cloned())
}

/// Runs `run` with `context` current on this thread (`runWithModelInvocationContext`).
pub fn run_with_model_invocation_context<T>(
    context: Arc<ModelInvocationContext>,
    run: impl FnOnce() -> T,
) -> T {
    let _scope = StorageScope::enter(context);
    run()
}

/// A stream that makes its context current around every step (the async iterator wrapper of
/// `runWithModelInvocationContext`).
pub struct ModelInvocationContextStream {
    context: Arc<ModelInvocationContext>,
    inner: Box<dyn ModelEventStream>,
}

impl ModelInvocationContextStream {
    /// Wraps `inner`.
    pub fn new(context: Arc<ModelInvocationContext>, inner: Box<dyn ModelEventStream>) -> Self {
        ModelInvocationContextStream { context, inner }
    }
}

impl ModelEventStream for ModelInvocationContextStream {
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<ModelEvent>, ModelProtocolError> {
        let _scope = StorageScope::enter(Arc::clone(&self.context));
        self.inner.next(cancel)
    }
}

/// Runs a stream-producing call with `context` current and wraps the stream it returns so the
/// context stays current while it is consumed.
pub fn run_stream_with_model_invocation_context<E>(
    context: Arc<ModelInvocationContext>,
    run: impl FnOnce() -> Result<Box<dyn ModelEventStream>, E>,
) -> Result<Box<dyn ModelEventStream>, E> {
    let stream = run_with_model_invocation_context(Arc::clone(&context), run)?;
    Ok(Box::new(ModelInvocationContextStream::new(context, stream)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::index::ModelStreamEvent;

    /// Yields `remaining` events, and fails a step that does not see retry number 7.
    struct Probe {
        remaining: usize,
    }

    impl ModelEventStream for Probe {
        fn next(
            &mut self,
            _cancel: &CancelToken,
        ) -> Result<Option<ModelEvent>, ModelProtocolError> {
            let seen = get_current_model_invocation_context()
                .and_then(|context| context.stream_idle_timeout_retry_number);
            if seen != Some(7) {
                return Err(ModelProtocolError::new(
                    crate::model::index::ModelErrorCode::InvalidModelRequest,
                    format!("step saw {seen:?}"),
                    None,
                ));
            }
            if self.remaining == 0 {
                return Ok(None);
            }
            self.remaining -= 1;
            Ok(Some(ModelStreamEvent::Start))
        }
    }

    fn context(number: i64) -> Arc<ModelInvocationContext> {
        Arc::new(ModelInvocationContext {
            stream_idle_timeout_retry_number: Some(number),
            ..ModelInvocationContext::default()
        })
    }

    #[test]
    fn context_is_scoped_and_nested() {
        assert!(get_current_model_invocation_context().is_none());
        let inner = run_with_model_invocation_context(context(1), || {
            let outer = get_current_model_invocation_context().unwrap();
            let nested = run_with_model_invocation_context(context(2), || {
                get_current_model_invocation_context()
                    .unwrap()
                    .stream_idle_timeout_retry_number
            });
            (outer.stream_idle_timeout_retry_number, nested)
        });
        assert_eq!(inner, (Some(1), Some(2)));
        assert!(get_current_model_invocation_context().is_none());
    }

    #[test]
    fn wrapped_stream_sees_its_context_on_every_step() {
        let cancel = CancelToken::new();
        let mut stream = run_stream_with_model_invocation_context(context(7), || {
            Ok::<_, ModelProtocolError>(
                Box::new(Probe { remaining: 2 }) as Box<dyn ModelEventStream>
            )
        })
        .unwrap();
        let mut count = 0;
        while stream.next(&cancel).unwrap().is_some() {
            count += 1;
            assert!(get_current_model_invocation_context().is_none());
        }
        assert_eq!(count, 2);
    }
}
