//! Port of `apps/zcode-cli/packages/contracts/src/tools/workflow-settings.ts`: the two run
//! settings that can be adjusted in the confirmation window (shared by CreateWorkflow and
//! AmendWorkflow).
//!
//! docs/dynamic-workflow/launch.md, "Adjusting the settings in the window".
//!
//! Two schemas, one each way:
//!   - [`workflow_adjustable_settings_schema`]: the facts `resolveInput` writes back into the
//!     input, telling the confirmation window "this agent applies the values you change in the
//!     window" plus the local ceiling.
//!   - [`workflow_settings_adjustment_schema`]: the changes carried back in the answer's
//!     `content` when the user presses Allow.
//!
//! The written-back block travels in the **input channel**, not in the `create_workflow`
//! display: the display's field set is frozen (see the warning in tool-result-metadata.ts), and
//! one extra key makes a client that parses it strictly drop the whole block, chart included;
//! the input channel has no schema in any client version. An old client that does not know the
//! block keeps drawing the plain-text condition line, an old agent does not write the block, and
//! so a new client does not offer a change it would throw away.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_schema::{Schema, boolean, number, object, record, string};

/// Length limit of the canonical form `providerId/modelId[$level]` (a team plan's providerId is
/// a UUID).
const WORKFLOW_SETTINGS_MAX_MODEL_CHARS: usize = 512;

/// The "adjustable in the confirmation window" facts written back by `resolveInput`. Same stance
/// as `script_line_offset` and `AmendWorkflow.predecessor`: a resolved result, not a parameter
/// to fill in; the model's JSON schema does not list it, and a value the model forces in is
/// overwritten unconditionally.
pub fn workflow_adjustable_settings_schema() -> Schema {
    object([
        // The host has a model catalog and can resolve the model picked in the window. When
        // false the window only lets the upper bound be adjusted, and the model row is a sentence.
        ("subagent_model", boolean()),
        // The default concurrency D (the key name predates the notion of "default concurrency"
        // and is kept for compatibility with old clients); absent when the port cannot tell. It
        // is not a limit: the stepper has no upper bound, it only uses it for the "default N"
        // hint and to decide "equal to the default = no bound of its own".
        ("concurrency_ceiling", number().int().positive().optional()),
    ])
    .strict()
}

/// The type inferred from [`workflow_adjustable_settings_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowAdjustableSettings {
    /// See [`workflow_adjustable_settings_schema`].
    pub subagent_model: bool,
    /// See [`workflow_adjustable_settings_schema`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_ceiling: Option<i64>,
}

/// The most distinct model names one script can name (the entry limit of the bindings table).
/// Far above any real script; it only keeps the table bounded.
pub const WORKFLOW_MODEL_BINDINGS_MAX_ENTRIES: usize = 64;
/// Length limit of one model name in a script (the name is a model id or
/// `providerId/modelId[$level]`).
const WORKFLOW_MODEL_NAME_MAX_CHARS: usize = 512;

/// Model named by the script -> canonical form (docs/dynamic-workflow/launch.md, "Models the
/// script names"): the key is the name exactly as the script **wrote** it (not trimmed: that is
/// the string the runtime persona carries), the value is `providerId/modelId[$level]`.
///
/// Same stance and same channel as [`workflow_adjustable_settings_schema`]: `resolveInput`
/// writes it back into the input, the model's JSON schema does not list it, and a value the
/// model forces in is overwritten unconditionally. The confirmation window does not draw it name
/// by name (the script's choice is the author model's decision); its presence only turns the
/// model sentence into "subagents run by default on"; the answer has no field to change it.
pub fn workflow_model_bindings_schema() -> Schema {
    record(
        string().min(1).max(WORKFLOW_MODEL_NAME_MAX_CHARS),
        string()
            .trim()
            .min(1)
            .max(WORKFLOW_SETTINGS_MAX_MODEL_CHARS),
    )
    .refine(
        |bindings| {
            bindings
                .as_object()
                .is_some_and(|map| map.len() <= WORKFLOW_MODEL_BINDINGS_MAX_ENTRIES)
        },
        format!("at most {WORKFLOW_MODEL_BINDINGS_MAX_ENTRIES} model names"),
    )
}

/// The type inferred from [`workflow_model_bindings_schema`]: script name -> canonical model, in
/// JavaScript key order; every value is a string once the schema accepted it.
pub type WorkflowModelBindings = Map<String, Value>;

/// The settings the user changed in the confirmation window, i.e. the `content` of the Allow
/// answer. It uses the tool's own field names and tri-state: omitted = unchanged, `null` = back
/// to the default (session model / default concurrency), a value = set it; word for word the
/// same rule as the model side of `AmendWorkflow`, so the agent side has one parser only.
///
/// Deliberately **not** strict: the answer comes from the client, and the broker takes the two
/// keys it knows and drops the rest, instead of voiding both of the user's changes because of
/// one key it does not know.
pub fn workflow_settings_adjustment_schema() -> Schema {
    object([
        (
            "subagent_model",
            string()
                .trim()
                .min(1)
                .max(WORKFLOW_SETTINGS_MAX_MODEL_CHARS)
                .nullable()
                .optional(),
        ),
        (
            "max_concurrency",
            number().int().positive().nullable().optional(),
        ),
    ])
}

/// The type inferred from [`workflow_settings_adjustment_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorkflowSettingsAdjustment {
    /// Omitted = unchanged, `null` = the session model, a value = that model.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub subagent_model: Maybe<String>,
    /// Omitted = unchanged, `null` = the default concurrency, a value = that bound.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max_concurrency: Maybe<i64>,
}

/// `parseWorkflowSettingsAdjustment(content)`: the change made of the keys it knows; `None` when
/// the content has the wrong shape or no known key at all.
pub fn parse_workflow_settings_adjustment(content: &Value) -> Option<WorkflowSettingsAdjustment> {
    let parsed = zc_schema::zod3::safe_parse(&workflow_settings_adjustment_schema(), content)
        .into_result()
        .ok()?;
    let data: WorkflowSettingsAdjustment = zc_schema::typed::from_value(parsed).ok()?;
    let mut adjustment = WorkflowSettingsAdjustment::default();
    if !data.subagent_model.is_absent() {
        adjustment.subagent_model = data.subagent_model;
    }
    if !data.max_concurrency.is_absent() {
        adjustment.max_concurrency = data.max_concurrency;
    }
    if adjustment.subagent_model.is_absent() && adjustment.max_concurrency.is_absent() {
        None
    } else {
        Some(adjustment)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parsed_json(content: Value) -> Option<String> {
        parse_workflow_settings_adjustment(&content)
            .map(|adjustment| serde_json::to_string(&adjustment).expect("serializes"))
    }

    #[test]
    fn keeps_the_two_known_fields_in_the_tools_tri_state() {
        assert_eq!(
            parsed_json(json!({ "subagent_model": "a/b$high", "max_concurrency": 4 })).as_deref(),
            Some(r#"{"subagent_model":"a/b$high","max_concurrency":4}"#)
        );
        assert_eq!(
            parsed_json(json!({ "subagent_model": null, "max_concurrency": null })).as_deref(),
            Some(r#"{"subagent_model":null,"max_concurrency":null}"#)
        );
    }

    #[test]
    fn drops_unknown_keys_and_answers_nothing_when_no_known_key_is_left() {
        assert_eq!(
            parsed_json(json!({ "max_concurrency": 2, "color": "red" })).as_deref(),
            Some(r#"{"max_concurrency":2}"#)
        );
        assert_eq!(parsed_json(json!({ "color": "red" })), None);
        assert_eq!(parsed_json(Value::Null), None);
    }

    #[test]
    fn has_no_upper_limit_on_the_bound() {
        assert_eq!(
            parsed_json(json!({ "max_concurrency": 50_000 })).as_deref(),
            Some(r#"{"max_concurrency":50000}"#)
        );
    }

    #[test]
    fn rejects_a_malformed_value_as_a_whole() {
        assert_eq!(parsed_json(json!({ "max_concurrency": 0 })), None);
        assert_eq!(parsed_json(json!({ "subagent_model": "  " })), None);
    }

    #[test]
    fn trims_the_model_value() {
        assert_eq!(
            parsed_json(json!({ "subagent_model": "  a/b  " })).as_deref(),
            Some(r#"{"subagent_model":"a/b"}"#)
        );
    }

    #[test]
    fn an_answer_cannot_carry_model_bindings() {
        assert_eq!(
            parsed_json(json!({ "model_bindings": { "a": "zhipu/GLM-5.3" } })),
            None
        );
        assert_eq!(
            parsed_json(
                json!({ "max_concurrency": 3, "model_bindings": { "a": "zhipu/GLM-5.3" } })
            )
            .as_deref(),
            Some(r#"{"max_concurrency":3}"#)
        );
    }

    #[test]
    fn model_bindings_are_bounded_and_keep_keys_verbatim() {
        let schema = workflow_model_bindings_schema();
        let bindings = json!({ "GLM-5.3-Flash": "zhipu/GLM-5.3-Flash", " spaced ": "acme/gpt-5" });
        assert_eq!(
            zc_schema::zod3::parse(&schema, &bindings).expect("accepted"),
            bindings
        );
        assert!(!zc_schema::zod3::safe_parse(&schema, &json!({ "": "a/b" })).success);
        assert!(!zc_schema::zod3::safe_parse(&schema, &json!({ "a": "  " })).success);
        let huge: Map<String, Value> = (0..65)
            .map(|index| (format!("m{index}"), json!("a/b")))
            .collect();
        let error = zc_schema::zod3::parse(&schema, &Value::Object(huge))
            .expect_err("65 names are too many");
        assert_eq!(error.issues[0].message, "at most 64 model names");
        let full: Map<String, Value> = (0..64)
            .map(|index| (format!("m{index}"), json!("a/b")))
            .collect();
        assert!(zc_schema::zod3::safe_parse(&schema, &Value::Object(full)).success);
    }

    #[test]
    fn adjustable_settings_are_strict_about_their_own_keys() {
        let schema = workflow_adjustable_settings_schema();
        let block = json!({ "subagent_model": true, "concurrency_ceiling": 13 });
        let parsed = zc_schema::zod3::parse(&schema, &block).expect("accepted");
        let typed: WorkflowAdjustableSettings =
            zc_schema::typed::from_value(parsed).expect("deserializes");
        assert_eq!(typed.concurrency_ceiling, Some(13));
        assert!(
            !zc_schema::zod3::safe_parse(
                &schema,
                &json!({ "subagent_model": true, "concurrency_ceiling": 13, "extra": 1 })
            )
            .success
        );
    }
}
