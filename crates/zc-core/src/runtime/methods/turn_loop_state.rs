//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-loop-state.ts` (211 lines): the
//! state of a regular turn loop, the compaction loop contexts, the rapid-refill rule and the
//! automation / off-peak restrictions of a turn.
//!
//! Mapping: `turnAbortSignal: AbortSignal` is a `CancelToken`; `Model` is `Arc<dyn Model>`;
//! the `getAgentListingTools?` / `getContinuationTools?` callbacks are shared closures;
//! `readonly { name: string }[]` is a list of names wrapped in [`AgentListingTool`];
//! `modelSelectionScope?: "execution"` is a `bool`-like enum of one value. A JavaScript `Set` that
//! is only asked `has` is a slice search. `trim` uses the JavaScript whitespace set.

use std::sync::Arc;

use zc_contracts::compact::index::{CompactPhase, CompactReason};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::shared::{MessageId, TraceId, TurnId};
use zc_contracts::interfaces::subagent_port::SubagentModelOverride;
use zc_contracts::model::index::{ModelStreamRecoveryStatus, ModelToolContract};
use zc_contracts::model::model::Model;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;
use zc_shared::model_selection::ModelSelection;
use zc_shared::off_peak_execution::OFF_PEAK_EXECUTION_TOOL_DENYLIST;

use crate::agent::message_history::RuntimeMessageEntry;
use crate::agent::turn_machine::TurnMachineImpl;
use crate::context::types::OutputStylePromptConfig;
use crate::runtime::types::{
    ActiveTurnSteeringState, DrainedPendingInputDiagnostics, ModelExecutionSelectionFallback,
};

/// `PendingStreamRecoveryRequest`.
pub type PendingStreamRecoveryRequest = ModelStreamRecoveryStatus;

/// `RAPID_REFILL_TOOL_TURN_THRESHOLD`.
pub const RAPID_REFILL_TOOL_TURN_THRESHOLD: i64 = 3;
/// `MAX_CONSECUTIVE_RAPID_REFILLS`.
pub const MAX_CONSECUTIVE_RAPID_REFILLS: i64 = 3;
/// `AUTOMATION_MUTATION_TOOL_NAMES`.
pub const AUTOMATION_MUTATION_TOOL_NAMES: [&str; 3] = ["CronCreate", "CronUpdate", "CronDelete"];
/// `AUTOMATION_QUERY_ID_PREFIX`.
const AUTOMATION_QUERY_ID_PREFIX: &str = "automation-";
/// The tools an off-peak dispatch turn hides; OffPeakList stays (read-only).
/// - OffPeakCreate: keeps an off-peak task from spawning itself recursively without end.
/// - Workflow and the dynamic execution entries: the independent workflow runner has not joined
///   the off-peak ticket lifecycle yet.
///
/// A constant of its own, never merged into `AUTOMATION_MUTATION_TOOL_NAMES`: a cron automation
/// turn explicitly allows OffPeakCreate (scheduling off-peak tasks), and merging would make an
/// automation turn deny it by mistake.
pub const OFF_PEAK_MUTATION_TOOL_NAMES: [&str; 6] = OFF_PEAK_EXECUTION_TOOL_DENYLIST;
/// The traceId of an off-peak dispatch's init segment has no fixed prefix; only the resume
/// segment is `${offPeakTaskId}:resume:*` (starting with offpeak-). The prefix is only the
/// resume fallback signal; the main signal must be the explicit offPeakTaskId.
const OFF_PEAK_QUERY_ID_PREFIX: &str = "offpeak-";

/// `CompactLoopTracking`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompactLoopTracking {
    /// `consecutiveRapidRefills`.
    pub consecutive_rapid_refills: i64,
    /// `toolTurnsSinceCompact`.
    pub tool_turns_since_compact: i64,
}

/// `RapidRefillDecision`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RapidRefillDecision {
    /// `consecutiveRapidRefills`.
    pub consecutive_rapid_refills: i64,
    /// `shouldBlock`.
    pub should_block: bool,
    /// `toolTurnsSinceCompact`.
    pub tool_turns_since_compact: i64,
}

/// `CompactAttemptOutcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactAttemptOutcome {
    /// `"skipped"`
    Skipped,
    /// `"compacted"`
    Compacted,
    /// `"failed"`
    Failed,
}

/// `AutoCompactOutcome`: a compaction attempt's outcome or `"rapid_refill_blocked"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoCompactOutcome {
    /// `"skipped"`
    Skipped,
    /// `"compacted"`
    Compacted,
    /// `"failed"`
    Failed,
    /// `"rapid_refill_blocked"`
    RapidRefillBlocked,
}

impl From<CompactAttemptOutcome> for AutoCompactOutcome {
    fn from(outcome: CompactAttemptOutcome) -> Self {
        match outcome {
            CompactAttemptOutcome::Skipped => AutoCompactOutcome::Skipped,
            CompactAttemptOutcome::Compacted => AutoCompactOutcome::Compacted,
            CompactAttemptOutcome::Failed => AutoCompactOutcome::Failed,
        }
    }
}

/// `{ name: string }`: a tool of the agent listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentListingTool {
    /// `name`.
    pub name: String,
}

/// `() => readonly { name: string }[]`.
pub type GetAgentListingTools = Arc<dyn Fn() -> Vec<AgentListingTool> + Send + Sync>;

/// `() => readonly ModelToolContract[]`.
pub type GetLoopContinuationTools = Arc<dyn Fn() -> Vec<ModelToolContract> + Send + Sync>;

/// `AutoCompactLoopContext`.
#[derive(Clone)]
pub struct AutoCompactLoopContext {
    /// `getAgentListingTools?`.
    pub get_agent_listing_tools: Option<GetAgentListingTools>,
    /// `compactReason`.
    pub compact_reason: CompactReason,
    /// `modelStepIndex`.
    pub model_step_index: i64,
    /// `phase`.
    pub phase: CompactPhase,
    /// `rapidRefill`.
    pub rapid_refill: RapidRefillDecision,
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `turnRequestState`.
    pub turn_request_state: TurnRequestState,
    /// `getContinuationTools?`.
    pub get_continuation_tools: Option<GetLoopContinuationTools>,
}

/// `ReactiveCompactLoopContext`.
#[derive(Clone)]
pub struct ReactiveCompactLoopContext {
    /// `agentListingTools?`.
    pub agent_listing_tools: Option<Vec<AgentListingTool>>,
    /// `activeEntries?`.
    pub active_entries: Option<Vec<RuntimeMessageEntry>>,
    /// `modelStepIndex`.
    pub model_step_index: i64,
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `rapidRefillCount`.
    pub rapid_refill_count: i64,
    /// `turnRequestState`.
    pub turn_request_state: TurnRequestState,
    /// `getContinuationTools?`.
    pub get_continuation_tools: Option<GetLoopContinuationTools>,
}

/// `TurnRequestState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnRequestState {
    /// `entries`.
    pub entries: Vec<RuntimeMessageEntry>,
    /// `outputTokenContinuationCount`.
    pub output_token_continuation_count: i64,
}

/// `modelSelectionScope?: "execution"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnModelSelectionScope {
    /// `"execution"`: the active model cannot be changed by a guide of the same loop.
    Execution,
}

/// `RegularTurnLoopState`.
pub struct RegularTurnLoopState {
    /// `offPeakExecutionId?`.
    pub off_peak_execution_id: Option<String>,
    /// `activeTurn?`.
    pub active_turn: Option<ActiveTurnSteeringState>,
    /// The turn's automation identity, passed explicitly by the host admission; never inferred
    /// from persisted task metadata.
    pub automation_id: Option<String>,
    /// The turn's off-peak task identity, passed explicitly by the host admission; exclusive
    /// with `automation_id`, never inferred from persisted metadata.
    pub off_peak_task_id: Option<String>,
    /// Once CronCreate hit the global limit, this user turn answers in plain text for good; the
    /// model may not restore it.
    pub automation_create_limit_reached: Option<bool>,
    /// `anomalyWarningsInjected`.
    pub anomaly_warnings_injected: i64,
    /// Whether this turn consumed a background result notification from a subagent.
    pub background_subagent_result_consumed: bool,
    /// Whether this turn consumed a background notification from a workflow (a dynamic-workflow
    /// run).
    pub workflow_result_consumed: bool,
    /// `compactTracking?`.
    pub compact_tracking: Option<CompactLoopTracking>,
    /// `currentUserMessageId`.
    pub current_user_message_id: MessageId,
    /// `drainedSteerForNextRequest?`.
    pub drained_steer_for_next_request: Option<DrainedPendingInputDiagnostics>,
    /// `events`.
    pub events: Vec<SessionEvent>,
    /// `input`.
    pub input: String,
    /// `inputId?`.
    pub input_id: Option<String>,
    /// `modelResponse`.
    pub model_response: String,
    /// The callable model fixed for this turn; a configuration change affects only loops
    /// created later.
    pub model: Arc<dyn Model>,
    /// `execution`: the active model cannot be rewritten by a guide of the same loop.
    pub model_selection_scope: Option<TurnModelSelectionScope>,
    /// The fallback declaration of this turn's execution selection; cleared after one hit, so
    /// the model fallen back to is never degraded twice.
    pub selection_fallback: Option<ModelExecutionSelectionFallback>,
    /// A request failure hit the fallback declaration but no fallback target is available; the
    /// TurnError attribution is published from it and the renderer voids the matching card.
    pub highspeed_fallback_unavailable: Option<bool>,
    /// The start snapshot used only by the expiry fallback of the speed-up card; not used for an
    /// off-peak ticket change.
    pub highspeed_fallback_selection: Option<ModelSelection>,
    /// The Core Server's foreground child selection override; wins over the profile and the
    /// parent model inheritance.
    pub subagent_model_override: Option<SubagentModelOverride>,
    /// `modelStepCount`.
    pub model_step_count: i64,
    /// How many assistant / compact products the current query has written successfully into
    /// the provider-visible persisted history.
    pub history_round_count: i64,
    /// `completedRealToolResultBatch`.
    pub completed_real_tool_result_batch: bool,
    /// `reactiveCompactAttemptedInCurrentModelStep`.
    pub reactive_compact_attempted_in_current_model_step: bool,
    /// `repeatedToolCallSignature?`.
    pub repeated_tool_call_signature: Option<String>,
    /// `repeatedToolCallStreakCount`.
    pub repeated_tool_call_streak_count: i64,
    /// `pendingStreamRecoveryRequest?`.
    pub pending_stream_recovery_request: Option<PendingStreamRecoveryRequest>,
    /// `stopHookContinuationCount`.
    pub stop_hook_continuation_count: i64,
    /// The raw transcript start of the final successful product turn; set only once it is sure
    /// that the loop will not continue.
    pub stable_product_start_message_id: Option<MessageId>,
    /// The final successful assistant boundary; comes in a pair with
    /// `stable_product_start_message_id`.
    pub stable_boundary_assistant_message_id: Option<MessageId>,
    /// `streamRecoveryRetryCount`.
    pub stream_recovery_retry_count: i64,
    /// `tokenCount`.
    pub token_count: i64,
    /// `toolCallCount`.
    pub tool_call_count: i64,
    /// The current turn's provider-local history; released when the turn ends.
    pub turn_request_state: TurnRequestState,
    /// Tool names this turn does not expose to the provider; the registry keeps them so that the
    /// execution boundary can check in depth.
    pub tool_disallowlist: Option<Vec<String>>,
    /// `traceId`.
    pub trace_id: TraceId,
    /// `turnAbortSignal`.
    pub turn_abort_signal: CancelToken,
    /// `turnId`.
    pub turn_id: TurnId,
    /// `turnMachine`.
    pub turn_machine: TurnMachineImpl,
    /// The provider-visible output style captured by the current turn; it does not mean an
    /// explicit subagent model override.
    pub turn_output_style: Option<OutputStylePromptConfig>,
    /// `turnTraceContext`.
    pub turn_trace_context: TraceContext,
    /// `userMessageId`.
    pub user_message_id: MessageId,
}

/// `string?.trim()` truthiness: present and not only whitespace.
fn trimmed_non_empty(value: Option<&str>) -> Option<&str> {
    let trimmed = value?.trim_matches(zc_json::number::is_js_whitespace);
    (!trimmed.is_empty()).then_some(trimmed)
}

/// `isAutomationMutationRestrictedTurn(state)`.
pub fn is_automation_mutation_restricted_turn(state: &RegularTurnLoopState) -> bool {
    if trimmed_non_empty(state.automation_id.as_deref()).is_some() {
        return true;
    }
    if trimmed_non_empty(state.turn_trace_context.query_id.as_deref())
        .is_some_and(|query_id| query_id.starts_with(AUTOMATION_QUERY_ID_PREFIX))
    {
        return true;
    }

    let disallowed_tools = state.tool_disallowlist.as_deref().unwrap_or_default();
    // An active / busy automation input merges its turn-scoped denylist into the current loop;
    // even when the original automationId is no longer the loop's first input, the same fact
    // must reach the handler's execution boundary.
    AUTOMATION_MUTATION_TOOL_NAMES
        .iter()
        .all(|tool_name| disallowed_tools.iter().any(|name| name == tool_name))
}

/// Whether this turn is an off-peak automatic dispatch turn (OffPeakCreate must be denied). The
/// three signals mirror `isAutomationMutationRestrictedTurn`: the explicit offPeakTaskId is the
/// main signal; the resume segment's traceId prefix and the turn denylist are fallbacks in depth.
pub fn is_off_peak_create_restricted_turn(state: &RegularTurnLoopState) -> bool {
    if trimmed_non_empty(state.off_peak_task_id.as_deref()).is_some() {
        return true;
    }
    if trimmed_non_empty(state.turn_trace_context.query_id.as_deref())
        .is_some_and(|query_id| query_id.starts_with(OFF_PEAK_QUERY_ID_PREFIX))
    {
        return true;
    }

    // The fallback recognises only the OffPeakCreate sentinel: an old host's denylist may not
    // carry the newly added tools yet.
    state
        .tool_disallowlist
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|name| name == OFF_PEAK_MUTATION_TOOL_NAMES[0])
}

/// `evaluateRapidRefill(tracking)`.
pub fn evaluate_rapid_refill(tracking: Option<&CompactLoopTracking>) -> RapidRefillDecision {
    let tool_turns_since_compact = tracking.map_or(0, |tracking| tracking.tool_turns_since_compact);
    let consecutive_rapid_refills = match tracking {
        Some(tracking) if tool_turns_since_compact < RAPID_REFILL_TOOL_TURN_THRESHOLD => {
            tracking.consecutive_rapid_refills + 1
        }
        _ => 0,
    };

    RapidRefillDecision {
        consecutive_rapid_refills,
        should_block: consecutive_rapid_refills >= MAX_CONSECUTIVE_RAPID_REFILLS,
        tool_turns_since_compact,
    }
}

/// `recordCompactSuccess(state, decision)`.
pub fn record_compact_success(state: &mut RegularTurnLoopState, decision: &RapidRefillDecision) {
    state.compact_tracking = Some(CompactLoopTracking {
        consecutive_rapid_refills: decision.consecutive_rapid_refills,
        tool_turns_since_compact: 0,
    });
}

/// `recordCompletedToolBatch(state)`.
pub fn record_completed_tool_batch(state: &mut RegularTurnLoopState) {
    // The old guard lived for the whole user turn and stayed used after a complete tool batch,
    // so a later real overflow could not compact reactively again.
    state.reactive_compact_attempted_in_current_model_step = false;
    if let Some(compact_tracking) = state.compact_tracking.as_mut() {
        compact_tracking.tool_turns_since_compact += 1;
    }
}

/// `recordModelHistoryRound(state)`.
pub fn record_model_history_round(state: &mut RegularTurnLoopState) {
    // toolCallCount expands parallel tools by their number and cannot express the rounds the
    // model really wrote into the history. Call sites keep the commit boundary of the existing
    // modelStepCount and count history rounds besides, without changing the loop's control.
    state.history_round_count += 1;
}

/// `recordCompactHistoryRound(state)`.
pub fn record_compact_history_round(state: &mut RegularTurnLoopState) {
    // A compact summary is separate provider-visible persisted history, but not an ordinary
    // model step; it counts once on its own.
    state.history_round_count += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `rapid refill`): the decision after every
    /// tracking state the loop can hold, and the constants.
    #[test]
    fn the_rapid_refill_rule_decides_as_the_original() {
        let cases = [
            (None, (0, false, 0)),
            (Some((0, 0)), (1, false, 0)),
            (Some((1, 2)), (2, false, 2)),
            (Some((2, 1)), (3, true, 1)),
            (Some((5, 3)), (0, false, 3)),
            (Some((2, 4)), (0, false, 4)),
        ];
        for (tracking, (consecutive, block, since)) in cases {
            let tracking = tracking.map(|(consecutive, since)| CompactLoopTracking {
                consecutive_rapid_refills: consecutive,
                tool_turns_since_compact: since,
            });
            assert_eq!(
                evaluate_rapid_refill(tracking.as_ref()),
                RapidRefillDecision {
                    consecutive_rapid_refills: consecutive,
                    should_block: block,
                    tool_turns_since_compact: since,
                },
                "{tracking:?}"
            );
        }
        assert_eq!(OFF_PEAK_MUTATION_TOOL_NAMES[0], "OffPeakCreate");
        assert_eq!(
            AUTOMATION_MUTATION_TOOL_NAMES,
            ["CronCreate", "CronUpdate", "CronDelete"]
        );
    }
}
