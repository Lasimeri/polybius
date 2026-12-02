//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/child-client-ports.ts`: the single
//! place where a child runtime's client-facing ports are derived from its parent's.
//!
//! A child runtime has two session identities. The ledger identity `sessionId` (event
//! persistence, transcript, trace, session store) is the child's own. The routing identity (every
//! agent-to-app reverse request: permission, AskUserQuestion, provider runtime headers) must be
//! the parent's, up to the root session. The client knows only the root session; asked with a
//! child session, the desktop side finds no session, never answers, and the subagent hangs.
//!
//! The rule used to be scattered over the child assembly points: core's subagent wrapped two
//! private layers, the dwf actor and the legacy workflow child passed the app options' ports
//! through, so two were wrong and one right. The derivation is gathered here and called by the
//! **parent runtime** (`AgentRuntime.createChildClientPorts`), which fills `parentSessionId`
//! itself, so a caller cannot give a wrong value.
//!
//! `Omit<SubagentInteractionOriginContext, "parentSessionId">` is the struct
//! [`ChildClientPortsContext`] (the same fields without the parent's session);
//! `ChildClientPortsContext & { parentSessionId }` is `SubagentInteractionOriginContext`.
//! The port object literal of `rerouteProviderRuntimeHeadersPort` is the private
//! `ReroutedProviderRuntimeHeadersPort`.

use std::sync::Arc;

use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::shared::{SessionId, TurnId};

use super::subagent_interaction_broker::create_subagent_interaction_broker;
use crate::runtime::types::{
    ProviderRuntimeHeadersPort, ProviderRuntimeHeadersRefreshInput,
    ProviderRuntimeHeadersRefreshResult, ProviderRuntimeHeadersShouldRefreshInput, RuntimeError,
};
use crate::subagent::interaction_origin::SubagentInteractionOriginContext;

/// The ports of one runtime that face the protocol client.
#[derive(Clone, Default)]
pub struct ClientFacingPorts {
    /// `permissionBroker`.
    pub permission_broker: Option<Arc<dyn PermissionBrokerPort>>,
    /// `providerRuntimeHeadersPort`.
    pub provider_runtime_headers_port: Option<Arc<dyn ProviderRuntimeHeadersPort>>,
}

/// The attribution a child needs. `parentSessionId` is not here: only the parent runtime can
/// provide it, which is the mechanical guarantee that the routing identity cannot be chosen
/// wrong.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChildClientPortsContext {
    /// The child's agent id.
    pub agent_id: String,
    /// The child's profile name.
    pub agent_type: String,
    /// The child's session.
    pub child_session_id: SessionId,
    /// The Agent call's description.
    pub description: String,
    /// The parent's Agent call.
    pub parent_tool_call_id: Option<String>,
    /// The parent's turn.
    pub parent_turn_id: Option<TurnId>,
}

/// Derives the child's client-facing ports from the parent's.
///
/// - `providerRuntimeHeadersPort`: wrapped so that the input's `sessionId` is rewritten to the
///   parent session (the main runtime reports its own session, see
///   methods/model-runtime-headers.ts). With nesting, the **outer layer writes last** (the layer
///   closest to the client runs last), so the final value is always the root session.
/// - `permissionBroker`: wrapped so that `request.sessionId` is rewritten, outer layer last as
///   well; `origin` keeps the innermost value, so the subagent's attribution is not erased by an
///   outer layer.
pub fn derive_child_client_ports(
    parent: &ClientFacingPorts,
    context: &SubagentInteractionOriginContext,
) -> ClientFacingPorts {
    ClientFacingPorts {
        permission_broker: parent
            .permission_broker
            .as_ref()
            .map(|broker| create_subagent_interaction_broker(Arc::clone(broker), context.clone())),
        provider_runtime_headers_port: parent.provider_runtime_headers_port.as_ref().map(|port| {
            reroute_provider_runtime_headers_port(
                Arc::clone(port),
                context.parent_session_id.clone(),
            )
        }),
    }
}

/// Provider runtime headers are a separate reverse protocol request that does not pass through
/// the child's event mirror; the child session's sessionId is only the CLI's internal ledger and
/// the desktop subscribes only to the parent task's session, so refreshing the account credential
/// header must route through the parent session. The service layer checks whether the requested
/// model equals the parent session's current model; when it does not, it syncs only this
/// request's header and does not switch the parent session to the child's model.
fn reroute_provider_runtime_headers_port(
    parent_port: Arc<dyn ProviderRuntimeHeadersPort>,
    parent_session_id: SessionId,
) -> Arc<dyn ProviderRuntimeHeadersPort> {
    Arc::new(ReroutedProviderRuntimeHeadersPort {
        parent_port,
        parent_session_id,
    })
}

/// The port `rerouteProviderRuntimeHeadersPort` returns.
struct ReroutedProviderRuntimeHeadersPort {
    parent_port: Arc<dyn ProviderRuntimeHeadersPort>,
    parent_session_id: SessionId,
}

impl ProviderRuntimeHeadersPort for ReroutedProviderRuntimeHeadersPort {
    fn should_refresh_before_model_request(
        &self,
        input: &ProviderRuntimeHeadersShouldRefreshInput,
    ) -> Option<bool> {
        Some(
            self.parent_port
                .should_refresh_before_model_request(input)
                .unwrap_or(true),
        )
    }

    fn refresh_before_model_request(
        &self,
        input: ProviderRuntimeHeadersRefreshInput,
    ) -> Result<ProviderRuntimeHeadersRefreshResult, RuntimeError> {
        self.parent_port
            .refresh_before_model_request(ProviderRuntimeHeadersRefreshInput {
                session_id: self.parent_session_id.clone(),
                ..input
            })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use zc_contracts::tracing::tracer::TraceContext;
    use zc_shared::request_security_edition::verification_policy::RequestVerificationReason;

    use super::*;

    /// The parent port of `lanes/t6/batch3_probe.ts`: no `shouldRefreshBeforeModelRequest`.
    #[derive(Default)]
    struct ParentHeaders {
        seen: Mutex<Vec<(String, String, String)>>,
    }

    impl ProviderRuntimeHeadersPort for ParentHeaders {
        fn refresh_before_model_request(
            &self,
            input: ProviderRuntimeHeadersRefreshInput,
        ) -> Result<ProviderRuntimeHeadersRefreshResult, RuntimeError> {
            self.seen.lock().unwrap_or_else(|p| p.into_inner()).push((
                input.session_id,
                input.provider_id,
                input.model_id,
            ));
            Ok(ProviderRuntimeHeadersRefreshResult {
                headers_applied: true,
                request_auth: None,
            })
        }
    }

    fn context(parent_session_id: &str) -> SubagentInteractionOriginContext {
        SubagentInteractionOriginContext {
            agent_id: "agent_x".to_string(),
            agent_type: "explore".to_string(),
            child_session_id: "ses_child".to_string(),
            description: "d".to_string(),
            parent_session_id: parent_session_id.to_string(),
            parent_tool_call_id: None,
            parent_turn_id: None,
        }
    }

    #[test]
    fn headers_route_through_the_parent_session_as_in_the_original() {
        let parent_headers = Arc::new(ParentHeaders::default());
        let parent = ClientFacingPorts {
            permission_broker: None,
            provider_runtime_headers_port: Some(parent_headers.clone()),
        };
        let derived = derive_child_client_ports(&parent, &context("ses_parent"));
        assert!(derived.permission_broker.is_none());
        let port = derived
            .provider_runtime_headers_port
            .expect("a parent headers port is derived");
        assert_eq!(
            port.should_refresh_before_model_request(&ProviderRuntimeHeadersShouldRefreshInput {
                provider_id: "p".to_string(),
                model_id: "m".to_string(),
            }),
            Some(true)
        );
        port.refresh_before_model_request(ProviderRuntimeHeadersRefreshInput {
            account_access: None,
            expected_account_scope: None,
            rejected_project_token_fingerprint: None,
            abort_signal: None,
            model_id: "m".to_string(),
            provider_id: "p".to_string(),
            reason: RequestVerificationReason::ModelRequest,
            session_id: "ses_child".to_string(),
            trace_context: TraceContext::new("trace_1"),
            turn_id: None,
        })
        .expect("the parent port answers");
        assert_eq!(
            *parent_headers
                .seen
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
            vec![("ses_parent".to_string(), "p".to_string(), "m".to_string())]
        );
    }

    #[test]
    fn no_parent_ports_derive_none() {
        let derived = derive_child_client_ports(&ClientFacingPorts::default(), &context("p"));
        assert!(derived.permission_broker.is_none());
        assert!(derived.provider_runtime_headers_port.is_none());
    }
}
