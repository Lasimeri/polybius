//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/permission.port.ts`: the permission
//! broker port, the asynchronous permission boundary to the client.
//!
//! Differences from the TypeScript:
//! - `requestPermission` returns a promise that may carry a `registered` promise ("the request
//!   can now be answered"). The port is a blocking trait: `request_permission` blocks until the
//!   decision, and an implementation that registers asynchronously calls
//!   `PermissionBrokerRequestOptions::on_registered` once the request can be answered.
//! - `requestedAt` / `resolvedAt` (`Date`) are epoch milliseconds.
//! - The core tests a broker for two methods the port does not declare
//!   (`typeof broker.resolvePermission === "function"`, `typeof broker.listPendingRequests ===
//!   "function"`; runtime/helpers/permission-broker.ts, the manual broker of
//!   core/permission/broker.ts has both). They are the port's optional methods here, in the form
//!   the other ports use: [`PermissionBrokerOptionalMethod`], `implements` (default: none) and
//!   default bodies for an implementation without them (request R-T6-1).

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use super::session_port::{CollaborationMode, PortError, RiskLevel};
use super::shared::{InteractionRequestOrigin, SessionId, ToolCallId, TraceId, TurnId};
use crate::events::session_events::PermissionDecision;
use crate::model::index::ModelToolSideEffectScope;

/// What a permission rule does (`PermissionRuleBehavior`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionRuleBehavior {
    /// Allow without asking.
    #[serde(rename = "allow")]
    Allow,
    /// Deny.
    #[serde(rename = "deny")]
    Deny,
    /// Ask the user.
    #[serde(rename = "ask")]
    Ask,
}

/// Capability groups a permission can cover (`PermissionCapabilityGroup`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionCapabilityGroup {
    /// The official computer-use tools.
    #[serde(rename = "official_cua")]
    OfficialCua,
}

impl PermissionCapabilityGroup {
    /// The wire string of the group.
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionCapabilityGroup::OfficialCua => "official_cua",
        }
    }
}

/// One rule: a tool and an optional content pattern (`PermissionRuleValue`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRuleValue {
    /// The tool the rule applies to.
    pub tool_name: String,
    /// The content pattern (a command prefix, a path glob, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_content: Option<String>,
}

/// `scope` of a ruleset: only `"session"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionRulesetScope {
    /// Remembered for the current session only.
    #[serde(rename = "session")]
    Session,
}

/// The `version` of a ruleset: only `1` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PermissionRulesetVersion1;

impl Serialize for PermissionRulesetVersion1 {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(1)
    }
}

impl<'de> Deserialize<'de> for PermissionRulesetVersion1 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let version = f64::deserialize(deserializer)?;
        if version == 1.0 {
            Ok(PermissionRulesetVersion1)
        } else {
            Err(serde::de::Error::custom(format!(
                "unsupported permission ruleset version {version}"
            )))
        }
    }
}

/// A set of permission rules (`PermissionRuleset`). Unknown keys are kept (`[key: string]:
/// unknown`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRuleset {
    /// Remembered grants of group collaboration tasks apply only within the current session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<PermissionRulesetScope>,
    /// Always 1 when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<PermissionRulesetVersion1>,
    /// Allow rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<Vec<PermissionRuleValue>>,
    /// Deny rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deny: Option<Vec<PermissionRuleValue>>,
    /// Ask rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Vec<PermissionRuleValue>>,
    /// The collaboration mode the ruleset was saved with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CollaborationMode>,
    /// Every other key.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `type` of a permission update: only `"addRules"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionUpdateType {
    /// Add rules.
    #[serde(rename = "addRules")]
    AddRules,
}

/// A change to the ruleset (`PermissionUpdate`). The fields are in the order every construction
/// site of the original writes them (recorded in lanes/t23/event_mapper_probe.out, rows
/// `session-updates` and `options`), not in the interface's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionUpdate {
    /// The behaviour of the added rules.
    pub behavior: PermissionRuleBehavior,
    /// The rules.
    pub rules: Vec<PermissionRuleValue>,
    /// Always `addRules`.
    #[serde(rename = "type")]
    pub type_: PermissionUpdateType,
}

/// Where a deny reason came from (`PermissionBrokerReasonSource`). Like plan feedback, a
/// workflow Refine is a deny with a reason, and only a reason with one of these sources may be
/// promoted to a real user message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionBrokerReasonSource {
    /// Feedback on a plan approval.
    #[serde(rename = "plan_approval_feedback")]
    PlanApprovalFeedback,
    /// Feedback on a workflow refine.
    #[serde(rename = "workflow_refine_feedback")]
    WorkflowRefineFeedback,
}

/// Narrows the option set a permission ask may offer (`PermissionOptionsPolicy`).
/// `no-always-allow` drops the persistent project rule option: some tools carry different code
/// on every call (CreateWorkflow scripts), so "always allow" would permanently disable the gate
/// rather than remember a comparable decision. `session-always-allow` replaces the persistent
/// rule with a session-scoped one that lives only in the runtime's memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionOptionsPolicy {
    /// No "always allow" option.
    #[serde(rename = "no-always-allow")]
    NoAlwaysAllow,
    /// "Always allow" for this session only.
    #[serde(rename = "session-always-allow")]
    SessionAlwaysAllow,
}

/// The approval mode of a request: only `"user-once"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionApprovalMode {
    /// The user approves this one call.
    #[serde(rename = "user-once")]
    UserOnce,
}

/// One permission request (`PermissionBrokerRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionBrokerRequest {
    /// The approval mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_mode: Option<PermissionApprovalMode>,
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: SessionId,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    /// The trace.
    pub trace_id: TraceId,
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// The tool input.
    pub input: Value,
    /// The collaboration mode.
    pub mode: CollaborationMode,
    /// The rule that asked.
    pub rule_id: String,
    /// Why the tool asks.
    pub reason: String,
    /// The risk.
    pub risk_level: RiskLevel,
    /// What the call may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
    /// Rules the client may offer to remember.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_permission_updates: Option<Vec<PermissionUpdate>>,
    /// Narrows the offered options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_policy: Option<PermissionOptionsPolicy>,
    /// When the request was made (epoch ms; an ISO string in JSON).
    #[serde(with = "crate::events::session_events::iso_date")]
    pub requested_at: i64,
    /// The subagent that asked, when it was not the main agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<InteractionRequestOrigin>,
}

/// The broker's answer (`PermissionBrokerResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionBrokerResult {
    /// The decision.
    pub decision: PermissionDecision,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// V4 permission feedback keeps the provider-visible original text; only broker results
    /// carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_reason_formatting: Option<bool>,
    /// Where the reason came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_source: Option<PermissionBrokerReasonSource>,
    /// The input the user modified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_input: Option<Value>,
    /// Rules to persist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_updates: Option<Vec<PermissionUpdate>>,
    /// Session-scoped grants ("Always allow in this session"). Applied to the runtime's
    /// in-memory session ruleset only; never persisted with `permission_updates`. Synthesized by
    /// the broker on the answer side because the wire option schema is strict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_permission_updates: Option<Vec<PermissionUpdate>>,
    /// Fields the user changed in the confirmation window before approving, keyed by the tool's
    /// own input field names; `null` means "back to the field's default". Carried only on an
    /// allow and applied only by a tool that declares `applyInputAdjustments` (CreateWorkflow and
    /// AmendWorkflow: docs/dynamic-workflow/launch.md "Adjusting the settings in the window").
    /// Synthesized by the broker from the v4 answer's `content`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_adjustments: Option<Map<String, Value>>,
    /// When the request was answered (epoch ms; an ISO string in JSON).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::iso_date_opt"
    )]
    pub resolved_at: Option<i64>,
}

/// Claims the single winning answer of a request with side effects (`claimResponse`).
pub type ClaimResponse = Arc<dyn Fn() -> bool + Send + Sync>;

/// Called once the request can be answered (the `registered` promise of the TypeScript port).
pub type OnRegistered = Arc<dyn Fn() + Send + Sync>;

/// Options of one request (`PermissionBrokerRequestOptions`).
#[derive(Clone, Default)]
pub struct PermissionBrokerRequestOptions {
    /// An answer with commit side effects first obtains the single winner; on failure the user
    /// approval is kept and hooks no longer compete.
    pub claim_response: Option<ClaimResponse>,
    /// Stops waiting (`signal`).
    pub cancel: Option<CancelToken>,
    /// Gives up after this many milliseconds.
    pub timeout_ms: Option<i64>,
    /// Required when registration is asynchronous; absent means the call registers
    /// synchronously. It only says "answerable", it holds no authorization state.
    pub on_registered: Option<OnRegistered>,
}

impl fmt::Debug for PermissionBrokerRequestOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PermissionBrokerRequestOptions")
            .field("claim_response", &self.claim_response.is_some())
            .field(
                "cancelled",
                &self.cancel.as_ref().map(CancelToken::is_cancelled),
            )
            .field("timeout_ms", &self.timeout_ms)
            .field("on_registered", &self.on_registered.is_some())
            .finish()
    }
}

/// The optional methods of [`PermissionBrokerPort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionBrokerOptionalMethod {
    /// `resolvePermission(requestIdOrToolCallId, result)`.
    ResolvePermission,
    /// `listPendingRequests()`.
    ListPendingRequests,
}

/// The asynchronous permission boundary to the client (`PermissionBrokerPort`).
pub trait PermissionBrokerPort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: PermissionBrokerOptionalMethod) -> bool {
        let _ = method;
        false
    }

    /// Asks for a permission and blocks until it is answered, cancelled or timed out.
    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        options: &PermissionBrokerRequestOptions,
    ) -> Result<PermissionBrokerResult, PortError>;

    /// Optional. Answers the pending request with this request id (or, failing that, this tool
    /// call id); false when none is pending. Default (not provided): false.
    fn resolve_permission(
        &self,
        request_id_or_tool_call_id: &str,
        result: &PermissionBrokerResult,
    ) -> bool {
        let _ = (request_id_or_tool_call_id, result);
        false
    }

    /// Optional. The pending requests, in the order they were asked. Default (not provided):
    /// none.
    fn list_pending_requests(&self) -> Vec<PermissionBrokerRequest> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ruleset_keeps_unknown_keys_in_place_order() {
        let value = json!({
            "version": 1,
            "allow": [{"toolName": "Bash", "ruleContent": "git status"}],
            "mode": "build",
            "custom": {"a": 1}
        });
        let ruleset: PermissionRuleset = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(ruleset.extra.get("custom"), Some(&json!({"a": 1})));
        assert_eq!(serde_json::to_value(&ruleset).unwrap(), value);
        assert!(serde_json::from_value::<PermissionRuleset>(json!({"version": 2})).is_err());
    }

    /// The recorded form (lanes/t23/event_mapper_probe.out, row `session-updates`).
    #[test]
    fn permission_update_serializes_type_last() {
        let update = PermissionUpdate {
            behavior: PermissionRuleBehavior::Allow,
            rules: vec![PermissionRuleValue {
                tool_name: "CreateWorkflow".to_string(),
                rule_content: None,
            }],
            type_: PermissionUpdateType::AddRules,
        };
        assert_eq!(
            serde_json::to_string(&update).unwrap(),
            r#"{"behavior":"allow","rules":[{"toolName":"CreateWorkflow"}],"type":"addRules"}"#
        );
    }
}
