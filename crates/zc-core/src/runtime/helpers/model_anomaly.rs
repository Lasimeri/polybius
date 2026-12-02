//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/model-anomaly.ts`: the repeated
//! tool call and tool call budget warnings of a turn.
//!
//! `RepeatedToolCallWarningState` is a structural interface in TypeScript that the turn loop
//! state satisfies; here it is a trait of field accessors that the turn loop state implements.
//! `Partial<ModelAnomalyGuardConfig>` is the contracts' `ModelAnomalyGuardConfigPatch` (the same
//! three optional fields). Object keys are sorted by UTF-16 units, as `Array.prototype.sort`
//! sorts strings.

use serde_json::Value;
use zc_contracts::config::index::ModelAnomalyGuardConfigPatch;
use zc_contracts::interfaces::shared::ToolCallId;
use zc_contracts::model::ModelToolCall;
use zc_json::stringify::{quote, to_string};

/// `RepeatedToolCallWarningState`: the counters a turn keeps across its tool calls.
pub trait RepeatedToolCallWarningState {
    /// `anomalyWarningsInjected`.
    fn anomaly_warnings_injected(&mut self) -> &mut i64;
    /// `repeatedToolCallSignature`.
    fn repeated_tool_call_signature(&mut self) -> &mut Option<String>;
    /// `repeatedToolCallStreakCount`.
    fn repeated_tool_call_streak_count(&mut self) -> &mut i64;
}

/// `RepeatedToolCallWarningObservation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatedToolCallWarningObservation {
    /// How many identical calls in a row.
    pub observed_count: i64,
    /// The threshold that was reached.
    pub threshold: i64,
    /// The call that reached it.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// Whether a reminder goes to the model.
    pub warning_injected: bool,
}

/// `ToolCallBudgetWarningObservation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallBudgetWarningObservation {
    /// The tool calls of the turn so far.
    pub observed_count: i64,
    /// The threshold that was crossed.
    pub threshold: i64,
    /// Whether a reminder goes to the model.
    pub warning_injected: bool,
}

/// `detectRepeatedToolCallWarnings`: one observation each time a streak of identical calls
/// (same tool, same input) reaches the threshold (default 3; 0 or less turns it off).
pub fn detect_repeated_tool_call_warnings(
    tool_calls: &[ModelToolCall],
    state: &mut dyn RepeatedToolCallWarningState,
    config: Option<&ModelAnomalyGuardConfigPatch>,
) -> Vec<RepeatedToolCallWarningObservation> {
    let threshold = config
        .and_then(|config| config.repeated_tool_call_warning_threshold)
        .unwrap_or(3);
    let max_budget_warnings_per_turn = config
        .and_then(|config| config.max_budget_warnings_per_turn)
        .unwrap_or(3);
    if threshold <= 0 {
        return Vec::new();
    }

    let mut observations = Vec::new();

    for tool_call in tool_calls {
        let signature = build_repeated_tool_call_signature(&tool_call.name, &tool_call.input);
        if state.repeated_tool_call_signature().as_deref() == Some(signature.as_str()) {
            *state.repeated_tool_call_streak_count() += 1;
        } else {
            *state.repeated_tool_call_signature() = Some(signature);
            *state.repeated_tool_call_streak_count() = 1;
        }

        if *state.repeated_tool_call_streak_count() != threshold {
            continue;
        }

        let warning_injected = *state.anomaly_warnings_injected() < max_budget_warnings_per_turn;
        if warning_injected {
            *state.anomaly_warnings_injected() += 1;
        }

        observations.push(RepeatedToolCallWarningObservation {
            observed_count: *state.repeated_tool_call_streak_count(),
            threshold,
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            warning_injected,
        });
    }

    observations
}

/// `detectToolCallBudgetWarning`: an observation when this step's calls cross the configured
/// threshold of the turn (none is configured by default).
pub fn detect_tool_call_budget_warning(
    current_tool_call_count: i64,
    new_tool_call_count: i64,
    state: &mut dyn RepeatedToolCallWarningState,
    config: Option<&ModelAnomalyGuardConfigPatch>,
) -> Option<ToolCallBudgetWarningObservation> {
    let threshold = config.and_then(|config| config.tool_call_warning_threshold)?;
    if threshold <= 0 {
        return None;
    }

    let previous_tool_call_count = current_tool_call_count - new_tool_call_count;
    if previous_tool_call_count >= threshold || current_tool_call_count < threshold {
        return None;
    }

    let max_budget_warnings_per_turn = config
        .and_then(|config| config.max_budget_warnings_per_turn)
        .unwrap_or(3);
    let warning_injected = *state.anomaly_warnings_injected() < max_budget_warnings_per_turn;
    if warning_injected {
        *state.anomaly_warnings_injected() += 1;
    }

    Some(ToolCallBudgetWarningObservation {
        observed_count: current_tool_call_count,
        threshold,
        warning_injected,
    })
}

/// `buildRepeatedToolCallReminderBody`.
pub fn build_repeated_tool_call_reminder_body(tool_name: &str, observed_count: i64) -> String {
    [
        format!("You have called {tool_name} with the same input {observed_count} times in a row."),
        "Do not repeat the exact same tool call again unless the user explicitly asked you to retry it unchanged.".to_string(),
        "Use the existing result to take a different next step, explain the blocker, or ask the user for guidance.".to_string(),
    ]
    .join("\n")
}

/// `buildToolCallBudgetReminderBody`.
pub fn build_tool_call_budget_reminder_body(observed_count: i64) -> String {
    [
        format!("This turn has already made {observed_count} tool calls."),
        "Do not keep calling tools reflexively. Use the gathered results to choose a different next step, summarize the blocker, or ask the user for guidance if you are stuck.".to_string(),
    ]
    .join("\n")
}

/// `buildRepeatedToolCallSignature`: the quoted tool name and the input with sorted keys.
fn build_repeated_tool_call_signature(tool_name: &str, input: &Value) -> String {
    format!("{}:{}", quote(tool_name), stable_json(input))
}

/// `stableJson`: JSON with the keys of every object sorted. The depth is bounded by the JSON
/// parser that produced the input (serde_json's nesting limit).
fn stable_json(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(stable_json).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(record) => {
            let mut keys: Vec<&String> = record.keys().collect();
            keys.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
            let entries: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", quote(key), stable_json(&record[key])))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        _ => to_string(value),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Default)]
    struct State {
        anomaly_warnings_injected: i64,
        repeated_tool_call_signature: Option<String>,
        repeated_tool_call_streak_count: i64,
    }

    impl RepeatedToolCallWarningState for State {
        fn anomaly_warnings_injected(&mut self) -> &mut i64 {
            &mut self.anomaly_warnings_injected
        }
        fn repeated_tool_call_signature(&mut self) -> &mut Option<String> {
            &mut self.repeated_tool_call_signature
        }
        fn repeated_tool_call_streak_count(&mut self) -> &mut i64 {
            &mut self.repeated_tool_call_streak_count
        }
    }

    fn call(id: &str, name: &str, input: Value) -> ModelToolCall {
        ModelToolCall {
            id: id.to_string(),
            name: name.to_string(),
            input,
            provider_executed: None,
        }
    }

    fn patch(
        tool_call: Option<i64>,
        repeated: Option<i64>,
        max: Option<i64>,
    ) -> ModelAnomalyGuardConfigPatch {
        ModelAnomalyGuardConfigPatch {
            tool_call_warning_threshold: tool_call,
            repeated_tool_call_warning_threshold: repeated,
            max_budget_warnings_per_turn: max,
        }
    }

    fn observation(
        count: i64,
        threshold: i64,
        id: &str,
        name: &str,
        injected: bool,
    ) -> RepeatedToolCallWarningObservation {
        RepeatedToolCallWarningObservation {
            observed_count: count,
            threshold,
            tool_call_id: id.to_string(),
            tool_name: name.to_string(),
            warning_injected: injected,
        }
    }

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn repeated_calls_reach_the_threshold_once() {
        let mut state = State::default();
        let first = detect_repeated_tool_call_warnings(
            &[
                call("c1", "Read", json!({"b": 2, "a": 1})),
                call("c2", "Read", json!({"a": 1, "b": 2})),
                call("c3", "Read", json!({"a": 1, "b": 2})),
                call("c4", "Read", json!({"a": 1, "b": 2})),
            ],
            &mut state,
            None,
        );
        assert_eq!(first, [observation(3, 3, "c3", "Read", true)]);
        assert_eq!(state.anomaly_warnings_injected, 1);
        assert_eq!(state.repeated_tool_call_streak_count, 4);
        assert_eq!(
            state.repeated_tool_call_signature.as_deref(),
            Some("\"Read\":{\"a\":1,\"b\":2}")
        );

        let config = patch(None, Some(2), Some(1));
        let second = detect_repeated_tool_call_warnings(
            &[
                call("c5", "Read", json!({"a": 2})),
                call("c6", "Read", json!({"a": 2})),
            ],
            &mut state,
            Some(&config),
        );
        assert_eq!(second, [observation(2, 2, "c6", "Read", false)]);
        assert_eq!(state.anomaly_warnings_injected, 1);
        assert_eq!(state.repeated_tool_call_streak_count, 2);
        assert_eq!(
            state.repeated_tool_call_signature.as_deref(),
            Some("\"Read\":{\"a\":2}")
        );

        let off = patch(None, Some(0), None);
        assert!(
            detect_repeated_tool_call_warnings(
                &[call("c7", "Read", json!(1))],
                &mut state,
                Some(&off)
            )
            .is_empty()
        );
    }

    #[test]
    fn nested_inputs_compare_with_sorted_keys() {
        let mut state = State::default();
        let config = patch(None, Some(2), None);
        let observations = detect_repeated_tool_call_warnings(
            &[
                call("n1", "Bash", json!({"cmd": ["ls", {"z": null, "y": 1.5}]})),
                call("n2", "Bash", json!({"cmd": ["ls", {"y": 1.5, "z": null}]})),
                call("n3", "Grep", json!({"cmd": ["ls", {"y": 1.5, "z": null}]})),
            ],
            &mut state,
            Some(&config),
        );
        assert_eq!(observations, [observation(2, 2, "n2", "Bash", true)]);
        assert_eq!(state.anomaly_warnings_injected, 1);
        assert_eq!(state.repeated_tool_call_streak_count, 1);
        assert_eq!(
            state.repeated_tool_call_signature.as_deref(),
            Some("\"Grep\":{\"cmd\":[\"ls\",{\"y\":1.5,\"z\":null}]}")
        );
    }

    #[test]
    fn budget_warnings_fire_when_the_threshold_is_crossed() {
        let mut state = State::default();
        assert_eq!(
            detect_tool_call_budget_warning(10, 2, &mut state, None),
            None
        );
        let five = patch(Some(5), None, None);
        assert_eq!(
            detect_tool_call_budget_warning(4, 2, &mut state, Some(&five)),
            None
        );
        assert_eq!(
            detect_tool_call_budget_warning(6, 2, &mut state, Some(&five)),
            Some(ToolCallBudgetWarningObservation {
                observed_count: 6,
                threshold: 5,
                warning_injected: true,
            })
        );
        let capped = patch(Some(5), None, Some(1));
        assert_eq!(
            detect_tool_call_budget_warning(5, 1, &mut state, Some(&capped)),
            Some(ToolCallBudgetWarningObservation {
                observed_count: 5,
                threshold: 5,
                warning_injected: false,
            })
        );
        assert_eq!(
            detect_tool_call_budget_warning(8, 2, &mut state, Some(&five)),
            None
        );
        assert_eq!(state.anomaly_warnings_injected, 1);
        assert_eq!(state.repeated_tool_call_streak_count, 0);
    }

    #[test]
    fn reminder_bodies() {
        assert_eq!(
            build_repeated_tool_call_reminder_body("Read", 3),
            "You have called Read with the same input 3 times in a row.\nDo not repeat the exact same tool call again unless the user explicitly asked you to retry it unchanged.\nUse the existing result to take a different next step, explain the blocker, or ask the user for guidance."
        );
        assert_eq!(
            build_tool_call_budget_reminder_body(40),
            "This turn has already made 40 tool calls.\nDo not keep calling tools reflexively. Use the gathered results to choose a different next step, summarize the blocker, or ask the user for guidance if you are stuck."
        );
    }
}
