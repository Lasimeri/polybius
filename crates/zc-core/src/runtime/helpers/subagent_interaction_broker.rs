//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/subagent-interaction-broker.ts`: the
//! permission broker a subagent asks through. A child's permission requests, AskUserQuestion and
//! ExitPlanMode need the parent task's interface: the request goes out under the parent's session
//! and carries the child's origin, so that the interface and the logs know who asks.
//!
//! The wrapper stacks: the outer layer (closer to the client) rewrites `sessionId` last, so any
//! depth ends at the root session; `origin` keeps the inner value, so the origin is always the
//! child that really asked, never a layer in between. The parent's answer is returned as it is.
//!
//! Addition: [`with_subagent_origin`] is the rewrite alone, for a caller that holds a request but
//! no broker port (the chat screen's prompter).

use std::sync::Arc;

use zc_contracts::interfaces::permission_port::{
    PermissionBrokerPort, PermissionBrokerRequest, PermissionBrokerRequestOptions,
    PermissionBrokerResult,
};
use zc_contracts::interfaces::session_port::PortError;

use crate::subagent::interaction_origin::{
    SubagentInteractionOriginContext, build_subagent_interaction_origin,
};

/// `SubagentInteractionBrokerContext`.
pub type SubagentInteractionBrokerContext = SubagentInteractionOriginContext;

/// The request as the parent broker receives it: the parent's session, the child's origin
/// (an origin the request already has is kept).
pub fn with_subagent_origin(
    request: &PermissionBrokerRequest,
    context: &SubagentInteractionBrokerContext,
) -> PermissionBrokerRequest {
    let mut forwarded = request.clone();
    forwarded.session_id = context.parent_session_id.clone();
    if forwarded.origin.is_none() {
        forwarded.origin = Some(build_subagent_interaction_origin(
            context,
            request.turn_id.as_deref(),
        ));
    }
    forwarded
}

/// The broker `createSubagentInteractionBroker` returns.
pub struct SubagentInteractionBroker {
    parent_broker: Arc<dyn PermissionBrokerPort>,
    context: SubagentInteractionBrokerContext,
}

impl PermissionBrokerPort for SubagentInteractionBroker {
    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        options: &PermissionBrokerRequestOptions,
    ) -> Result<PermissionBrokerResult, PortError> {
        self.parent_broker
            .request_permission(&with_subagent_origin(request, &self.context), options)
    }
}

/// `createSubagentInteractionBroker`.
pub fn create_subagent_interaction_broker(
    parent_broker: Arc<dyn PermissionBrokerPort>,
    context: SubagentInteractionBrokerContext,
) -> Arc<dyn PermissionBrokerPort> {
    Arc::new(SubagentInteractionBroker {
        parent_broker,
        context,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use zc_contracts::events::session_events::PermissionDecision;
    use zc_contracts::interfaces::session_port::{CollaborationMode, RiskLevel};

    use super::*;

    #[derive(Default)]
    struct Recording(Mutex<Vec<PermissionBrokerRequest>>);

    impl PermissionBrokerPort for Recording {
        fn request_permission(
            &self,
            request: &PermissionBrokerRequest,
            _options: &PermissionBrokerRequestOptions,
        ) -> Result<PermissionBrokerResult, PortError> {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(request.clone());
            Ok(PermissionBrokerResult {
                decision: PermissionDecision::Allow,
                reason: None,
                preserve_reason_formatting: None,
                reason_source: None,
                modified_input: None,
                permission_updates: None,
                session_permission_updates: None,
                input_adjustments: None,
                resolved_at: None,
            })
        }
    }

    fn context(agent: &str, child: &str, parent: &str) -> SubagentInteractionBrokerContext {
        SubagentInteractionBrokerContext {
            agent_id: agent.to_string(),
            agent_type: "general-purpose".to_string(),
            child_session_id: child.to_string(),
            description: "Make a file".to_string(),
            parent_session_id: parent.to_string(),
            parent_tool_call_id: Some("call_agent".to_string()),
            parent_turn_id: None,
        }
    }

    #[test]
    fn stacked_brokers_ask_under_the_root_session_with_the_innermost_origin() {
        let root = Arc::new(Recording::default());
        let middle = create_subagent_interaction_broker(
            root.clone(),
            context("agent_mid", "sess_mid", "sess_root"),
        );
        let inner = create_subagent_interaction_broker(
            middle,
            context("agent_leaf", "sess_leaf", "sess_mid"),
        );
        let request = PermissionBrokerRequest {
            approval_mode: None,
            request_id: "perm_1".to_string(),
            session_id: "sess_leaf".to_string(),
            turn_id: Some("turn_leaf".to_string()),
            trace_id: "trace".to_string(),
            tool_call_id: "child_1".to_string(),
            tool_name: "Bash".to_string(),
            input: json!({"command": "touch x"}),
            mode: CollaborationMode::Build,
            rule_id: "mode.build.sideEffect".to_string(),
            reason: "Tool has side effects and requires approval".to_string(),
            risk_level: RiskLevel::Medium,
            side_effect_scope: None,
            suggested_permission_updates: None,
            options_policy: None,
            requested_at: 0,
            origin: None,
        };
        let answer = inner.request_permission(&request, &PermissionBrokerRequestOptions::default());
        assert!(answer.is_ok());
        let seen = root
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].session_id, "sess_root");
        let origin = seen[0].origin.as_ref().expect("an origin");
        assert_eq!(origin.agent_id, "agent_leaf");
        assert_eq!(origin.child_session_id, "sess_leaf");
        assert_eq!(origin.child_turn_id.as_deref(), Some("turn_leaf"));
        assert_eq!(origin.parent_session_id, "sess_mid");
    }
}
