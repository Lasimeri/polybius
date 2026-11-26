//! Port of `packages/shared/src/workspace-hook-review-monotonicity.ts`: the single verdict
//! function of review monotonicity.
//!
//! Background: the rule "`reviewFlowId/generation` is monotonic only inside one Runtime
//! controller" was re-implemented independently in three places (the product projection when
//! replaying events, the prompt-turn observer as a live monitor, the renderer review store when
//! showing a binding), and the copies had already diverged mechanically; keeping them in sync
//! by word-for-word identical comments alone is fragile. This module concentrates the "verdict"
//! in a pure function; the "applied policy" (drop / defer / accept the new flow) still belongs to
//! each consumer. A new mirroring consumer must use this function and must not hand-write the
//! comparison again.

use serde::{Deserialize, Serialize};

/// The identity triple of a review: only these three fields are compared, the other payload
/// fields take no part in monotonicity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewIdentity {
    /// The review flow id.
    pub review_flow_id: String,
    /// The generation inside the flow.
    pub generation: i64,
    /// The interaction id.
    pub interaction_id: String,
}

/// - `no_current`: there is no current authority, the candidate takes over;
/// - `same_flow_advance`: same flow with a higher generation, accepted (supersede);
/// - `same_flow_replay`: same flow, same generation and same interactionId, an idempotent
///   replay, ignored;
/// - `same_flow_conflict`: same flow and generation but a different interactionId, a violation
///   of controller monotonicity, ignored;
/// - `same_flow_stale`: same flow with a lower generation, a late event, ignored;
/// - `cross_flow`: a different flow (the Runtime was replaced), generations are not comparable
///   across flows; the caller decides by its own epoch evidence (projection drop / prompt-turn
///   defer / store accepts the new authority).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceHookReviewMonotonicityVerdict {
    /// `"no_current"`
    NoCurrent,
    /// `"same_flow_advance"`
    SameFlowAdvance,
    /// `"same_flow_replay"`
    SameFlowReplay,
    /// `"same_flow_conflict"`
    SameFlowConflict,
    /// `"same_flow_stale"`
    SameFlowStale,
    /// `"cross_flow"`
    CrossFlow,
}

/// `verdictWorkspaceHookReviewRequest`.
pub fn verdict_workspace_hook_review_request(
    current: Option<&WorkspaceHookReviewIdentity>,
    candidate: &WorkspaceHookReviewIdentity,
) -> WorkspaceHookReviewMonotonicityVerdict {
    let Some(current) = current else {
        return WorkspaceHookReviewMonotonicityVerdict::NoCurrent;
    };
    if candidate.review_flow_id != current.review_flow_id {
        return WorkspaceHookReviewMonotonicityVerdict::CrossFlow;
    }
    if candidate.generation > current.generation {
        return WorkspaceHookReviewMonotonicityVerdict::SameFlowAdvance;
    }
    if candidate.generation < current.generation {
        return WorkspaceHookReviewMonotonicityVerdict::SameFlowStale;
    }
    if candidate.interaction_id == current.interaction_id {
        WorkspaceHookReviewMonotonicityVerdict::SameFlowReplay
    } else {
        WorkspaceHookReviewMonotonicityVerdict::SameFlowConflict
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WorkspaceHookReviewMonotonicityVerdict as V;

    fn identity(flow: &str, generation: i64, interaction: &str) -> WorkspaceHookReviewIdentity {
        WorkspaceHookReviewIdentity {
            review_flow_id: flow.to_string(),
            generation,
            interaction_id: interaction.to_string(),
        }
    }

    // From test/workspaceHookReviewMonotonicity.test.ts.
    #[test]
    fn verdicts() {
        let current = identity("flow-a", 2, "interaction-2");
        assert_eq!(
            verdict_workspace_hook_review_request(None, &identity("flow-a", 1, "interaction-1")),
            V::NoCurrent
        );
        let cases = [
            (identity("flow-a", 3, "interaction-3"), V::SameFlowAdvance),
            (identity("flow-a", 1, "interaction-1"), V::SameFlowStale),
            (identity("flow-a", 2, "interaction-2"), V::SameFlowReplay),
            (
                identity("flow-a", 2, "interaction-other"),
                V::SameFlowConflict,
            ),
            // After a Runtime replacement the generation restarts at 1; generations of different
            // flows are not comparable.
            (identity("flow-b", 1, "interaction-1"), V::CrossFlow),
            (identity("flow-b", 9, "interaction-9"), V::CrossFlow),
        ];
        for (candidate, expected) in cases {
            assert_eq!(
                verdict_workspace_hook_review_request(Some(&current), &candidate),
                expected
            );
        }
        assert_eq!(
            serde_json::to_value(V::SameFlowConflict).expect("serializes"),
            serde_json::json!("same_flow_conflict")
        );
    }
}
