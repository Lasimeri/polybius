//! Port of `apps/zcode-cli/packages/core/src/subagent/interaction-origin.ts`: the origin a
//! subagent's permission request or question carries, so that the client knows which child
//! asks.

use zc_contracts::interfaces::shared::{
    InteractionRequestOrigin, SessionId, SubagentInteractionRequestOriginKind, TurnId,
};

/// `SubagentInteractionOriginContext`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubagentInteractionOriginContext {
    /// The child's agent id.
    pub agent_id: String,
    /// The child's profile name.
    pub agent_type: String,
    /// The child's session.
    pub child_session_id: SessionId,
    /// The Agent call's description.
    pub description: String,
    /// The parent's session.
    pub parent_session_id: SessionId,
    /// The parent's Agent call.
    pub parent_tool_call_id: Option<String>,
    /// The parent's turn.
    pub parent_turn_id: Option<TurnId>,
}

/// `buildSubagentInteractionOrigin`: empty optional ids are left out, as the original's spreads
/// leave out falsy values.
pub fn build_subagent_interaction_origin(
    context: &SubagentInteractionOriginContext,
    child_turn_id: Option<&str>,
) -> InteractionRequestOrigin {
    let present = |value: Option<&str>| value.filter(|id| !id.is_empty()).map(str::to_string);
    InteractionRequestOrigin {
        kind: SubagentInteractionRequestOriginKind::Subagent,
        agent_id: context.agent_id.clone(),
        agent_type: context.agent_type.clone(),
        child_session_id: context.child_session_id.clone(),
        child_turn_id: present(child_turn_id),
        description: Some(context.description.clone()),
        parent_session_id: context.parent_session_id.clone(),
        parent_tool_call_id: present(context.parent_tool_call_id.as_deref()),
        parent_turn_id: present(context.parent_turn_id.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origin_keeps_the_original_key_order() {
        let context = SubagentInteractionOriginContext {
            agent_id: "agent_a".to_string(),
            agent_type: "general-purpose".to_string(),
            child_session_id: "sess_subagent_agent_a".to_string(),
            description: "Make a file".to_string(),
            parent_session_id: "sess_p".to_string(),
            parent_tool_call_id: Some("call_agent".to_string()),
            parent_turn_id: Some("turn_p".to_string()),
        };
        // The key order of lanes/t3/agent_probe.ts `permission.origin`.
        assert_eq!(
            zc_json::stringify::to_string(
                &serde_json::to_value(build_subagent_interaction_origin(&context, Some("turn_c")))
                    .expect("serializes")
            ),
            r#"{"kind":"subagent","agentId":"agent_a","agentType":"general-purpose","childSessionId":"sess_subagent_agent_a","childTurnId":"turn_c","description":"Make a file","parentSessionId":"sess_p","parentToolCallId":"call_agent","parentTurnId":"turn_p"}"#
        );
        let bare = SubagentInteractionOriginContext {
            parent_tool_call_id: Some(String::new()),
            parent_turn_id: None,
            ..context
        };
        let origin = build_subagent_interaction_origin(&bare, None);
        assert_eq!(origin.child_turn_id, None);
        assert_eq!(origin.parent_tool_call_id, None);
        assert_eq!(origin.parent_turn_id, None);
    }
}
