//! Port of `packages/services/src/session/automationCronValidation.ts` (85 lines).
//!
//! What an automation may be given: a cron expression that parses, a repeat rule whose numbers and
//! lists fit its unit.
//!
//! Differences:
//! - The rule's type holds whole numbers and known names alone, so a fraction, a negative number,
//!   an unknown unit or an unknown `monthlyMode` is refused where the rule is read and never
//!   reaches [`assert_valid_automation_schedule_rule`]; the reasons of lines 42 and 63 have no
//!   counterpart here.
//! - [`read_automation_schedule_rule`] is that reading and has no counterpart in the original, which
//!   looks at no anchor here: an `anchorAt` that is absent, null or any number passes there and
//!   passes here. automationService.ts writes its own instant over it (line 154 on create, lines
//!   280 to 285 on update), so the caller of the reading hands that instant in.
//! - A date with slashes and a time is no valid expression here, see `zc_libs::cron`.
//!
//! Proven by lanes/t26/session_cron_probe.out, written by the original (105 `expr` rows and 91
//! `rule` rows), and by the 24 rows of lanes/t26/automation_anchor_probe.out: what the original's
//! service stores for each form of the anchor.

use std::fmt;

use serde::Deserialize;
use serde_json::Value;
use zc_libs::cron;
use zc_shared::automation_types::{
    ZCodeAutomationIntervalUnit, ZCodeAutomationMonthlyMode, ZCodeAutomationScheduleRule,
};

/// The most months between two rounds of a monthly rule.
const MAX_MONTHLY_INTERVAL: u64 = 1200;

/// Whether the expression parses.
pub fn is_valid_cron_expr(cron_expr: &str) -> bool {
    cron::is_valid(cron_expr)
}

/// A repeat rule that cannot be scheduled, with its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidAutomationScheduleRuleError(pub String);

impl fmt::Display for InvalidAutomationScheduleRuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Line 18: "invalid schedule rule of a timed task:".
        write!(
            f,
            "\u{975e}\u{6cd5}\u{7684}\u{5b9a}\u{65f6}\u{4efb}\u{52a1}\u{8c03}\u{5ea6}\u{89c4}\
             \u{5219}\u{ff1a}{}",
            self.0
        )
    }
}

impl std::error::Error for InvalidAutomationScheduleRuleError {}

fn refuse(reason: &str) -> Result<(), InvalidAutomationScheduleRuleError> {
    Err(InvalidAutomationScheduleRuleError(reason.to_string()))
}

/// Reads a rule as a caller hands it in. `anchor_at` is the instant that the service writes over the
/// rule's own anchor, so an anchor that is absent, null or any number is taken; every other member
/// is refused when the type cannot hold it.
pub fn read_automation_schedule_rule(
    rule: &Value,
    anchor_at: i64,
) -> Result<ZCodeAutomationScheduleRule, serde_json::Error> {
    let mut rule = rule.clone();
    if let Some(members) = rule.as_object_mut()
        && matches!(
            members.get("anchorAt"),
            None | Some(Value::Null | Value::Number(_))
        )
    {
        members.insert("anchorAt".to_string(), anchor_at.into());
    }
    ZCodeAutomationScheduleRule::deserialize(rule)
}

/// A list that is given must hold something, and every entry must lie between the two bounds.
fn fits(list: &Option<Vec<u64>>, min: u64, max: u64) -> bool {
    list.as_ref().is_none_or(|entries| {
        !entries.is_empty() && entries.iter().all(|entry| (min..=max).contains(entry))
    })
}

fn is_given(list: &Option<Vec<u64>>) -> bool {
    list.as_ref().is_some_and(|entries| !entries.is_empty())
}

/// Refuses a rule that cannot be scheduled; the first broken check gives the reason.
pub fn assert_valid_automation_schedule_rule(
    rule: &ZCodeAutomationScheduleRule,
) -> Result<(), InvalidAutomationScheduleRuleError> {
    let monthly = rule.unit == ZCodeAutomationIntervalUnit::Monthly;
    if rule.interval == 0 {
        // Line 45: "must be a positive whole number".
        return refuse("interval \u{5fc5}\u{987b}\u{662f}\u{6b63}\u{6574}\u{6570}");
    }
    if monthly && rule.interval > MAX_MONTHLY_INTERVAL {
        // Line 49: "cannot exceed".
        return refuse("monthly interval \u{4e0d}\u{80fd}\u{8d85}\u{8fc7} 1200");
    }
    if rule.hour > 23 {
        // Line 53: "must be a whole number of 0-23".
        return refuse("hour \u{5fc5}\u{987b}\u{662f} 0-23 \u{7684}\u{6574}\u{6570}");
    }
    if rule.minute > 59 {
        // Line 56: "must be a whole number of 0-59".
        return refuse("minute \u{5fc5}\u{987b}\u{662f} 0-59 \u{7684}\u{6574}\u{6570}");
    }
    if !fits(&rule.weekdays, 0, 6) {
        // Line 66: "must be a list of whole numbers of 0-6 that is not empty".
        return refuse(
            "weekdays \u{5fc5}\u{987b}\u{662f} 0-6 \
             \u{7684}\u{975e}\u{7a7a}\u{6574}\u{6570}\u{6570}\u{7ec4}",
        );
    }
    if rule.unit == ZCodeAutomationIntervalUnit::Weekly && !is_given(&rule.weekdays) {
        // Line 69: "a weekly rule must hold valid weekdays".
        return refuse(
            "weekly \u{89c4}\u{5219}\u{5fc5}\u{987b}\u{5305}\u{542b}\u{6709}\u{6548}\u{7684} \
             weekdays",
        );
    }
    if monthly {
        if rule.monthly_mode == Some(ZCodeAutomationMonthlyMode::Weekday) {
            if !is_given(&rule.weekdays) {
                // Line 73: "a monthly weekday rule must hold valid weekdays".
                return refuse(
                    "monthly weekday \
                     \u{89c4}\u{5219}\u{5fc5}\u{987b}\u{5305}\u{542b}\u{6709}\u{6548}\u{7684} \
                     weekdays",
                );
            }
        } else if !is_given(&rule.month_days) {
            // Line 76: "a monthly date rule must hold valid monthDays".
            return refuse(
                "monthly date \
                 \u{89c4}\u{5219}\u{5fc5}\u{987b}\u{5305}\u{542b}\u{6709}\u{6548}\u{7684} \
                 monthDays",
            );
        }
    }
    if !fits(&rule.months, 1, 12) {
        // Line 80: "must be a list of whole numbers of 1-12 that is not empty".
        return refuse(
            "months \u{5fc5}\u{987b}\u{662f} 1-12 \
             \u{7684}\u{975e}\u{7a7a}\u{6574}\u{6570}\u{6570}\u{7ec4}",
        );
    }
    if !fits(&rule.month_days, 1, 31) {
        // Line 83: "must be a list of whole numbers of 1-31 that is not empty".
        return refuse(
            "monthDays \u{5fc5}\u{987b}\u{662f} 1-31 \
             \u{7684}\u{975e}\u{7a7a}\u{6574}\u{6570}\u{6570}\u{7ec4}",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/session_cron_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn an_expression_is_valid_when_the_original_says_so() {
        let rows = rows("expr");
        assert_eq!(rows.len(), 105);
        let differ: Vec<String> = rows
            .iter()
            .filter(|row| {
                let input = row["input"].as_str().expect("a text");
                row["valid"].as_bool() != Some(is_valid_cron_expr(input))
            })
            .map(|row| {
                format!(
                    "{} {} original {}",
                    row["group"], row["input"], row["valid"]
                )
            })
            .collect();
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    #[test]
    fn a_rule_is_refused_with_the_reason_of_the_original() {
        let rows = rows("rule");
        assert_eq!(rows.len(), 91);
        let mut unread = 0;
        for (index, row) in rows.iter().enumerate() {
            let Ok(rule) = read_automation_schedule_rule(&row["input"], 0) else {
                unread += 1;
                assert!(row["error"].is_string(), "rule row {index} is accepted");
                continue;
            };
            let error = assert_valid_automation_schedule_rule(&rule)
                .err()
                .map(|error| error.to_string());
            assert_eq!(error.as_deref(), row["error"].as_str(), "rule row {index}");
        }
        assert_eq!(unread, 18);
    }

    #[test]
    fn a_rule_is_stored_with_the_instant_of_the_service_whatever_its_anchor() {
        const ANCHORS: &str = include_str!("../../../../lanes/t26/automation_anchor_probe.out");
        let mut count = 0;
        for line in ANCHORS.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] == "meta" {
                continue;
            }
            count += 1;
            let stored = row["calls"]
                .as_array()
                .expect("calls")
                .iter()
                .flat_map(|call| call["given"].as_array().expect("arguments"))
                .map(|given| &given["scheduleRule"])
                .find(|rule| rule.is_object())
                .expect("a stored rule");
            let anchor_at = stored["anchorAt"].as_i64().expect("an instant");
            let rule = read_automation_schedule_rule(&row["rule"], anchor_at)
                .unwrap_or_else(|error| panic!("anchor row {count}: {error}"));
            assert_eq!(assert_valid_automation_schedule_rule(&rule), Ok(()));
            assert_eq!(
                serde_json::to_value(&rule).expect("a rule is JSON"),
                *stored,
                "anchor row {count}"
            );
        }
        assert_eq!(count, 24);
    }

    #[test]
    fn an_anchor_that_is_no_number_is_refused() {
        let mut rule = rows("rule")[0]["input"].clone();
        assert!(read_automation_schedule_rule(&rule, 0).is_ok());
        rule["anchorAt"] = "1".into();
        assert!(read_automation_schedule_rule(&rule, 0).is_err());
        assert!(read_automation_schedule_rule(&Value::Null, 0).is_err());
    }
}
