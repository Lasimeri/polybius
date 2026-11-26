//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-roster.port.ts`:
//! the **situation cross-section** of a dynamic workflow run: phases, subagents, health.
//!
//! Split out of dynamic-workflow-run.port.ts for the same reason as dwf-journal-introspection.ts:
//! that contract hit the oxlint max-lines limit. The public surface does not change: the main
//! port file re-exports every name here, so the `@zcode/contracts` import path is untouched.
//!
//! The three groups of fields hang off `DynamicWorkflowRunDetail` and are derived by the read
//! side in `getRunDetail`; the contract and the invariants are in the comments of each type
//! below.
//!
//! One discipline runs through all three groups: **time has a single source**, the
//! `dwf_event.time_created` column (the moment the event was written to the journal). A reader
//! that falls back to `Date.now()` is wrong: it would mark a week of history in one cold read as
//! "just now", and the whole reason these groups exist is to make "how long ago" trustworthy. An
//! old journal without that column leaves the time fields **absent**, never 0 and never NaN.
//!
//! Differences from the TypeScript:
//! - The string unions are enums; counts and journal times are `i64` (epoch milliseconds), the
//!   one fractional field (`retryAfterMs`) is `f64` and written as JavaScript writes it.

use serde::{Deserialize, Serialize};

use crate::events::session_events::js_number_opt;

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
    /// The standing of a phase in the situation cross-section.
    ///
    /// - `ahead`: the script declared it, control flow has not reached it, and it is the
    ///   **only** state with `rounds: 0`;
    /// - `current`: the run is alive and it is the last phase entered;
    /// - `unfinished`: the run is terminal and an ask in this phase never settled (the process
    ///   died under it);
    /// - `done`: everything else.
    DynamicWorkflowRunPhaseState {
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

/// One phase (a `phase("...")` marker) in the situation cross-section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunPhaseView {
    /// The author's own word, the same vocabulary as `run-launched.phaseNames` /
    /// `phase-entered.name`.
    pub name: String,
    /// The standing of the phase.
    pub state: DynamicWorkflowRunPhaseState,
    /// How many times it was entered (re-entering the same name adds 1). Always 0 for `ahead`,
    /// always at least 1 otherwise.
    pub rounds: i64,
    /// Nodes born in this phase that have settled.
    pub nodes_settled: i64,
    /// Nodes born in this phase that have not settled.
    pub nodes_running: i64,
    /// The **latest** entry (epoch ms) and the exit of that entry (the moment of the next
    /// `phase-entered` with another name). The latest rather than the first: for a phase a back
    /// edge looped through three times, the reader asks "how long has this lap been running".
    /// The current phase has no exit; when events carry no timestamp both are absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entered_at: Option<i64>,
    /// See `entered_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exited_at: Option<i64>,
}

string_enum!(
    /// The standing of a subagent. **The order of reading is the order of writing**; the first
    /// rule that hits decides.
    ///
    /// Run not terminal: `parked` (a question of its own sits waiting for an answer), then
    /// `waiting` (the last lifecycle event of the current ask is `node-waiting`: waiting for a
    /// slot or backing off), then `executing` (an ask row is still running), then `failed` (the
    /// last settled ask failed), then `idle`.
    ///
    /// Run terminal: the three live words retire, leaving `unfinished` (an ask row is still
    /// marked running, i.e. the process died under it), then `failed`, then `done`.
    DynamicWorkflowRunSubagentState {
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

/// The most recently observed tool call of an ask. `target` is a **hint** for humans (a file
/// path, the head of a command), not the input itself: every link of this chain from the engine
/// to here cuts by the same bound, and the full input never arrives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicWorkflowRunSubagentLastTool {
    /// The tool.
    pub name: String,
    /// A hint at what it touched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The journal time of the `node-progress` that observed it (epoch ms); absent when the
    /// event has no timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// The ask a subagent is running right now (present while an ask row is still `running`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSubagentAsk {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: i64,
    /// Which ask of this subagent it is (the journal's `actorSeq`); absent on old rows that do
    /// not store the column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_seq: Option<i64>,
    /// The head (first 240 characters) of the instructions the author wrote for this ask. The
    /// read side answers "what was this subagent sent to do" from it: the phase can only say
    /// "running". Absent on old journals without `instructionsHead`; the full instructions are
    /// **not** read to fill it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_head: Option<String>,
    /// The `node-dispatched` time of this ask (epoch ms); absent when the event has no
    /// timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// The round it has parsed up to and the number of tool calls made so far (arriving with
    /// `node-progress`). Always absent on old journals without `node-progress`: absent reads as
    /// "unknown", `0` reads as "not one tool called"; these are two different facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<i64>,
    /// See `turn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<i64>,
    /// The latest tool call observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tool: Option<DynamicWorkflowRunSubagentLastTool>,
}

string_enum!(
    /// What the current ask is waiting for: `slot` = the process-wide admission gate; `backoff`
    /// = the runner is backing off before a retry.
    DynamicWorkflowRunSubagentWaitCause {
        /// `"slot"`
        Slot = "slot",
        /// `"backoff"`
        Backoff = "backoff",
    }
);

/// What the current ask is waiting for (the observation of the last `node-waiting`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSubagentWait {
    /// What it waits for.
    pub cause: DynamicWorkflowRunSubagentWaitCause,
    /// Why (free text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// How long the backoff still lasts (ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub retry_after_ms: Option<f64>,
    /// The moment this wait **began** (the first `node-waiting` after the latest non-waiting
    /// lifecycle event), not the moment of the last one: a backoff ladder emits several, and the
    /// reader asks "how long has it been stuck". Absent when the events carry no timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// One subagent (= one actor instance) in the situation cross-section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSubagentView {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: i64,
    /// The effective name of `agent("poet")`; absent for an anonymous actor (no fallback label
    /// is synthesised here, as with `pendingQuestions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its standing.
    pub state: DynamicWorkflowRunSubagentState,
    /// The phase its current (or last) ask was born in; falls back to the phase it was born in
    /// itself when neither can be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// The ask it is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_ask: Option<DynamicWorkflowRunSubagentAsk>,
    /// What the ask waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<DynamicWorkflowRunSubagentWait>,
    /// The question it is parked on (`pendingQuestions[].qid`). **Possible only when the parking
    /// table can actually be consulted**: a read with `health.pendingQuestionsKnown` false does
    /// not know whether anyone is waiting, see that field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parked_on: Option<String>,
    /// The asks it has settled and the failed ones among them, and the tokens of those asks (the
    /// node rows' `stats`).
    pub steps_settled: i64,
    /// See `steps_settled`.
    pub steps_failed: i64,
    /// See `steps_settled`.
    pub tokens: i64,
    /// The last moment it was seen moving (the last progress-type event of any of its nodes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_progress_at: Option<i64>,
}

/// The concurrency situation of a run: how far it is pressed down, what it should have been, and
/// why and since when.
///
/// **The whole object is present only when `effective < cap`** (the same rule of absence as
/// `maxConcurrency` on the detail surface): a run at its own bound has nothing to say, and
/// presence here already means "it is being limited".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicWorkflowRunConcurrencyHealth {
    /// The number the governor lets through right now: min(shared gate, `cap`).
    pub effective: i64,
    /// **This run's own** bound: the number the user set for it, and only if none was set the
    /// ceiling of this machine.
    ///
    /// The ceiling is deliberately not reported: a run started with `max_concurrency: 3` on a
    /// six-core machine would show "3/6" forever, which reads as throttling although it runs on
    /// the bound the user set by hand: that bound is a setting, not a fault.
    pub cap: i64,
    /// The reason of the last `concurrency-changed` event (`rate_limited` / `recovered` ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// When that event was written to the journal; absent without a timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// Whether the run as a whole is still moving.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunHealth {
    /// The moment of the last progress-type event of the whole run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_progress_at: Option<i64>,
    /// The moment of the last `run-stalled` event, with **no** progress-type event after it.
    /// "Waiting for a slot" is not progress: that wait is the stall itself, and counting it
    /// would hide every stall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stalled_since: Option<i64>,
    /// The concurrency situation (see [`DynamicWorkflowRunConcurrencyHealth`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<DynamicWorkflowRunConcurrencyHealth>,
    /// The number of asks that failed in a row **at the end** of the settlement order: three
    /// failures in a row and three scattered ones are two different situations.
    pub consecutive_failures: i64,
    /// Settlements that hit the completion cache (`node-settled { cached: true }`).
    pub cached_steps: i64,
    /// **Terminal runs only**: the number of node rows still marked `running` (the ones the
    /// process died under). Absent when 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leftover_running: Option<i64>,
    /// Whether this read **can** answer "is any question waiting for an answer".
    ///
    /// Parked questions live only in the memory of the process that asked them (see
    /// `DynamicWorkflowRunDetail::pending_questions`), so when reading a run in flight under
    /// another process "no pending question" and "unknown" look exactly alike, and they are two
    /// completely different next steps for the model. It is true when this session holds the
    /// run's registry entry, or the run is terminal (a terminal run has, by definition, nobody
    /// listening). When false, `pendingQuestions` is absent as a whole and no subagent is
    /// reported as `parked`.
    pub pending_questions_known: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn round_trip<T>(value: &Value) -> T
    where
        T: serde::de::DeserializeOwned + Serialize,
    {
        let typed: T = serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(&serde_json::to_value(&typed).expect("writes"), value);
        typed
    }

    #[test]
    fn a_phase_keeps_its_declared_key_order() {
        let value = json!({
            "name": "plan", "state": "ahead", "rounds": 0, "nodesSettled": 0, "nodesRunning": 0
        });
        let phase: DynamicWorkflowRunPhaseView = round_trip(&value);
        assert_eq!(phase.state, DynamicWorkflowRunPhaseState::Ahead);
        let value = json!({
            "name": "build", "state": "current", "rounds": 3, "nodesSettled": 4, "nodesRunning": 1,
            "enteredAt": 1_700_000_000_000_i64
        });
        let phase: DynamicWorkflowRunPhaseView = round_trip(&value);
        assert_eq!(
            (phase.entered_at, phase.exited_at),
            (Some(1_700_000_000_000), None)
        );
    }

    #[test]
    fn a_subagent_with_its_ask_and_wait_round_trips() {
        let value = json!({
            "siteId": "actor#1", "ordinal": 2, "name": "poet", "state": "waiting",
            "phaseName": "draft",
            "currentAsk": {
                "siteId": "actor#1", "ordinal": 2, "actorSeq": 3, "instructionsHead": "Write",
                "startedAt": 10, "turn": 0, "toolCalls": 0,
                "lastTool": { "name": "Read", "target": "a.ts", "at": 11 }
            },
            "wait": { "cause": "backoff", "reason": "429", "retryAfterMs": 1500, "since": 12 },
            "stepsSettled": 1, "stepsFailed": 0, "tokens": 900, "lastProgressAt": 13
        });
        let view: DynamicWorkflowRunSubagentView = round_trip(&value);
        assert_eq!(view.state, DynamicWorkflowRunSubagentState::Waiting);
        let wait = view.wait.expect("wait");
        assert_eq!(wait.cause, DynamicWorkflowRunSubagentWaitCause::Backoff);
        assert_eq!(wait.retry_after_ms, Some(1500.0));
    }

    #[test]
    fn health_and_concurrency_round_trip() {
        let value = json!({
            "lastProgressAt": 5, "stalledSince": 6,
            "concurrency": { "effective": 2, "cap": 4, "reason": "rate_limited", "since": 7 },
            "consecutiveFailures": 3, "cachedSteps": 1, "leftoverRunning": 2,
            "pendingQuestionsKnown": false
        });
        let health: DynamicWorkflowRunHealth = round_trip(&value);
        assert_eq!(health.concurrency.expect("concurrency").cap, 4);
        let minimal = json!({
            "consecutiveFailures": 0, "cachedSteps": 0, "pendingQuestionsKnown": true
        });
        let health: DynamicWorkflowRunHealth = round_trip(&minimal);
        assert!(health.pending_questions_known);
    }

    #[test]
    fn the_state_words_are_the_closed_sets_of_the_original() {
        let phases: Vec<&str> = DynamicWorkflowRunPhaseState::ALL
            .iter()
            .map(|state| state.as_str())
            .collect();
        assert_eq!(phases, ["done", "current", "ahead", "unfinished"]);
        let subagents: Vec<&str> = DynamicWorkflowRunSubagentState::ALL
            .iter()
            .map(|state| state.as_str())
            .collect();
        assert_eq!(
            subagents,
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
    }
}
