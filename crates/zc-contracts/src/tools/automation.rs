//! Port of `apps/zcode-cli/packages/contracts/src/tools/automation.ts`: the cron automation tools,
//! session-level scheduled task management (CronCreate, CronUpdate, CronList, CronDelete).
//!
//! Differences from the TypeScript:
//! - The `*JsonSchema` constants are functions.
//! - `hasRelativeDelayMinutes(input)` takes the `delayMinutes` field (absent, `null` or a
//!   number) as a [`Maybe`]; the refinements apply the same test to the parsed JSON value.
//! - Descriptions keep their characters exactly; em dashes are written `\u{2014}`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_schema::{PathSegment, RefineParams, Schema, array, boolean, enum_, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

fn non_empty_string() -> Schema {
    string().trim().min(1)
}

// contracts still uses zod 3 while the shared protocol uses zod 4; schema instances of the two
// versions cannot be composed. The field contract matches the shared ModelSelection leaf for
// leaf; delete this local declaration once the zod versions are unified.
fn cron_model_selection_schema() -> Schema {
    object([
        ("providerId", non_empty_string()),
        ("modelId", non_empty_string()),
        (
            "options",
            object([
                ("reasoningLevel", non_empty_string().optional()),
                ("maxOutputTokens", number().int().positive().optional()),
            ])
            .strict()
            .optional(),
        ),
    ])
    .strict()
}

/// The `options` of [`CronModelSelection`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronModelSelectionOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<i64>,
}

/// The type inferred from `cronModelSelectionSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronModelSelection {
    pub provider_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<CronModelSelectionOptions>,
}

/// The single rule for telling a relative task: only an explicit positive integer is a relative
/// delay. `delayMinutes` used to be a required nullable, which forced ordinary cron creation to
/// pass `null` explicitly: old callers that omit the field, and providers that do not reliably
/// keep `null`, failed to parse outright, or under a `!== null` test took `undefined` down the
/// relative branch and turned a recurring task into a one-shot. `undefined` and `null` both mean
/// "not relative", backward compatible with the existing `{ cron, prompt, title }` protocol.
pub fn has_relative_delay_minutes(delay_minutes: &Maybe<i64>) -> bool {
    delay_minutes.is_value()
}

/// [`has_relative_delay_minutes`] on a parsed input value.
fn has_relative_delay(input: &Value) -> bool {
    input.get("delayMinutes").is_some_and(Value::is_number)
}

/// `input[key] !== undefined` on a parsed input value (`null` counts as defined).
fn defined(input: &Value, key: &str) -> bool {
    input.get(key).is_some()
}

fn at(message: &str, key: &str) -> RefineParams {
    RefineParams::new()
        .message(message)
        .path(vec![PathSegment::Key(key.to_string())])
}

fn interval_unit_schema() -> Schema {
    enum_(&["minute", "hourly", "daily", "weekly", "monthly", "yearly"])
}

fn interval_schema() -> Schema {
    number().int().min(1).max(200)
}

/// The input of CronCreate.
pub fn cron_create_input_schema() -> Schema {
    object([
        (
            "cron",
            non_empty_string().optional().describe(
                "Standard 5-field cron expression in the user's local timezone: minute hour day-of-month month day-of-week. Use it only for an absolute named date/time or a recurring schedule; required unless delayMinutes is set. For any relative delay such as 'in 8 minutes'/'8分钟后' or 'in 2 hours'/'2小时后', omit cron and use delayMinutes instead \u{2014} never convert a relative phrase into a fixed clock time or calendar date, because a just-passed one-shot time silently rolls a full year forward. Examples: '*/20 * * * *' means every 20 minutes, '0 * * * *' means hourly, and '0 9 * * 1-5' means weekdays at 09:00. Do not convert to UTC.",
            ),
        ),
        (
            "delayMinutes",
            number().int().positive().max(525_600).nullable().optional().describe(
                "For any relative delay from now \u{2014} 'in 3 minutes' (3), '8分钟后' (8), 'in 2 hours' (120), 'later'/'稍后' \u{2014} set the exact positive delay in whole minutes and omit cron. The host calculates the future local schedule from its real current clock, so never compute an absolute time or cron yourself. For an absolute named date/time or a recurring schedule, omit it (or set null) and provide cron.",
            ),
        ),
        (
            "prompt",
            non_empty_string().describe(
                "Complete prompt to send at every scheduled fire. Include all instructions needed when the automation runs. Describe the final work directly; do not ask it to create or schedule another automation or call CronCreate.",
            ),
        ),
        (
            "title",
            non_empty_string().describe(
                "Concise automation title that preserves the user's natural-language schedule phrase verbatim. For example, for '每20分钟提醒我喝水', use '每20分钟喝水提醒', not '喝水提醒'.",
            ),
        ),
        (
            "recurring",
            boolean().optional().describe(
                "true (default) repeats until paused or deleted. false creates a finite automation; without maxRuns it runs once.",
            ),
        ),
        (
            "maxRuns",
            number().int().positive().optional().describe(
                "Maximum successful scheduled dispatch count. Use only with recurring=false; omit for a one-shot automation (defaults to 1).",
            ),
        ),
        // The session-side "custom repeat" carrier. Every N minutes/hours/days/weeks/months/years
        // is expressed as intervalUnit + interval, as in the UI; the real interval is carried by
        // the host's scheduleRule and the cron is only a legal compatible display. The step
        // ceilings of the cron fields (minute 59, hour 24, day-of-month 31, month 12) must not
        // distort the real frequency. The carrier excludes delayMinutes (one-shot).
        (
            "intervalUnit",
            interval_unit_schema().optional().describe(
                "Custom recurring interval unit for every N minutes/hours/days/weeks/months/years. Pair with interval (1-200) for every N-unit request, even if cron can express N; submit a legal compatible cron whose time/day slots are used by the scheduleRule. Omit both for ordinary calendar cron schedules.",
            ),
        ),
        (
            "interval",
            interval_schema().optional().describe(
                "Integer interval from 1 to 200 paired with intervalUnit. The host carries the real interval via scheduleRule; the compatible cron is only a legal display expression. Must be set together with intervalUnit.",
            ),
        ),
    ])
    .strict()
    .refine(
        |input| has_relative_delay(input) || defined(input, "cron"),
        at("cron is required when delayMinutes is not set", "cron"),
    )
    .refine(
        |input| !has_relative_delay(input) || !defined(input, "cron"),
        at(
            "a relative delay must omit cron; the host computes the schedule from its real clock",
            "cron",
        ),
    )
    .refine(
        |input| !has_relative_delay(input) || input.get("recurring") != Some(&Value::Bool(true)),
        at(
            "a relative delay creates a one-shot automation and cannot use recurring=true",
            "recurring",
        ),
    )
    .refine(
        |input| !has_relative_delay(input) || !defined(input, "maxRuns"),
        at("a relative delay runs once and cannot use maxRuns", "maxRuns"),
    )
    // intervalUnit + interval is a recurring carrier and contradicts the one-shot relative
    // delayMinutes (recurring vs one-shot); passing both forms a contradictory state that the
    // contract layer must refuse (the service layer has its own domain defence).
    .refine(
        |input| !defined(input, "intervalUnit") || !has_relative_delay(input),
        at(
            "intervalUnit is a recurring carrier and cannot combine with a relative delayMinutes",
            "intervalUnit",
        ),
    )
    // intervalUnit and interval must come as a pair: one of them alone cannot fix the real
    // interval; refuse it.
    .refine(
        |input| defined(input, "intervalUnit") == defined(input, "interval"),
        at("intervalUnit and interval must be set together", "interval"),
    )
    // The carrier is by definition an endless long-period loop; one-shot or finite counts
    // contradict its scheduling semantics.
    .refine(
        |input| !defined(input, "intervalUnit") || input.get("recurring") != Some(&Value::Bool(false)),
        at("intervalUnit is a recurring carrier and requires recurring=true", "recurring"),
    )
    .refine(
        |input| !defined(input, "intervalUnit") || !defined(input, "maxRuns"),
        at("intervalUnit is a recurring carrier and cannot combine with maxRuns", "maxRuns"),
    )
}

/// `"minute" | "hourly" | "daily" | "weekly" | "monthly" | "yearly"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CronIntervalUnit {
    /// `"minute"`
    #[serde(rename = "minute")]
    Minute,
    /// `"hourly"`
    #[serde(rename = "hourly")]
    Hourly,
    /// `"daily"`
    #[serde(rename = "daily")]
    Daily,
    /// `"weekly"`
    #[serde(rename = "weekly")]
    Weekly,
    /// `"monthly"`
    #[serde(rename = "monthly")]
    Monthly,
    /// `"yearly"`
    #[serde(rename = "yearly")]
    Yearly,
}

/// The type inferred from [`cron_create_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronCreateInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub delay_minutes: Maybe<i64>,
    pub prompt: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_unit: Option<CronIntervalUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<i64>,
}

/// `CronCreateInputJsonSchema`.
pub fn cron_create_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_create_input_schema())
}

fn cron_update_input_object_schema() -> Schema {
    object([
        (
            "id",
            non_empty_string().describe("Automation id returned by CronCreate or CronList"),
        ),
        (
            "cron",
            non_empty_string().optional().describe(
                "Replacement standard 5-field cron expression in the user's local timezone. Omit to preserve the existing schedule. Do not convert to UTC.",
            ),
        ),
        (
            "prompt",
            non_empty_string().optional().describe(
                "Replacement prompt for future scheduled fires. Omit to preserve the existing prompt.",
            ),
        ),
        // With an optional title, a model that only changes cron/prompt leaves the old time or
        // the old task meaning in the title. A session update must submit the final title
        // explicitly, so the same in-place update persists it and echoes a consistent result.
        (
            "title",
            non_empty_string().describe(
                "Required synchronized automation title describing the task after this update. Keep the user's natural-language schedule phrase consistent with cron (for example, changing every 5 minutes to every 6 minutes must also change the title), and update the title when the prompt meaning changes.",
            ),
        ),
        (
            "recurring",
            boolean().optional().describe(
                "Replacement recurrence mode. true repeats indefinitely and clears any old finite maxRuns limit; false is finite. Do not combine true with a numeric maxRuns.",
            ),
        ),
        (
            "maxRuns",
            number().int().positive().nullable().optional().describe(
                "Replacement maximum successful scheduled dispatch count for recurring=false. null clears the existing limit and is valid only when recurring=true is included in the same update; when recurring=true is supplied without maxRuns, the service clears the old limit automatically.",
            ),
        ),
        // The custom-repeat carrier, with the same meaning as intervalUnit + interval on the
        // create side (every N units always runs through scheduleRule).
        (
            "intervalUnit",
            interval_unit_schema().optional().describe(
                "Switch this automation to a long recurring interval whose step exceeds a cron field ceiling (hourly N>24, daily N>31, etc.). Pair with interval and submit a legal compatible cron (omit cron to keep the existing schedule's minute).",
            ),
        ),
        (
            "interval",
            interval_schema().optional().describe(
                "Positive integer interval paired with intervalUnit. Must be set together with intervalUnit.",
            ),
        ),
    ])
    .strict()
}

const CRON_UPDATE_FIELDS: [&str; 7] = [
    "cron",
    "prompt",
    "title",
    "recurring",
    "maxRuns",
    "intervalUnit",
    "interval",
];

/// The input of CronUpdate: at least one field, plus the recurring/maxRuns and carrier
/// invariants.
pub fn cron_update_input_schema() -> Schema {
    cron_update_input_object_schema()
        .refine(
            |input| CRON_UPDATE_FIELDS.iter().any(|field| defined(input, field)),
            "CronUpdate requires at least one field to update",
        )
        .refine(
            |input| {
                input.get("maxRuns") != Some(&Value::Null)
                    || input.get("recurring") == Some(&Value::Bool(true))
            },
            at("Clearing maxRuns requires recurring=true in the same update", "maxRuns"),
        )
        .refine(
            |input| {
                input.get("recurring") != Some(&Value::Bool(true))
                    || !input.get("maxRuns").is_some_and(Value::is_number)
            },
            at("recurring=true cannot be combined with a numeric maxRuns", "maxRuns"),
        )
        // intervalUnit and interval must come as a pair (the same meaning as on the create side).
        .refine(
            |input| defined(input, "intervalUnit") == defined(input, "interval"),
            at("intervalUnit and interval must be set together", "interval"),
        )
        // The carrier switches a historical one-shot task into an endless loop; the caller must
        // not pass contradictory finite-count semantics at the same time.
        .refine(
            |input| {
                !defined(input, "intervalUnit")
                    || input.get("recurring") != Some(&Value::Bool(false))
            },
            at(
                "intervalUnit is a recurring carrier and cannot combine with recurring=false",
                "recurring",
            ),
        )
        .refine(
            |input| {
                !defined(input, "intervalUnit")
                    || !defined(input, "maxRuns")
                    || (input.get("maxRuns") == Some(&Value::Null)
                        && input.get("recurring") == Some(&Value::Bool(true)))
            },
            at(
                "intervalUnit is a recurring carrier and only allows maxRuns=null with recurring=true",
                "maxRuns",
            ),
        )
}

/// The type inferred from [`cron_update_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronUpdateInput {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<bool>,
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max_runs: Maybe<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_unit: Option<CronIntervalUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<i64>,
}

// The provider-visible schema used to express the recurring/maxRuns combinations with a
// top-level anyOf, which collides head-on with core's cross-provider guard (no $ref/$defs/anyOf
// or other provider-internal keys); anyOf also brought the follow-on problem of "some providers
// only read the branches' required and miss the top-level id/title". The provider only sees the
// clean object schema (the top-level required takes effect naturally); the combination
// invariants are enforced by the refinements of the runtime cron_update_input_schema, the model
// side is guided by the recurring/maxRuns descriptions, and illegal combinations are refused at
// tool execution with a clear error.
/// `CronUpdateInputJsonSchema`: the plain object schema, without the refinements.
pub fn cron_update_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_update_input_object_schema())
}

/// The input of CronList (no fields).
pub fn cron_list_input_schema() -> Schema {
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// The type inferred from [`cron_list_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronListInput {}

/// `CronListInputJsonSchema`.
pub fn cron_list_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_list_input_schema())
}

/// The input of CronDelete.
pub fn cron_delete_input_schema() -> Schema {
    object([(
        "id",
        non_empty_string().describe("Automation id returned by CronCreate or CronList"),
    )])
    .strict()
}

/// The type inferred from [`cron_delete_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronDeleteInput {
    pub id: String,
}

/// `CronDeleteInputJsonSchema`.
pub fn cron_delete_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_delete_input_schema())
}

/// The contract-layer mirror (zod v3) of the custom repeat rule. Kept in step with
/// `ZCodeAutomationScheduleRule` of `@zcode/shared`; shared is not imported here, to avoid
/// crossing the zod v3 of the agent contracts with the zod v4 of shared (the same mirroring
/// convention as browser-control). `cronExpr` stays as a compatible display; this field is the
/// authority for scheduling, and the session-side long-interval carrier is carried by it once
/// normalized.
pub fn cron_automation_schedule_rule_schema() -> Schema {
    object([
        ("unit", interval_unit_schema()),
        ("interval", number().int().positive()),
        ("hour", number().int().min(0).max(23)),
        ("minute", number().int().min(0).max(59)),
        ("anchorAt", number().int()),
        ("weekdays", array(number().int().min(0).max(6)).optional()),
        ("monthDays", array(number().int().min(1).max(31)).optional()),
        // For yearly: human months 1-12. When absent, falls back to the month of anchorAt
        // (compatible with old records that do not have the field).
        ("months", array(number().int().min(1).max(12)).optional()),
        ("monthlyMode", enum_(&["date", "weekday"]).optional()),
    ])
    .strict()
}

/// `"date" | "weekday"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CronMonthlyMode {
    /// `"date"`
    #[serde(rename = "date")]
    Date,
    /// `"weekday"`
    #[serde(rename = "weekday")]
    Weekday,
}

/// The type inferred from [`cron_automation_schedule_rule_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronAutomationScheduleRule {
    pub unit: CronIntervalUnit,
    pub interval: i64,
    pub hour: i64,
    pub minute: i64,
    pub anchor_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_days: Option<Vec<i64>>,
    /// For yearly: human months 1-12; absent falls back to the month of `anchor_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<Vec<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_mode: Option<CronMonthlyMode>,
}

/// One automation as the cron tools report it.
pub fn cron_automation_schema() -> Schema {
    object([
        ("automationId", non_empty_string()),
        ("title", string()),
        ("cronExpr", non_empty_string()),
        ("prompt", non_empty_string()),
        ("enabled", boolean()),
        (
            "lifecycleStatus",
            enum_(&["active", "completed", "failed", "paused"]),
        ),
        ("nextRunAt", number().int().nonnegative().optional()),
        ("lastRunAt", number().int().nonnegative().optional()),
        ("runCount", number().int().nonnegative()),
        ("recurring", boolean()),
        ("maxRuns", number().int().positive().optional()),
        ("modelSelection", cron_model_selection_schema().optional()),
        (
            "mode",
            enum_(&["build", "edit", "plan", "yolo", "guarded"]).optional(),
        ),
        // The custom repeat rule; when absent, scheduling falls back to parsing cronExpr. The
        // session card must read this field to show a real interval that cron cannot express
        // (such as every 50 hours or every 40 days, where the compatible cronExpr is only
        // `0 * * * *`).
        (
            "scheduleRule",
            cron_automation_schedule_rule_schema().optional(),
        ),
    ])
    .strict()
}

/// `"active" | "completed" | "failed" | "paused"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CronAutomationLifecycleStatus {
    /// `"active"`
    #[serde(rename = "active")]
    Active,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"paused"`
    #[serde(rename = "paused")]
    Paused,
}

/// `"build" | "edit" | "plan" | "yolo" | "guarded"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CronAutomationMode {
    /// `"build"`
    #[serde(rename = "build")]
    Build,
    /// `"edit"`
    #[serde(rename = "edit")]
    Edit,
    /// `"plan"`
    #[serde(rename = "plan")]
    Plan,
    /// `"yolo"`
    #[serde(rename = "yolo")]
    Yolo,
    /// `"guarded"`
    #[serde(rename = "guarded")]
    Guarded,
}

/// The type inferred from [`cron_automation_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CronAutomation {
    pub automation_id: String,
    pub title: String,
    pub cron_expr: String,
    pub prompt: String,
    pub enabled: bool,
    pub lifecycle_status: CronAutomationLifecycleStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<i64>,
    pub run_count: i64,
    pub recurring: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<CronModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CronAutomationMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_rule: Option<CronAutomationScheduleRule>,
}

/// The output of CronCreate.
pub fn cron_create_output_schema() -> Schema {
    object([
        ("automation", cron_automation_schema()),
        ("message", non_empty_string()),
    ])
    .strict()
}

/// The type inferred from [`cron_create_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronCreateOutput {
    pub automation: CronAutomation,
    pub message: String,
}

/// `CronCreateOutputJsonSchema`.
pub fn cron_create_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_create_output_schema())
}

/// The output of CronUpdate.
pub fn cron_update_output_schema() -> Schema {
    object([
        ("automation", cron_automation_schema()),
        ("message", non_empty_string()),
    ])
    .strict()
}

/// The type inferred from [`cron_update_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronUpdateOutput {
    pub automation: CronAutomation,
    pub message: String,
}

/// `CronUpdateOutputJsonSchema`.
pub fn cron_update_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_update_output_schema())
}

/// The output of CronList.
pub fn cron_list_output_schema() -> Schema {
    object([("automations", array(cron_automation_schema()))]).strict()
}

/// The type inferred from [`cron_list_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronListOutput {
    pub automations: Vec<CronAutomation>,
}

/// `CronListOutputJsonSchema`.
pub fn cron_list_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_list_output_schema())
}

/// The output of CronDelete.
pub fn cron_delete_output_schema() -> Schema {
    object([
        ("deleted", boolean()),
        ("id", non_empty_string()),
        ("message", non_empty_string()),
    ])
    .strict()
}

/// The type inferred from [`cron_delete_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CronDeleteOutput {
    pub deleted: bool,
    pub id: String,
    pub message: String,
}

/// `CronDeleteOutputJsonSchema`.
pub fn cron_delete_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&cron_delete_output_schema())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Serializes a JSON Schema; golden texts write the em dash as `@EM@`.
    fn assert_schema(schema: JsonSchema, golden: &str) {
        let got = serde_json::to_string(&Value::Object(schema)).expect("serializes");
        assert_eq!(got, golden.replace("@EM@", "\u{2014}"));
    }

    /// The golden texts of `tool_cron_*_input` in crates/zc-schema/tests/zod_golden.rs.
    #[test]
    fn the_input_json_schemas_are_the_ones_the_original_emits() {
        assert_schema(
            cron_create_input_json_schema(),
            r##"{"type":"object","properties":{"cron":{"type":"string","minLength":1,"description":"Standard 5-field cron expression in the user's local timezone: minute hour day-of-month month day-of-week. Use it only for an absolute named date/time or a recurring schedule; required unless delayMinutes is set. For any relative delay such as 'in 8 minutes'/'8分钟后' or 'in 2 hours'/'2小时后', omit cron and use delayMinutes instead @EM@ never convert a relative phrase into a fixed clock time or calendar date, because a just-passed one-shot time silently rolls a full year forward. Examples: '*/20 * * * *' means every 20 minutes, '0 * * * *' means hourly, and '0 9 * * 1-5' means weekdays at 09:00. Do not convert to UTC."},"delayMinutes":{"description":"For any relative delay from now @EM@ 'in 3 minutes' (3), '8分钟后' (8), 'in 2 hours' (120), 'later'/'稍后' @EM@ set the exact positive delay in whole minutes and omit cron. The host calculates the future local schedule from its real current clock, so never compute an absolute time or cron yourself. For an absolute named date/time or a recurring schedule, omit it (or set null) and provide cron.","oneOf":[{"type":"integer","exclusiveMinimum":0,"maximum":525600},{"type":"null"}]},"prompt":{"type":"string","minLength":1,"description":"Complete prompt to send at every scheduled fire. Include all instructions needed when the automation runs. Describe the final work directly; do not ask it to create or schedule another automation or call CronCreate."},"title":{"type":"string","minLength":1,"description":"Concise automation title that preserves the user's natural-language schedule phrase verbatim. For example, for '每20分钟提醒我喝水', use '每20分钟喝水提醒', not '喝水提醒'."},"recurring":{"type":"boolean","description":"true (default) repeats until paused or deleted. false creates a finite automation; without maxRuns it runs once."},"maxRuns":{"type":"integer","exclusiveMinimum":0,"description":"Maximum successful scheduled dispatch count. Use only with recurring=false; omit for a one-shot automation (defaults to 1)."},"intervalUnit":{"type":"string","enum":["minute","hourly","daily","weekly","monthly","yearly"],"description":"Custom recurring interval unit for every N minutes/hours/days/weeks/months/years. Pair with interval (1-200) for every N-unit request, even if cron can express N; submit a legal compatible cron whose time/day slots are used by the scheduleRule. Omit both for ordinary calendar cron schedules."},"interval":{"type":"integer","minimum":1,"maximum":200,"description":"Integer interval from 1 to 200 paired with intervalUnit. The host carries the real interval via scheduleRule; the compatible cron is only a legal display expression. Must be set together with intervalUnit."}},"required":["prompt","title"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
        );
        assert_schema(
            cron_delete_input_json_schema(),
            r##"{"type":"object","properties":{"id":{"type":"string","minLength":1,"description":"Automation id returned by CronCreate or CronList"}},"required":["id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
        );
        assert_schema(
            cron_list_input_json_schema(),
            r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
        );
        assert_schema(
            cron_update_input_json_schema(),
            r##"{"type":"object","properties":{"id":{"type":"string","minLength":1,"description":"Automation id returned by CronCreate or CronList"},"cron":{"type":"string","minLength":1,"description":"Replacement standard 5-field cron expression in the user's local timezone. Omit to preserve the existing schedule. Do not convert to UTC."},"prompt":{"type":"string","minLength":1,"description":"Replacement prompt for future scheduled fires. Omit to preserve the existing prompt."},"title":{"type":"string","minLength":1,"description":"Required synchronized automation title describing the task after this update. Keep the user's natural-language schedule phrase consistent with cron (for example, changing every 5 minutes to every 6 minutes must also change the title), and update the title when the prompt meaning changes."},"recurring":{"type":"boolean","description":"Replacement recurrence mode. true repeats indefinitely and clears any old finite maxRuns limit; false is finite. Do not combine true with a numeric maxRuns."},"maxRuns":{"description":"Replacement maximum successful scheduled dispatch count for recurring=false. null clears the existing limit and is valid only when recurring=true is included in the same update; when recurring=true is supplied without maxRuns, the service clears the old limit automatically.","oneOf":[{"type":"integer","exclusiveMinimum":0},{"type":"null"}]},"intervalUnit":{"type":"string","enum":["minute","hourly","daily","weekly","monthly","yearly"],"description":"Switch this automation to a long recurring interval whose step exceeds a cron field ceiling (hourly N>24, daily N>31, etc.). Pair with interval and submit a legal compatible cron (omit cron to keep the existing schedule's minute)."},"interval":{"type":"integer","minimum":1,"maximum":200,"description":"Positive integer interval paired with intervalUnit. Must be set together with intervalUnit."}},"required":["id","title"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
        );
    }

    /// Printed by `./x js lanes/f05/obs-tools.mjs lines` (automation:Cron*OutputJsonSchema).
    #[test]
    fn the_output_json_schemas_are_the_ones_the_original_emits() {
        let automation = r##"{"type":"object","properties":{"automationId":{"type":"string","minLength":1},"title":{"type":"string"},"cronExpr":{"type":"string","minLength":1},"prompt":{"type":"string","minLength":1},"enabled":{"type":"boolean"},"lifecycleStatus":{"type":"string","enum":["active","completed","failed","paused"]},"nextRunAt":{"type":"integer","minimum":0},"lastRunAt":{"type":"integer","minimum":0},"runCount":{"type":"integer","minimum":0},"recurring":{"type":"boolean"},"maxRuns":{"type":"integer","exclusiveMinimum":0},"modelSelection":{"type":"object","properties":{"providerId":{"type":"string","minLength":1},"modelId":{"type":"string","minLength":1},"options":{"type":"object","properties":{"reasoningLevel":{"type":"string","minLength":1},"maxOutputTokens":{"type":"integer","exclusiveMinimum":0}},"additionalProperties":false}},"required":["providerId","modelId"],"additionalProperties":false},"mode":{"type":"string","enum":["build","edit","plan","yolo","guarded"]},"scheduleRule":{"type":"object","properties":{"unit":{"type":"string","enum":["minute","hourly","daily","weekly","monthly","yearly"]},"interval":{"type":"integer","exclusiveMinimum":0},"hour":{"type":"integer","minimum":0,"maximum":23},"minute":{"type":"integer","minimum":0,"maximum":59},"anchorAt":{"type":"integer"},"weekdays":{"type":"array","items":{"type":"integer","minimum":0,"maximum":6}},"monthDays":{"type":"array","items":{"type":"integer","minimum":1,"maximum":31}},"months":{"type":"array","items":{"type":"integer","minimum":1,"maximum":12}},"monthlyMode":{"type":"string","enum":["date","weekday"]}},"required":["unit","interval","hour","minute","anchorAt"],"additionalProperties":false}},"required":["automationId","title","cronExpr","prompt","enabled","lifecycleStatus","runCount","recurring"],"additionalProperties":false}"##;
        let wrapped = format!(
            r##"{{"type":"object","properties":{{"automation":{automation},"message":{{"type":"string","minLength":1}}}},"required":["automation","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}}"##
        );
        assert_schema(cron_create_output_json_schema(), &wrapped);
        assert_schema(cron_update_output_json_schema(), &wrapped);
        assert_schema(
            cron_list_output_json_schema(),
            &format!(
                r##"{{"type":"object","properties":{{"automations":{{"type":"array","items":{automation}}}}},"required":["automations"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}}"##
            ),
        );
        assert_schema(
            cron_delete_output_json_schema(),
            r##"{"type":"object","properties":{"deleted":{"type":"boolean"},"id":{"type":"string","minLength":1},"message":{"type":"string","minLength":1}},"required":["deleted","id","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
        );
    }

    fn create_accepts(value: Value) -> bool {
        zc_schema::zod3::safe_parse(&cron_create_input_schema(), &value).success
    }

    fn update_accepts(value: Value) -> bool {
        zc_schema::zod3::safe_parse(&cron_update_input_schema(), &value).success
    }

    #[test]
    fn cron_create_uses_a_structured_delay_for_relative_times() {
        let parsed = zc_schema::zod3::parse(
            &cron_create_input_schema(),
            &json!({ "delayMinutes": 3, "prompt": "提醒我接水", "title": "3分钟后接水提醒", "recurring": false }),
        )
        .expect("relative delay");
        assert_eq!(
            (parsed["delayMinutes"].clone(), parsed["recurring"].clone()),
            (json!(3), json!(false))
        );
        assert!(create_accepts(
            json!({ "cron": "0 9 * * *", "prompt": "每天九点提醒我喝水", "title": "每天9点喝水提醒" })
        ));
        let with_null = zc_schema::zod3::parse(
            &cron_create_input_schema(),
            &json!({ "cron": "*/20 * * * *", "delayMinutes": null, "prompt": "提醒我喝水", "title": "每20分钟喝水提醒" }),
        )
        .expect("null delay");
        let typed: CronCreateInput = zc_schema::typed::from_value(with_null).expect("typed");
        assert_eq!(typed.delay_minutes, Maybe::Null);
        assert!(!has_relative_delay_minutes(&typed.delay_minutes));
        assert!(!create_accepts(
            json!({ "prompt": "提醒我接水", "title": "接水提醒" })
        ));
        assert!(!create_accepts(
            json!({ "delayMinutes": null, "prompt": "提醒我接水", "title": "接水提醒" })
        ));
        assert!(!create_accepts(
            json!({ "cron": "*/5 * * * *", "delayMinutes": 3, "prompt": "提醒我接水", "title": "3分钟后接水提醒", "recurring": false })
        ));
        let error = zc_schema::zod3::parse(
            &cron_create_input_schema(),
            &json!({ "prompt": "p", "title": "t" }),
        )
        .expect_err("cron missing");
        assert_eq!(
            error.issues[0].message,
            "cron is required when delayMinutes is not set"
        );
        assert_eq!(error.issues[0].path_string(), "cron");
    }

    #[test]
    fn cron_update_accepts_strict_patches_and_keeps_the_recurring_max_runs_invariants() {
        let parsed = zc_schema::zod3::parse(
            &cron_update_input_schema(),
            &json!({ "id": "automation-1", "title": "新的标题", "recurring": true, "maxRuns": null }),
        )
        .expect("clears the limit");
        assert_eq!(
            parsed,
            json!({ "id": "automation-1", "title": "新的标题", "recurring": true, "maxRuns": null })
        );
        assert!(update_accepts(
            json!({ "id": "automation-1", "title": "无限循环的新标题", "recurring": true })
        ));
        assert!(!update_accepts(json!({ "id": "automation-1" })));
        assert!(!update_accepts(
            json!({ "id": "automation-1", "cron": "*/6 * * * *" })
        ));
        assert!(!update_accepts(
            json!({ "id": "automation-1", "title": "新的标题", "maxRuns": null })
        ));
        assert!(!update_accepts(
            json!({ "id": "automation-1", "title": "新的标题", "recurring": false, "maxRuns": null })
        ));
        assert!(!update_accepts(
            json!({ "id": "automation-1", "title": "新的标题", "recurring": true, "maxRuns": 3 })
        ));
        assert!(!update_accepts(
            json!({ "id": "automation-1", "title": "新的标题", "prompt": "新的提示词", "enabled": false })
        ));
    }

    #[test]
    fn cron_create_uses_interval_unit_and_interval_for_long_periods() {
        let base = |extra: Value| {
            let mut input = json!({ "cron": "0 9 * * *", "prompt": "x", "title": "t" });
            for (key, value) in extra.as_object().expect("object") {
                input[key] = value.clone();
            }
            input
        };
        assert!(create_accepts(base(
            json!({ "cron": "0 * * * *", "intervalUnit": "hourly", "interval": 50 })
        )));
        assert!(create_accepts(base(
            json!({ "intervalUnit": "daily", "interval": 40 })
        )));
        assert!(create_accepts(base(
            json!({ "cron": "* * * * *", "intervalUnit": "minute", "interval": 200 })
        )));
        for interval in [json!(0), json!(201), json!(1.5)] {
            assert!(!create_accepts(base(
                json!({ "intervalUnit": "daily", "interval": interval })
            )));
        }
        assert!(!create_accepts(base(json!({ "intervalUnit": "daily" }))));
        assert!(!create_accepts(base(json!({ "interval": 40 }))));
        assert!(!create_accepts(base(
            json!({ "intervalUnit": "daily", "interval": 40, "delayMinutes": 5, "recurring": false })
        )));
        assert!(!create_accepts(base(
            json!({ "intervalUnit": "daily", "interval": 40, "recurring": false })
        )));
        assert!(!create_accepts(base(
            json!({ "intervalUnit": "daily", "interval": 40, "maxRuns": 2 })
        )));
        assert!(!create_accepts(base(
            json!({ "intervalUnit": "decade", "interval": 10 })
        )));
    }

    #[test]
    fn cron_update_can_switch_a_task_to_a_long_interval() {
        let parsed = zc_schema::zod3::parse(
            &cron_update_input_schema(),
            &json!({ "id": "automation-1", "title": "每40天发送1+1", "cron": "0 9 * * *", "intervalUnit": "daily", "interval": 40 }),
        )
        .expect("long interval");
        assert_eq!(
            parsed,
            json!({ "id": "automation-1", "cron": "0 9 * * *", "title": "每40天发送1+1", "intervalUnit": "daily", "interval": 40 })
        );
        assert!(update_accepts(
            json!({ "id": "automation-1", "title": "每200个月发送1+1", "cron": "0 9 15 * *", "intervalUnit": "monthly", "interval": 200 })
        ));
        for interval in [json!(0), json!(201), json!(1.5)] {
            assert!(!update_accepts(
                json!({ "id": "automation-1", "title": "t", "intervalUnit": "monthly", "interval": interval })
            ));
        }
        assert!(!update_accepts(
            json!({ "id": "a", "title": "t", "intervalUnit": "daily", "interval": 40, "recurring": false })
        ));
        assert!(!update_accepts(
            json!({ "id": "a", "title": "t", "intervalUnit": "daily", "interval": 40, "maxRuns": 2 })
        ));
        assert!(!update_accepts(
            json!({ "id": "automation-1", "title": "t", "intervalUnit": "monthly" })
        ));
    }
}
