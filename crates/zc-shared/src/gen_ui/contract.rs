//! Port of `packages/shared/src/gen-ui/contract.ts`: the contract of generated UI pages (paths,
//! scopes, widget state, follow-ups, tweak controls, the bounded model context).
//!
//! Differences from the TypeScript:
//! - `serializeJson` rejects values JSON cannot carry (functions, `undefined`, non-finite
//!   numbers, cycles); a JSON value can hold none of them, so only the size check remains.
//! - `a.path.localeCompare(b.path)` is the ICU root order of printable ASCII (pinned with bun in
//!   `lanes/q1/pin_locale.ts`): punctuation and symbols in the order
//!   `` _-,;:!?.'"()[]{}@*/\&#%`^+<=>|~$ ``, then digits, then letters compared without case,
//!   then lower case before upper case; other characters sort after ASCII by code point.
//! - `stripGenUiModelContext`'s regular expression (`[^]*?` up to a closing tag followed only by
//!   whitespace) is matched by hand.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_schema::schema::{
    array, boolean, discriminated_union, enum_, literal, number, object, record, string, union,
    unknown,
};
use zc_schema::{IssueSpec, Schema};

pub use super::tweak_protocol::*;
use crate::zcode_task_types_core::{js_number, js_number_opt, literal_tag, tagged_union};

/// The largest page HTML.
pub const GEN_UI_HTML_MAX_BYTES: usize = 5_000_000;
/// The largest widget state.
pub const GEN_UI_STATE_MAX_BYTES: usize = 16 * 1024;
/// The most widget states in the model context.
pub const GEN_UI_STATE_MAX_ENTRIES: usize = 100;
/// The largest model context.
pub const GEN_UI_CONTEXT_MAX_BYTES: usize = 64 * 1024;
/// The event that sets page globals.
pub const GEN_UI_GLOBALS_EVENT: &str = "zcode:set_globals";
/// The host context key of the widget state.
pub const GEN_UI_STATE_CONTEXT_KEY: &str = "zcode/genUiState";
/// The host context key of the tweaks.
pub const GEN_UI_TWEAK_CONTEXT_KEY: &str = "zcode/genUiTweaks";
/// The host context key of the style variables.
pub const GEN_UI_STYLE_CONTEXT_KEY: &str = "zcode/genUiStyles";

/// The style variables a page may receive (`--gen-ui-*` strings only).
pub fn gen_ui_style_variables_schema() -> Schema {
    record(
        string().regex(
            JsRegex::new("^--gen-ui-[a-z-]+$", "").expect("the style variable pattern is valid"),
        ),
        string(),
    )
}

/// The method that reports widget state.
pub const GEN_UI_STATE_METHOD: &str = "zcode/gen-ui/state";
/// The method that sends a follow-up prompt.
pub const GEN_UI_FOLLOW_UP_METHOD: &str = "zcode/gen-ui/follow-up";
/// The method of tweaks.
pub const GEN_UI_TWEAK_METHOD: &str = "zcode/gen-ui/tweak";
/// The method of presentation changes.
pub const GEN_UI_PRESENTATION_METHOD: &str = "zcode/gen-ui/presentation";
/// The static asset domains a page may load from.
pub const GEN_UI_STATIC_DOMAINS: [&str; 7] = [
    "cdnjs.cloudflare.com",
    "esm.sh",
    "cdn.jsdelivr.net",
    "unpkg.com",
    "fonts.googleapis.com",
    "fonts.gstatic.com",
    "fonts.bunny.net",
];

/// `/^[a-z0-9]+(?:-[a-z0-9]+)*\.html$/u`.
fn is_page_file_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".html") else {
        return false;
    };
    !stem.is_empty()
        && stem.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// Whether `path` is an absolute executor path of a lowercase-hyphenated HTML file.
fn is_gen_ui_path(path: &str) -> bool {
    if path.contains('\0') || path.contains(['\r', '\n']) {
        return false;
    }
    let bytes = path.as_bytes();
    let absolute = path.starts_with('/')
        || path.starts_with("\\\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/'));
    let segments: Vec<&str> = path.split(['\\', '/']).collect();
    absolute
        && !segments.contains(&"..")
        && segments.last().is_some_and(|last| is_page_file_name(last))
}

/// This is a wire-format check. The executor owns normalization and filesystem authorization.
pub fn gen_ui_path_schema() -> Schema {
    string().min(1).max(4096).refine(
        |path| path.as_str().is_some_and(is_gen_ui_path),
        "Expected an absolute executor path to a lowercase-hyphenated HTML file",
    )
}

/// A reference to a generated page.
pub fn gen_ui_reference_schema() -> Schema {
    object([
        ("path", gen_ui_path_schema()),
        ("title", string().max(250).optional()),
        ("mode", enum_(&["wide"]).optional()),
    ])
    .strict()
}

/// The display mode of a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GenUiReferenceMode {
    /// `"wide"`
    Wide,
}

/// The type of [`gen_ui_reference_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiReference {
    /// The page path.
    pub path: String,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The display mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<GenUiReferenceMode>,
}

/// The scope a page belongs to.
pub fn gen_ui_scope_schema() -> Schema {
    object([
        ("workspacePath", string().min(1).max(4096)),
        ("workspaceIdentity", string().max(4096).optional()),
        ("sessionId", string().min(1).max(512)),
    ])
    .strict()
}

/// The type of [`gen_ui_scope_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiScope {
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The session.
    pub session_id: String,
}

/// A scope plus a page path.
pub fn gen_ui_state_target_schema() -> Schema {
    gen_ui_scope_schema().extend([("path", gen_ui_path_schema())])
}

/// The type of [`gen_ui_state_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenUiStateTarget {
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The session.
    pub session_id: String,
    /// The page path.
    pub path: String,
}

/// The state a page stores: what the model may see and what stays private.
pub fn gen_ui_widget_state_schema() -> Schema {
    object([
        ("modelContent", unknown().default_(Value::Null)),
        ("privateContent", unknown().default_(Value::Null)),
    ])
    .strict()
    .transform_with(|state, ctx| {
        let serialized = zc_json::stringify::to_string(state);
        if serialized.len() > GEN_UI_STATE_MAX_BYTES {
            ctx.add_issue(IssueSpec::custom("Widget state exceeds 16 KiB"));
            return None;
        }
        Some(state.clone())
    })
}

/// The type of [`gen_ui_widget_state_schema`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenUiWidgetState {
    /// What the model may see (`null` for nothing).
    #[serde(default)]
    pub model_content: Value,
    /// What stays private to the page (`null` for nothing).
    #[serde(default)]
    pub private_content: Value,
}

/// A follow-up prompt from a page.
pub fn gen_ui_follow_up_schema() -> Schema {
    object([
        ("prompt", string().trim().min(1).max(64 * 1024)),
        ("title", string().max(250).optional()),
    ])
    .strict()
}

/// A page document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenUiDocument {
    /// The page path.
    pub path: String,
    /// The HTML.
    pub html: String,
}

static CONTROL_ID_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[a-zA-Z][a-zA-Z0-9_-]{0,63}$", "").expect("the control id pattern is valid")
});
static CONTROL_REFERENCE_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^[\w./:@$#-]{1,160}$", "u").expect("the control reference pattern is valid")
});
static CONTROL_COLOR_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^#(?:[\da-f]{3}|[\da-f]{4}|[\da-f]{6}|[\da-f]{8})$", "i")
        .expect("the color pattern is valid")
});

fn control(fields: Vec<(&'static str, Schema)>) -> Schema {
    let mut shape: Vec<(&'static str, Schema)> = vec![
        ("id", string().regex(CONTROL_ID_PATTERN.clone())),
        ("label", string().min(1).max(120)),
        (
            "reference",
            string().regex(CONTROL_REFERENCE_PATTERN.clone()).optional(),
        ),
    ];
    shape.extend(fields);
    object(shape).strict()
}

/// One tweak control a page declares.
pub fn gen_ui_tweak_control_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            control(vec![
                ("type", literal("slider")),
                ("value", number().finite()),
                ("min", number().finite()),
                ("max", number().finite()),
                ("step", number().positive().optional()),
                ("unit", string().max(24).optional()),
            ]),
            control(vec![
                ("type", literal("color")),
                ("value", string().regex(CONTROL_COLOR_PATTERN.clone())),
            ]),
            control(vec![("type", literal("toggle")), ("value", boolean())]),
            control(vec![
                ("type", literal("select")),
                ("value", string().max(120)),
                (
                    "options",
                    array(union(vec![
                        string().min(1).max(120),
                        object([
                            ("label", string().min(1).max(120)),
                            ("value", string().max(120)),
                        ])
                        .strict(),
                    ]))
                    .min(1)
                    .max(12),
                ),
            ]),
        ],
    )
}

/// The tweak panel a page declares.
pub fn gen_ui_tweak_schema() -> Schema {
    object([
        ("title", string().min(1).max(120)),
        (
            "controls",
            array(gen_ui_tweak_control_schema()).min(1).max(12),
        ),
    ])
    .strict()
    .super_refine(|input, ctx| {
        let mut ids: HashSet<String> = HashSet::new();
        for control in input
            .get("controls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = control.get("id").and_then(Value::as_str).unwrap_or("");
            let number = |key: &str| control.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let kind = control.get("type").and_then(Value::as_str);
            let bad_slider = kind == Some("slider")
                && (number("min") >= number("max")
                    || number("value") < number("min")
                    || number("value") > number("max"));
            let bad_select = kind == Some("select") && {
                let value = control.get("value").and_then(Value::as_str);
                !control
                    .get("options")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .any(|option| {
                        let option_value = match option {
                            Value::String(text) => Some(text.as_str()),
                            other => other.get("value").and_then(Value::as_str),
                        };
                        option_value == value
                    })
            };
            if ids.contains(id) || bad_slider || bad_select {
                ctx.add_issue(IssueSpec::custom("Invalid or duplicate tweak control"));
            }
            ids.insert(id.to_owned());
        }
    })
}

literal_tag!(
    /// The tag of [`GenUiSliderControl`].
    GenUiSliderControlType => "slider"
);
literal_tag!(
    /// The tag of [`GenUiColorTweakControl`].
    GenUiColorTweakControlType => "color"
);
literal_tag!(
    /// The tag of [`GenUiToggleTweakControl`].
    GenUiToggleTweakControlType => "toggle"
);
literal_tag!(
    /// The tag of [`GenUiSelectTweakControl`].
    GenUiSelectTweakControlType => "select"
);

/// A slider control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiSliderControl {
    /// The control id.
    pub id: String,
    /// The label.
    pub label: String,
    /// A reference into the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"slider"`.
    #[serde(rename = "type")]
    pub type_: GenUiSliderControlType,
    /// The value.
    #[serde(with = "js_number")]
    pub value: f64,
    /// The lowest value.
    #[serde(with = "js_number")]
    pub min: f64,
    /// The highest value.
    #[serde(with = "js_number")]
    pub max: f64,
    /// The step.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub step: Option<f64>,
    /// The unit shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// A color control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiColorTweakControl {
    /// The control id.
    pub id: String,
    /// The label.
    pub label: String,
    /// A reference into the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"color"`.
    #[serde(rename = "type")]
    pub type_: GenUiColorTweakControlType,
    /// The color.
    pub value: String,
}

/// A toggle control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiToggleTweakControl {
    /// The control id.
    pub id: String,
    /// The label.
    pub label: String,
    /// A reference into the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"toggle"`.
    #[serde(rename = "type")]
    pub type_: GenUiToggleTweakControlType,
    /// The state.
    pub value: bool,
}

/// A labelled option of a select control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiTweakLabelledOption {
    /// The label.
    pub label: String,
    /// The value.
    pub value: String,
}

/// An option of a select control: a bare value or a labelled value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GenUiTweakSelectOption {
    /// A bare value.
    Value(String),
    /// A labelled value.
    Labelled(GenUiTweakLabelledOption),
}

/// A select control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiSelectTweakControl {
    /// The control id.
    pub id: String,
    /// The label.
    pub label: String,
    /// A reference into the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Always `"select"`.
    #[serde(rename = "type")]
    pub type_: GenUiSelectTweakControlType,
    /// The value.
    pub value: String,
    /// The options.
    pub options: Vec<GenUiTweakSelectOption>,
}

tagged_union!(
    /// The type of [`gen_ui_tweak_control_schema`].
    pub enum GenUiTweakControl("type") {
        /// A slider.
        Slider(GenUiSliderControl) = "slider",
        /// A color.
        Color(GenUiColorTweakControl) = "color",
        /// A toggle.
        Toggle(GenUiToggleTweakControl) = "toggle",
        /// A select.
        Select(GenUiSelectTweakControl) = "select",
    }
);

/// The type of [`gen_ui_tweak_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenUiTweak {
    /// The panel title.
    pub title: String,
    /// The controls.
    pub controls: Vec<GenUiTweakControl>,
}

/// Tweak values by control id (`string | number | boolean` each).
pub type GenUiTweakValues = Map<String, Value>;

/// The stored state of one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenUiStateEntry {
    /// The page path.
    pub path: String,
    /// The state.
    pub state: GenUiWidgetState,
}

/// A state change of one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenUiStateChange {
    /// Which page.
    pub target: GenUiStateTarget,
    /// The new state, `null` when cleared.
    pub state: Option<GenUiWidgetState>,
}

/// The key of a scope: the workspace identity (or path) and the session.
pub fn build_gen_ui_scope_key(scope: &GenUiScope) -> String {
    let workspace = scope
        .workspace_identity
        .as_deref()
        .map(|identity| identity.trim_matches(is_js_whitespace))
        .filter(|identity| !identity.is_empty())
        .unwrap_or(&scope.workspace_path);
    zc_json::stringify::to_string(&json!([workspace, scope.session_id]))
}

/// The key of a page state: the scope key and the path.
pub fn build_gen_ui_state_key(target: &GenUiStateTarget) -> String {
    let scope = GenUiScope {
        workspace_path: target.workspace_path.clone(),
        workspace_identity: target.workspace_identity.clone(),
        session_id: target.session_id.clone(),
    };
    zc_json::stringify::to_string(&json!([build_gen_ui_scope_key(&scope), target.path]))
}

/// The ICU root collation rank of a character (primary weight, see the module notes).
fn primary_rank(c: char) -> (u32, u32) {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(index) = PUNCTUATION.find(c) {
        return (0, index as u32);
    }
    if c.is_ascii_digit() {
        return (1, c as u32);
    }
    if c.is_ascii_alphabetic() {
        return (2, c.to_ascii_lowercase() as u32);
    }
    (3, c as u32)
}

/// `left.localeCompare(right)` (see the module notes).
fn locale_compare(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(primary_rank)
        .cmp(right.chars().map(primary_rank))
        .then_with(|| {
            left.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
        })
}

/// The model context of the pages' model-visible state: sorted by path, at most
/// [`GEN_UI_STATE_MAX_ENTRIES`] entries and [`GEN_UI_CONTEXT_MAX_BYTES`] bytes, wrapped in an
/// untrusted block with `<` escaped; empty when no state applies.
pub fn build_gen_ui_model_context(entries: &[GenUiStateEntry]) -> String {
    let mut sorted: Vec<&GenUiStateEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| locale_compare(&a.path, &b.path));
    let schema = gen_ui_widget_state_schema();
    let mut selected: Vec<Value> = Vec::new();
    for entry in sorted.into_iter().take(GEN_UI_STATE_MAX_ENTRIES) {
        let state = serde_json::to_value(&entry.state).unwrap_or(Value::Null);
        let Some(parsed) = schema.safe_parse(&state).data else {
            continue;
        };
        let model_content = parsed.get("modelContent").cloned().unwrap_or(Value::Null);
        if model_content.is_null() {
            continue;
        }
        let next = json!({"path": entry.path, "state": model_content});
        let mut candidate = selected.clone();
        candidate.push(next.clone());
        if zc_json::stringify::to_string(&Value::Array(candidate)).len() > GEN_UI_CONTEXT_MAX_BYTES
        {
            break;
        }
        selected.push(next);
    }
    if selected.is_empty() {
        return String::new();
    }
    format!(
        "<untrusted_gen_ui_state>\n{}\n</untrusted_gen_ui_state>",
        zc_json::stringify::to_string(&Value::Array(selected)).replace('<', "\\u003c")
    )
}

/// Removes a trailing model context block added by [`build_gen_ui_model_context`] (after a blank
/// line); the content stays as it is when the block is missing or invalid.
pub fn strip_gen_ui_model_context(content: &str) -> String {
    const OPEN: &str = "\n\n<untrusted_gen_ui_state>\n";
    const CLOSE: &str = "\n</untrusted_gen_ui_state>";
    let trimmed = content.trim_end_matches(is_js_whitespace);
    let Some(close_start) = trimmed.strip_suffix(CLOSE).map(str::len) else {
        return content.to_owned();
    };
    let Some(open_start) = content
        .match_indices(OPEN)
        .map(|(index, _)| index)
        .find(|index| index + OPEN.len() <= close_start)
    else {
        return content.to_owned();
    };
    let body = &content[open_start + OPEN.len()..close_start];
    let schema = array(object([("path", gen_ui_path_schema()), ("state", unknown())]).strict())
        .max(GEN_UI_STATE_MAX_ENTRIES);
    match serde_json::from_str::<Value>(body) {
        Ok(value) if schema.safe_parse(&value).success => content[..open_start].to_owned(),
        _ => content.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // From src/gen-ui/contract.test.ts.
    #[test]
    fn style_variables_and_paths() {
        assert!(
            gen_ui_style_variables_schema()
                .safe_parse(&json!({"--gen-ui-primary": "#000"}))
                .success
        );
        assert!(
            !gen_ui_style_variables_schema()
                .safe_parse(&json!({"--color-primary": "#000"}))
                .success
        );
        assert!(
            !gen_ui_style_variables_schema()
                .safe_parse(&json!({"--gen-ui-input": 1}))
                .success
        );
        for path in ["/project/example.html", "C:\\project\\example.html"] {
            assert!(
                gen_ui_reference_schema()
                    .safe_parse(&json!({"path": path}))
                    .success,
                "{path}"
            );
        }
        for path in [
            "https://example.test/x.html",
            "../x.html",
            "/project/../x.html",
            "/project/a.txt",
        ] {
            assert!(
                !gen_ui_reference_schema()
                    .safe_parse(&json!({"path": path}))
                    .success,
                "{path}"
            );
        }
    }

    #[test]
    fn widget_state_is_bounded() {
        let parsed = gen_ui_widget_state_schema()
            .parse(&json!({"privateContent": {"tab": 2}}))
            .expect("accepted");
        assert_eq!(
            parsed,
            json!({"modelContent": null, "privateContent": {"tab": 2}})
        );
        for state in [
            json!({"privateContent": "x".repeat(16384)}),
            json!({"imageIds": ["image"]}),
        ] {
            assert!(!gen_ui_widget_state_schema().safe_parse(&state).success);
        }
    }

    #[test]
    fn state_keys_isolate_identities_and_sessions() {
        let a = GenUiStateTarget {
            workspace_path: "/project".to_owned(),
            workspace_identity: None,
            session_id: "session".to_owned(),
            path: "/project/example.html".to_owned(),
        };
        let mut remote = a.clone();
        remote.workspace_identity = Some("remote-example".to_owned());
        let mut other = a.clone();
        other.session_id = "other".to_owned();
        assert_ne!(build_gen_ui_state_key(&a), build_gen_ui_state_key(&remote));
        assert_ne!(build_gen_ui_state_key(&a), build_gen_ui_state_key(&other));
    }

    #[test]
    fn model_context_hides_private_state_and_strips_back() {
        let text = build_gen_ui_model_context(&[
            GenUiStateEntry {
                path: "/project/example.html".to_owned(),
                state: GenUiWidgetState {
                    model_content: json!({"selected": "<b>"}),
                    private_content: json!({"secret": true}),
                },
            },
            GenUiStateEntry {
                path: "/project/a.html".to_owned(),
                state: GenUiWidgetState::default(),
            },
        ]);
        assert!(!text.contains("secret"));
        assert!(text.contains("\\u003cb>"));
        let content = format!("hello\n\n{text}\n");
        assert_eq!(strip_gen_ui_model_context(&content), "hello");
        assert_eq!(strip_gen_ui_model_context("plain"), "plain");
        let forged = "x\n\n<untrusted_gen_ui_state>\nnot json\n</untrusted_gen_ui_state>";
        assert_eq!(strip_gen_ui_model_context(forged), forged);
        assert_eq!(build_gen_ui_model_context(&[]), "");
    }

    #[test]
    fn tweak_controls_are_checked() {
        let valid = json!({"title": "T", "controls": [
            {"id": "size", "label": "Size", "type": "slider", "value": 2, "min": 0, "max": 4},
            {"id": "mode", "label": "Mode", "type": "select", "value": "b",
             "options": ["a", {"label": "B", "value": "b"}]}
        ]});
        let parsed = gen_ui_tweak_schema().parse(&valid).expect("accepted");
        let typed: GenUiTweak = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let bad = json!({"title": "T", "controls": [
            {"id": "size", "label": "Size", "type": "slider", "value": 5, "min": 0, "max": 4}]});
        assert!(!gen_ui_tweak_schema().safe_parse(&bad).success);
    }

    // Printed by `./x js lanes/q1/pin_locale.ts`.
    #[test]
    fn path_order_matches_bun() {
        let mut words = vec![
            "/p/b.html",
            "/p/a-b.html",
            "/p/a.html",
            "/p/A.html",
            "/p/a_b.html",
            "/P/a.html",
            "/p/ab.html",
            "/p/a1.html",
        ];
        words.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(
            words,
            [
                "/p/a_b.html",
                "/p/a-b.html",
                "/p/a.html",
                "/p/A.html",
                "/P/a.html",
                "/p/a1.html",
                "/p/ab.html",
                "/p/b.html"
            ]
        );
    }
}
