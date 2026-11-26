//! Port of `packages/shared/src/gen-ui/tweakProtocol.ts`: the tweak protocol of generated UI
//! pages (annotation controls on selected elements).
//!
//! The unnamed objects get names: `GenUiAnnotationControls`, `GenUiTweakTarget`,
//! `GenUiTweakRect`, `GenUiTweakSelection`, `GenUiTweakChange`, `GenUiAnnotationControlChange`.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use zc_regex::JsRegex;
use zc_schema::schema::{
    array, boolean, discriminated_union, literal, number, object, string, union,
};
use zc_schema::{IssueSpec, Schema};

use crate::zcode_task_types_core::{js_number, literal_tag, tagged_union};

static COLOR_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^#(?:[\da-f]{3}|[\da-f]{4}|[\da-f]{6}|[\da-f]{8})$", "i")
        .expect("the color pattern is valid")
});

fn value() -> Schema {
    union(vec![string(), number().finite(), boolean()])
}

fn callback() -> Schema {
    string().min(1).max(128)
}

fn base() -> Vec<(&'static str, Schema)> {
    vec![
        ("callback", callback()),
        ("label", string().min(1).max(120)),
        ("reference", string().max(160).optional()),
    ]
}

fn with_base(fields: Vec<(&'static str, Schema)>) -> Schema {
    let mut shape = base();
    shape.extend(fields);
    object(shape).strict()
}

/// One annotation control.
pub fn gen_ui_annotation_control_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            with_base(vec![
                ("type", literal("range")),
                ("currentValue", number().finite()),
                ("min", number().finite()),
                ("max", number().finite()),
                ("step", number().positive()),
            ]),
            with_base(vec![
                ("type", literal("color")),
                ("currentValue", string().regex(COLOR_PATTERN.clone())),
            ]),
            with_base(vec![
                ("type", literal("toggle")),
                ("currentValue", boolean()),
            ]),
            with_base(vec![
                ("type", literal("select")),
                ("currentValue", string().max(120)),
                (
                    "options",
                    array(
                        object([
                            ("label", string().min(1).max(120)),
                            ("value", string().max(120)),
                        ])
                        .strict(),
                    )
                    .min(1)
                    .max(12),
                ),
            ]),
        ],
    )
}

literal_tag!(
    /// The tag of [`GenUiRangeControl`].
    GenUiRangeControlType => "range"
);
literal_tag!(
    /// The tag of [`GenUiColorControl`].
    GenUiColorControlType => "color"
);
literal_tag!(
    /// The tag of [`GenUiToggleControl`].
    GenUiToggleControlType => "toggle"
);
literal_tag!(
    /// The tag of [`GenUiSelectControl`].
    GenUiSelectControlType => "select"
);

/// A slider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiRangeControl {
    /// The callback the page registered.
    pub callback: String,
    /// The label.
    pub label: String,
    /// A reference text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"range"`.
    #[serde(rename = "type")]
    pub type_: GenUiRangeControlType,
    /// The current value.
    #[serde(with = "js_number")]
    pub current_value: f64,
    /// The lowest value.
    #[serde(with = "js_number")]
    pub min: f64,
    /// The highest value.
    #[serde(with = "js_number")]
    pub max: f64,
    /// The step.
    #[serde(with = "js_number")]
    pub step: f64,
}

/// A color picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiColorControl {
    /// The callback the page registered.
    pub callback: String,
    /// The label.
    pub label: String,
    /// A reference text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"color"`.
    #[serde(rename = "type")]
    pub type_: GenUiColorControlType,
    /// The current color (`#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`).
    pub current_value: String,
}

/// A switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiToggleControl {
    /// The callback the page registered.
    pub callback: String,
    /// The label.
    pub label: String,
    /// A reference text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"toggle"`.
    #[serde(rename = "type")]
    pub type_: GenUiToggleControlType,
    /// The current state.
    pub current_value: bool,
}

/// An option of a select control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiSelectOption {
    /// The label.
    pub label: String,
    /// The value.
    pub value: String,
}

/// A select control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiSelectControl {
    /// The callback the page registered.
    pub callback: String,
    /// The label.
    pub label: String,
    /// A reference text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"select"`.
    #[serde(rename = "type")]
    pub type_: GenUiSelectControlType,
    /// The current value.
    pub current_value: String,
    /// The options.
    pub options: Vec<GenUiSelectOption>,
}

tagged_union!(
    /// The type of [`gen_ui_annotation_control_schema`].
    pub enum GenUiAnnotationControl("type") {
        /// A slider.
        Range(GenUiRangeControl) = "range",
        /// A color picker.
        Color(GenUiColorControl) = "color",
        /// A switch.
        Toggle(GenUiToggleControl) = "toggle",
        /// A select control.
        Select(GenUiSelectControl) = "select",
    }
);

impl GenUiAnnotationControl {
    fn callback(&self) -> &str {
        match self {
            GenUiAnnotationControl::Range(control) => &control.callback,
            GenUiAnnotationControl::Color(control) => &control.callback,
            GenUiAnnotationControl::Toggle(control) => &control.callback,
            GenUiAnnotationControl::Select(control) => &control.callback,
        }
    }

    fn current_value(&self) -> Value {
        match self {
            GenUiAnnotationControl::Range(control) => {
                zc_json::number::canonical(control.current_value)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            }
            GenUiAnnotationControl::Color(control) => Value::String(control.current_value.clone()),
            GenUiAnnotationControl::Toggle(control) => Value::Bool(control.current_value),
            GenUiAnnotationControl::Select(control) => Value::String(control.current_value.clone()),
        }
    }
}

/// Whether `candidate` is a valid value of the control.
pub fn is_gen_ui_annotation_value(control: &GenUiAnnotationControl, candidate: &Value) -> bool {
    match control {
        GenUiAnnotationControl::Range(range) => candidate
            .as_f64()
            .is_some_and(|value| value.is_finite() && value >= range.min && value <= range.max),
        GenUiAnnotationControl::Color(_) => candidate
            .as_str()
            .is_some_and(|value| COLOR_PATTERN.is_match(value)),
        GenUiAnnotationControl::Toggle(_) => candidate.is_boolean(),
        GenUiAnnotationControl::Select(select) => candidate
            .as_str()
            .is_some_and(|value| select.options.iter().any(|option| option.value == value)),
    }
}

fn annotation_controls() -> Schema {
    object([
        ("controlsMode", literal("replace")),
        (
            "controls",
            array(gen_ui_annotation_control_schema()).min(1).max(12),
        ),
    ])
    .strict()
    .super_refine(|input, ctx| {
        let controls: Vec<GenUiAnnotationControl> = input
            .get("controls")
            .cloned()
            .and_then(|controls| serde_json::from_value(controls).ok())
            .unwrap_or_default();
        let callbacks: HashSet<&str> = controls
            .iter()
            .map(GenUiAnnotationControl::callback)
            .collect();
        if callbacks.len() != controls.len()
            || controls
                .iter()
                .any(|control| !is_gen_ui_annotation_value(control, &control.current_value()))
            || zc_json::utf16::len(&zc_json::stringify::to_string(input)) > 16384
        {
            ctx.add_issue(IssueSpec::custom("Invalid annotation controls"));
        }
    })
}

fn target_id() -> Schema {
    string().min(1).max(128)
}

fn registration_id() -> Schema {
    string().min(1).max(128)
}

fn target() -> Schema {
    object([
        ("id", target_id()),
        ("label", string().min(1).max(80)),
        ("selector", string().max(1024)),
        ("tagName", string().min(1).max(120)),
        (
            "rect",
            object([
                ("x", number().finite()),
                ("y", number().finite()),
                ("width", number().nonnegative()),
                ("height", number().nonnegative()),
            ])
            .strict(),
        ),
    ])
    .strict()
}

fn registration(kind: &'static str) -> Schema {
    object([
        ("type", literal(kind)),
        ("registrationId", registration_id()),
        ("annotationControls", annotation_controls()),
        ("targets", array(target()).length(1)),
    ])
    .strict()
}

/// A message of the tweak channel.
pub fn gen_ui_tweak_message_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            registration("register"),
            registration("update"),
            object([
                ("type", literal("dispose")),
                ("registrationId", registration_id()),
            ])
            .strict(),
            object([
                ("type", literal("select")),
                ("registrationId", registration_id()),
                ("targetId", target_id()),
            ])
            .strict(),
            object([("type", literal("escape"))]).strict(),
        ],
    )
}

/// The result of a tweak.
pub fn gen_ui_tweak_result_schema() -> Schema {
    object([("annotationControls", annotation_controls().optional())]).strict()
}

/// The annotation state sent with a message.
pub fn gen_ui_tweak_annotation_schema() -> Schema {
    object([
        ("active", boolean()),
        (
            "selection",
            object([
                ("registrationId", registration_id()),
                ("targetId", target_id()),
            ])
            .nullable(),
        ),
        (
            "changes",
            array(
                object([
                    ("registrationId", registration_id()),
                    ("targetId", target_id()),
                    (
                        "annotationControlChanges",
                        array(
                            object([
                                ("callback", callback()),
                                ("previousValue", value()),
                                ("value", value()),
                            ])
                            .strict(),
                        )
                        .max(12),
                    ),
                ])
                .strict(),
            )
            .max(64),
        ),
    ])
    .strict()
}

literal_tag!(
    /// The only controls mode.
    GenUiControlsMode => "replace"
);

/// The controls of a registration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiAnnotationControls {
    /// Always `"replace"`.
    pub controls_mode: GenUiControlsMode,
    /// The controls.
    pub controls: Vec<GenUiAnnotationControl>,
}

/// The rectangle of a target.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiTweakRect {
    /// Left.
    #[serde(with = "js_number")]
    pub x: f64,
    /// Top.
    #[serde(with = "js_number")]
    pub y: f64,
    /// Width.
    #[serde(with = "js_number")]
    pub width: f64,
    /// Height.
    #[serde(with = "js_number")]
    pub height: f64,
}

/// A tweakable element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiTweakTarget {
    /// The target id.
    pub id: String,
    /// The label.
    pub label: String,
    /// The CSS selector.
    pub selector: String,
    /// The tag name.
    pub tag_name: String,
    /// The rectangle.
    pub rect: GenUiTweakRect,
}

/// The type of [`gen_ui_tweak_message_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum GenUiTweakMessage {
    /// Registers controls for targets.
    Register {
        /// The registration.
        registration_id: String,
        /// The controls.
        annotation_controls: GenUiAnnotationControls,
        /// Exactly one target.
        targets: Vec<GenUiTweakTarget>,
    },
    /// Updates a registration.
    Update {
        /// The registration.
        registration_id: String,
        /// The controls.
        annotation_controls: GenUiAnnotationControls,
        /// Exactly one target.
        targets: Vec<GenUiTweakTarget>,
    },
    /// Removes a registration.
    Dispose {
        /// The registration.
        registration_id: String,
    },
    /// Selects a target.
    Select {
        /// The registration.
        registration_id: String,
        /// The target.
        target_id: String,
    },
    /// Leaves tweak mode.
    Escape,
}

/// The type of [`gen_ui_tweak_result_schema`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiTweakResult {
    /// The new controls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_controls: Option<GenUiAnnotationControls>,
}

/// The selected target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenUiTweakSelection {
    /// The registration.
    pub registration_id: String,
    /// The target.
    pub target_id: String,
}

/// A control value (`string | number | boolean`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GenUiAnnotationValue {
    /// A string.
    Text(String),
    /// A finite number.
    Number(Number),
    /// A boolean.
    Boolean(bool),
}

/// One changed control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiAnnotationControlChange {
    /// The control callback.
    pub callback: String,
    /// The value before.
    pub previous_value: GenUiAnnotationValue,
    /// The value after.
    pub value: GenUiAnnotationValue,
}

/// The changes of one target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiTweakChange {
    /// The registration.
    pub registration_id: String,
    /// The target.
    pub target_id: String,
    /// The changed controls.
    pub annotation_control_changes: Vec<GenUiAnnotationControlChange>,
}

/// The type of [`gen_ui_tweak_annotation_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiTweakAnnotation {
    /// Whether tweak mode is active.
    pub active: bool,
    /// The selected target, `null` when none.
    pub selection: Option<GenUiTweakSelection>,
    /// The changes.
    pub changes: Vec<GenUiTweakChange>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn register(controls: Value) -> Value {
        json!({"type": "register", "registrationId": "r1",
            "annotationControls": {"controlsMode": "replace", "controls": controls},
            "targets": [{"id": "t1", "label": "Title", "selector": "h1", "tagName": "H1",
                "rect": {"x": 0, "y": 1.5, "width": 10, "height": 2}}]})
    }

    #[test]
    fn registrations_validate_control_values() {
        let schema = gen_ui_tweak_message_schema();
        let valid = register(json!([
            {"callback": "size", "label": "Size", "type": "range", "currentValue": 3,
             "min": 0, "max": 10, "step": 0.5},
            {"callback": "color", "label": "Color", "type": "color", "currentValue": "#AbC"},
            {"callback": "mode", "label": "Mode", "type": "select", "currentValue": "a",
             "options": [{"label": "A", "value": "a"}]}
        ]));
        let parsed = schema.parse(&valid).expect("accepted");
        let typed: GenUiTweakMessage = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let out_of_range = register(json!([{"callback": "size", "label": "Size",
            "type": "range", "currentValue": 11, "min": 0, "max": 10, "step": 1}]));
        assert!(!schema.safe_parse(&out_of_range).success);
        let duplicate = register(json!([
            {"callback": "x", "label": "A", "type": "toggle", "currentValue": true},
            {"callback": "x", "label": "B", "type": "toggle", "currentValue": false}
        ]));
        assert!(!schema.safe_parse(&duplicate).success);
        assert!(schema.safe_parse(&json!({"type": "escape"})).success);
    }

    #[test]
    fn annotation_round_trips() {
        let value = json!({"active": true, "selection": null, "changes": [{"registrationId": "r",
            "targetId": "t", "annotationControlChanges": [{"callback": "c",
            "previousValue": 1, "value": "x"}]}]});
        let parsed = gen_ui_tweak_annotation_schema()
            .parse(&value)
            .expect("accepted");
        let typed: GenUiTweakAnnotation = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        let select: GenUiAnnotationControl = serde_json::from_value(json!({"callback": "m",
            "label": "M", "type": "select", "currentValue": "a",
            "options": [{"label": "A", "value": "a"}]}))
        .expect("typed");
        assert!(is_gen_ui_annotation_value(&select, &json!("a")));
        assert!(!is_gen_ui_annotation_value(&select, &json!("b")));
        assert!(gen_ui_tweak_result_schema().safe_parse(&json!({})).success);
    }
}
