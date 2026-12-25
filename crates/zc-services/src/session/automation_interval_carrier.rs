//! Port of `packages/services/src/session/automationIntervalCarrier.ts` (72 lines).
//!
//! The session's cron tool and the interface hand over a custom repetition as a pair, the unit and
//! the interval. The service checks the pair again, so that an old client or an internal call that
//! went around the protocol cannot store an interval the interface has no meaning for.
//!
//! Differences:
//! - `interval`, `relativeDelayMinutes` and `maxRuns` are f64 in the input, as the original takes
//!   any number and refuses a fraction itself. An absent and a null `maxRuns` are both `None`: the
//!   original asks only whether it is a number.
//! - The Chinese texts are written as escapes with the original's line beside them.
//!
//! No type here can hold a user's text or a credential.
//!
//! Proven by the 26 `carrier` and 4 `force` rows of lanes/t26/group_j_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The rows say `hour` and `day` for the unit,
//! words outside the protocol's set; the original asks only whether a unit is there, and the tests
//! put `hourly` and `daily` in their place.

use std::fmt;

use zc_json::Maybe;
use zc_shared::automation_types::{
    ZCodeAutomationIntervalUnit, ZCodeAutomationScheduleRule, ZCodeAutomationUpdateParams,
};

/// The pair is incomplete, out of range or beside a field that excludes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidAutomationIntervalCarrierError(pub String);

impl fmt::Display for InvalidAutomationIntervalCarrierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Line 13: "invalid input of a custom repetition:".
        write!(
            f,
            "\u{975e}\u{6cd5}\u{7684}\u{81ea}\u{5b9a}\u{4e49}\u{91cd}\u{590d}\u{5165}\u{53c2}\
             \u{ff1a}{}",
            self.0
        )
    }
}

impl std::error::Error for InvalidAutomationIntervalCarrierError {}

/// The fields the check looks at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AutomationIntervalCarrierInput<'a> {
    /// The unit of the pair.
    pub interval_unit: Option<ZCodeAutomationIntervalUnit>,
    /// The interval of the pair.
    pub interval: Option<f64>,
    /// A rule handed over directly; `Null` clears the stored one.
    pub schedule_rule: Maybe<&'a ZCodeAutomationScheduleRule>,
    /// The delay of a task that runs once.
    pub relative_delay_minutes: Option<f64>,
    /// Whether the task repeats.
    pub recurring: Option<bool>,
    /// The most runs, when they are limited.
    pub max_runs: Option<f64>,
}

/// The largest interval the session side accepts. The management page keeps its own, wider limit
/// for the rules it stored before.
const MAX_SESSION_AUTOMATION_INTERVAL: f64 = 200.0;

fn refuse(reason: &str) -> Result<(), InvalidAutomationIntervalCarrierError> {
    Err(InvalidAutomationIntervalCarrierError(reason.to_string()))
}

/// Checks the pair and what stands beside it.
pub fn assert_valid_automation_interval_carrier(
    input: &AutomationIntervalCarrierInput<'_>,
) -> Result<(), InvalidAutomationIntervalCarrierError> {
    let has_unit = input.interval_unit.is_some();
    if has_unit != input.interval.is_some() {
        // Line 36: "intervalUnit and interval must be submitted together or left out together".
        return refuse(
            "intervalUnit \u{4e0e} interval \u{5fc5}\u{987b}\u{540c}\u{65f6}\u{63d0}\u{4ea4}\
             \u{6216}\u{540c}\u{65f6}\u{7701}\u{7565}",
        );
    }
    if input.interval.is_some_and(|interval| {
        interval.fract() != 0.0 || !(1.0..=MAX_SESSION_AUTOMATION_INTERVAL).contains(&interval)
    }) {
        // Line 43: "interval must be an integer of 1-200".
        return refuse("interval \u{5fc5}\u{987b}\u{662f} 1-200 \u{7684}\u{6574}\u{6570}");
    }
    if !has_unit {
        return Ok(());
    }
    if input.relative_delay_minutes.is_some() {
        // Line 47: "intervalUnit is a periodic carrier, it cannot be submitted together with a
        // relativeDelayMinutes that runs once".
        return refuse(
            "intervalUnit \u{662f}\u{5468}\u{671f} carrier\u{ff0c}\u{4e0d}\u{80fd}\u{4e0e}\
             \u{4e00}\u{6b21}\u{6027} relativeDelayMinutes \u{540c}\u{65f6}\u{63d0}\u{4ea4}",
        );
    }
    if input.schedule_rule.is_specified() {
        // Line 52: "an intervalUnit carrier cannot be submitted together with a scheduleRule handed
        // over directly". A null rule clears the stored one, so it excludes the pair as well.
        return refuse(
            "intervalUnit carrier \u{4e0d}\u{80fd}\u{4e0e}\u{76f4}\u{4f20} scheduleRule \
             \u{540c}\u{65f6}\u{63d0}\u{4ea4}",
        );
    }
    // The pair means endless repetition. With `recurring: false` or a limit of runs the repository
    // would end the task after its first or last run and leave a rule that says otherwise.
    if input.recurring == Some(false) {
        // Line 58: "an intervalUnit carrier must use recurring=true".
        return refuse("intervalUnit carrier \u{5fc5}\u{987b}\u{4f7f}\u{7528} recurring=true");
    }
    if input.max_runs.is_some() {
        // Line 62: "an intervalUnit carrier cannot be submitted together with a finite maxRuns".
        return refuse(
            "intervalUnit carrier \u{4e0d}\u{80fd}\u{4e0e}\u{6709}\u{9650} maxRuns \
             \u{540c}\u{65f6}\u{63d0}\u{4ea4}",
        );
    }
    Ok(())
}

/// An update by the pair also switches the task to endless repetition, in one step, so that the
/// rule and the task's way of life stay together.
pub fn force_interval_carrier_recurring(
    params: ZCodeAutomationUpdateParams,
) -> ZCodeAutomationUpdateParams {
    ZCodeAutomationUpdateParams {
        recurring: Some(true),
        max_runs: Maybe::Null,
        ..params
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_j_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// A number of a row; `NaN` and `Infinity` stand as their names.
    fn number(value: Option<&Value>) -> Option<f64> {
        let value = value?;
        match value.as_str() {
            Some(name) => Some(name.parse().expect("the name of a number")),
            None => value.as_f64(),
        }
    }

    #[test]
    fn a_pair_is_checked_as_in_the_original() {
        let rule = ZCodeAutomationScheduleRule {
            unit: ZCodeAutomationIntervalUnit::Hourly,
            interval: 2,
            hour: 0,
            minute: 0,
            anchor_at: 0,
            weekdays: None,
            month_days: None,
            months: None,
            monthly_mode: None,
        };
        let rows = rows("carrier");
        assert_eq!(rows.len(), 26);
        for (at, row) in rows.iter().enumerate() {
            let input = &row["input"];
            let answer =
                assert_valid_automation_interval_carrier(&AutomationIntervalCarrierInput {
                    interval_unit: input
                        .get("intervalUnit")
                        .map(|_| ZCodeAutomationIntervalUnit::Hourly),
                    interval: number(input.get("interval")),
                    schedule_rule: match input.get("scheduleRule") {
                        None => Maybe::Absent,
                        Some(Value::Null) => Maybe::Null,
                        Some(_) => Maybe::Value(&rule),
                    },
                    relative_delay_minutes: number(input.get("relativeDelayMinutes")),
                    recurring: input.get("recurring").and_then(Value::as_bool),
                    max_runs: number(input.get("maxRuns")),
                });
            let message = answer.err().map(|error| error.to_string());
            assert_eq!(
                row["error"]["message"].as_str(),
                message.as_deref(),
                "row {at}"
            );
        }
    }

    #[test]
    fn an_update_by_the_pair_repeats_without_end() {
        let rows = rows("force");
        assert_eq!(rows.len(), 4);
        for (at, row) in rows.iter().enumerate() {
            let read = |value: &Value| -> ZCodeAutomationUpdateParams {
                let mut value = value.clone();
                if let Some(unit) = value.get_mut("intervalUnit") {
                    *unit = Value::from("daily");
                }
                serde_json::from_value(value).expect("the parameters of an update")
            };
            let answer = force_interval_carrier_recurring(read(&row["params"]));
            assert!(answer == read(&row["answer"]), "row {at}");
        }
    }
}
