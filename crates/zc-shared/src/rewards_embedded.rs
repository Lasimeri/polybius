//! Port of `packages/shared/src/rewardsEmbedded.ts` (a Z.ai account feature: the embedded
//! rewards page): its data shapes and its pure URL functions; there is no network behaviour in
//! the file.
//!
//! URLs are parsed by `zc_net::url::Url`, which does not apply the UTS 46 host mapping; the hosts
//! compared here are ASCII, so nothing depends on it. `searchParams.set` is the private
//! [`set_search_param`].

use serde::{Deserialize, Serialize};
use zc_net::url::Url;
use zc_schema::{Schema, enum_, number, object};

/// The session partition of the rewards page.
pub const REWARDS_PARTITION: &str = "persist:zcode-rewards";
/// The event that sends the context to the page.
pub const REWARDS_CONTEXT_EVENT: &str = "zcode-rewards-context";

/// The context the rewards page gets.
pub fn rewards_context_schema() -> Schema {
    object([
        ("theme", enum_(&["zai-light", "zai-dark"])),
        ("locale", enum_(&["zh-CN", "en-US", "fa-IR"])),
        (
            "auth",
            object([
                ("status", enum_(&["ready", "anonymous"])),
                ("provider", enum_(&["zai", "bigmodel"]).nullable()),
                ("revision", number().int().nonnegative()),
            ]),
        ),
    ])
}

/// The theme of the rewards page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RewardsTheme {
    /// `"zai-light"`
    ZaiLight,
    /// `"zai-dark"`
    ZaiDark,
}

impl RewardsTheme {
    /// The theme as written in the URL.
    pub fn as_str(self) -> &'static str {
        match self {
            RewardsTheme::ZaiLight => "zai-light",
            RewardsTheme::ZaiDark => "zai-dark",
        }
    }
}

/// The locale of the rewards page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RewardsLocale {
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
    /// `"fa-IR"`
    #[serde(rename = "fa-IR")]
    FaIr,
}

/// The authentication status of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RewardsAuthStatus {
    /// `"ready"`
    Ready,
    /// `"anonymous"`
    Anonymous,
}

/// The account provider of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RewardsAuthProvider {
    /// `"zai"`
    Zai,
    /// `"bigmodel"`
    Bigmodel,
}

/// The authentication part of the context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewardsAuth {
    /// The status.
    pub status: RewardsAuthStatus,
    /// The provider, `null` when anonymous.
    pub provider: Option<RewardsAuthProvider>,
    /// The revision of the authentication state.
    pub revision: u64,
}

/// The type inferred from [`rewards_context_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewardsContext {
    /// The theme.
    pub theme: RewardsTheme,
    /// The locale.
    pub locale: RewardsLocale,
    /// The authentication.
    pub auth: RewardsAuth,
}

/// The options of [`is_trusted_rewards_url`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IsTrustedRewardsUrlOptions {
    /// Allow the local dev server.
    pub dev: Option<bool>,
    /// Allow loopback hosts over http (end-to-end tests).
    pub e2e: Option<bool>,
}

/// `url.searchParams.set(key, value)`: the first pair of `key` takes the value and keeps its
/// place, later pairs of `key` go away; without one the pair is appended.
fn set_search_param(url: &mut Url, key: &str, value: &str) {
    let mut pairs = url.query_pairs();
    match pairs.iter().position(|(name, _)| name == key) {
        Some(first) => {
            pairs[first].1 = value.to_owned();
            let mut index = 0;
            pairs.retain(|(name, _)| {
                let keep = name != key || index == first;
                index += 1;
                keep
            });
        }
        None => pairs.push((key.to_owned(), value.to_owned())),
    }
    url.set_query_pairs(&pairs);
}

fn is_rewards_path(path: &str) -> bool {
    matches!(
        path,
        "/cn/rewards" | "/cn/rewards/" | "/en/rewards" | "/en/rewards/"
    )
}

/// Whether `value` is the embedded rewards page of a trusted origin.
pub fn is_trusted_rewards_url(value: &str, options: IsTrustedRewardsUrlOptions) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if !url.username().is_empty() || !url.password().is_empty() {
        return false;
    }
    let origin = url.origin();
    let trusted = origin == "https://zcode.z.ai"
        || (options.dev == Some(true) && origin == "http://localhost:3000")
        || (options.e2e == Some(true)
            && url.scheme() == "http"
            && matches!(url.hostname(), "127.0.0.1" | "localhost"));
    let embedded = url
        .query_pairs()
        .into_iter()
        .find(|(name, _)| name == "embedded")
        .map(|(_, value)| value);
    trusted && is_rewards_path(url.pathname()) && embedded.as_deref() == Some("app")
}

/// The environment of the rewards origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RewardsEnv {
    /// `"test"`
    Test,
    /// `"production"`
    Production,
}

/// The options of [`resolve_rewards_origin`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveRewardsOriginOptions {
    /// The environment.
    pub env: RewardsEnv,
    /// Allow the local dev server.
    pub dev: Option<bool>,
    /// An origin to use instead (`override`).
    pub override_: Option<String>,
    /// Allow loopback hosts (end-to-end tests).
    pub e2e: Option<bool>,
}

/// The origin of the rewards page: a trusted override, otherwise the origin of the environment.
pub fn resolve_rewards_origin(options: &ResolveRewardsOriginOptions) -> String {
    // An invalid configured value falls back to the trusted environment address, so a menu
    // click never throws.
    if let Some(override_) = options
        .override_
        .as_deref()
        .filter(|value| !value.is_empty())
        && let Some(url) = build_rewards_url(override_, "en-US", RewardsTheme::ZaiDark)
        && is_trusted_rewards_url(
            &url,
            IsTrustedRewardsUrlOptions {
                dev: options.dev,
                e2e: options.e2e,
            },
        )
        && let Ok(parsed) = Url::parse(override_)
    {
        return parsed.origin();
    }
    match options.env {
        RewardsEnv::Test => "https://zcode.z.ai".to_owned(),
        RewardsEnv::Production => "https://zcode.z.ai".to_owned(),
    }
}

/// The embedded rewards page URL of an origin; `None` where `new URL` throws (an invalid origin).
pub fn build_rewards_url(origin: &str, locale: &str, theme: RewardsTheme) -> Option<String> {
    let base = Url::parse(origin).ok()?;
    let path = format!("/{}/rewards", if locale == "zh-CN" { "cn" } else { "en" });
    let mut url = base.join(&path).ok()?;
    set_search_param(&mut url, "embedded", "app");
    set_search_param(&mut url, "theme", theme.as_str());
    Some(url.href())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Values printed by the original under `./x js lanes/o1/pin3.ts`.
    #[test]
    fn trusts_only_embedded_rewards_pages() {
        let cases = [
            (
                "https://zcode.z.ai/cn/rewards?embedded=app",
                [true, true, true],
            ),
            (
                "https://zcode.z.ai/en/rewards/?embedded=app&theme=x",
                [true, true, true],
            ),
            (
                "https://zcode.z.ai/en/rewards?embedded=no",
                [false, false, false],
            ),
            (
                "https://u@zcode.z.ai/en/rewards?embedded=app",
                [false, false, false],
            ),
            (
                "http://localhost:3000/en/rewards?embedded=app",
                [false, true, true],
            ),
            (
                "http://127.0.0.1:9/cn/rewards?embedded=app",
                [false, false, true],
            ),
        ];
        for (url, expected) in cases {
            let actual = [
                is_trusted_rewards_url(url, IsTrustedRewardsUrlOptions::default()),
                is_trusted_rewards_url(
                    url,
                    IsTrustedRewardsUrlOptions {
                        dev: Some(true),
                        e2e: None,
                    },
                ),
                is_trusted_rewards_url(
                    url,
                    IsTrustedRewardsUrlOptions {
                        dev: None,
                        e2e: Some(true),
                    },
                ),
            ];
            assert_eq!(actual, expected, "{url}");
        }
    }

    #[test]
    fn builds_urls_and_resolves_origins() {
        assert_eq!(
            build_rewards_url("http://localhost:3000/x", "zh-CN", RewardsTheme::ZaiLight)
                .as_deref(),
            Some("http://localhost:3000/cn/rewards?embedded=app&theme=zai-light")
        );
        let resolve = |env, dev, override_: &str| {
            resolve_rewards_origin(&ResolveRewardsOriginOptions {
                env,
                dev,
                override_: Some(override_.to_owned()),
                e2e: None,
            })
        };
        assert_eq!(
            resolve(RewardsEnv::Test, Some(true), "http://localhost:3000/abc"),
            "http://localhost:3000"
        );
        assert_eq!(
            resolve(RewardsEnv::Production, None, "http://evil.example"),
            "https://zcode.z.ai"
        );
        assert_eq!(resolve(RewardsEnv::Test, None, "::"), "https://zcode.z.ai");
    }

    #[test]
    fn context_round_trips() {
        let value = json!({
            "theme": "zai-dark", "locale": "fa-IR",
            "auth": {"status": "anonymous", "provider": null, "revision": 3}
        });
        let parsed = rewards_context_schema().parse(&value).expect("valid");
        let typed: RewardsContext = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }
}
