//! Port of `packages/shared/src/cloudContent.ts`: the wire schema of cloud-delivered dialog
//! content (campaigns, features, notices).
//!
//! Differences from the TypeScript:
//! - The unnamed member objects get names: `CloudContentImage`, `CloudContentVideoHero`,
//!   `CloudContentLottieHero`, `CloudContentInteractiveBundleHero`, the actions
//!   `CloudContent*Action`, and the dialog parts `CloudContentDialog`, `CloudContentDescription`,
//!   `CloudContentButton`.
//! - `Record<string, T>` fields (`data`, `events`, `actions`) are key-order-preserving
//!   `serde_json::Map`s; the schema validates their members.
//! - The `url` refine parses with `zc_net::url::Url` (`URL.canParse` / `new URL`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_regex::JsRegex;
use zc_schema::schema::{
    array, boolean, discriminated_union, enum_, literal, number, object, record, string,
    unknown,
};
use zc_schema::{IssueSpec, Schema};

use crate::zcode_task_types_core::{js_number_opt, literal_tag, tagged_union};

/// The theme of a dialog button; an empty or missing variant becomes `"default"`.
pub fn cloud_button_theme_schema() -> Schema {
    object([
        (
            "variant",
            enum_(&[
                "",
                "default",
                "outline",
                "secondary",
                "ghost",
                "destructive",
                "warning",
                "link",
            ])
            .optional()
            .transform(|value| match value.as_str() {
                Some(text) if !text.is_empty() => value.clone(),
                _ => Value::String("default".to_owned()),
            }),
        ),
        ("class", string().max(512).optional()),
        ("style", string().max(512).optional()),
    ])
}

/// True for a parsable `http:` / `https:` URL without credentials.
fn is_plain_web_url(value: &str) -> bool {
    let Ok(parsed) = zc_net::url::Url::parse(value) else {
        return false;
    };
    // `/^https?:\/\//iu`: a non-ASCII case variant cannot pass `Url::parse` as a scheme.
    let lower = value.to_ascii_lowercase();
    let web = lower.starts_with("http://") || lower.starts_with("https://");
    web && parsed.username().is_empty() && parsed.password().is_empty()
}

fn url() -> Schema {
    string()
        .max(4096)
        .url()
        .refine(
            |value| value.as_str().is_some_and(is_plain_web_url),
            None::<&str>,
        )
}

fn id() -> Schema {
    string().min(1).max(128)
}

fn image() -> Schema {
    object([
        ("type", literal("image")),
        ("src", url()),
        ("darkSrc", url().optional()),
        ("alt", string().max(500)),
        ("fit", enum_(&["cover", "contain"]).optional()),
    ])
}

/// The ZIP bundle of an interactive hero.
pub fn content_bundle_schema() -> Schema {
    object([
        ("format", literal("zip")),
        ("url", url()),
        ("entry", string().min(1).max(240)),
        (
            "sha256",
            string().regex(
                JsRegex::new("^[a-f0-9]{64}$", "u").expect("the sha256 pattern is valid"),
            ),
        ),
        (
            "sizeBytes",
            number()
                .int()
                .positive()
                .max(8 * 1024 * 1024)
                .optional(),
        ),
    ])
}

fn hero() -> Schema {
    discriminated_union(
        "type",
        vec![
            image(),
            object([
                ("type", literal("video")),
                ("src", url()),
                ("darkSrc", url().optional()),
                ("poster", url()),
                ("autoplay", boolean().optional()),
                ("loop", boolean().optional()),
                ("muted", literal(true)),
                ("fit", enum_(&["cover", "contain"]).optional()),
            ]),
            object([
                ("type", literal("lottie")),
                ("src", url()),
                ("darkSrc", url().optional()),
                ("autoplay", boolean().optional()),
                ("loop", boolean().optional()),
                ("speed", number().min(0.1).max(4).optional()),
                ("fallback", image().optional()),
            ]),
            object([
                ("type", literal("interactive_bundle")),
                ("runtime", literal("zcode-hero-sandbox-v1")),
                ("bundle", content_bundle_schema()),
                ("viewport", object([("aspectRatio", literal("4:3"))])),
                (
                    "data",
                    record(string(), unknown()).refine(
                        |value| {
                            zc_json::utf16::len(&zc_json::stringify::to_string(value)) <= 64000
                        },
                        None::<&str>,
                    ),
                ),
                (
                    "events",
                    record(id(), id()).refine(
                        |value| value.as_object().is_some_and(|map| map.len() <= 16),
                        None::<&str>,
                    ),
                ),
                ("fallback", image().optional()),
            ]),
        ],
    )
}

fn action() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([("type", literal("close"))]),
            object([("type", literal("dismiss_content"))]),
            object([
                ("type", literal("navigate")),
                (
                    "destination",
                    enum_(&["model_settings", "plugin_store", "settings"]),
                ),
            ]),
            object([
                ("type", literal("copy_text")),
                ("text", string().max(20000)),
            ]),
            object([("type", literal("open_external")), ("url", url())]),
            object([("type", literal("claim_plan")), ("planId", id())]),
        ],
    )
}

/// The whole dialog payload.
pub fn cloud_content_payload_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("id", id()),
        ("revision", number().int().positive()),
        ("kind", enum_(&["campaign", "feature", "notice"])),
        ("locale", enum_(&["zh-CN", "en-US"])),
        (
            "dialog",
            object([
                ("title", string().min(1).max(500)),
                (
                    "description",
                    object([
                        ("format", enum_(&["plain_text", "html", "markdown"])),
                        ("text", string().max(20000)),
                    ]),
                ),
                ("hero", hero()),
                (
                    "buttons",
                    array(object([
                        ("id", id()),
                        ("label", string().min(1).max(200)),
                        ("variant", enum_(&["primary", "secondary", "link"])),
                        ("theme", cloud_button_theme_schema().nullish()),
                        ("actionId", id()),
                    ]))
                    .max(4),
                ),
            ]),
        ),
        (
            "actions",
            record(id(), action()).refine(
                |value| value.as_object().is_some_and(|map| map.len() <= 16),
                None::<&str>,
            ),
        ),
    ])
    .super_refine(|payload, context| {
        let actions = payload.get("actions").and_then(Value::as_object);
        let buttons = payload
            .get("dialog")
            .and_then(|dialog| dialog.get("buttons"))
            .and_then(Value::as_array);
        let mut ids: Vec<&str> = Vec::new();
        for button in buttons.into_iter().flatten() {
            let button_id = button.get("id").and_then(Value::as_str).unwrap_or("");
            let action_id = button.get("actionId").and_then(Value::as_str).unwrap_or("");
            if ids.contains(&button_id) || !actions.is_some_and(|map| map.contains_key(action_id))
            {
                context.add_issue(IssueSpec::custom("Duplicate button or missing action"));
            }
            ids.push(button_id);
        }
    })
}

/// The visual variant of a button theme (after the transform: never empty).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudButtonThemeVariant {
    /// `"default"` (also what `""` and a missing variant become).
    #[default]
    #[serde(alias = "")]
    Default,
    /// `"outline"`
    Outline,
    /// `"secondary"`
    Secondary,
    /// `"ghost"`
    Ghost,
    /// `"destructive"`
    Destructive,
    /// `"warning"`
    Warning,
    /// `"link"`
    Link,
}

/// The type of [`cloud_button_theme_schema`] (its output).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudButtonTheme {
    /// The variant.
    #[serde(default)]
    pub variant: CloudButtonThemeVariant,
    /// Extra CSS classes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// Extra inline CSS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

literal_tag!(
    /// The tag of [`CloudContentImage`].
    CloudContentImageType => "image"
);
literal_tag!(
    /// The tag of [`CloudContentVideoHero`].
    CloudContentVideoHeroType => "video"
);
literal_tag!(
    /// The tag of [`CloudContentLottieHero`].
    CloudContentLottieHeroType => "lottie"
);
literal_tag!(
    /// The tag of [`CloudContentInteractiveBundleHero`].
    CloudContentInteractiveBundleHeroType => "interactive_bundle"
);
literal_tag!(
    /// The runtime of [`CloudContentInteractiveBundleHero`].
    CloudContentHeroRuntime => "zcode-hero-sandbox-v1"
);
literal_tag!(
    /// The only aspect ratio of an interactive hero viewport.
    CloudContentAspectRatio => "4:3"
);
literal_tag!(
    /// The format of [`CloudContentBundle`].
    CloudContentBundleFormat => "zip"
);

/// How media fills the hero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudContentFit {
    /// `"cover"`
    Cover,
    /// `"contain"`
    Contain,
}

/// An image hero (also the fallback of the other heroes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentImage {
    /// Always `"image"`.
    #[serde(rename = "type")]
    pub type_: CloudContentImageType,
    /// The image URL.
    pub src: String,
    /// The image URL for the dark theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_src: Option<String>,
    /// The alternative text.
    pub alt: String,
    /// How the image fills the hero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<CloudContentFit>,
}

/// The type of [`content_bundle_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentBundle {
    /// Always `"zip"`.
    pub format: CloudContentBundleFormat,
    /// The bundle URL.
    pub url: String,
    /// The entry file inside the archive.
    pub entry: String,
    /// The SHA-256 of the archive, lower-case hex.
    pub sha256: String,
    /// The archive size, at most 8 MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// A video hero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentVideoHero {
    /// Always `"video"`.
    #[serde(rename = "type")]
    pub type_: CloudContentVideoHeroType,
    /// The video URL.
    pub src: String,
    /// The video URL for the dark theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_src: Option<String>,
    /// The poster image URL.
    pub poster: String,
    /// Whether the video starts by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoplay: Option<bool>,
    /// Whether the video loops.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub loop_: Option<bool>,
    /// Always `true`.
    pub muted: bool,
    /// How the video fills the hero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<CloudContentFit>,
}

/// A Lottie animation hero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentLottieHero {
    /// Always `"lottie"`.
    #[serde(rename = "type")]
    pub type_: CloudContentLottieHeroType,
    /// The animation URL.
    pub src: String,
    /// The animation URL for the dark theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_src: Option<String>,
    /// Whether the animation starts by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoplay: Option<bool>,
    /// Whether the animation loops.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub loop_: Option<bool>,
    /// The playback speed, 0.1 to 4.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub speed: Option<f64>,
    /// The image shown when the animation cannot play.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<CloudContentImage>,
}

/// The viewport of an interactive hero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentViewport {
    /// Always `"4:3"`.
    pub aspect_ratio: CloudContentAspectRatio,
}

/// An interactive hero running a sandboxed bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentInteractiveBundleHero {
    /// Always `"interactive_bundle"`.
    #[serde(rename = "type")]
    pub type_: CloudContentInteractiveBundleHeroType,
    /// Always `"zcode-hero-sandbox-v1"`.
    pub runtime: CloudContentHeroRuntime,
    /// The bundle.
    pub bundle: CloudContentBundle,
    /// The viewport.
    pub viewport: CloudContentViewport,
    /// Data handed to the bundle (at most 64,000 characters of JSON).
    pub data: Map<String, Value>,
    /// Bundle events mapped to action ids (at most 16).
    pub events: Map<String, Value>,
    /// The image shown when the bundle cannot run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<CloudContentImage>,
}

tagged_union!(
    /// The hero of a dialog.
    pub enum CloudContentHero("type") {
        /// An image.
        Image(CloudContentImage) = "image",
        /// A video.
        Video(CloudContentVideoHero) = "video",
        /// A Lottie animation.
        Lottie(CloudContentLottieHero) = "lottie",
        /// A sandboxed interactive bundle.
        InteractiveBundle(CloudContentInteractiveBundleHero) = "interactive_bundle",
    }
);

/// The `type` of a hero (`CloudContentPayload["dialog"]["hero"]["type"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudContentHeroType {
    /// `"image"`
    Image,
    /// `"video"`
    Video,
    /// `"lottie"`
    Lottie,
    /// `"interactive_bundle"`
    InteractiveBundle,
}

impl CloudContentHero {
    /// The hero's `type`.
    pub fn hero_type(&self) -> CloudContentHeroType {
        match self {
            CloudContentHero::Image(_) => CloudContentHeroType::Image,
            CloudContentHero::Video(_) => CloudContentHeroType::Video,
            CloudContentHero::Lottie(_) => CloudContentHeroType::Lottie,
            CloudContentHero::InteractiveBundle(_) => CloudContentHeroType::InteractiveBundle,
        }
    }
}

literal_tag!(
    /// The tag of [`CloudContentCloseAction`].
    CloudContentCloseActionType => "close"
);
literal_tag!(
    /// The tag of [`CloudContentDismissContentAction`].
    CloudContentDismissContentActionType => "dismiss_content"
);
literal_tag!(
    /// The tag of [`CloudContentNavigateAction`].
    CloudContentNavigateActionType => "navigate"
);
literal_tag!(
    /// The tag of [`CloudContentCopyTextAction`].
    CloudContentCopyTextActionType => "copy_text"
);
literal_tag!(
    /// The tag of [`CloudContentOpenExternalAction`].
    CloudContentOpenExternalActionType => "open_external"
);
literal_tag!(
    /// The tag of [`CloudContentClaimPlanAction`].
    CloudContentClaimPlanActionType => "claim_plan"
);

/// Closes the dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudContentCloseAction {
    /// Always `"close"`.
    #[serde(rename = "type")]
    pub type_: CloudContentCloseActionType,
}

/// Dismisses the content for good.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudContentDismissContentAction {
    /// Always `"dismiss_content"`.
    #[serde(rename = "type")]
    pub type_: CloudContentDismissContentActionType,
}

/// Where a navigate action goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudContentNavigateDestination {
    /// `"model_settings"`
    ModelSettings,
    /// `"plugin_store"`
    PluginStore,
    /// `"settings"`
    Settings,
}

/// Opens a screen of the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudContentNavigateAction {
    /// Always `"navigate"`.
    #[serde(rename = "type")]
    pub type_: CloudContentNavigateActionType,
    /// The screen.
    pub destination: CloudContentNavigateDestination,
}

/// Copies a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudContentCopyTextAction {
    /// Always `"copy_text"`.
    #[serde(rename = "type")]
    pub type_: CloudContentCopyTextActionType,
    /// The text, at most 20,000 characters.
    pub text: String,
}

/// Opens a URL in the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudContentOpenExternalAction {
    /// Always `"open_external"`.
    #[serde(rename = "type")]
    pub type_: CloudContentOpenExternalActionType,
    /// The URL.
    pub url: String,
}

/// Claims a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentClaimPlanAction {
    /// Always `"claim_plan"`.
    #[serde(rename = "type")]
    pub type_: CloudContentClaimPlanActionType,
    /// The plan.
    pub plan_id: String,
}

tagged_union!(
    /// An action a button triggers.
    pub enum CloudContentAction("type") {
        /// Close.
        Close(CloudContentCloseAction) = "close",
        /// Dismiss.
        DismissContent(CloudContentDismissContentAction) = "dismiss_content",
        /// Navigate.
        Navigate(CloudContentNavigateAction) = "navigate",
        /// Copy a text.
        CopyText(CloudContentCopyTextAction) = "copy_text",
        /// Open a URL.
        OpenExternal(CloudContentOpenExternalAction) = "open_external",
        /// Claim a plan.
        ClaimPlan(CloudContentClaimPlanAction) = "claim_plan",
    }
);

/// What the content is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudContentKind {
    /// `"campaign"`
    Campaign,
    /// `"feature"`
    Feature,
    /// `"notice"`
    Notice,
}

/// The language of the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CloudContentLocale {
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
}

/// The format of the description text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudContentDescriptionFormat {
    /// `"plain_text"`
    PlainText,
    /// `"html"`
    Html,
    /// `"markdown"`
    Markdown,
}

/// The description of a dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudContentDescription {
    /// The text format.
    pub format: CloudContentDescriptionFormat,
    /// The text, at most 20,000 characters.
    pub text: String,
}

/// The visual weight of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudContentButtonVariant {
    /// `"primary"`
    Primary,
    /// `"secondary"`
    Secondary,
    /// `"link"`
    Link,
}

/// A dialog button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentButton {
    /// The button id, unique in the dialog.
    pub id: String,
    /// The label.
    pub label: String,
    /// The visual weight.
    pub variant: CloudContentButtonVariant,
    /// The theme.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub theme: Maybe<CloudButtonTheme>,
    /// The key of the action in [`CloudContentPayload::actions`].
    pub action_id: String,
}

/// The dialog of a payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloudContentDialog {
    /// The title.
    pub title: String,
    /// The description.
    pub description: CloudContentDescription,
    /// The hero.
    pub hero: CloudContentHero,
    /// At most four buttons.
    pub buttons: Vec<CloudContentButton>,
}

/// The type of [`cloud_content_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudContentPayload {
    /// Always `1`.
    pub schema_version: u64,
    /// The content id.
    pub id: String,
    /// The revision, positive.
    pub revision: u64,
    /// What the content is.
    pub kind: CloudContentKind,
    /// The language.
    pub locale: CloudContentLocale,
    /// The dialog.
    pub dialog: CloudContentDialog,
    /// The actions by id (each a [`CloudContentAction`]).
    pub actions: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn payload() -> Value {
        json!({
            "schemaVersion": 1,
            "id": "notice",
            "revision": 1,
            "kind": "feature",
            "locale": "en-US",
            "dialog": {
                "title": "Title",
                "description": {"format": "html", "text": "<b>Hello</b>"},
                "hero": {
                    "type": "interactive_bundle",
                    "runtime": "zcode-hero-sandbox-v1",
                    "bundle": {
                        "format": "zip",
                        "url": "https://example.com/hero.zip",
                        "sha256": "a".repeat(64),
                        "sizeBytes": 100,
                        "entry": "index.html"
                    },
                    "viewport": {"aspectRatio": "4:3"},
                    "data": {},
                    "events": {}
                },
                "buttons": [
                    {"id": "close", "label": "Close", "variant": "primary", "actionId": "close"}
                ]
            },
            "actions": {"close": {"type": "close"}}
        })
    }

    // From test/cloudContent.test.ts.
    #[test]
    fn rejects_malformed_urls() {
        let mut bad = payload();
        bad["dialog"]["hero"]["bundle"]["url"] = json!("https://");
        assert!(!cloud_content_payload_schema().safe_parse(&bad).success);
    }

    #[test]
    fn accepts_the_complete_zip_payload() {
        let parsed = cloud_content_payload_schema()
            .parse(&payload())
            .expect("accepted");
        assert_eq!(parsed["dialog"]["title"], json!("Title"));
        let typed: CloudContentPayload =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(
            typed.dialog.hero.hero_type(),
            CloudContentHeroType::InteractiveBundle
        );
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }

    #[test]
    fn rejects_bad_version_zip_and_dangling_buttons() {
        let schema = cloud_content_payload_schema();
        let mut bad = payload();
        bad["schemaVersion"] = json!(2);
        assert!(!schema.safe_parse(&bad).success);
        let mut bad = payload();
        bad["actions"] = json!({});
        assert!(!schema.safe_parse(&bad).success);
        let mut bad = payload();
        bad["dialog"]["hero"]["bundle"]["sha256"] = json!("bad");
        assert!(!schema.safe_parse(&bad).success);
    }

    #[test]
    fn rejects_oversized_duplicates_and_unknown_actions() {
        let schema = cloud_content_payload_schema();
        let mut bad = payload();
        bad["dialog"]["description"]["text"] = json!("x".repeat(20001));
        assert!(!schema.safe_parse(&bad).success);
        bad["dialog"]["description"]["text"] = json!("okay");
        let first = bad["dialog"]["buttons"][0].clone();
        bad["dialog"]["buttons"]
            .as_array_mut()
            .expect("array")
            .push(first);
        assert!(!schema.safe_parse(&bad).success);
        let mut bad = payload();
        bad["actions"] = json!({"close": {"type": "execute_js"}});
        assert!(!schema.safe_parse(&bad).success);
    }

    #[test]
    fn url_refine_rejects_credentials_and_other_schemes() {
        assert!(is_plain_web_url("HTTPS://example.com/a"));
        assert!(!is_plain_web_url("https://user:pw@example.com/"));
        assert!(!is_plain_web_url("ftp://example.com/"));
        assert!(!is_plain_web_url("https://"));
    }

    #[test]
    fn button_theme_variant_defaults() {
        let parsed = cloud_button_theme_schema()
            .parse(&json!({"variant": ""}))
            .expect("accepted");
        assert_eq!(parsed, json!({"variant": "default"}));
        let parsed = cloud_button_theme_schema().parse(&json!({})).expect("accepted");
        assert_eq!(parsed["variant"], json!("default"));
        let typed: CloudButtonTheme =
            serde_json::from_value(json!({"variant": ""})).expect("deserializes");
        assert_eq!(typed.variant, CloudButtonThemeVariant::Default);
    }
}
