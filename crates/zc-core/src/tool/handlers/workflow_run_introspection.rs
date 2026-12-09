//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-run-introspection.ts`
//! (152 lines): the pieces ListWorkflowRuns and GetWorkflowRun share: the two business
//! failures, the steering text of both descriptions, and the model-facing formatters of
//! timestamps, durations, ages, counts and XML-ish attributes.
//!
//! Differences: numbers are `f64` (JavaScript numbers); `new Date(ms).toISOString()` is
//! `zc_json::date::to_iso_checked` of the truncated value (the `catch` branch is its `None`).
//! `workflowRunAttribute`'s `string | number | boolean` value is [`WorkflowRunAttributeValue`].
//! The re-export `escapeXml as escapeWorkflowRunText` is a `pub use`.

use std::sync::OnceLock;

use zc_json::date::to_iso_checked;
use zc_json::number::to_js_string;
use zc_regex::JsRegex;

pub use crate::runtime_task::notification::escape_xml as escape_workflow_run_text;
use crate::runtime_task::notification::escape_xml;
use crate::tool::types::ToolHandlerFailure;

/// `WORKFLOW_RUN_INTROSPECTION_ERROR_CODE`.
const ERROR_CODE_INTROSPECTION_UNAVAILABLE: i64 = 1;
const ERROR_CODE_RUN_NOT_FOUND: i64 = 2;

/// `workflowIntrospectionUnavailableFailure()`: never a silent empty list.
pub fn workflow_introspection_unavailable_failure() -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: ERROR_CODE_INTROSPECTION_UNAVAILABLE,
        message: "workflow_introspection_unavailable: this session cannot read workflow runs \u{2014} workflow execution is not available here, so no run history is reachable. This is a capability gap, not an empty project.".to_string(),
    }
}

/// `workflowRunNotFoundFailure(runId)`.
pub fn workflow_run_not_found_failure(run_id: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: ERROR_CODE_RUN_NOT_FOUND,
        message: format!(
            "run_not_found: no workflow run with ID {run_id} exists for this project. Use ListWorkflowRuns to see the runs that do."
        ),
    }
}

/// `WORKFLOW_RUN_INTROSPECTION_STEERING`: the asynchronous guidance both descriptions share.
pub const WORKFLOW_RUN_INTROSPECTION_STEERING: &str = "Runs this session starts settle on their own: you receive a completion notification carrying the final output. Do NOT poll this tool while waiting for one \u{2014} continue with other work.\n\
Reach for it when: (a) the user asks how a workflow is going, (b) you want to review this project's earlier runs, including ones other sessions started, (c) a completion notification was truncated and you need the run's full record by ID.";

/// `formatWorkflowRunTimestamp(epochMs)`: epoch ms to ISO 8601 (UTC); a bad value falls back to
/// the raw number.
pub fn format_workflow_run_timestamp(epoch_ms: f64) -> String {
    if !epoch_ms.is_finite() {
        return to_js_string(epoch_ms);
    }
    let truncated = epoch_ms.trunc();
    if truncated.abs() > i64::MAX as f64 {
        return to_js_string(epoch_ms);
    }
    match to_iso_checked(truncated as i64) {
        Some(iso) => iso,
        None => to_js_string(epoch_ms),
    }
}

/// `DURATION_MS`.
const DURATION_SECOND: f64 = 1_000.0;
const DURATION_MINUTE: f64 = 60_000.0;
const DURATION_HOUR: f64 = 3_600_000.0;
const DURATION_DAY: f64 = 86_400_000.0;

/// `padTwo(value)`.
fn pad_two(value: f64) -> String {
    if value < 10.0 {
        format!("0{}", to_js_string(value))
    } else {
        to_js_string(value)
    }
}

/// `formatWorkflowRunDuration(ms)`: two levels only (`40s` / `5m 10s` / `2h 15m` / `3d 2h`);
/// non-finite and negative values fold to 0.
pub fn format_workflow_run_duration(ms: f64) -> String {
    let total = if ms.is_finite() && ms > 0.0 { ms } else { 0.0 };
    if total < DURATION_MINUTE {
        return format!("{}s", to_js_string((total / DURATION_SECOND).floor()));
    }
    if total < DURATION_HOUR {
        let minutes = (total / DURATION_MINUTE).floor();
        let seconds = ((total % DURATION_MINUTE) / DURATION_SECOND).floor();
        return format!("{}m {}s", to_js_string(minutes), pad_two(seconds));
    }
    if total < DURATION_DAY {
        let hours = (total / DURATION_HOUR).floor();
        let minutes = ((total % DURATION_HOUR) / DURATION_MINUTE).floor();
        return format!("{}h {}m", to_js_string(hours), pad_two(minutes));
    }
    let days = (total / DURATION_DAY).floor();
    let hours = ((total % DURATION_DAY) / DURATION_HOUR).floor();
    format!("{}d {}h", to_js_string(days), to_js_string(hours))
}

/// `formatRelativeAge(now, at)`: `None` when the age cannot be told.
pub fn format_relative_age(now: f64, at: Option<f64>) -> Option<String> {
    let at = at?;
    if !at.is_finite() || !now.is_finite() {
        return None;
    }
    Some(format!("{} ago", format_workflow_run_duration(now - at)))
}

/// `formatWorkflowRunInstant(now, at)`.
pub fn format_workflow_run_instant(now: f64, at: f64) -> String {
    let age = format_relative_age(now, Some(at));
    let iso = format_workflow_run_timestamp(at);
    match age {
        None => iso,
        Some(age) => format!("{iso} ({age})"),
    }
}

fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
    slot.get_or_init(|| JsRegex::new(pattern, flags).expect("the pattern is a valid expression"))
}

/// `formatWorkflowRunCount(value)`: thousands separators inserted by hand.
pub fn format_workflow_run_count(value: f64) -> String {
    static THOUSANDS: OnceLock<JsRegex> = OnceLock::new();
    if !value.is_finite() {
        return to_js_string(value);
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let digits = to_js_string(value.abs().trunc());
    format!(
        "{sign}{}",
        regex(&THOUSANDS, r"\B(?=(\d{3})+(?!\d))", "gu").replace_all(&digits, ",")
    )
}

/// The value of `workflowRunAttribute` (`string | number | boolean`).
#[derive(Debug, Clone, PartialEq)]
pub enum WorkflowRunAttributeValue<'a> {
    Text(&'a str),
    Number(f64),
    Boolean(bool),
}

/// `workflowRunAttribute(name, value)`: whitespace folded to one space, then escaped.
pub fn workflow_run_attribute(name: &str, value: WorkflowRunAttributeValue<'_>) -> String {
    static WHITESPACE: OnceLock<JsRegex> = OnceLock::new();
    let text = match value {
        WorkflowRunAttributeValue::Text(text) => regex(&WHITESPACE, r"\s+", "gu")
            .replace_all(text, " ")
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_string(),
        WorkflowRunAttributeValue::Number(number) => to_js_string(number),
        WorkflowRunAttributeValue::Boolean(boolean) => boolean.to_string(),
    };
    format!("{name}=\"{}\"", escape_xml(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t14/scratch/introspection_probe.ts.
    #[test]
    fn the_formatters_answer_as_the_original() {
        assert_eq!(format_workflow_run_duration(40_500.0), "40s");
        assert_eq!(format_workflow_run_duration(310_000.0), "5m 10s");
        assert_eq!(format_workflow_run_duration(65_000.0), "1m 05s");
        assert_eq!(format_workflow_run_duration(8_100_000.0), "2h 15m");
        assert_eq!(format_workflow_run_duration(266_400_000.0), "3d 2h");
        assert_eq!(format_workflow_run_duration(-5.0), "0s");
        assert_eq!(format_workflow_run_count(1_234_567.0), "1,234,567");
        assert_eq!(format_workflow_run_count(-999.0), "-999");
        assert_eq!(
            format_workflow_run_timestamp(0.0),
            "1970-01-01T00:00:00.000Z"
        );
        assert_eq!(format_workflow_run_timestamp(f64::NAN), "NaN");
        assert_eq!(format_workflow_run_timestamp(9e15), "9000000000000000");
        assert_eq!(
            format_workflow_run_instant(61_000.0, 0.0),
            "1970-01-01T00:00:00.000Z (1m 01s ago)"
        );
        assert_eq!(format_relative_age(1.0, None), None);
        assert_eq!(
            workflow_run_attribute("label", WorkflowRunAttributeValue::Text(" a\n b <c> ")),
            "label=\"a b &lt;c&gt;\""
        );
        assert_eq!(
            workflow_run_attribute("n", WorkflowRunAttributeValue::Number(3.0)),
            "n=\"3\""
        );
    }
}
