//! Port of `apps/zcode-cli/packages/core/src/permission/plan-mode-policy.ts`: the permission of
//! the two plan-mode transition tools, decided before every other rule.

use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::tools::plan_mode::{ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME};

/// What the transition policy looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanModeTransitionContext<'a> {
    /// The tool.
    pub tool_name: &'a str,
    /// The session's mode.
    pub mode: CollaborationMode,
    /// Plan mode on top of the mode (`None`: plan mode is on exactly when the mode is `plan`).
    pub plan_enabled: Option<bool>,
    /// The mode before plan mode.
    pub pre_plan_mode: Option<CollaborationMode>,
}

/// `"allow" | "deny"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanModeTransitionBehavior {
    /// Allow.
    Allow,
    /// Deny.
    Deny,
}

/// The policy's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanModeTransitionPermission {
    /// Allow or deny.
    pub behavior: PlanModeTransitionBehavior,
    /// Why.
    pub reason: String,
    /// The rule.
    pub rule_id: String,
}

/// EnterPlanMode is always allowed without a prompt; ExitPlanMode is denied unless plan mode is
/// on; every other tool is left to the other rules (`None`).
pub fn resolve_plan_mode_transition_permission(
    context: &PlanModeTransitionContext<'_>,
) -> Option<PlanModeTransitionPermission> {
    if context.tool_name == ENTER_PLAN_MODE_TOOL_NAME {
        return Some(PlanModeTransitionPermission {
            behavior: PlanModeTransitionBehavior::Allow,
            reason: "EnterPlanMode switches to plan mode without a permission prompt".to_string(),
            rule_id: "tool.plan.enter".to_string(),
        });
    }
    if context.tool_name == EXIT_PLAN_MODE_TOOL_NAME
        && !context
            .plan_enabled
            .unwrap_or(context.mode == CollaborationMode::Plan)
    {
        return Some(PlanModeTransitionPermission {
            behavior: PlanModeTransitionBehavior::Deny,
            reason: "ExitPlanMode can only be used while plan mode is active".to_string(),
            rule_id: "mode.plan.exitOnly".to_string(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t3/permission_probe.ts, `plan-policy` lines.
    #[test]
    fn transitions_are_the_originals() {
        let decide = |tool_name, mode, plan_enabled| {
            resolve_plan_mode_transition_permission(&PlanModeTransitionContext {
                tool_name,
                mode,
                plan_enabled,
                pre_plan_mode: None,
            })
            .map(|answer| (answer.behavior, answer.rule_id))
        };
        use CollaborationMode::{Build, Plan};
        use PlanModeTransitionBehavior::{Allow, Deny};
        assert_eq!(
            decide("EnterPlanMode", Build, None),
            Some((Allow, "tool.plan.enter".to_string()))
        );
        assert_eq!(
            decide("ExitPlanMode", Build, None),
            Some((Deny, "mode.plan.exitOnly".to_string()))
        );
        assert_eq!(decide("ExitPlanMode", Plan, None), None);
        assert_eq!(decide("ExitPlanMode", Build, Some(true)), None);
        assert_eq!(
            decide("ExitPlanMode", Plan, Some(false)),
            Some((Deny, "mode.plan.exitOnly".to_string()))
        );
        assert_eq!(decide("Write", Plan, None), None);
    }
}
