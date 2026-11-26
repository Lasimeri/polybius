//! Port of `packages/shared/src/rewardsBridge.ts` (a Z.ai account feature: the embedded rewards
//! page): the script injected into the page.
//!
//! `installRewardsPageBridge` is not ported: it is a JavaScript function that the preload
//! serializes into the web page's main world (it installs `window.zcodeBridge`); it has no Rust
//! counterpart, and PORTING.md section 7 keeps Z.ai account behaviour out of the port.
//! [`create_rewards_injection_script`] is pure string building and is ported byte for byte.

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;

use crate::errors::SharedError;
use crate::rewards_embedded::{RewardsContext, rewards_context_schema};

/// The credentials injected into the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RewardsCredentials {
    /// The OAuth access token.
    pub oauth: Option<String>,
    /// The ZCode JWT.
    pub jwt: Option<String>,
}

fn non_blank(value: Option<&String>) -> Value {
    value
        .map(|text| text.trim_matches(is_js_whitespace))
        .filter(|text| !text.is_empty())
        .map_or(Value::Null, |text| Value::String(text.to_owned()))
}

/// The script that clears stale tokens, stores the current ones and announces the context to
/// the page; it does nothing when `expected_url` is given and the page is elsewhere.
pub fn create_rewards_injection_script(
    context: &RewardsContext,
    credentials: &RewardsCredentials,
    expected_url: Option<&str>,
) -> Result<String, SharedError> {
    let context =
        serde_json::to_value(context).map_err(|error| SharedError::message(error.to_string()))?;
    let snapshot = rewards_context_schema().parse(&context)?;
    let auth = &snapshot["auth"];
    let mut values = Map::new();
    if auth["status"] == "ready" {
        let provider = match &auth["provider"] {
            Value::String(provider) => provider.clone(),
            _ => "null".to_owned(),
        };
        values.insert(
            format!("oauth:{provider}:access_token"),
            non_blank(credentials.oauth.as_ref()),
        );
        values.insert(
            "zcodejwttoken".to_owned(),
            non_blank(credentials.jwt.as_ref()),
        );
    }
    let guard = expected_url
        .filter(|url| !url.is_empty())
        .map(|url| {
            format!(
                "if (window.location.href !== {}) return;",
                zc_json::stringify::quote(url)
            )
        })
        .unwrap_or_default();
    Ok(format!(
        "(() => {{\n    {guard}\n    for (const key of [\"oauth:zai:access_token\", \"oauth:bigmodel:access_token\", \"zcodejwttoken\"]) localStorage.removeItem(key);\n    for (const [key, value] of Object.entries({})) if (value) localStorage.setItem(key, value);\n    window.dispatchEvent(new CustomEvent(\"zcode-rewards-context\", {{ detail: {} }}));\n  }})()",
        zc_json::stringify::to_string(&Value::Object(values)),
        zc_json::stringify::to_string(&snapshot)
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn script_carries_trimmed_credentials_only_when_ready() {
        let context: RewardsContext = serde_json::from_value(json!({"theme": "zai-dark",
            "locale": "en-US", "auth": {"status": "ready", "provider": "zai", "revision": 2}}))
        .expect("context");
        let script = create_rewards_injection_script(
            &context,
            &RewardsCredentials {
                oauth: Some(" tok ".to_owned()),
                jwt: Some("  ".to_owned()),
            },
            Some("https://example.test/r"),
        )
        .expect("script");
        assert!(script.starts_with(
            "(() => {\n    if (window.location.href !== \"https://example.test/r\") return;\n"
        ));
        assert!(script.contains(
            "Object.entries({\"oauth:zai:access_token\":\"tok\",\"zcodejwttoken\":null})"
        ));
        assert!(script.ends_with(
            "{ detail: {\"theme\":\"zai-dark\",\"locale\":\"en-US\",\"auth\":{\"status\":\"ready\",\"provider\":\"zai\",\"revision\":2}} }));\n  })()"
        ));
        let anonymous: RewardsContext = serde_json::from_value(json!({"theme": "zai-light",
            "locale": "zh-CN", "auth": {"status": "anonymous", "provider": null, "revision": 0}}))
        .expect("context");
        let script =
            create_rewards_injection_script(&anonymous, &RewardsCredentials::default(), None)
                .expect("script");
        assert!(script.starts_with("(() => {\n    \n"));
        assert!(script.contains("Object.entries({})"));
    }
}
