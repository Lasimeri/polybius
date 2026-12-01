//! Port of `apps/zcode-cli/packages/core/src/subagent/coordinator-response.ts`: the port through
//! which a child agent's RespondToCoordinator call reaches its parent. The port binds the child's
//! identity (agent id and type, child session, the parent's Agent call); the model cannot route a
//! response elsewhere. `respond` hands the response to the parent's queue synchronously and
//! answers with a fresh `response_<uuid>` id.
//!
//! Differences: the original's `enqueue` throws to fail; here it returns `Err(message)` (the
//! failed result carries that message as `error`, as the original's `error.message`).
//! `EnqueueSubagentMessageInput` lives in the original's runtime/types.ts; the runtime is not
//! ported, so the type is defined here.

use std::sync::Arc;

use zc_contracts::interfaces::coordinator_response_port::{
    CoordinatorResponsePort, CoordinatorResponseRequest, CoordinatorResponseResult,
    CoordinatorResponseStatus,
};
use zc_contracts::tracing::tracer::TraceContext;

/// `EnqueueSubagentMessageInput`: one response on its way into the parent's queue.
#[derive(Debug, Clone, PartialEq)]
pub struct EnqueueSubagentMessageInput {
    /// `response_<uuid>`.
    pub response_id: String,
    /// The child's agent id.
    pub agent_id: String,
    /// The child's agent type.
    pub agent_type: String,
    /// The child's session.
    pub child_session_id: String,
    /// The child's RespondToCoordinator call.
    pub child_tool_call_id: String,
    /// The parent's Agent call that started the child, when known.
    pub parent_tool_call_id: Option<String>,
    /// The response's summary.
    pub summary: String,
    /// The response.
    pub message: String,
    /// The call's trace.
    pub trace_context: TraceContext,
}

/// Hands a response to the parent's queue; `Err` is the reason it could not.
pub type EnqueueSubagentMessage =
    Arc<dyn Fn(EnqueueSubagentMessageInput) -> Result<(), String> + Send + Sync>;

/// Makes the id of a response (`createResponseId`).
pub type CreateResponseId = Arc<dyn Fn() -> String + Send + Sync>;

/// `CreateCoordinatorResponsePortOptions`.
#[derive(Clone)]
pub struct CreateCoordinatorResponsePortOptions {
    /// The child's agent id.
    pub agent_id: String,
    /// The child's agent type.
    pub agent_type: String,
    /// The child's session.
    pub child_session_id: String,
    /// The parent's Agent call that started the child.
    pub parent_tool_call_id: Option<String>,
    /// Makes response ids; `response_<uuid>` when absent.
    pub create_response_id: Option<CreateResponseId>,
    /// Hands a response to the parent's queue.
    pub enqueue: EnqueueSubagentMessage,
}

struct BoundCoordinatorResponsePort {
    options: CreateCoordinatorResponsePortOptions,
}

impl CoordinatorResponsePort for BoundCoordinatorResponsePort {
    fn respond(&self, request: CoordinatorResponseRequest) -> CoordinatorResponseResult {
        let response_id = self.options.create_response_id.as_ref().map_or_else(
            || format!("response_{}", zc_libs::ids::uuid_v4()),
            |create| create(),
        );
        let queued = (self.options.enqueue)(EnqueueSubagentMessageInput {
            response_id: response_id.clone(),
            agent_id: self.options.agent_id.clone(),
            agent_type: self.options.agent_type.clone(),
            child_session_id: self.options.child_session_id.clone(),
            child_tool_call_id: request.child_tool_call_id,
            parent_tool_call_id: self
                .options
                .parent_tool_call_id
                .clone()
                .filter(|id| !id.is_empty()),
            summary: request.summary,
            message: request.message,
            trace_context: request.trace,
        });
        match queued {
            Ok(()) => CoordinatorResponseResult {
                status: CoordinatorResponseStatus::Success,
                response_id,
                message: "Response was queued for the coordinator.".to_string(),
                error: None,
            },
            Err(error) => CoordinatorResponseResult {
                status: CoordinatorResponseStatus::Failed,
                response_id,
                message: "Response could not be queued for the coordinator.".to_string(),
                error: Some(error),
            },
        }
    }
}

/// `createCoordinatorResponsePort`.
pub fn create_coordinator_response_port(
    options: CreateCoordinatorResponsePortOptions,
) -> Arc<dyn CoordinatorResponsePort> {
    Arc::new(BoundCoordinatorResponsePort { options })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn trace() -> TraceContext {
        TraceContext {
            trace_id: "trace_1".to_string(),
            query_id: None,
            span_id: None,
            parent_span_id: None,
            parent_id: None,
            session_id: Some("ses_child".to_string()),
            turn_id: None,
            attributes: None,
        }
    }

    fn request() -> CoordinatorResponseRequest {
        CoordinatorResponseRequest {
            child_tool_call_id: "child_r".to_string(),
            summary: "Halfway".to_string(),
            message: "Found <two> files & more.".to_string(),
            trace: trace(),
        }
    }

    #[test]
    fn a_response_is_queued_with_the_bound_identity_or_fails_with_the_reason() {
        let seen: Arc<Mutex<Vec<EnqueueSubagentMessageInput>>> = Arc::default();
        let sink = seen.clone();
        let port = create_coordinator_response_port(CreateCoordinatorResponsePortOptions {
            agent_id: "agent_1".to_string(),
            agent_type: "general-purpose".to_string(),
            child_session_id: "ses_child".to_string(),
            parent_tool_call_id: Some("call_fg".to_string()),
            create_response_id: Some(Arc::new(|| "response_1".to_string())),
            enqueue: Arc::new(move |input| {
                sink.lock().unwrap().push(input);
                Ok(())
            }),
        });
        let result = port.respond(request());
        assert_eq!(
            result,
            CoordinatorResponseResult {
                status: CoordinatorResponseStatus::Success,
                response_id: "response_1".to_string(),
                message: "Response was queued for the coordinator.".to_string(),
                error: None,
            }
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [EnqueueSubagentMessageInput {
                response_id: "response_1".to_string(),
                agent_id: "agent_1".to_string(),
                agent_type: "general-purpose".to_string(),
                child_session_id: "ses_child".to_string(),
                child_tool_call_id: "child_r".to_string(),
                parent_tool_call_id: Some("call_fg".to_string()),
                summary: "Halfway".to_string(),
                message: "Found <two> files & more.".to_string(),
                trace_context: trace(),
            }]
        );

        // Without an id maker the id is `response_<uuid>` (respond_probe.ts `<RESPONSE>`); a
        // refusing queue fails with its reason.
        let refusing = create_coordinator_response_port(CreateCoordinatorResponsePortOptions {
            agent_id: "agent_1".to_string(),
            agent_type: "general-purpose".to_string(),
            child_session_id: "ses_child".to_string(),
            parent_tool_call_id: None,
            create_response_id: None,
            enqueue: Arc::new(|_| Err("queue closed".to_string())),
        });
        let failed = refusing.respond(request());
        assert_eq!(failed.status, CoordinatorResponseStatus::Failed);
        assert_eq!(
            failed.message,
            "Response could not be queued for the coordinator."
        );
        assert_eq!(failed.error.as_deref(), Some("queue closed"));
        let uuid = failed.response_id.strip_prefix("response_").unwrap();
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.matches('-').count(), 4);
    }
}
