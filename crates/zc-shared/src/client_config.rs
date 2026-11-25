//! Port of `packages/shared/src/clientConfig.ts`: the public client configuration the service
//! publishes, reduced to the fields the client reads.
//!
//! Differences from the TypeScript: `ClientConfigSnapshot` lists its keys in the order
//! `parseClientConfigSnapshot` writes them (plugin store order, UI recommendations, zsrc URL),
//! which is what `JSON.stringify` of a parsed snapshot prints; the interface declares the last
//! two the other way round. A thrown `Error` is `SharedError::Error`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::{Schema, array, boolean, literal, object, string, unknown};

use crate::errors::SharedError;
use crate::plugin_store_order::{PluginStoreOrder, parse_plugin_store_order};

/// A UI plugin recommendation: only the plugin and the surface identity are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPluginRecommendation {
    /// The plugin id (trimmed, not empty).
    pub plugin_id: String,
    /// The surface id (trimmed, not empty).
    pub surface_id: String,
}

/// Only the public fields that are wired in explicitly enter the service snapshot; account and
/// provider configuration is never passed through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfigSnapshot {
    /// The display order of the plugin store, `null` when absent or invalid.
    pub plugin_store_order: Option<PluginStoreOrder>,
    /// The valid UI plugin recommendations, empty when absent or invalid.
    pub ui_plugin_recommendations: Vec<UiPluginRecommendation>,
    /// The security report entry (an `http` or `https` URL), `null` when absent or invalid.
    pub zsrc_url: Option<String>,
}

fn ui_plugin_recommendations_schema() -> Schema {
    array(object([
        ("pluginId", string().trim().min(1)),
        ("surfaceId", string().trim().min(1)),
    ]))
}

fn http_scheme_regex() -> JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            JsRegex::new(r"^https?:\/\/", "i").expect("the http scheme pattern is valid")
        })
        .clone()
}

fn zsrc_schema() -> Schema {
    object([(
        "url",
        string().trim().url().refine(
            |value| {
                value
                    .as_str()
                    .is_some_and(|text| http_scheme_regex().is_match(text))
            },
            None,
        ),
    )])
}

/// The options of reading the client configuration.
pub fn client_config_read_options_schema() -> Schema {
    object([("forceRefresh", boolean().optional())])
}

/// The type inferred from [`client_config_read_options_schema`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfigReadOptions {
    /// Reads past the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_refresh: Option<bool>,
}

fn envelope_schema() -> Schema {
    object([
        ("code", literal(0)),
        (
            "data",
            object([(
                "configs",
                object([
                    ("pluginStoreOrder", unknown().optional()),
                    ("zsrc", unknown().optional()),
                    ("uiPluginRecommendations", unknown().optional()),
                ])
                .nullish(),
            )])
            .nullish(),
        ),
    ])
}

/// Reads the public client configuration out of the service response; a field that is invalid
/// falls back on its own and never spoils another one. An invalid envelope is an error.
pub fn parse_client_config_snapshot(payload: &Value) -> Result<ClientConfigSnapshot, SharedError> {
    let Some(parsed) = envelope_schema().safe_parse(payload).data else {
        return Err(SharedError::message(
            "Invalid public client config response",
        ));
    };
    let configs = parsed.get("data").and_then(|data| data.get("configs"));
    let field = |name: &str| configs.and_then(|configs| configs.get(name));

    let plugin_store_order =
        parse_plugin_store_order(field("pluginStoreOrder").unwrap_or(&Value::Null));
    let ui_plugin_recommendations = ui_plugin_recommendations_schema()
        .safe_parse_opt(field("uiPluginRecommendations"))
        .data
        .and_then(|data| zc_schema::typed::from_value(data).ok())
        .unwrap_or_default();
    let zsrc_url = zsrc_schema()
        .safe_parse_opt(field("zsrc"))
        .data
        .and_then(|data| data.get("url")?.as_str().map(str::to_owned));
    Ok(ClientConfigSnapshot {
        plugin_store_order,
        ui_plugin_recommendations,
        zsrc_url,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn snapshot(configs: Value) -> ClientConfigSnapshot {
        parse_client_config_snapshot(&json!({"code": 0, "data": {"configs": configs}}))
            .expect("a valid envelope")
    }

    fn to_json(snapshot: &ClientConfigSnapshot) -> String {
        zc_json::stringify::stringify(snapshot).expect("serializes")
    }

    fn empty() -> ClientConfigSnapshot {
        ClientConfigSnapshot {
            plugin_store_order: None,
            ui_plugin_recommendations: Vec::new(),
            zsrc_url: None,
        }
    }

    // From test/clientConfig.test.ts.
    #[test]
    fn a_valid_empty_response_revokes_the_public_configuration() {
        assert_eq!(
            parse_client_config_snapshot(&json!({"code": 0, "data": null})).expect("valid"),
            empty()
        );
        assert_eq!(
            snapshot(json!({"privateField": "not public"})),
            empty(),
            "unknown fields are not passed through"
        );
        assert_eq!(
            to_json(&empty()),
            r#"{"pluginStoreOrder":null,"uiPluginRecommendations":[],"zsrcUrl":null}"#
        );
    }

    #[test]
    fn the_envelope_is_strict_and_a_bad_mode_field_is_isolated() {
        let error = parse_client_config_snapshot(&json!({"code": 1001})).expect_err("bad code");
        assert!(
            error
                .to_string()
                .contains("Invalid public client config response")
        );
        assert!(parse_client_config_snapshot(&json!({"data": {"configs": {}}})).is_err());
        assert!(parse_client_config_snapshot(&json!("text")).is_err());
        let isolated = snapshot(json!({"pluginStoreOrder": {
            "code": {"categoryOrder": 3},
            "work": {"categoryOrder": ["finance"]}
        }}));
        assert_eq!(
            to_json(&isolated),
            r#"{"pluginStoreOrder":{"work":{"categoryOrder":["finance"]}},"uiPluginRecommendations":[],"zsrcUrl":null}"#
        );
    }

    #[test]
    fn zsrc_is_trimmed_and_its_other_fields_are_dropped() {
        let parsed = snapshot(json!({"zsrc": {
            "url": "  https://security.example.test/report  ", "privateField": "secret"
        }}));
        assert_eq!(
            parsed.zsrc_url.as_deref(),
            Some("https://security.example.test/report")
        );
        assert_eq!(parsed.plugin_store_order, None);
        assert!(parsed.ui_plugin_recommendations.is_empty());
    }

    #[test]
    fn a_bad_zsrc_hides_the_entry_without_touching_the_order() {
        let cases = [
            None,
            Some(Value::Null),
            Some(json!({})),
            Some(json!({"url": ""})),
            Some(json!({"url": "   "})),
            Some(json!({"url": 42})),
            Some(json!({"url": "/relative"})),
            Some(json!({"url": "javascript:alert(1)"})),
            Some(json!({"url": "file:///tmp/test"})),
            Some(json!({"url": "https://"})),
            Some(json!("https://security.example.test")),
        ];
        for zsrc in cases {
            let mut configs = json!({"pluginStoreOrder": {"work": {"categoryOrder": ["finance"]}}});
            if let Some(zsrc) = &zsrc {
                configs["zsrc"] = zsrc.clone();
            }
            assert_eq!(
                to_json(&snapshot(configs)),
                r#"{"pluginStoreOrder":{"work":{"categoryOrder":["finance"]}},"uiPluginRecommendations":[],"zsrcUrl":null}"#,
                "{zsrc:?}"
            );
        }
    }

    #[test]
    fn the_scheme_may_have_mixed_case_and_surrounding_space() {
        let parsed = snapshot(json!({"zsrc": {"url": "  HtTpS://security.example.test/report  "}}));
        assert_eq!(
            parsed.zsrc_url.as_deref(),
            Some("HtTpS://security.example.test/report")
        );
    }

    #[test]
    fn recommendations_keep_only_the_plugin_and_surface_identity() {
        let parsed = snapshot(json!({"uiPluginRecommendations": [
            {"pluginId": " panel@example ", "surfaceId": " main ", "resourceUri": "not trusted"}
        ]}));
        assert_eq!(
            parsed.ui_plugin_recommendations,
            vec![UiPluginRecommendation {
                plugin_id: "panel@example".to_owned(),
                surface_id: "main".to_owned()
            }]
        );
    }

    #[test]
    fn invalid_or_empty_recommendations_give_an_empty_list() {
        let cases = [
            None,
            Some(Value::Null),
            Some(json!({})),
            Some(json!([])),
            Some(json!([{"pluginId": "p"}])),
            Some(json!([{"pluginId": "", "surfaceId": "s"}])),
            Some(json!([{"pluginId": "p", "surfaceId": 2}])),
        ];
        for recommendations in cases {
            let mut configs = json!({"zsrc": {"url": "https://example.com/report"}});
            if let Some(recommendations) = &recommendations {
                configs["uiPluginRecommendations"] = recommendations.clone();
            }
            let parsed = snapshot(configs);
            assert!(
                parsed.ui_plugin_recommendations.is_empty(),
                "{recommendations:?}"
            );
            assert_eq!(
                parsed.zsrc_url.as_deref(),
                Some("https://example.com/report")
            );
        }
    }

    #[test]
    fn read_options_schema_accepts_force_refresh_only_as_a_boolean() {
        let schema = client_config_read_options_schema();
        let parsed = schema.parse(&json!({"forceRefresh": true})).expect("valid");
        let options: ClientConfigReadOptions = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(options.force_refresh, Some(true));
        assert!(schema.parse(&json!({})).is_ok());
        assert!(schema.parse(&json!({"forceRefresh": "yes"})).is_err());
        assert_eq!(
            zc_json::stringify::stringify(&ClientConfigReadOptions::default()).expect("serializes"),
            "{}"
        );
    }
}
