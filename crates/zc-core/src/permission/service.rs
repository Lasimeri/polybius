//! Port of `apps/zcode-cli/packages/core/src/permission/service.ts`: the permission decision
//! for one tool call (allow, ask the user, deny), by collaboration mode, the tool's capability,
//! the project's rules, the session's rules and the configuration.
//!
//! Order of the rules, as in the TypeScript: the plan-mode transition tools; tools that need the
//! user's interaction; guarded mode's single-use confirmation of dangerous commands; tools that
//! always ask (only hard blocks and session rules beat them); yolo and guarded pass everything
//! else; auto mode is refused; the disallowed list; the project's deny, then ask rules; the
//! preapproved channel reply; plan mode's gate; the project's allow rules; preapproved WebFetch
//! hosts and workflow drafts; the allowed list; edit mode; build mode.
//!
//! Difference: the session rules sit behind a mutex (the service is shared by the turns of a
//! session); a capability is the merged object the executor resolves
//! (`resolveRuntimePermissionCapability`), deserializable from its JSON.

use std::collections::HashSet;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_contracts::interfaces::permission_port::{
    PermissionApprovalMode, PermissionCapabilityGroup, PermissionOptionsPolicy,
    PermissionRuleBehavior, PermissionRuleValue, PermissionRuleset, PermissionUpdate,
};
use zc_contracts::interfaces::session_port::{CollaborationMode, RiskLevel};
use zc_contracts::tools::amend_workflow::{
    AMEND_WORKFLOW_TOOL_NAME, is_amend_workflow_owned_predecessor,
};
use zc_contracts::tools::contract::ToolSideEffectScope;
use zc_contracts::tools::fill_workflow_hole::{
    FILL_WORKFLOW_HOLE_TOOL_NAME, is_fill_workflow_hole_owned_run,
};
use zc_shared::zcode_protocol_legacy_types::OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME;

use crate::permission::plan_mode_policy::{
    PlanModeTransitionBehavior, PlanModeTransitionContext, resolve_plan_mode_transition_permission,
};
use crate::permission::rule_matching::{web_fetch_rule_subjects, wildcard_to_reg_exp};
use crate::permission::workflow_draft_path::is_preapproved_workflow_draft_write;
use crate::tool::executor::permission_rules::apply_permission_updates;
use crate::tool::types::ToolPermissionRulePolicy;
use crate::tool::webfetch_preapproved::is_web_fetch_preapproved_url;

/// The rule id of a preapproved workflow draft write.
const WORKFLOW_DRAFT_PREAPPROVED_RULE_ID: &str = "tool.workflowDraft.preapproved";

/// What a decision is about (`PermissionContext`).
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionContext {
    /// The tool.
    pub tool_name: String,
    /// The call's input.
    pub input: Value,
    /// The tool's declared risk.
    pub risk_level: RiskLevel,
    /// The session's collaboration mode.
    pub mode: CollaborationMode,
    /// Plan mode on top of the mode (`None`: on exactly when the mode is `plan`).
    pub plan_enabled: Option<bool>,
    /// The mode before plan mode.
    pub pre_plan_mode: Option<CollaborationMode>,
    /// The session's working directory (only workflow drafts look at it).
    pub working_directory: Option<String>,
}

/// The `permission` part of a capability: the tool's permission spec merged with the runtime's
/// (every field optional, as the executor spreads them).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionCapabilitySpec {
    /// The permission name (`edit`, `bash`, `mcp`, `channel.reply`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    /// Ask in every mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_ask: Option<bool>,
    /// What the call may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ToolSideEffectScope>,
    /// The risk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_level: Option<RiskLevel>,
    /// Ask by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_approval: Option<bool>,
}

/// What the tool says about a call (`PermissionToolCapability`): its metadata, the runtime's
/// reading of the input, and the permission spec.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionToolCapability {
    /// The guarded-mode rule that matched a dangerous command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_approval_rule: Option<String>,
    /// Allowed in plan mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_in_plan_mode: Option<bool>,
    /// Ask in every mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_ask: Option<bool>,
    /// Read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Destructive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Needs the user's interaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_user_interaction: Option<bool>,
    /// What the call may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ToolSideEffectScope>,
    /// The risk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_level: Option<RiskLevel>,
    /// Ask by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_approval: Option<bool>,
    /// The verified capability group (official Computer Use).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_capability_group: Option<PermissionCapabilityGroup>,
    /// The permission spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<PermissionCapabilitySpec>,
}

/// `"allow" | "ask" | "deny"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionBehavior {
    /// Allow.
    #[serde(rename = "allow")]
    Allow,
    /// Ask the user.
    #[serde(rename = "ask")]
    Ask,
    /// Deny.
    #[serde(rename = "deny")]
    Deny,
}

/// A decision (`PermissionDecisionResult`), its fields in the order the TypeScript builds them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDecisionResult {
    /// Allow, ask or deny.
    pub decision: PermissionBehavior,
    /// `decision == allow`.
    pub allowed: bool,
    /// `decision == ask`.
    pub escalated: bool,
    /// The mode decided in.
    pub mode: CollaborationMode,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The resolved risk.
    pub risk_level: RiskLevel,
    /// The rule that decided.
    pub rule_id: String,
    /// The resolved scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ToolSideEffectScope>,
    /// The ask comes from the tool's own `alwaysAsk`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_ask: Option<bool>,
    /// `user-once`: a single-use confirmation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_mode: Option<PermissionApprovalMode>,
    /// The options the ask may offer, overriding the tool's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_policy: Option<PermissionOptionsPolicy>,
    /// An input the decision replaced (no rule of the service sets it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_input: Option<Value>,
}

/// The configuration (`PermissionConfig`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionConfig {
    /// Tools allowed without asking.
    pub allowed_tools: HashSet<String>,
    /// Tools always denied.
    pub disallowed_tools: HashSet<String>,
    /// High-risk tools run without asking in build mode.
    pub auto_approve_high_risk: bool,
    /// Medium-risk tools run in auto mode (auto mode is not implemented).
    pub allow_medium_risk_in_auto_mode: bool,
}

/// `defaultPermissionConfig`.
pub fn default_permission_config() -> PermissionConfig {
    PermissionConfig::default()
}

/// The capability with every default filled in (`ResolvedPermissionCapability`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedPermissionCapability {
    allowed_in_plan_mode: bool,
    always_ask: bool,
    read_only: bool,
    destructive: bool,
    requires_user_interaction: bool,
    side_effect_scope: ToolSideEffectScope,
    risk_level: RiskLevel,
    needs_approval: bool,
    permission_capability_group: Option<PermissionCapabilityGroup>,
    permission_name: Option<String>,
}

/// The permission service of a session.
#[derive(Debug)]
pub struct PermissionService {
    config: PermissionConfig,
    /// The session's allow rules ("Always allow in this session"): one service is one session,
    /// so they end with it. Only the always-ask gate reads them.
    session_rules: Mutex<PermissionRuleset>,
}

impl Default for PermissionService {
    fn default() -> PermissionService {
        PermissionService::new(default_permission_config())
    }
}

impl PermissionService {
    /// A service with `config`.
    pub fn new(config: PermissionConfig) -> PermissionService {
        PermissionService {
            config,
            session_rules: Mutex::new(PermissionRuleset {
                version: Some(zc_contracts::interfaces::permission_port::PermissionRulesetVersion1),
                ..PermissionRuleset::default()
            }),
        }
    }

    /// Remembers session-scoped grants.
    pub fn grant_session_permission(&self, updates: &[PermissionUpdate]) {
        let mut rules = self
            .session_rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *rules = apply_permission_updates(&rules, updates);
    }

    /// The decision for one call.
    pub fn check_permission(
        &self,
        context: &PermissionContext,
        tool_capability: Option<&PermissionToolCapability>,
        project_rules: Option<&PermissionRuleset>,
        rule_policy: Option<&dyn ToolPermissionRulePolicy>,
    ) -> PermissionDecisionResult {
        let capability = self.resolve_capability(context, tool_capability);
        let tool_name = context.tool_name.as_str();
        if let Some(transition) =
            resolve_plan_mode_transition_permission(&PlanModeTransitionContext {
                tool_name,
                mode: context.mode,
                plan_enabled: context.plan_enabled,
                pre_plan_mode: context.pre_plan_mode,
            })
        {
            let behavior = match transition.behavior {
                PlanModeTransitionBehavior::Allow => PermissionBehavior::Allow,
                PlanModeTransitionBehavior::Deny => PermissionBehavior::Deny,
            };
            return result(
                behavior,
                context,
                &capability,
                &transition.rule_id,
                Some(&transition.reason),
            );
        }

        if capability.requires_user_interaction {
            if self.config.disallowed_tools.contains(tool_name) {
                return deny(
                    context,
                    &capability,
                    "rule.disallowedTools",
                    &format!("Tool {tool_name} is explicitly disallowed"),
                );
            }
            return ask(
                context,
                &capability,
                "tool.userInteraction",
                &format!("Tool {tool_name} requires user interaction"),
            );
        }

        // Plan mode wins over guarded mode's yolo base policy: an approval cannot lift plan
        // mode's limits.
        let plan_enabled = context
            .plan_enabled
            .unwrap_or(context.mode == CollaborationMode::Plan);
        let user_approval_rule = tool_capability.and_then(|c| c.user_approval_rule.as_deref());
        if !plan_enabled
            && context.mode == CollaborationMode::Guarded
            && let Some(rule) = user_approval_rule
        {
            return guarded_single_use_ask(context, &capability, rule);
        }

        // A tool's own confirmation stage is not skipped by guarded mode's yolo base policy.
        if capability.always_ask {
            return self.check_always_ask(context, &capability, project_rules, rule_policy);
        }

        if matches!(
            context.mode,
            CollaborationMode::Yolo | CollaborationMode::Guarded
        ) && !plan_enabled
        {
            return allow(
                context,
                &capability,
                "mode.yolo",
                "Yolo mode bypasses permission prompts",
            );
        }

        if context.mode == CollaborationMode::Auto {
            return deny(
                context,
                &capability,
                "mode.auto.unimplemented",
                "Auto mode is reserved but not implemented yet",
            );
        }

        if self.config.disallowed_tools.contains(tool_name) {
            return deny(
                context,
                &capability,
                "rule.disallowedTools",
                &format!("Tool {tool_name} is explicitly disallowed"),
            );
        }

        if self.matches_project_rules(
            project_rules,
            PermissionRuleBehavior::Deny,
            context,
            &capability,
            rule_policy,
        ) {
            return deny(
                context,
                &capability,
                "rule.project.deny",
                &format!("Tool {tool_name} is denied by project permission rules"),
            );
        }

        if self.matches_project_rules(
            project_rules,
            PermissionRuleBehavior::Ask,
            context,
            &capability,
            rule_policy,
        ) {
            return ask(
                context,
                &capability,
                "rule.project.ask",
                &format!("Tool {tool_name} requires approval by project permission rules"),
            );
        }

        // The host checks the reply's audience again; a network side effect must not prompt for
        // this approval-free contract. After explicit deny / ask, and only for the built-in tool
        // with exactly this capability.
        if tool_name == "ReplyToChannel"
            && capability.permission_name.as_deref() == Some("channel.reply")
            && capability.side_effect_scope == ToolSideEffectScope::Network
            && capability.risk_level == RiskLevel::Medium
            && !capability.destructive
            && !capability.needs_approval
        {
            return allow(
                context,
                &capability,
                "tool.channelReply.preapproved",
                "The originating bot conversation is already authorized",
            );
        }

        if plan_enabled {
            let plan_decision = self.check_plan_mode(context, &capability);
            if let Some(decision) = &plan_decision
                && decision.decision == PermissionBehavior::Deny
            {
                return decision.clone();
            }
            // Plan mode on top of guarded: the single-use confirmation skipped above is made here,
            // after the gate let the tool through; the gate's denial still comes first.
            if context.mode == CollaborationMode::Guarded
                && let Some(rule) = user_approval_rule
            {
                return guarded_single_use_ask(context, &capability, rule);
            }
            if let Some(decision) = plan_decision {
                return decision;
            }
            // The gate let the tool through: decide by the mode underneath (yolo and guarded were
            // skipped above because plan mode was on).
            if matches!(
                context.mode,
                CollaborationMode::Yolo | CollaborationMode::Guarded
            ) {
                return allow(
                    context,
                    &capability,
                    "mode.yolo",
                    "Yolo mode bypasses permission prompts",
                );
            }
        }

        if self.matches_project_rules(
            project_rules,
            PermissionRuleBehavior::Allow,
            context,
            &capability,
            rule_policy,
        ) {
            return allow(
                context,
                &capability,
                "rule.project.allow",
                &format!("Tool {tool_name} is allowed by project permission rules"),
            );
        }

        if is_preapproved_web_fetch_request(context) {
            return allow(
                context,
                &capability,
                "tool.webfetch.preapproved",
                "WebFetch URL is preapproved",
            );
        }

        // Workflow drafts: after plan mode (plan mode still stops every write, drafts included)
        // and after the project's deny and ask rules.
        if is_preapproved_workflow_draft_write(
            tool_name,
            &context.input,
            context.working_directory.as_deref(),
        ) {
            return allow(
                context,
                &capability,
                WORKFLOW_DRAFT_PREAPPROVED_RULE_ID,
                "Workflow draft file is preapproved",
            );
        }

        if self.config.allowed_tools.contains(tool_name) {
            return allow(
                context,
                &capability,
                "rule.allowedTools",
                &format!("Tool {tool_name} is explicitly allowed"),
            );
        }

        if context.mode == CollaborationMode::Edit {
            return self.check_edit_mode(context, &capability);
        }
        self.check_build_mode(context, &capability)
    }

    fn matches_project_rules(
        &self,
        ruleset: Option<&PermissionRuleset>,
        behavior: PermissionRuleBehavior,
        context: &PermissionContext,
        capability: &ResolvedPermissionCapability,
        rule_policy: Option<&dyn ToolPermissionRulePolicy>,
    ) -> bool {
        let Some(ruleset) = ruleset else {
            return false;
        };
        let rules = match behavior {
            PermissionRuleBehavior::Allow => &ruleset.allow,
            PermissionRuleBehavior::Deny => &ruleset.deny,
            PermissionRuleBehavior::Ask => &ruleset.ask,
        };
        let Some(rules) = rules else {
            return false;
        };
        let tool_rules: Vec<PermissionRuleValue> = rules
            .iter()
            .filter(|rule| matches_rule_scope(rule, &context.tool_name, capability))
            .cloned()
            .collect();
        if tool_rules.is_empty() {
            return false;
        }
        if let Some(policy) = rule_policy {
            return policy.evaluate_rules(behavior, &tool_rules);
        }
        tool_rules
            .iter()
            .any(|rule| matches_rule(rule, context, capability))
    }

    /// The decision for a tool that declares `alwaysAsk`: it beats every allowing branch (yolo,
    /// plan mode's read-only pass) but not the hard blocks (auto mode, the disallowed list, the
    /// project's deny rules); a session rule or an owned workflow amendment lets it through.
    fn check_always_ask(
        &self,
        context: &PermissionContext,
        capability: &ResolvedPermissionCapability,
        project_rules: Option<&PermissionRuleset>,
        rule_policy: Option<&dyn ToolPermissionRulePolicy>,
    ) -> PermissionDecisionResult {
        let tool_name = context.tool_name.as_str();
        if context.mode == CollaborationMode::Auto {
            return deny(
                context,
                capability,
                "mode.auto.unimplemented",
                "Auto mode is reserved but not implemented yet",
            );
        }
        if self.config.disallowed_tools.contains(tool_name) {
            return deny(
                context,
                capability,
                "rule.disallowedTools",
                &format!("Tool {tool_name} is explicitly disallowed"),
            );
        }
        if self.matches_project_rules(
            project_rules,
            PermissionRuleBehavior::Deny,
            context,
            capability,
            rule_policy,
        ) {
            return deny(
                context,
                capability,
                "rule.project.deny",
                &format!("Tool {tool_name} is denied by project permission rules"),
            );
        }
        let session_rules = self
            .session_rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if self.matches_project_rules(
            Some(&session_rules),
            PermissionRuleBehavior::Allow,
            context,
            capability,
            rule_policy,
        ) {
            return allow(
                context,
                capability,
                "rule.session.allow",
                &format!("Tool {tool_name} was allowed for this session"),
            );
        }
        if is_owned_workflow_amend(context) {
            return allow(
                context,
                capability,
                "rule.session.workflowOwner",
                &format!("Tool {tool_name} amends a run this session started"),
            );
        }
        ask(
            context,
            capability,
            "tool.alwaysAsk",
            &format!("Tool {tool_name} always requires explicit approval"),
        )
    }

    /// Plan mode's gate: it only narrows the mode underneath. `None` lets the call through to
    /// the mode's own decision.
    fn check_plan_mode(
        &self,
        context: &PermissionContext,
        capability: &ResolvedPermissionCapability,
    ) -> Option<PermissionDecisionResult> {
        if capability.read_only && !capability.destructive && !capability.needs_approval {
            return Some(allow(
                context,
                capability,
                "mode.plan.readOnly",
                "Plan mode allows read-only tool execution",
            ));
        }
        // Read-only tools that need approval (WebFetch, read-only MCP tools) pass the gate and
        // are decided by the mode underneath.
        if capability.read_only && !capability.destructive {
            return None;
        }
        if capability.permission_name.as_deref() == Some("mcp") && !capability.destructive {
            if matches!(
                context.mode,
                CollaborationMode::Yolo | CollaborationMode::Guarded
            ) {
                return None;
            }
            // The ask comes before the allow rules; a remembered rule would not apply in plan
            // mode, so no "always allow" is offered.
            let mut decision = ask(
                context,
                capability,
                "mode.plan.mcp",
                "Plan mode requires approval for MCP tools that are not read-only",
            );
            decision.options_policy = Some(PermissionOptionsPolicy::NoAlwaysAllow);
            return Some(decision);
        }
        if capability.allowed_in_plan_mode
            && capability.side_effect_scope == ToolSideEffectScope::Session
            && !capability.destructive
            && !capability.needs_approval
        {
            return Some(allow(
                context,
                capability,
                "mode.plan.explicitSessionCapability",
                "Plan mode allows this explicit non-destructive session control action",
            ));
        }
        Some(deny(
            context,
            capability,
            "mode.plan.nonReadOnly",
            "Plan mode only allows read-only, non-destructive tools",
        ))
    }

    fn check_build_mode(
        &self,
        context: &PermissionContext,
        capability: &ResolvedPermissionCapability,
    ) -> PermissionDecisionResult {
        if capability.read_only && !capability.destructive && !capability.needs_approval {
            return allow(
                context,
                capability,
                "mode.build.readOnly",
                "Build mode allows read-only tools",
            );
        }
        if capability.risk_level == RiskLevel::Critical {
            return ask(
                context,
                capability,
                "mode.build.criticalRisk",
                "Critical risk tools require explicit approval",
            );
        }
        if capability.risk_level == RiskLevel::High && !self.config.auto_approve_high_risk {
            return ask(
                context,
                capability,
                "mode.build.highRisk",
                "High risk tools require explicit approval",
            );
        }
        if capability.side_effect_scope == ToolSideEffectScope::Session
            && capability.risk_level == RiskLevel::Low
            && !capability.destructive
            && !capability.needs_approval
        {
            return allow(
                context,
                capability,
                "mode.build.sessionState",
                "Build mode allows low-risk session-local state updates",
            );
        }
        if capability.needs_approval
            || capability.destructive
            || capability.side_effect_scope != ToolSideEffectScope::None
        {
            return ask(
                context,
                capability,
                "mode.build.sideEffect",
                "Tool has side effects and requires approval",
            );
        }
        allow(
            context,
            capability,
            "mode.build.lowRisk",
            "Build mode allows low-risk tool execution",
        )
    }

    fn check_edit_mode(
        &self,
        context: &PermissionContext,
        capability: &ResolvedPermissionCapability,
    ) -> PermissionDecisionResult {
        if capability.permission_name.as_deref() == Some("edit")
            && capability.side_effect_scope == ToolSideEffectScope::Workspace
        {
            return allow(
                context,
                capability,
                "mode.edit.fileEdit",
                "Edit mode allows file edit tools",
            );
        }
        self.check_build_mode(context, capability)
    }

    /// True when the decision for the call is "ask".
    pub fn requires_approval(
        &self,
        context: &PermissionContext,
        tool_capability: Option<&PermissionToolCapability>,
    ) -> bool {
        self.check_permission(context, tool_capability, None, None)
            .decision
            == PermissionBehavior::Ask
    }

    /// The risk of a tool: its declared risk, else by name (read tools low, write tools and
    /// Bash medium, the rest medium).
    pub fn get_risk_level(
        &self,
        tool_name: &str,
        tool_capability: Option<&PermissionToolCapability>,
    ) -> RiskLevel {
        if let Some(risk) = tool_capability.and_then(|capability| capability.risk_level) {
            return risk;
        }
        if is_read_only_tool(tool_name) {
            return RiskLevel::Low;
        }
        if is_write_tool(tool_name) {
            return RiskLevel::Medium;
        }
        if is_destructive_tool(tool_name) {
            return RiskLevel::High;
        }
        RiskLevel::Medium
    }

    fn resolve_capability(
        &self,
        context: &PermissionContext,
        tool_capability: Option<&PermissionToolCapability>,
    ) -> ResolvedPermissionCapability {
        let permission = tool_capability.and_then(|capability| capability.permission.as_ref());
        let read_only_by_name = is_read_only_tool(&context.tool_name);
        let declared_scope = permission
            .and_then(|spec| spec.side_effect_scope)
            .or_else(|| tool_capability.and_then(|capability| capability.side_effect_scope));
        ResolvedPermissionCapability {
            allowed_in_plan_mode: tool_capability
                .and_then(|capability| capability.allowed_in_plan_mode)
                .unwrap_or(false),
            always_ask: permission
                .and_then(|spec| spec.always_ask)
                .or_else(|| tool_capability.and_then(|capability| capability.always_ask))
                .unwrap_or(false),
            read_only: tool_capability
                .and_then(|capability| capability.read_only)
                .unwrap_or(read_only_by_name),
            destructive: tool_capability
                .and_then(|capability| capability.destructive)
                .unwrap_or_else(|| is_destructive_tool(&context.tool_name)),
            requires_user_interaction: tool_capability
                .and_then(|capability| capability.requires_user_interaction)
                .unwrap_or(declared_scope == Some(ToolSideEffectScope::UserInteraction)),
            side_effect_scope: declared_scope.unwrap_or(if read_only_by_name {
                ToolSideEffectScope::None
            } else {
                ToolSideEffectScope::Workspace
            }),
            risk_level: permission
                .and_then(|spec| spec.risk_level)
                .unwrap_or_else(|| self.get_risk_level(&context.tool_name, tool_capability)),
            needs_approval: permission
                .and_then(|spec| spec.needs_approval)
                .or_else(|| tool_capability.and_then(|capability| capability.needs_approval))
                .unwrap_or(!read_only_by_name),
            permission_capability_group: tool_capability
                .and_then(|capability| capability.permission_capability_group),
            permission_name: permission.and_then(|spec| spec.permission.clone()),
        }
    }
}

fn is_read_only_tool(name: &str) -> bool {
    [
        "Read",
        "Glob",
        "Grep",
        "WebSearch",
        "WebFetch",
        "TodoRead",
        "TodoWrite",
        "AskUserQuestion",
        "Agent",
        "Task",
        "Skill",
    ]
    .contains(&name)
}

fn is_write_tool(name: &str) -> bool {
    ["Write", "Edit", "ApplyPatch", "Bash"].contains(&name)
}

fn is_destructive_tool(name: &str) -> bool {
    name == "Bash"
}

fn matches_rule_tool_name(rule_tool_name: &str, context_tool_name: &str) -> bool {
    rule_tool_name == context_tool_name
        || (context_tool_name == "Write" && rule_tool_name == "Edit")
}

fn matches_rule_scope(
    rule: &PermissionRuleValue,
    context_tool_name: &str,
    capability: &ResolvedPermissionCapability,
) -> bool {
    if rule.tool_name == OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME {
        // The reserved key matches only a tool entry that carries the host-verified official
        // Computer Use capability: a third-party tool of the same name cannot claim it.
        return capability.permission_capability_group
            == Some(PermissionCapabilityGroup::OfficialCua);
    }
    matches_rule_tool_name(&rule.tool_name, context_tool_name)
}

fn matches_rule(
    rule: &PermissionRuleValue,
    context: &PermissionContext,
    capability: &ResolvedPermissionCapability,
) -> bool {
    if !matches_rule_scope(rule, &context.tool_name, capability) {
        return false;
    }
    let Some(rule_content) = &rule.rule_content else {
        return true;
    };
    // `if (!rule.ruleContent) return true`: an empty content matches like none.
    if rule_content.is_empty() {
        return true;
    }
    let subjects = rule_subjects(&context.input, &context.tool_name);
    subjects
        .iter()
        .any(|subject| matches_rule_content(subject, rule_content))
}

fn rule_subjects(input: &Value, tool_name: &str) -> Vec<String> {
    match input {
        Value::String(text) => vec![text.clone()],
        Value::Object(record) => {
            if tool_name == "WebFetch"
                && let Some(Value::String(url)) = record.get("url")
            {
                return web_fetch_rule_subjects(url);
            }
            [
                "command",
                "url",
                "file_path",
                "path",
                "pattern",
                "patch_text",
            ]
            .iter()
            .find_map(|key| match record.get(*key) {
                Some(Value::String(value)) => Some(vec![value.clone()]),
                _ => None,
            })
            .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn is_preapproved_web_fetch_request(context: &PermissionContext) -> bool {
    if context.tool_name != "WebFetch" {
        return false;
    }
    match context.input.get("url") {
        Some(Value::String(url)) => is_web_fetch_preapproved_url(url),
        _ => false,
    }
}

fn matches_rule_content(subject: &str, rule_content: &str) -> bool {
    if let Some(prefix) = rule_content.strip_suffix(":*") {
        return subject == prefix
            || subject.starts_with(&format!("{prefix} "))
            || subject.starts_with(&format!("{prefix}\t"));
    }
    if rule_content.contains('*') {
        return wildcard_to_reg_exp(rule_content).is_some_and(|pattern| pattern.is_match(subject));
    }
    subject == rule_content
}

/// An AmendWorkflow of a run this session started and the user did not stop (or a
/// FillWorkflowHole of such a run), by the facts the input carries.
fn is_owned_workflow_amend(context: &PermissionContext) -> bool {
    let Some(input) = context.input.as_object() else {
        return false;
    };
    if context.tool_name == AMEND_WORKFLOW_TOOL_NAME {
        return is_amend_workflow_owned_predecessor(input.get("predecessor"));
    }
    if context.tool_name == FILL_WORKFLOW_HOLE_TOOL_NAME {
        return is_fill_workflow_hole_owned_run(input.get("hole"));
    }
    false
}

/// Guarded mode's single-use confirmation of a dangerous command: no "always allow".
fn guarded_single_use_ask(
    context: &PermissionContext,
    capability: &ResolvedPermissionCapability,
    rule_id: &str,
) -> PermissionDecisionResult {
    let mut decision = ask(
        context,
        capability,
        rule_id,
        "Dangerous command requires your approval for this execution",
    );
    decision.approval_mode = Some(PermissionApprovalMode::UserOnce);
    decision
}

fn allow(
    context: &PermissionContext,
    capability: &ResolvedPermissionCapability,
    rule_id: &str,
    reason: &str,
) -> PermissionDecisionResult {
    result(
        PermissionBehavior::Allow,
        context,
        capability,
        rule_id,
        Some(reason),
    )
}

fn ask(
    context: &PermissionContext,
    capability: &ResolvedPermissionCapability,
    rule_id: &str,
    reason: &str,
) -> PermissionDecisionResult {
    result(
        PermissionBehavior::Ask,
        context,
        capability,
        rule_id,
        Some(reason),
    )
}

fn deny(
    context: &PermissionContext,
    capability: &ResolvedPermissionCapability,
    rule_id: &str,
    reason: &str,
) -> PermissionDecisionResult {
    result(
        PermissionBehavior::Deny,
        context,
        capability,
        rule_id,
        Some(reason),
    )
}

fn result(
    decision: PermissionBehavior,
    context: &PermissionContext,
    capability: &ResolvedPermissionCapability,
    rule_id: &str,
    reason: Option<&str>,
) -> PermissionDecisionResult {
    PermissionDecisionResult {
        decision,
        allowed: decision == PermissionBehavior::Allow,
        escalated: decision == PermissionBehavior::Ask,
        mode: context.mode,
        reason: reason.map(str::to_string),
        risk_level: capability.risk_level,
        rule_id: rule_id.to_string(),
        side_effect_scope: Some(capability.side_effect_scope),
        always_ask: capability.always_ask.then_some(true),
        approval_mode: None,
        options_policy: None,
        modified_input: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(tool: &str, risk: &str, input: &str, variant: &str) -> PermissionContext {
        let (mode, plan_enabled, pre_plan) = match variant {
            "build+plan" => ("build", Some(true), Some("build")),
            "yolo+plan" => ("yolo", Some(true), Some("yolo")),
            "guarded+plan" => ("guarded", Some(true), Some("guarded")),
            "plan-noplan" => ("plan", Some(false), None),
            other => (other, None, None),
        };
        let mode_of = |text: &str| -> CollaborationMode {
            serde_json::from_value(Value::String(text.to_string())).expect("a mode")
        };
        PermissionContext {
            tool_name: tool.to_string(),
            input: serde_json::from_str(input).expect("JSON input"),
            risk_level: serde_json::from_value(Value::String(risk.to_string())).expect("a risk"),
            mode: mode_of(mode),
            plan_enabled,
            pre_plan_mode: pre_plan.map(mode_of),
            working_directory: Some("/w".to_string()),
        }
    }

    fn word<T: Serialize>(value: T) -> String {
        serde_json::to_value(value)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default()
    }

    /// `decision ruleId risk scope [always] [user-once] [no-always-allow]`.
    fn summary(decision: &PermissionDecisionResult) -> String {
        let mut parts = vec![
            word(decision.decision),
            decision.rule_id.clone(),
            word(decision.risk_level),
            decision.side_effect_scope.map(word).unwrap_or_default(),
        ];
        if decision.always_ask == Some(true) {
            parts.push("always".to_string());
        }
        if let Some(mode) = decision.approval_mode {
            parts.push(word(mode));
        }
        if let Some(policy) = decision.options_policy {
            parts.push(word(policy));
        }
        parts.join(" ")
    }

    /// Every decision below was printed by the original PermissionService for the capability the
    /// executor resolves for each tool (lanes/t3/permission_service_table.ts generated this
    /// table; lanes/t3/permission_probe.ts prints the same rows in full).
    #[test]
    fn every_mode_decides_as_the_original() {
        // Variants, in order: build, edit, plan, yolo, guarded, auto, build+plan, yolo+plan,
        // guarded+plan, plan-noplan.
        let variants = [
            "build",
            "edit",
            "plan",
            "yolo",
            "guarded",
            "auto",
            "build+plan",
            "yolo+plan",
            "guarded+plan",
            "plan-noplan",
        ];
        let cases: &[(&str, &str, &str, &str, &str)] = &[
            (
                "Read",
                "low",
                r#"{"file_path":"/w/a.txt"}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":false,"permission":{"permission":"read","sideEffectScope":"none","riskLevel":"low","needsApproval":false}}"#,
                "allow mode.build.readOnly low none;allow mode.build.readOnly low none;allow mode.plan.readOnly low none;allow mode.yolo low none;allow mode.yolo low none;deny mode.auto.unimplemented low none;allow mode.plan.readOnly low none;allow mode.plan.readOnly low none;allow mode.plan.readOnly low none;allow mode.build.readOnly low none",
            ),
            (
                "Write",
                "medium",
                r#"{"file_path":"/w/a.txt","content":"x"}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true,"permission":{"permission":"edit","sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true}}"#,
                "ask mode.build.sideEffect medium workspace;allow mode.edit.fileEdit medium workspace;deny mode.plan.nonReadOnly medium workspace;allow mode.yolo medium workspace;allow mode.yolo medium workspace;deny mode.auto.unimplemented medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;ask mode.build.sideEffect medium workspace",
            ),
            (
                "Edit",
                "medium",
                r#"{"file_path":"/w/a.txt","old_string":"x","new_string":"y"}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true,"permission":{"permission":"edit","sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true}}"#,
                "ask mode.build.sideEffect medium workspace;allow mode.edit.fileEdit medium workspace;deny mode.plan.nonReadOnly medium workspace;allow mode.yolo medium workspace;allow mode.yolo medium workspace;deny mode.auto.unimplemented medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;ask mode.build.sideEffect medium workspace",
            ),
            (
                "Write",
                "medium",
                r#"{"file_path":".zcode/workflow-drafts/d.js","content":"x"}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true,"permission":{"permission":"edit","sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true}}"#,
                "allow tool.workflowDraft.preapproved medium workspace;allow tool.workflowDraft.preapproved medium workspace;deny mode.plan.nonReadOnly medium workspace;allow mode.yolo medium workspace;allow mode.yolo medium workspace;deny mode.auto.unimplemented medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;allow tool.workflowDraft.preapproved medium workspace",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"make test"}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"system","riskLevel":"high","needsApproval":true,"permission":{"permission":"bash","sideEffectScope":"system","riskLevel":"high","needsApproval":true}}"#,
                "ask mode.build.highRisk high system;ask mode.build.highRisk high system;deny mode.plan.nonReadOnly high system;allow mode.yolo high system;allow mode.yolo high system;deny mode.auto.unimplemented high system;deny mode.plan.nonReadOnly high system;deny mode.plan.nonReadOnly high system;deny mode.plan.nonReadOnly high system;ask mode.build.highRisk high system",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"ls -la"}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":false,"permission":{"permission":"bash","sideEffectScope":"none","riskLevel":"low","needsApproval":false}}"#,
                "allow mode.build.readOnly low none;allow mode.build.readOnly low none;allow mode.plan.readOnly low none;allow mode.yolo low none;allow mode.yolo low none;deny mode.auto.unimplemented low none;allow mode.plan.readOnly low none;allow mode.plan.readOnly low none;allow mode.plan.readOnly low none;allow mode.build.readOnly low none",
            ),
            (
                "TodoWrite",
                "low",
                r#"{"todos":[]}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"session","riskLevel":"low","needsApproval":false,"permission":{"permission":"todo.write","sideEffectScope":"session","riskLevel":"low","needsApproval":false}}"#,
                "allow mode.build.readOnly low session;allow mode.build.readOnly low session;allow mode.plan.readOnly low session;allow mode.yolo low session;allow mode.yolo low session;deny mode.auto.unimplemented low session;allow mode.plan.readOnly low session;allow mode.plan.readOnly low session;allow mode.plan.readOnly low session;allow mode.build.readOnly low session",
            ),
            (
                "TodoRead",
                "low",
                r#"{}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":false,"permission":{"permission":"todo.read","sideEffectScope":"none","riskLevel":"low","needsApproval":false}}"#,
                "allow mode.build.readOnly low none;allow mode.build.readOnly low none;allow mode.plan.readOnly low none;allow mode.yolo low none;allow mode.yolo low none;deny mode.auto.unimplemented low none;allow mode.plan.readOnly low none;allow mode.plan.readOnly low none;allow mode.plan.readOnly low none;allow mode.build.readOnly low none",
            ),
            (
                "AskUserQuestion",
                "low",
                r#"{"questions":[]}"#,
                r#"{"readOnly":true,"destructive":false,"requiresUserInteraction":true,"sideEffectScope":"userInteraction","riskLevel":"low","needsApproval":true,"permission":{"permission":"userInteraction.askQuestion","sideEffectScope":"userInteraction","riskLevel":"low","needsApproval":true}}"#,
                "ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction;ask tool.userInteraction low userInteraction",
            ),
            (
                "EnterPlanMode",
                "low",
                r#"{}"#,
                r#"{"readOnly":false,"destructive":false,"requiresUserInteraction":false,"sideEffectScope":"session","riskLevel":"low","needsApproval":false,"permission":{"permission":"plan.enter","sideEffectScope":"session","riskLevel":"low","needsApproval":false}}"#,
                "allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session;allow tool.plan.enter low session",
            ),
            (
                "ExitPlanMode",
                "low",
                r#"{"plan":"p"}"#,
                r#"{"readOnly":false,"destructive":false,"requiresUserInteraction":true,"sideEffectScope":"session","riskLevel":"low","needsApproval":true,"permission":{"permission":"plan.exit","sideEffectScope":"session","riskLevel":"low","needsApproval":true}}"#,
                "deny mode.plan.exitOnly low session;deny mode.plan.exitOnly low session;ask tool.userInteraction low session;deny mode.plan.exitOnly low session;deny mode.plan.exitOnly low session;deny mode.plan.exitOnly low session;ask tool.userInteraction low session;ask tool.userInteraction low session;ask tool.userInteraction low session;deny mode.plan.exitOnly low session",
            ),
            (
                "WebFetch",
                "medium",
                r#"{"url":"https://example.com/x","prompt":"p"}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"network","riskLevel":"medium","needsApproval":true,"permission":{"permission":"webfetch","sideEffectScope":"network","riskLevel":"medium","needsApproval":true}}"#,
                "ask mode.build.sideEffect medium network;ask mode.build.sideEffect medium network;ask mode.build.sideEffect medium network;allow mode.yolo medium network;allow mode.yolo medium network;deny mode.auto.unimplemented medium network;ask mode.build.sideEffect medium network;allow mode.yolo medium network;allow mode.yolo medium network;ask mode.build.sideEffect medium network",
            ),
            (
                "WebFetch",
                "medium",
                r#"{"url":"https://doc.rust-lang.org/std","prompt":"p"}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"network","riskLevel":"medium","needsApproval":true,"permission":{"permission":"webfetch","sideEffectScope":"network","riskLevel":"medium","needsApproval":true}}"#,
                "allow tool.webfetch.preapproved medium network;allow tool.webfetch.preapproved medium network;allow tool.webfetch.preapproved medium network;allow mode.yolo medium network;allow mode.yolo medium network;deny mode.auto.unimplemented medium network;allow tool.webfetch.preapproved medium network;allow mode.yolo medium network;allow mode.yolo medium network;allow tool.webfetch.preapproved medium network",
            ),
            (
                "ReplyToChannel",
                "medium",
                r#"{"text":"hi"}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"network","riskLevel":"medium","needsApproval":false,"permission":{"permission":"channel.reply","sideEffectScope":"network","riskLevel":"medium","needsApproval":false}}"#,
                "allow tool.channelReply.preapproved medium network;allow tool.channelReply.preapproved medium network;allow tool.channelReply.preapproved medium network;allow mode.yolo medium network;allow mode.yolo medium network;deny mode.auto.unimplemented medium network;allow tool.channelReply.preapproved medium network;allow tool.channelReply.preapproved medium network;allow tool.channelReply.preapproved medium network;allow tool.channelReply.preapproved medium network",
            ),
            (
                "CreateWorkflow",
                "low",
                r#"{"name":"w"}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":true,"permission":{"permission":"createWorkflow","alwaysAsk":true,"sideEffectScope":"none","riskLevel":"low","needsApproval":true}}"#,
                "ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always;deny mode.auto.unimplemented low none always;ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always;ask tool.alwaysAsk low none always",
            ),
            (
                "mcp__srv__do",
                "medium",
                r#"{"x":1}"#,
                r#"{"readOnly":false,"destructive":false,"sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true,"permission":{"permission":"mcp","sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true}}"#,
                "ask mode.build.sideEffect medium workspace;ask mode.build.sideEffect medium workspace;ask mode.plan.mcp medium workspace no-always-allow;allow mode.yolo medium workspace;allow mode.yolo medium workspace;deny mode.auto.unimplemented medium workspace;ask mode.plan.mcp medium workspace no-always-allow;allow mode.yolo medium workspace;allow mode.yolo medium workspace;ask mode.build.sideEffect medium workspace",
            ),
            (
                "mcp__srv__look",
                "low",
                r#"{"x":1}"#,
                r#"{"readOnly":true,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":true,"permission":{"permission":"mcp","sideEffectScope":"none","riskLevel":"low","needsApproval":true}}"#,
                "ask mode.build.sideEffect low none;ask mode.build.sideEffect low none;ask mode.build.sideEffect low none;allow mode.yolo low none;allow mode.yolo low none;deny mode.auto.unimplemented low none;ask mode.build.sideEffect low none;allow mode.yolo low none;allow mode.yolo low none;ask mode.build.sideEffect low none",
            ),
            (
                "Danger",
                "critical",
                r#"{}"#,
                r#"{"readOnly":false,"destructive":true,"sideEffectScope":"system","riskLevel":"critical","needsApproval":true}"#,
                "ask mode.build.criticalRisk critical system;ask mode.build.criticalRisk critical system;deny mode.plan.nonReadOnly critical system;allow mode.yolo critical system;allow mode.yolo critical system;deny mode.auto.unimplemented critical system;deny mode.plan.nonReadOnly critical system;deny mode.plan.nonReadOnly critical system;deny mode.plan.nonReadOnly critical system;ask mode.build.criticalRisk critical system",
            ),
            (
                "SessionCtl",
                "low",
                r#"{}"#,
                r#"{"readOnly":false,"destructive":false,"allowedInPlanMode":true,"sideEffectScope":"session","riskLevel":"low","needsApproval":false}"#,
                "allow mode.build.sessionState low session;allow mode.build.sessionState low session;allow mode.plan.explicitSessionCapability low session;allow mode.yolo low session;allow mode.yolo low session;deny mode.auto.unimplemented low session;allow mode.plan.explicitSessionCapability low session;allow mode.plan.explicitSessionCapability low session;allow mode.plan.explicitSessionCapability low session;allow mode.build.sessionState low session",
            ),
            (
                "Mystery",
                "medium",
                r#"{}"#,
                r#"null"#,
                "ask mode.build.sideEffect medium workspace;ask mode.build.sideEffect medium workspace;deny mode.plan.nonReadOnly medium workspace;allow mode.yolo medium workspace;allow mode.yolo medium workspace;deny mode.auto.unimplemented medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;deny mode.plan.nonReadOnly medium workspace;ask mode.build.sideEffect medium workspace",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"git push --force"}"#,
                r#"{"readOnly":false,"destructive":true,"userApprovalRule":"git.forcePush","sideEffectScope":"system","riskLevel":"high","needsApproval":true}"#,
                "ask mode.build.highRisk high system;ask mode.build.highRisk high system;deny mode.plan.nonReadOnly high system;allow mode.yolo high system;ask git.forcePush high system user-once;deny mode.auto.unimplemented high system;deny mode.plan.nonReadOnly high system;deny mode.plan.nonReadOnly high system;deny mode.plan.nonReadOnly high system;ask mode.build.highRisk high system",
            ),
        ];
        let reasons = [
            ("mode.build.readOnly", "Build mode allows read-only tools"),
            (
                "mode.plan.readOnly",
                "Plan mode allows read-only tool execution",
            ),
            ("mode.yolo", "Yolo mode bypasses permission prompts"),
            (
                "mode.auto.unimplemented",
                "Auto mode is reserved but not implemented yet",
            ),
            (
                "mode.build.sideEffect",
                "Tool has side effects and requires approval",
            ),
            ("mode.edit.fileEdit", "Edit mode allows file edit tools"),
            (
                "mode.plan.nonReadOnly",
                "Plan mode only allows read-only, non-destructive tools",
            ),
            (
                "tool.workflowDraft.preapproved",
                "Workflow draft file is preapproved",
            ),
            (
                "mode.build.highRisk",
                "High risk tools require explicit approval",
            ),
            (
                "tool.userInteraction",
                "Tool {tool} requires user interaction",
            ),
            (
                "tool.plan.enter",
                "EnterPlanMode switches to plan mode without a permission prompt",
            ),
            (
                "mode.plan.exitOnly",
                "ExitPlanMode can only be used while plan mode is active",
            ),
            ("tool.webfetch.preapproved", "WebFetch URL is preapproved"),
            (
                "tool.channelReply.preapproved",
                "The originating bot conversation is already authorized",
            ),
            (
                "tool.alwaysAsk",
                "Tool {tool} always requires explicit approval",
            ),
            (
                "mode.plan.mcp",
                "Plan mode requires approval for MCP tools that are not read-only",
            ),
            (
                "mode.build.criticalRisk",
                "Critical risk tools require explicit approval",
            ),
            (
                "mode.build.sessionState",
                "Build mode allows low-risk session-local state updates",
            ),
            (
                "mode.plan.explicitSessionCapability",
                "Plan mode allows this explicit non-destructive session control action",
            ),
            (
                "git.forcePush",
                "Dangerous command requires your approval for this execution",
            ),
        ];
        let service = PermissionService::default();
        let mut checked = 0;
        for (tool, risk, input, capability, decisions) in cases {
            let capability: Option<PermissionToolCapability> =
                serde_json::from_str(capability).expect("a capability or null");
            for (variant, expected) in variants.iter().zip(decisions.split(';')) {
                let decision = service.check_permission(
                    &context(tool, risk, input, variant),
                    capability.as_ref(),
                    None,
                    None,
                );
                assert_eq!(summary(&decision), expected, "{tool} {input} in {variant}");
                let template = reasons
                    .iter()
                    .find(|(rule, _)| *rule == decision.rule_id)
                    .map(|(_, reason)| reason.replace("{tool}", tool))
                    .expect("a reason for every rule");
                assert_eq!(decision.reason.as_deref(), Some(template.as_str()));
                checked += 1;
            }
        }
        assert_eq!(checked, 210);
    }

    /// Project rules, the configuration and session rules (lanes/t3/permission_probe.ts,
    /// `rules`, `config` and `session` lines).
    #[test]
    fn rules_and_configuration_decide_as_the_original() {
        let write = r#"{"readOnly":false,"destructive":false,"sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true,"permission":{"permission":"edit","sideEffectScope":"workspace","riskLevel":"medium","needsApproval":true}}"#;
        let bash = r#"{"readOnly":false,"destructive":false,"sideEffectScope":"system","riskLevel":"high","needsApproval":true,"permission":{"permission":"bash","sideEffectScope":"system","riskLevel":"high","needsApproval":true}}"#;
        let read = r#"{"readOnly":true,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":false,"permission":{"permission":"read","sideEffectScope":"none","riskLevel":"low","needsApproval":false}}"#;
        let web = r#"{"readOnly":true,"destructive":false,"sideEffectScope":"network","riskLevel":"medium","needsApproval":true,"permission":{"permission":"webfetch","sideEffectScope":"network","riskLevel":"medium","needsApproval":true}}"#;
        let workflow = r#"{"readOnly":false,"destructive":false,"sideEffectScope":"none","riskLevel":"low","needsApproval":true,"permission":{"permission":"createWorkflow","alwaysAsk":true,"sideEffectScope":"none","riskLevel":"low","needsApproval":true}}"#;
        let ask_user = r#"{"readOnly":true,"destructive":false,"requiresUserInteraction":true,"sideEffectScope":"userInteraction","riskLevel":"low","needsApproval":true,"permission":{"permission":"userInteraction.askQuestion","sideEffectScope":"userInteraction","riskLevel":"low","needsApproval":true}}"#;
        let rules: PermissionRuleset = serde_json::from_str(
            r#"{"version":1,"allow":[{"toolName":"Write","ruleContent":"/w/a.txt"},{"toolName":"WebFetch","ruleContent":"domain:example.com"}],"deny":[{"toolName":"Bash","ruleContent":"rm:*"}],"ask":[{"toolName":"Read","ruleContent":"/w/secret*"}]}"#,
        )
        .unwrap();
        let decide = |service: &PermissionService,
                      tool: &str,
                      risk: &str,
                      input: &str,
                      capability: &str,
                      mode: &str,
                      rules: Option<&PermissionRuleset>| {
            let capability: PermissionToolCapability = serde_json::from_str(capability).unwrap();
            let decision = service.check_permission(
                &context(tool, risk, input, mode),
                Some(&capability),
                rules,
                None,
            );
            format!(
                "{} {} | {}",
                word(decision.decision),
                decision.rule_id,
                decision.reason.unwrap_or_default()
            )
        };
        let service = PermissionService::default();
        let cases = [
            (
                "Write",
                "medium",
                r#"{"file_path":"/w/a.txt","content":"x"}"#,
                write,
                "build",
                "allow rule.project.allow | Tool Write is allowed by project permission rules",
            ),
            (
                "Write",
                "medium",
                r#"{"file_path":"/w/a.txt","content":"x"}"#,
                write,
                "yolo",
                "allow mode.yolo | Yolo mode bypasses permission prompts",
            ),
            (
                "Write",
                "medium",
                r#"{"file_path":"/w/a.txt","content":"x"}"#,
                write,
                "plan",
                "deny mode.plan.nonReadOnly | Plan mode only allows read-only, non-destructive tools",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"rm -rf build"}"#,
                bash,
                "build",
                "deny rule.project.deny | Tool Bash is denied by project permission rules",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"rm -rf build"}"#,
                bash,
                "yolo",
                "allow mode.yolo | Yolo mode bypasses permission prompts",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"rm -rf build"}"#,
                bash,
                "plan",
                "deny rule.project.deny | Tool Bash is denied by project permission rules",
            ),
            (
                "Read",
                "low",
                r#"{"file_path":"/w/secret.txt"}"#,
                read,
                "build",
                "ask rule.project.ask | Tool Read requires approval by project permission rules",
            ),
            (
                "Read",
                "low",
                r#"{"file_path":"/w/secret.txt"}"#,
                read,
                "plan",
                "ask rule.project.ask | Tool Read requires approval by project permission rules",
            ),
            (
                "Read",
                "low",
                r#"{"file_path":"/w/public.txt"}"#,
                read,
                "build",
                "allow mode.build.readOnly | Build mode allows read-only tools",
            ),
            (
                "Read",
                "low",
                r#"{"file_path":"/w/public.txt"}"#,
                read,
                "plan",
                "allow mode.plan.readOnly | Plan mode allows read-only tool execution",
            ),
            (
                "WebFetch",
                "medium",
                r#"{"url":"https://example.com/page","prompt":"p"}"#,
                web,
                "build",
                "allow rule.project.allow | Tool WebFetch is allowed by project permission rules",
            ),
            (
                "WebFetch",
                "medium",
                r#"{"url":"https://example.com/page","prompt":"p"}"#,
                web,
                "plan",
                "allow rule.project.allow | Tool WebFetch is allowed by project permission rules",
            ),
            (
                "WebFetch",
                "medium",
                r#"{"url":"https://other.org/page","prompt":"p"}"#,
                web,
                "build",
                "ask mode.build.sideEffect | Tool has side effects and requires approval",
            ),
            (
                "WebFetch",
                "medium",
                r#"{"url":"https://other.org/page","prompt":"p"}"#,
                web,
                "plan",
                "ask mode.build.sideEffect | Tool has side effects and requires approval",
            ),
            (
                "CreateWorkflow",
                "medium",
                r#"{"name":"w"}"#,
                workflow,
                "yolo",
                "ask tool.alwaysAsk | Tool CreateWorkflow always requires explicit approval",
            ),
        ];
        for (tool, risk, input, capability, mode, expected) in cases {
            assert_eq!(
                decide(&service, tool, risk, input, capability, mode, Some(&rules)),
                expected,
                "{tool} {input} {mode}"
            );
        }
        let configured = PermissionService::new(PermissionConfig {
            allowed_tools: ["Write".to_string()].into_iter().collect(),
            disallowed_tools: ["Edit", "AskUserQuestion", "CreateWorkflow"]
                .iter()
                .map(|tool| tool.to_string())
                .collect(),
            auto_approve_high_risk: true,
            allow_medium_risk_in_auto_mode: false,
        });
        let configured_cases = [
            (
                "Write",
                "medium",
                r#"{"file_path":"/w/a.txt","content":"x"}"#,
                write,
                "build",
                "allow rule.allowedTools | Tool Write is explicitly allowed",
            ),
            (
                "Edit",
                "medium",
                r#"{"file_path":"/w/a.txt","old_string":"x","new_string":"y"}"#,
                write,
                "build",
                "deny rule.disallowedTools | Tool Edit is explicitly disallowed",
            ),
            (
                "Edit",
                "medium",
                r#"{"file_path":"/w/a.txt","old_string":"x","new_string":"y"}"#,
                write,
                "yolo",
                "allow mode.yolo | Yolo mode bypasses permission prompts",
            ),
            (
                "Bash",
                "high",
                r#"{"command":"make test"}"#,
                bash,
                "build",
                "ask mode.build.sideEffect | Tool has side effects and requires approval",
            ),
            (
                "AskUserQuestion",
                "low",
                r#"{"questions":[]}"#,
                ask_user,
                "yolo",
                "deny rule.disallowedTools | Tool AskUserQuestion is explicitly disallowed",
            ),
            (
                "CreateWorkflow",
                "low",
                r#"{"name":"w"}"#,
                workflow,
                "yolo",
                "deny rule.disallowedTools | Tool CreateWorkflow is explicitly disallowed",
            ),
        ];
        for (tool, risk, input, capability, mode, expected) in configured_cases {
            assert_eq!(
                decide(&configured, tool, risk, input, capability, mode, None),
                expected,
                "{tool} {mode}"
            );
        }
        let sessioned = PermissionService::default();
        let workflow_input = r#"{"name":"w"}"#;
        assert_eq!(
            decide(
                &sessioned,
                "CreateWorkflow",
                "medium",
                workflow_input,
                workflow,
                "build",
                None
            ),
            "ask tool.alwaysAsk | Tool CreateWorkflow always requires explicit approval"
        );
        sessioned.grant_session_permission(&[PermissionUpdate {
            type_: zc_contracts::interfaces::permission_port::PermissionUpdateType::AddRules,
            behavior: PermissionRuleBehavior::Allow,
            rules: vec![PermissionRuleValue {
                tool_name: "CreateWorkflow".to_string(),
                rule_content: None,
            }],
        }]);
        assert_eq!(
            decide(
                &sessioned,
                "CreateWorkflow",
                "medium",
                workflow_input,
                workflow,
                "build",
                None
            ),
            "allow rule.session.allow | Tool CreateWorkflow was allowed for this session"
        );
        assert_eq!(
            decide(
                &sessioned,
                "Write",
                "medium",
                r#"{"file_path":"/w/b"}"#,
                write,
                "build",
                None
            ),
            "ask mode.build.sideEffect | Tool has side effects and requires approval"
        );
        assert_eq!(
            [
                service.get_risk_level("Read", None),
                service.get_risk_level("Write", None),
                service.get_risk_level("Bash", None),
                service.get_risk_level("Other", None),
            ],
            [
                RiskLevel::Low,
                RiskLevel::Medium,
                RiskLevel::Medium,
                RiskLevel::Medium
            ]
        );
    }
}
