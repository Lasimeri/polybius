//! Port of `apps/zcode-cli/packages/core/src/tool/executor/model-status-sink.ts` (51 lines): the
//! default status outlet of a tool's own model requests.
//!
//! `statusSink` cannot be the duty of each call site (WebSearch remembered it, WebFetch did
//! not). A request without a sink still passes the admission gate and still queues, but the
//! runner's queued / admitted / 429 events have nowhere to go: the executor's deadline does not
//! know to pause (18 WebFetch calls waited 20 to 45 s in the queue and were cancelled by the
//! 60 s timeout, with `queuedMs: 0` in the error), and the driver does not see the subagent
//! waiting. Same treatment as the admission port: the default is bound at the boundary
//! instead of relying on call sites: the executor wraps the `context.model` it hands the
//! handler, adding the session event outlet when the call site set no sink and keeping the
//! call site's own sink when it did.
//!
//! Differences: the original reads the ambient `getCurrentModelInvocationContext()` inside the
//! `withModelInvocationContext` callback. In the port the call context is the `invocation`
//! parameter of `generate_text` / `stream_text`, which `with_model_invocation_context`'s
//! `create_context(request)` does not see; so the wrapper [`DefaultStatusSinkModel`] does the
//! same merge (`{ ...current, ...(current.statusSink === undefined ? { statusSink } : {}) }`)
//! with the call's invocation. `publish` is synchronous (the contracts' `ModelStatusSink`);
//! `context: Pick<ToolExecutionContext, ...>` is [`ToolModelStatusSinkContext`]; `new Date()`
//! is the system clock's wall time.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::{
    ModelEventStream, ModelId, ModelNetworkStatusEvent, ModelOptionSpecs, ModelOptions,
    ModelProperties, ModelProtocolError, ModelProviderId, ModelRequest, ModelResult,
    ModelStatusSink,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelRequestCapabilities};
use zc_rt::{Clock, SystemClock};
use zc_shared::uuid::create_uuid;

use crate::tool::types::ToolEventEmitter;

/// `Pick<ToolExecutionContext, "emitEvent" | "sessionId" | "turnId" | "traceId">`.
#[derive(Clone)]
pub struct ToolModelStatusSinkContext {
    /// `emitEvent`
    pub emit_event: Option<ToolEventEmitter>,
    /// `sessionId`
    pub session_id: String,
    /// `turnId`
    pub turn_id: Option<String>,
    /// `traceId`
    pub trace_id: String,
}

/// The sink [`create_tool_model_status_sink`] returns: every status event becomes a
/// `model_network_status` session event.
struct ToolModelStatusSink {
    emit_event: ToolEventEmitter,
    session_id: String,
    turn_id: Option<String>,
    trace_id: String,
}

impl ModelStatusSink for ToolModelStatusSink {
    fn publish(&self, status_event: &ModelNetworkStatusEvent) {
        (self.emit_event)(SessionEvent {
            id: create_uuid(),
            session_id: self.session_id.clone(),
            turn_id: self.turn_id.clone(),
            type_: SessionEventType::ModelNetworkStatus,
            timestamp: SystemClock::new().wall_ms(),
            trace_id: self.trace_id.clone(),
            sequence_number: 0,
            payload: serde_json::to_value(status_event).unwrap_or(Value::Null),
        });
    }
}

/// `createToolModelStatusSink(context)`.
pub fn create_tool_model_status_sink(
    context: &ToolModelStatusSinkContext,
) -> Option<Arc<dyn ModelStatusSink>> {
    let emit_event = context.emit_event.clone()?;

    Some(Arc::new(ToolModelStatusSink {
        emit_event,
        session_id: context.session_id.clone(),
        turn_id: context.turn_id.clone(),
        trace_id: context.trace_id.clone(),
    }))
}

/// Adds the default outlet when the call site set no `statusSink`; keeps the call site's
/// own (the default does not override the call layer).
pub fn with_default_tool_model_status_sink(
    model: Option<Arc<dyn Model>>,
    sink: Option<Arc<dyn ModelStatusSink>>,
) -> Option<Arc<dyn Model>> {
    let (Some(model), Some(sink)) = (model.clone(), sink) else {
        return model;
    };
    Some(Arc::new(DefaultStatusSinkModel { model, sink }))
}

/// `withModelInvocationContext(model, () => current.statusSink === undefined ? { statusSink }
/// : {})`.
struct DefaultStatusSinkModel {
    model: Arc<dyn Model>,
    sink: Arc<dyn ModelStatusSink>,
}

impl DefaultStatusSinkModel {
    fn invocation(&self, current: &ModelInvocationContext) -> ModelInvocationContext {
        if current.status_sink.is_some() {
            return current.clone();
        }
        current.merged(&ModelInvocationContext {
            status_sink: Some(Arc::clone(&self.sink)),
            ..ModelInvocationContext::default()
        })
    }
}

impl Model for DefaultStatusSinkModel {
    fn request_capabilities(&self) -> Option<ModelRequestCapabilities> {
        self.model.request_capabilities()
    }

    fn provider_id(&self) -> &ModelProviderId {
        self.model.provider_id()
    }

    fn model_id(&self) -> &ModelId {
        self.model.model_id()
    }

    fn display_name(&self) -> Option<&str> {
        self.model.display_name()
    }

    fn properties(&self) -> &ModelProperties {
        self.model.properties()
    }

    fn option_specs(&self) -> &ModelOptionSpecs {
        self.model.option_specs()
    }

    fn options(&self) -> &ModelOptions {
        self.model.options()
    }

    fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
        Box::new(DefaultStatusSinkModel {
            model: Arc::from(self.model.bind(options)),
            sink: Arc::clone(&self.sink),
        })
    }

    fn generate_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<ModelResult, ModelProtocolError> {
        self.model
            .generate_text(request, &self.invocation(invocation))
    }

    fn stream_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
        self.model
            .stream_text(request, &self.invocation(invocation))
    }
}
