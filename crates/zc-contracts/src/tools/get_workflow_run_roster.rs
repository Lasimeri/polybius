//! Port of `apps/zcode-cli/packages/contracts/src/tools/get-workflow-run-roster.ts`: the schemas
//! of the **situation cross-section** of GetWorkflowRun: phases, subagents, health.
//!
//! Split out of get-workflow-run.ts for the same reason as the port-side
//! dynamic-workflow-run-roster.port.ts: that file was close to the oxlint max-lines limit and
//! these three groups of schemas form a block of their own. The public surface does not change:
//! get_workflow_run.rs re-exports every name here, so the `@zcode/contracts` import path stays
//! as it was.
//!
//! These are **field-by-field mirrors** of the port types (`DynamicWorkflowRunPhaseView` /
//! `...SubagentView` / `...Health`), with only zod's bounds added. The two sides must stay in
//! sync: the port is the fact of the read side, the schema is the contract of the model side,
//! and one missing field means a fact that was already found never reaches the model.
//!
//! Differences from the TypeScript:
//! - `GET_WORKFLOW_RUN_ROSTER_LIMITS` is a constant of a struct with `usize` fields
//!   (`max_phases`, ...).
//! - The inline `z.enum` fields are enums (`GetWorkflowRunPhaseState`, ...); fields declared
//!   `.int()` are `i64`, plain `z.number()` fields are `f64` written as JavaScript writes them.
//! - The TypeScript exports only four of the inferred types; the nested ones
//!   ([`GetWorkflowRunSubagentLastTool`], [`GetWorkflowRunSubagentWait`],
//!   [`GetWorkflowRunConcurrencyHealth`]) are named here because Rust needs a name for each.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, boolean, enum_, number, object, string};

use crate::events::session_events::js_number_opt;

/// The bounds of the situation cross-section ([`GET_WORKFLOW_RUN_ROSTER_LIMITS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GetWorkflowRunRosterLimits {
    /// Row bound of the phase table (the same value as the reducer's maxPhases).
    pub max_phases: usize,
    /// Length bound of a phase name.
    pub max_phase_name_length: usize,
    /// Row bound of the roster. Deliberately higher than the phase table: a 50-way fan-out is
    /// ordinary, and the reader asks exactly "who is doing what". Beyond this bound the whole
    /// block is cut and `subagentsTruncated` says so: a roster that silently lacks 18 rows
    /// reads as "there are only 64 subagents".
    pub max_subagents: usize,
    /// Length bound of an actor name.
    pub max_actor_name_length: usize,
    /// The task summary of one ask (the `instructionsHead` of `node-queued`).
    pub max_instructions_head_length: usize,
    /// Length bound of the last tool's name.
    pub max_last_tool_name_length: usize,
    /// Length bound of the last tool's target.
    pub max_last_tool_target_length: usize,
    /// The free-text reason of `node-waiting` (the provider error of a backoff, in a sentence).
    pub max_wait_reason_length: usize,
}

/// The bounds of the situation cross-section. Each equals an existing bound and none starts a
/// scheme of its own: the number of phases and their names follow the reducer's
/// `WORKFLOW_RUNS_LIMITS.maxPhases` / `maxPhaseNameLength`, the instruction head and the tool
/// name / target follow the engine side's `INSTRUCTIONS_HEAD_MAX_CHARS` /
/// `LAST_TOOL_TARGET_MAX_CHARS`.
pub const GET_WORKFLOW_RUN_ROSTER_LIMITS: GetWorkflowRunRosterLimits = GetWorkflowRunRosterLimits {
    max_phases: 32,
    max_phase_name_length: 128,
    max_subagents: 64,
    max_actor_name_length: 128,
    max_instructions_head_length: 240,
    max_last_tool_name_length: 64,
    max_last_tool_target_length: 120,
    max_wait_reason_length: 240,
};

/// Declares a string enum: one serde rename per variant, `as_str()` and `ALL` in order.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                $(#[$vmeta])*
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }
        }
    };
}

string_enum!(
    /// The standing of a phase. `ahead` = the script declared it but control flow has not
    /// reached it, and it is also the only state with `rounds: 0`.
    GetWorkflowRunPhaseState {
        /// `"done"`
        Done = "done",
        /// `"current"`
        Current = "current",
        /// `"ahead"`
        Ahead = "ahead",
        /// `"unfinished"`
        Unfinished = "unfinished",
    }
);

/// The standing of one phase in the situation cross-section (mirror of the port's
/// `DynamicWorkflowRunPhaseView`).
pub fn get_workflow_run_phase_schema() -> Schema {
    object([
        (
            "name",
            string()
                .min(1)
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phase_name_length),
        ),
        // `ahead` = the script declared it but control flow has not reached it, and it is also
        // the only state with `rounds: 0`.
        ("state", enum_(&["done", "current", "ahead", "unfinished"])),
        ("rounds", number().int().nonnegative()),
        ("nodesSettled", number().int().nonnegative()),
        ("nodesRunning", number().int().nonnegative()),
        // The latest entry / exit (epoch ms). Absent when the event has no timestamp, never 0.
        ("enteredAt", number().optional()),
        ("exitedAt", number().optional()),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_phase_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunPhase {
    /// The phase name.
    pub name: String,
    /// Its standing.
    pub state: GetWorkflowRunPhaseState,
    /// How many times it was entered.
    pub rounds: i64,
    /// Settled nodes.
    pub nodes_settled: i64,
    /// Running nodes.
    pub nodes_running: i64,
    /// The latest entry (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub entered_at: Option<f64>,
    /// The exit of that entry (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub exited_at: Option<f64>,
}

/// The most recently observed tool call of an ask. `target` is a hint (a path, the head of a
/// command), not the input.
pub fn get_workflow_run_subagent_last_tool_schema() -> Schema {
    object([
        (
            "name",
            string()
                .min(1)
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_last_tool_name_length),
        ),
        (
            "target",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_last_tool_target_length)
                .optional(),
        ),
        ("at", number().optional()),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_subagent_last_tool_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetWorkflowRunSubagentLastTool {
    /// The tool.
    pub name: String,
    /// A hint at what it touched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// When it was observed (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub at: Option<f64>,
}

/// The ask a subagent is running right now. An absent `turn` / `toolCalls` **reads as
/// "unknown"**, `0` reads as "not one tool called": an old journal has no `node-progress`, and
/// the two must be told apart.
pub fn get_workflow_run_subagent_ask_schema() -> Schema {
    object([
        ("siteId", string().min(1)),
        ("ordinal", number().int().nonnegative()),
        ("actorSeq", number().int().nonnegative().optional()),
        (
            "instructionsHead",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_instructions_head_length)
                .optional(),
        ),
        ("startedAt", number().optional()),
        ("turn", number().int().nonnegative().optional()),
        ("toolCalls", number().int().nonnegative().optional()),
        (
            "lastTool",
            get_workflow_run_subagent_last_tool_schema().optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_subagent_ask_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunSubagentAsk {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: i64,
    /// Which ask of the subagent it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_seq: Option<i64>,
    /// The head of the ask's instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_head: Option<String>,
    /// When the ask was dispatched (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub started_at: Option<f64>,
    /// The round it has parsed up to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<i64>,
    /// The tool calls made so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<i64>,
    /// The latest tool call observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tool: Option<GetWorkflowRunSubagentLastTool>,
}

string_enum!(
    /// What the current ask is waiting for: `slot` = the process-wide admission gate; `backoff`
    /// = the runner is backing off before a retry.
    GetWorkflowRunSubagentWaitCause {
        /// `"slot"`
        Slot = "slot",
        /// `"backoff"`
        Backoff = "backoff",
    }
);

/// What the current ask is waiting for.
pub fn get_workflow_run_subagent_wait_schema() -> Schema {
    object([
        ("cause", enum_(&["slot", "backoff"])),
        (
            "reason",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_wait_reason_length)
                .optional(),
        ),
        ("retryAfterMs", number().nonnegative().optional()),
        ("since", number().optional()),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_subagent_wait_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunSubagentWait {
    /// What it waits for.
    pub cause: GetWorkflowRunSubagentWaitCause,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// How long the backoff still lasts (ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub retry_after_ms: Option<f64>,
    /// When the wait began (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub since: Option<f64>,
}

string_enum!(
    /// The standing of a subagent. The seven words are a closed set, and **the order of reading
    /// is the order of writing** (the port's comment has the full decision chain): with the run
    /// alive `parked`, `waiting`, `executing`, `failed`, `idle`; with the run terminal only
    /// `unfinished`, `failed`, `done`.
    GetWorkflowRunSubagentState {
        /// `"idle"`
        Idle = "idle",
        /// `"executing"`
        Executing = "executing",
        /// `"waiting"`
        Waiting = "waiting",
        /// `"parked"`
        Parked = "parked",
        /// `"done"`
        Done = "done",
        /// `"failed"`
        Failed = "failed",
        /// `"unfinished"`
        Unfinished = "unfinished",
    }
);

/// One subagent of the roster (mirror of the port's `DynamicWorkflowRunSubagentView`).
pub fn get_workflow_run_subagent_schema() -> Schema {
    object([
        ("siteId", string().min(1)),
        ("ordinal", number().int().nonnegative()),
        (
            "name",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_actor_name_length)
                .optional(),
        ),
        (
            "state",
            enum_(&[
                "idle",
                "executing",
                "waiting",
                "parked",
                "done",
                "failed",
                "unfinished",
            ]),
        ),
        (
            "phaseName",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phase_name_length)
                .optional(),
        ),
        (
            "currentAsk",
            get_workflow_run_subagent_ask_schema().optional(),
        ),
        ("wait", get_workflow_run_subagent_wait_schema().optional()),
        // The question it is parked on; a read whose `health.pendingQuestionsKnown` is false is
        // never present.
        ("parkedOn", string().optional()),
        ("stepsSettled", number().int().nonnegative()),
        ("stepsFailed", number().int().nonnegative()),
        ("tokens", number().int().nonnegative()),
        ("lastProgressAt", number().optional()),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_subagent_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunSubagent {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: i64,
    /// The effective name of the actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its standing.
    pub state: GetWorkflowRunSubagentState,
    /// The phase of its current (or last) ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// The ask it is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_ask: Option<GetWorkflowRunSubagentAsk>,
    /// What the ask waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<GetWorkflowRunSubagentWait>,
    /// The question it is parked on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parked_on: Option<String>,
    /// Asks settled.
    pub steps_settled: i64,
    /// Asks failed.
    pub steps_failed: i64,
    /// Tokens of those asks.
    pub tokens: i64,
    /// The last moment it was seen moving (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub last_progress_at: Option<f64>,
}

/// The concurrency situation of a run. **The whole object is present only when the run is
/// pressed below its own bound**: a run at its own bound has nothing to say, and its presence
/// already means "being limited".
pub fn get_workflow_run_concurrency_health_schema() -> Schema {
    object([
        ("effective", number().int().nonnegative()),
        ("cap", number().int().positive()),
        (
            "reason",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_wait_reason_length)
                .optional(),
        ),
        ("since", number().optional()),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_concurrency_health_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunConcurrencyHealth {
    /// What the governor lets through right now.
    pub effective: i64,
    /// The run's own bound.
    pub cap: i64,
    /// Why (the reason of the last `concurrency-changed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Since when (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub since: Option<f64>,
}

/// Whether the run as a whole is still moving (mirror of the port's
/// `DynamicWorkflowRunHealth`).
pub fn get_workflow_run_health_schema() -> Schema {
    object([
        ("lastProgressAt", number().optional()),
        ("stalledSince", number().optional()),
        (
            "concurrency",
            get_workflow_run_concurrency_health_schema().optional(),
        ),
        ("consecutiveFailures", number().int().nonnegative()),
        ("cachedSteps", number().int().nonnegative()),
        // Terminal runs only: the node rows still marked `running` (the process died under
        // them). Absent when 0.
        ("leftoverRunning", number().int().positive().optional()),
        // Whether this read can answer "is any question waiting for an answer". When false the
        // `pendingQuestions` field is absent as a whole and no subagent is reported as
        // `parked`: "nobody is waiting" and "unknown" are two different facts.
        ("pendingQuestionsKnown", boolean()),
    ])
    .strict()
}

/// The type inferred from [`get_workflow_run_health_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunHealth {
    /// The last progress-type event of the run (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub last_progress_at: Option<f64>,
    /// The last stall with no progress after it (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub stalled_since: Option<f64>,
    /// The concurrency situation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<GetWorkflowRunConcurrencyHealth>,
    /// Asks that failed in a row at the end of the settlement order.
    pub consecutive_failures: i64,
    /// Settlements that hit the completion cache.
    pub cached_steps: i64,
    /// Terminal runs only: node rows still marked running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leftover_running: Option<i64>,
    /// Whether this read can answer "is any question waiting".
    pub pending_questions_known: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_schema::zod3;

    use super::*;

    /// Parses with zod 3 and reads the result back into the type, then writes it again.
    fn round_trip<T>(schema: &Schema, value: &Value) -> T
    where
        T: serde::de::DeserializeOwned + Serialize,
    {
        let parsed = zod3::parse(schema, value).expect("accepted");
        assert_eq!(&parsed, value);
        let typed: T = serde_json::from_value(parsed).expect("reads");
        assert_eq!(&serde_json::to_value(&typed).expect("writes"), value);
        typed
    }

    #[test]
    fn the_bounds_equal_the_reducer_and_engine_bounds() {
        let limits = GET_WORKFLOW_RUN_ROSTER_LIMITS;
        assert_eq!(
            (
                limits.max_phases,
                limits.max_phase_name_length,
                limits.max_subagents,
                limits.max_actor_name_length
            ),
            (32, 128, 64, 128)
        );
        assert_eq!(
            (
                limits.max_instructions_head_length,
                limits.max_last_tool_name_length,
                limits.max_last_tool_target_length,
                limits.max_wait_reason_length
            ),
            (240, 64, 120, 240)
        );
    }

    #[test]
    fn phases_round_trip_and_keep_their_bounds() {
        let schema = get_workflow_run_phase_schema();
        let value = json!({
            "name": "plan", "state": "ahead", "rounds": 0, "nodesSettled": 0, "nodesRunning": 0
        });
        let phase: GetWorkflowRunPhase = round_trip(&schema, &value);
        assert_eq!(phase.state, GetWorkflowRunPhaseState::Ahead);
        let value = json!({
            "name": "build", "state": "current", "rounds": 2, "nodesSettled": 3,
            "nodesRunning": 1, "enteredAt": 1_700_000_000_000_i64, "exitedAt": 1_700_000_001_500_i64
        });
        round_trip::<GetWorkflowRunPhase>(&schema, &value);
        let long_name = "x".repeat(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phase_name_length + 1);
        let refused = json!({
            "name": long_name, "state": "done", "rounds": 1, "nodesSettled": 0, "nodesRunning": 0
        });
        assert!(!zod3::safe_parse(&schema, &refused).success);
        let unknown_key = json!({
            "name": "a", "state": "done", "rounds": 1, "nodesSettled": 0, "nodesRunning": 0,
            "extra": true
        });
        assert!(!zod3::safe_parse(&schema, &unknown_key).success);
    }

    #[test]
    fn a_subagent_with_ask_wait_and_last_tool_round_trips() {
        let schema = get_workflow_run_subagent_schema();
        let value = json!({
            "siteId": "actor#1", "ordinal": 0, "name": "poet", "state": "waiting",
            "phaseName": "draft",
            "currentAsk": {
                "siteId": "actor#1", "ordinal": 0, "actorSeq": 1, "instructionsHead": "Write a poem",
                "startedAt": 100, "turn": 2, "toolCalls": 5,
                "lastTool": { "name": "Read", "target": "a.md", "at": 120 }
            },
            "wait": { "cause": "backoff", "reason": "rate limited", "retryAfterMs": 1500.5, "since": 130 },
            "parkedOn": "dwfq-1-1",
            "stepsSettled": 3, "stepsFailed": 1, "tokens": 1234, "lastProgressAt": 140
        });
        let subagent: GetWorkflowRunSubagent = round_trip(&schema, &value);
        assert_eq!(subagent.state, GetWorkflowRunSubagentState::Waiting);
        let wait = subagent.wait.expect("wait");
        assert_eq!(wait.cause, GetWorkflowRunSubagentWaitCause::Backoff);
        assert_eq!(wait.retry_after_ms, Some(1500.5));
        let ask = subagent.current_ask.expect("ask");
        assert_eq!((ask.turn, ask.tool_calls), (Some(2), Some(5)));
        assert_eq!(
            ask.last_tool.expect("last tool").target.as_deref(),
            Some("a.md")
        );
    }

    #[test]
    fn an_absent_turn_is_not_a_zero_turn() {
        let schema = get_workflow_run_subagent_ask_schema();
        let unknown = json!({ "siteId": "s", "ordinal": 1 });
        let ask: GetWorkflowRunSubagentAsk = round_trip(&schema, &unknown);
        assert_eq!((ask.turn, ask.tool_calls), (None, None));
        let zero = json!({ "siteId": "s", "ordinal": 1, "turn": 0, "toolCalls": 0 });
        let ask: GetWorkflowRunSubagentAsk = round_trip(&schema, &zero);
        assert_eq!((ask.turn, ask.tool_calls), (Some(0), Some(0)));
    }

    #[test]
    fn health_requires_the_known_flag_and_a_positive_cap() {
        let schema = get_workflow_run_health_schema();
        let value = json!({
            "lastProgressAt": 10, "stalledSince": 20,
            "concurrency": { "effective": 1, "cap": 4, "reason": "rate_limited", "since": 30 },
            "consecutiveFailures": 3, "cachedSteps": 2, "leftoverRunning": 1,
            "pendingQuestionsKnown": false
        });
        let health: GetWorkflowRunHealth = round_trip(&schema, &value);
        assert_eq!(health.concurrency.expect("concurrency").cap, 4);
        let missing_flag = json!({ "consecutiveFailures": 0, "cachedSteps": 0 });
        assert!(!zod3::safe_parse(&schema, &missing_flag).success);
        let zero_cap = json!({
            "concurrency": { "effective": 0, "cap": 0 },
            "consecutiveFailures": 0, "cachedSteps": 0, "pendingQuestionsKnown": true
        });
        assert!(!zod3::safe_parse(&schema, &zero_cap).success);
        let zero_leftover = json!({
            "consecutiveFailures": 0, "cachedSteps": 0, "leftoverRunning": 0,
            "pendingQuestionsKnown": true
        });
        assert!(!zod3::safe_parse(&schema, &zero_leftover).success);
    }

    #[test]
    fn the_enums_list_the_original_words_in_order() {
        let words = |all: &[GetWorkflowRunSubagentState]| -> Vec<&'static str> {
            all.iter().map(|state| state.as_str()).collect()
        };
        assert_eq!(
            words(GetWorkflowRunSubagentState::ALL),
            [
                "idle",
                "executing",
                "waiting",
                "parked",
                "done",
                "failed",
                "unfinished"
            ]
        );
        assert_eq!(
            GetWorkflowRunPhaseState::ALL
                .iter()
                .map(|state| state.as_str())
                .collect::<Vec<_>>(),
            ["done", "current", "ahead", "unfinished"]
        );
    }
}
