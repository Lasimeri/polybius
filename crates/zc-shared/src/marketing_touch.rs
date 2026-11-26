//! Port of `packages/shared/src/marketingTouch.ts`: the wire contract of marketing touch
//! deliveries (banners and popups).
//!
//! The unnamed objects get names (`MarketingText`, `MarketingBannerButton`, `MarketingBanner`,
//! the action argument structs, the visual bodies). `MarketingBannerDelivery` /
//! `MarketingPopupDelivery` are structs dispatched on `resource_position`. The banner button's
//! empty format is normalized to `"plaintext"` by the schema; the typed format accepts `""` as
//! `plaintext` for the same reason.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_schema::Schema;
use zc_schema::schema::{
    array, discriminated_union, enum_, literal, number, object, record, string, unknown,
};

use crate::cloud_content::{CloudButtonTheme, cloud_button_theme_schema};
use crate::errors::SharedError;
use crate::zcode_task_types_core::{js_number, literal_tag, tagged_union};

fn id() -> Schema {
    string().trim().min(1).max(128)
}

fn is_plain_web_url(value: &str) -> bool {
    zc_net::url::Url::parse(value).is_ok_and(|parsed| {
        matches!(parsed.scheme(), "http" | "https")
            && parsed.username().is_empty()
            && parsed.password().is_empty()
    })
}

fn url() -> Schema {
    string().max(4096).url().refine(
        |value| value.as_str().is_some_and(is_plain_web_url),
        None::<&str>,
    )
}

/// A downloadable asset with its checksum.
pub fn marketing_asset_schema() -> Schema {
    object([
        ("src", url()),
        (
            "sha256",
            string()
                .regex(JsRegex::new("^[a-f0-9]{64}$", "u").expect("the sha256 pattern is valid")),
        ),
    ])
}

fn text() -> Schema {
    object([
        ("format", enum_(&["plaintext", "html", "markdown"])),
        ("content", string().max(20_000)),
    ])
}

/// Where a navigate action goes.
pub fn marketing_navigation_schema() -> Schema {
    discriminated_union(
        "page",
        vec![
            object([("page", literal("upgrade"))]).strict(),
            object([("page", literal("rewards"))]).strict(),
            object([
                ("page", literal("settings")),
                (
                    "section",
                    enum_(&[
                        "general",
                        "appearance",
                        "models",
                        "browser",
                        "computer_use",
                        "memory",
                        "subagents",
                        "plugins",
                        "mcp",
                        "skills",
                        "commands",
                        "hooks",
                        "usage",
                    ])
                    .optional(),
                ),
                ("provider_id", id().optional()),
            ])
            .strict()
            .refine(
                |args| {
                    args.get("provider_id").is_none()
                        || args.get("section").and_then(Value::as_str) == Some("models")
                },
                None::<&str>,
            ),
            object([
                ("page", literal("plugin_marketplace")),
                (
                    "plugin_id",
                    id().regex(
                        JsRegex::new(r"^[^@\s]+@[^@\s]+$", "u")
                            .expect("the plugin id pattern is valid"),
                    )
                    .optional(),
                ),
            ])
            .strict(),
        ],
    )
}

/// What a button does.
pub fn marketing_action_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([("type", literal("close"))]),
            object([
                ("type", literal("open_url")),
                ("args", object([("url", url())])),
            ]),
            object([
                ("type", literal("claim_zcode_plan")),
                ("args", object([("plan_id", id())])),
            ]),
            object([
                ("type", literal("navigate")),
                ("args", marketing_navigation_schema()),
            ]),
            object([
                ("type", literal("copy_text")),
                (
                    "args",
                    object([(
                        "text",
                        string().max(20_000).refine(
                            |value| {
                                value.as_str().is_some_and(|text| {
                                    !text.trim_matches(is_js_whitespace).is_empty()
                                })
                            },
                            None::<&str>,
                        ),
                    )])
                    .strict(),
                ),
            ]),
        ],
    )
}

fn button() -> Schema {
    object([
        ("text", text()),
        ("action", marketing_action_schema()),
        ("theme", cloud_button_theme_schema().nullish()),
    ])
}

// A banner allows an empty format; reusing the popup constraint would drop valid deliveries,
// so only here it is normalized to plain text.
fn banner_button() -> Schema {
    button().omit(&["theme"]).extend([(
        "text",
        text().extend([(
            "format",
            enum_(&["", "plaintext", "html", "markdown"]).transform(|value| match value.as_str() {
                Some(format) if !format.is_empty() => value.clone(),
                _ => Value::String("plaintext".to_owned()),
            }),
        )]),
    )])
}

fn layout() -> Schema {
    enum_(&["", "v1"]).optional()
}

fn visual_args() -> Schema {
    record(string(), unknown())
        .refine(
            |value| zc_json::utf16::len(&zc_json::stringify::to_string(value)) <= 64_000,
            None::<&str>,
        )
        .optional()
}

fn image() -> Schema {
    object([
        ("type", literal("image")),
        (
            "image",
            object([
                ("default", marketing_asset_schema()),
                ("dark", marketing_asset_schema().nullish()),
            ]),
        ),
        ("args", visual_args()),
    ])
}

/// A hero or background visual.
pub fn marketing_visual_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            image(),
            object([
                ("type", literal("video")),
                (
                    "video",
                    object([
                        ("src", marketing_asset_schema()),
                        ("fallback", marketing_asset_schema()),
                    ]),
                ),
                ("args", visual_args()),
            ]),
            object([
                ("type", literal("bundle")),
                (
                    "bundle",
                    object([
                        ("bundle", marketing_asset_schema()),
                        (
                            "entry",
                            string().min(1).max(240).refine(
                                |value| {
                                    value.as_str().is_some_and(|entry| {
                                        !entry.contains('\\')
                                            && entry.split('/').all(|part| {
                                                !part.is_empty() && part != "." && part != ".."
                                            })
                                    })
                                },
                                None::<&str>,
                            ),
                        ),
                        ("fallback", marketing_asset_schema().nullish()),
                    ]),
                ),
                ("args", visual_args()),
            ]),
        ],
    )
}

/// A popup.
pub fn marketing_popup_schema() -> Schema {
    object([
        ("layout", layout()),
        ("title", text()),
        ("description", text()),
        ("hero", marketing_visual_schema().nullish()),
        ("buttons", array(button()).max(4)),
    ])
}

fn banner() -> Schema {
    object([
        ("layout", layout()),
        ("background", marketing_visual_schema()),
        ("buttons", array(banner_button()).max(2)),
        ("success_popup", marketing_popup_schema().nullish()),
    ])
    .refine(
        |value| {
            let types: Vec<&str> = value
                .get("buttons")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|button| {
                    button
                        .get("action")
                        .and_then(|action| action.get("type"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                })
                .collect();
            types.iter().filter(|kind| **kind == "close").count() <= 1
                && types.iter().filter(|kind| **kind != "close").count() <= 1
        },
        None::<&str>,
    )
}

fn delivery(position: &'static str, field: &'static str, body: Schema) -> Schema {
    object([
        ("campaign_id", id()),
        ("priority", number().int().min(0).max(100)),
        ("resource_position", literal(position)),
        (field, body),
    ])
}

// The server renamed the old card to banner; the discriminator and the content field must
// change together, or valid deliveries are dropped.
/// One delivery.
pub fn marketing_delivery_schema() -> Schema {
    discriminated_union(
        "resource_position",
        vec![
            delivery("banner", "banner", banner()),
            delivery("popup", "popup", marketing_popup_schema()),
        ],
    )
}

fn envelope() -> Schema {
    object([
        ("code", literal(0)),
        (
            "data",
            object([
                ("server_time", number().finite()),
                ("language", enum_(&["zh-CN", "en-US"])),
                ("deliveries", array(unknown()).max(32)),
            ]),
        ),
    ])
}

/// The type of [`marketing_asset_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingAsset {
    /// The asset URL.
    pub src: String,
    /// The SHA-256, lower-case hex.
    pub sha256: String,
}

/// The format of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarketingTextFormat {
    /// `"plaintext"` (also what an empty banner format becomes).
    #[serde(alias = "")]
    Plaintext,
    /// `"html"`
    Html,
    /// `"markdown"`
    Markdown,
}

/// A formatted text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingText {
    /// The format.
    pub format: MarketingTextFormat,
    /// The content.
    pub content: String,
}

/// A settings section a navigation may open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketingSettingsSection {
    /// `"general"`
    General,
    /// `"appearance"`
    Appearance,
    /// `"models"`
    Models,
    /// `"browser"`
    Browser,
    /// `"computer_use"`
    ComputerUse,
    /// `"memory"`
    Memory,
    /// `"subagents"`
    Subagents,
    /// `"plugins"`
    Plugins,
    /// `"mcp"`
    Mcp,
    /// `"skills"`
    Skills,
    /// `"commands"`
    Commands,
    /// `"hooks"`
    Hooks,
    /// `"usage"`
    Usage,
}

/// The type of [`marketing_navigation_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "page", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarketingNavigation {
    /// `{ page: "upgrade" }`
    Upgrade,
    /// `{ page: "rewards" }`
    Rewards,
    /// `{ page: "settings", section?, provider_id? }`
    Settings {
        /// The section.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<MarketingSettingsSection>,
        /// The provider (only with the models section).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_id: Option<String>,
    },
    /// `{ page: "plugin_marketplace", plugin_id? }`
    PluginMarketplace {
        /// The plugin (`name@marketplace`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plugin_id: Option<String>,
    },
}

/// The arguments of `open_url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingOpenUrlArgs {
    /// The URL.
    pub url: String,
}

/// The arguments of `claim_zcode_plan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingClaimPlanArgs {
    /// The plan.
    pub plan_id: String,
}

/// The arguments of `copy_text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingCopyTextArgs {
    /// The text.
    pub text: String,
}

/// The type of [`marketing_action_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MarketingAction {
    /// Close.
    Close,
    /// Open a URL.
    OpenUrl {
        /// The arguments.
        args: MarketingOpenUrlArgs,
    },
    /// Claim a plan.
    ClaimZcodePlan {
        /// The arguments.
        args: MarketingClaimPlanArgs,
    },
    /// Navigate.
    Navigate {
        /// The destination.
        args: MarketingNavigation,
    },
    /// Copy a text.
    CopyText {
        /// The arguments.
        args: MarketingCopyTextArgs,
    },
}

/// A popup button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingButton {
    /// The label.
    pub text: MarketingText,
    /// The action.
    pub action: MarketingAction,
    /// The theme.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub theme: Maybe<CloudButtonTheme>,
}

/// A banner button (no theme).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingBannerButton {
    /// The label.
    pub text: MarketingText,
    /// The action.
    pub action: MarketingAction,
}

/// The layout version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarketingLayout {
    /// `""`
    #[serde(rename = "")]
    Empty,
    /// `"v1"`
    #[serde(rename = "v1")]
    V1,
}

/// The images of an image visual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingImageAssets {
    /// The default image.
    pub default: MarketingAsset,
    /// The dark theme image.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub dark: Maybe<MarketingAsset>,
}

/// The videos of a video visual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingVideoAssets {
    /// The video.
    pub src: MarketingAsset,
    /// The fallback image.
    pub fallback: MarketingAsset,
}

/// The bundle of a bundle visual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketingBundleAssets {
    /// The archive.
    pub bundle: MarketingAsset,
    /// The entry file (a safe relative path).
    pub entry: String,
    /// The fallback image.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub fallback: Maybe<MarketingAsset>,
}

/// The type of [`marketing_visual_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MarketingVisual {
    /// An image.
    Image {
        /// The images.
        image: MarketingImageAssets,
        /// Free arguments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Map<String, Value>>,
    },
    /// A video.
    Video {
        /// The videos.
        video: MarketingVideoAssets,
        /// Free arguments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Map<String, Value>>,
    },
    /// An interactive bundle.
    Bundle {
        /// The bundle.
        bundle: MarketingBundleAssets,
        /// Free arguments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Map<String, Value>>,
    },
}

/// The type of [`marketing_popup_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketingPopup {
    /// The layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<MarketingLayout>,
    /// The title.
    pub title: MarketingText,
    /// The description.
    pub description: MarketingText,
    /// The hero.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub hero: Maybe<MarketingVisual>,
    /// At most four buttons.
    pub buttons: Vec<MarketingButton>,
}

/// A banner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketingBanner {
    /// The layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<MarketingLayout>,
    /// The background.
    pub background: MarketingVisual,
    /// At most one close button and one other button.
    pub buttons: Vec<MarketingBannerButton>,
    /// The popup shown after a successful action.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub success_popup: Maybe<MarketingPopup>,
}

literal_tag!(
    /// The position of a banner delivery.
    MarketingBannerPosition => "banner"
);
literal_tag!(
    /// The position of a popup delivery.
    MarketingPopupPosition => "popup"
);

/// A banner delivery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketingBannerDelivery {
    /// The campaign.
    pub campaign_id: String,
    /// The priority, 0 to 100.
    pub priority: u64,
    /// Always `"banner"`.
    pub resource_position: MarketingBannerPosition,
    /// The banner.
    pub banner: MarketingBanner,
}

/// A popup delivery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketingPopupDelivery {
    /// The campaign.
    pub campaign_id: String,
    /// The priority, 0 to 100.
    pub priority: u64,
    /// Always `"popup"`.
    pub resource_position: MarketingPopupPosition,
    /// The popup.
    pub popup: MarketingPopup,
}

tagged_union!(
    /// The type of [`marketing_delivery_schema`].
    pub enum MarketingDelivery("resource_position") {
        /// A banner.
        Banner(Box<MarketingBannerDelivery>) = "banner",
        /// A popup.
        Popup(Box<MarketingPopupDelivery>) = "popup",
    }
);

impl MarketingDelivery {
    /// The resource position (`"banner"` or `"popup"`).
    pub fn resource_position(&self) -> &'static str {
        match self {
            MarketingDelivery::Banner(_) => "banner",
            MarketingDelivery::Popup(_) => "popup",
        }
    }

    /// The campaign.
    pub fn campaign_id(&self) -> &str {
        match self {
            MarketingDelivery::Banner(delivery) => &delivery.campaign_id,
            MarketingDelivery::Popup(delivery) => &delivery.campaign_id,
        }
    }
}

/// The language of a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarketingLanguage {
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
}

/// The result of [`parse_marketing_touch_response`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketingTouchSnapshot {
    /// The server time in milliseconds.
    #[serde(with = "js_number")]
    pub server_time: f64,
    /// The language.
    pub language: MarketingLanguage,
    /// The valid deliveries, one per position.
    pub deliveries: Vec<MarketingDelivery>,
    /// How many deliveries were rejected.
    pub rejected_count: u64,
}

/// One bad delivery does not affect the other positions; a failed envelope must not pose as a
/// successful empty result (it fails).
pub fn parse_marketing_touch_response(
    input: &Value,
) -> Result<MarketingTouchSnapshot, SharedError> {
    let parsed = envelope().parse(input)?;
    let data = &parsed["data"];
    let schema = marketing_delivery_schema();
    let mut deliveries: Vec<MarketingDelivery> = Vec::new();
    let mut rejected_count = 0u64;
    let mut positions: Vec<&'static str> = Vec::new();
    for raw in data["deliveries"].as_array().into_iter().flatten() {
        let delivery = schema
            .safe_parse(raw)
            .data
            .and_then(|value| serde_json::from_value::<MarketingDelivery>(value).ok());
        match delivery {
            Some(delivery) if !positions.contains(&delivery.resource_position()) => {
                positions.push(delivery.resource_position());
                deliveries.push(delivery);
            }
            _ => rejected_count += 1,
        }
    }
    let language: MarketingLanguage = zc_schema::typed::from_value(data["language"].clone())?;
    Ok(MarketingTouchSnapshot {
        server_time: data["server_time"].as_f64().unwrap_or(f64::NAN) * 1000.0,
        language,
        deliveries,
        rejected_count,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn asset() -> Value {
        json!({"src": "https://cdn.example.com/banner.png", "sha256": "a".repeat(64)})
    }

    fn text() -> Value {
        json!({"format": "plaintext", "content": "Hello", "style": {}})
    }

    fn button(kind: &str) -> Value {
        json!({"text": text(), "action": {"type": kind, "args": {}}})
    }

    fn popup() -> Value {
        json!({"title": text(), "description": text(), "buttons": [button("close")]})
    }

    fn envelope(deliveries: Vec<Value>) -> Value {
        json!({"code": 0, "data": {"server_time": 1, "language": "en-US", "deliveries": deliveries}})
    }

    fn banner_delivery(format: Value, content: &str) -> Value {
        json!({"campaign_id": "banner", "resource_position": "banner", "priority": 1,
            "banner": {"background": {"type": "image", "image": {"default": asset()}},
                "buttons": [
                    {"text": {"format": format.clone(), "content": content}, "action": {"type": "close"}},
                    {"text": {"format": format, "content": content},
                     "action": {"type": "claim_zcode_plan", "args": {"plan_id": "plan"}}}
                ],
                "success_popup": popup()}})
    }

    // From test/marketingTouch.test.ts.
    #[test]
    fn rejects_lottie_without_dropping_siblings() {
        let hero = json!({"type": "lottie", "lottie": {"src": asset()}});
        let mut bad_popup = popup();
        bad_popup["hero"] = hero.clone();
        assert!(!marketing_popup_schema().safe_parse(&bad_popup).success);
        let result = parse_marketing_touch_response(&envelope(vec![
            json!({"campaign_id": "unsupported", "resource_position": "banner", "priority": 1,
                "banner": {"background": hero, "buttons": []}}),
            json!({"campaign_id": "valid", "resource_position": "popup", "priority": 1,
                "popup": popup()}),
        ]))
        .expect("parsed");
        assert_eq!(result.rejected_count, 1);
        let ids: Vec<&str> = result
            .deliveries
            .iter()
            .map(MarketingDelivery::campaign_id)
            .collect();
        assert_eq!(ids, ["valid"]);
    }

    #[test]
    fn accepts_video_backgrounds() {
        let background = json!({"type": "video", "video": {"src": asset(), "fallback": asset()}});
        let result =
            parse_marketing_touch_response(&envelope(vec![json!({"campaign_id": "video",
            "resource_position": "banner", "priority": 1,
            "banner": {"background": background, "buttons": [button("close")]}})]))
            .expect("parsed");
        assert_eq!(result.rejected_count, 0);
        assert_eq!(result.deliveries.len(), 1);
        assert_eq!(result.server_time, 1000.0);
    }

    #[test]
    fn empty_banner_formats_become_plaintext() {
        for content in ["", "领取"] {
            let result = parse_marketing_touch_response(&envelope(vec![banner_delivery(
                json!(""),
                content,
            )]))
            .expect("parsed");
            assert_eq!(result.rejected_count, 0);
            let MarketingDelivery::Banner(delivery) = &result.deliveries[0] else {
                panic!("a banner delivery");
            };
            for button in &delivery.banner.buttons {
                assert_eq!(button.text.format, MarketingTextFormat::Plaintext);
                assert_eq!(button.text.content, content);
            }
        }
        for format in [Value::Null, json!("unknown")] {
            let result =
                parse_marketing_touch_response(&envelope(vec![banner_delivery(format, "")]))
                    .expect("parsed");
            assert_eq!(result.rejected_count, 1);
        }
    }

    #[test]
    fn bundle_entries_must_be_safe_and_popups_strict() {
        let mut raw = banner_delivery(json!(""), "");
        raw["banner"]["background"] = json!({"type": "bundle", "bundle": {
            "bundle": {"src": "https://cdn.example.com/banner.zip", "sha256": "a".repeat(64)},
            "entry": "index.html", "fallback": asset()}, "args": {"heading": "Weekend"}});
        let ok = parse_marketing_touch_response(&envelope(vec![raw.clone()])).expect("parsed");
        assert_eq!(ok.rejected_count, 0);
        raw["banner"]["background"]["bundle"]["entry"] = json!("../index.html");
        let bad = parse_marketing_touch_response(&envelope(vec![raw])).expect("parsed");
        assert_eq!(bad.rejected_count, 1);
        let mut empty_format_popup = popup();
        empty_format_popup["title"]["format"] = json!("");
        let result =
            parse_marketing_touch_response(&envelope(vec![json!({"campaign_id": "popup",
            "resource_position": "popup", "priority": 1, "popup": empty_format_popup})]))
            .expect("parsed");
        assert_eq!(result.rejected_count, 1);
        assert!(parse_marketing_touch_response(&json!({"code": 1})).is_err());
        assert!(
            marketing_action_schema()
                .safe_parse(&json!({"type": "navigate", "args": {"page": "settings",
                "section": "mcp", "provider_id": "p"}}))
                .success
                .eq(&false)
        );
    }
}
