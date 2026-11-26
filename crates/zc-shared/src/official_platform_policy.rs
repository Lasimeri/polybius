//! Port of `packages/shared/src/officialPlatformPolicy.ts`: the ZCodium audited build's switches
//! of official platform features.
//!
//! One switch per official feature still on the books, all off by default; while off, the app
//! makes no official platform request (it short-circuits before reading credentials and before
//! any network request). Users can enable features one by one under "Official services" in the
//! settings.
//!
//! Two kinds of capability have no switch and never come back, whatever is enabled:
//! - conversation sharing: removed as a whole long ago;
//! - account / feedback / codingPlan / officialMcp / offPeak: removed together with the Zhipu
//!   plans and the official account system; the capability no longer exists, only the keys stay
//!   so call sites and messages can say "removed" instead of a vague refusal.
//!
//! Differences from the TypeScript: the process-level switch state is a `RwLock`;
//! `OfficialServiceKey | RemovedOfficialServiceKey` is [`AnyOfficialServiceKey`]; functions that
//! always or conditionally throw return `Result<(), SharedError>`; the path rules are prefix /
//! substring tests equivalent to their regular expressions.

use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

use crate::errors::SharedError;
use crate::protocol::PartialOfficialServiceSwitches;
use crate::runtime_env::EnvRecord;

/// A feature that still has a switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OfficialServiceKey {
    /// `"marketplace"`
    Marketplace,
    /// `"clientConfig"`
    ClientConfig,
}

impl OfficialServiceKey {
    /// The key as written in settings.
    pub fn as_str(self) -> &'static str {
        match self {
            OfficialServiceKey::Marketplace => "marketplace",
            OfficialServiceKey::ClientConfig => "clientConfig",
        }
    }
}

/// An official feature removed with the Zhipu plans: no switch, never available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemovedOfficialServiceKey {
    /// `"account"`
    Account,
    /// `"feedback"`
    Feedback,
    /// `"codingPlan"`
    CodingPlan,
    /// `"officialMcp"`
    OfficialMcp,
    /// `"offPeak"`
    OffPeak,
}

/// `OfficialServiceKey | RemovedOfficialServiceKey`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnyOfficialServiceKey {
    /// A switchable feature.
    Service(OfficialServiceKey),
    /// A removed feature.
    Removed(RemovedOfficialServiceKey),
}

/// The switches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialServiceSwitches {
    /// The plugin marketplace.
    pub marketplace: bool,
    /// The client configuration service.
    pub client_config: bool,
}

impl OfficialServiceSwitches {
    fn get(&self, key: OfficialServiceKey) -> bool {
        match key {
            OfficialServiceKey::Marketplace => self.marketplace,
            OfficialServiceKey::ClientConfig => self.client_config,
        }
    }

    fn set(&mut self, key: OfficialServiceKey) {
        match key {
            OfficialServiceKey::Marketplace => self.marketplace = true,
            OfficialServiceKey::ClientConfig => self.client_config = true,
        }
    }
}

/// Every switchable feature.
pub const OFFICIAL_SERVICE_KEYS: [OfficialServiceKey; 2] = [
    OfficialServiceKey::Marketplace,
    OfficialServiceKey::ClientConfig,
];

/// All switches off.
pub fn create_default_official_service_switches() -> OfficialServiceSwitches {
    OfficialServiceSwitches {
        marketplace: false,
        client_config: false,
    }
}

/// The process-level switch state: loaded from settings when the host starts, refreshed with
/// [`set_official_service_switches`] when settings change.
static OFFICIAL_SERVICE_SWITCHES: RwLock<OfficialServiceSwitches> =
    RwLock::new(OfficialServiceSwitches {
        marketplace: false,
        client_config: false,
    });

fn current_switches() -> OfficialServiceSwitches {
    *OFFICIAL_SERVICE_SWITCHES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reads switches from an untrusted value: only an explicit `true` enables a feature.
pub fn normalize_official_service_switches(input: &Value) -> OfficialServiceSwitches {
    let mut next = create_default_official_service_switches();
    if let Some(source) = input.as_object() {
        for key in OFFICIAL_SERVICE_KEYS {
            if source.get(key.as_str()) == Some(&Value::Bool(true)) {
                next.set(key);
            }
        }
    }
    next
}

/// The single mapping from environment variable to switch. CLI / headless reading and the
/// desktop's agent environment projection share it; the key names must not be written by hand
/// in two places. Removed features keep no variable: a leftover `=1` in the shell would look
/// like it still enables something while the call site always refuses.
pub const OFFICIAL_SERVICE_ENV_KEYS: [(&str, OfficialServiceKey); 2] = [
    (
        "ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE",
        OfficialServiceKey::Marketplace,
    ),
    (
        "ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG",
        OfficialServiceKey::ClientConfig,
    ),
];

/// CLI / headless enable official features through environment variables (the names above,
/// value `"1"`).
pub fn read_official_service_switches_from_env(env: &EnvRecord) -> PartialOfficialServiceSwitches {
    let mut result = PartialOfficialServiceSwitches::default();
    for (key, feature) in OFFICIAL_SERVICE_ENV_KEYS {
        if env
            .get(key)
            .map(|value| value.trim_matches(is_js_whitespace))
            == Some("1")
        {
            match feature {
                OfficialServiceKey::Marketplace => result.marketplace = Some(true),
                OfficialServiceKey::ClientConfig => result.client_config = Some(true),
            }
        }
    }
    result
}

/// The desktop's agent environment projection: the full key set from the settings (on `1`,
/// off `0`), in the order of [`OFFICIAL_SERVICE_ENV_KEYS`].
///
/// The full set is required: the user's shell may still hold `ZCODIUM_ENABLE_OFFICIAL_*=1`, the
/// desktop settings are the only source of truth, so disabled features are explicitly
/// overridden with 0 rather than relying on "missing key means off".
pub fn build_official_service_env_patch(input: &Value) -> Vec<(String, String)> {
    let switches = normalize_official_service_switches(input);
    OFFICIAL_SERVICE_ENV_KEYS
        .iter()
        .map(|(key, feature)| {
            (
                (*key).to_owned(),
                if switches.get(*feature) { "1" } else { "0" }.to_owned(),
            )
        })
        .collect()
}

/// Replaces the process-level switches.
pub fn set_official_service_switches(input: &Value) {
    *OFFICIAL_SERVICE_SWITCHES
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) =
        normalize_official_service_switches(input);
}

/// A copy of the process-level switches.
pub fn get_official_service_switches() -> OfficialServiceSwitches {
    current_switches()
}

/// Whether a feature is enabled.
pub fn is_official_service_enabled(key: OfficialServiceKey) -> bool {
    current_switches().get(key)
}

/// Any enabled feature counts as the platform being available; for historical checks that do
/// not distinguish features.
pub fn is_official_platform_enabled() -> bool {
    let switches = current_switches();
    OFFICIAL_SERVICE_KEYS.iter().any(|key| switches.get(*key))
}

fn not_enabled_message() -> String {
    format!(
        "ZCodium 默认不连接官方平台，此功能未开启。可在设置的\u{201c}官方服务\u{201d}里打开；反馈请访问 {ZCODIUM_ISSUES_URL}"
    )
}

/// Fails unless the feature is enabled.
pub fn assert_official_service_available(key: OfficialServiceKey) -> Result<(), SharedError> {
    if !is_official_service_enabled(key) {
        return Err(SharedError::message(not_enabled_message()));
    }
    Ok(())
}

/// Conversation sharing is removed: no switch, no combination brings it back.
pub fn is_conversation_share_available() -> bool {
    false
}

/// Always fails: conversation sharing is removed.
pub fn assert_conversation_share_removed() -> Result<(), SharedError> {
    Err(SharedError::message(format!(
        "对话分享已在 ZCodium 下线。反馈请访问 {ZCODIUM_ISSUES_URL}"
    )))
}

/// Where ZCodium issues are reported.
pub const ZCODIUM_ISSUES_URL: &str = "https://github.com/ZCodium-project/ZCodium/issues";

/// The ZCodium project site: audit conclusions, release notes and documentation.
pub const ZCODIUM_SITE_URL: &str = "https://zcodium-project.github.io/";

/// The Chinese names of removed features, only for error messages. Errors must not print the
/// English key: a user seeing "codingPlan is not enabled" cannot tell what it is, and these are
/// the names the settings page used to show.
fn removed_official_service_label(key: RemovedOfficialServiceKey) -> &'static str {
    match key {
        RemovedOfficialServiceKey::Account => "官方账号登录",
        RemovedOfficialServiceKey::Feedback => "官方反馈通道",
        RemovedOfficialServiceKey::CodingPlan => "官方套餐与额度",
        RemovedOfficialServiceKey::OfficialMcp => "官方 MCP 凭证",
        RemovedOfficialServiceKey::OffPeak => "官方闲时任务",
    }
}

/// Whether the feature is removed.
///
/// Call sites that still keep dormant code short-circuit with it instead of an unconditional
/// return (the TypeScript reason: unreachable code is not narrowed by the type checker); the
/// physical removal of the account subsystem is tracked separately.
pub fn is_official_service_removed(key: AnyOfficialServiceKey) -> bool {
    matches!(key, AnyOfficialServiceKey::Removed(_))
}

/// Always fails for a removed feature, like conversation sharing: no switch brings it back.
pub fn assert_official_service_removed(key: RemovedOfficialServiceKey) -> Result<(), SharedError> {
    Err(SharedError::message(format!(
        "\u{201c}{}\u{201d}功能已在 ZCodium 下线，无法再开启。反馈请访问 {ZCODIUM_ISSUES_URL}",
        removed_official_service_label(key)
    )))
}

/// Fails unless any official feature is enabled.
pub fn assert_official_platform_available() -> Result<(), SharedError> {
    if !is_official_platform_enabled() {
        return Err(SharedError::message(not_enabled_message()));
    }
    Ok(())
}

/// The lowercase hostname without one trailing dot, `None` when `input` is no URL.
fn platform_host(input: &str) -> Option<(String, Url)> {
    let url = Url::parse(input).ok()?;
    let host = url.hostname().to_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host).to_owned();
    Some((host, url))
}

fn is_domain_or_subdomain(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Only platform domains are blocked; the user's own model APIs, proxies and local addresses
/// stay allowed.
pub fn is_official_platform_url(input: &str) -> bool {
    platform_host(input).is_some_and(|(host, _)| {
        ["zcode.z.ai", "cdn-zcode.z.ai"]
            .iter()
            .any(|domain| is_domain_or_subdomain(&host, domain))
    })
}

/// One path pattern of a rule (each mirrors one regular expression of the TypeScript).
enum PathPattern {
    /// `^\/api\/v1\/(a|b|...)`: the path starts with `/api/v1/` followed by one of the words.
    ApiPrefix(&'static [&'static str]),
    /// `^\/prefix`.
    Prefix(&'static str),
    /// `\/text` anywhere.
    Contains(&'static str),
}

impl PathPattern {
    fn matches(&self, path: &str) -> bool {
        match self {
            PathPattern::ApiPrefix(words) => path
                .strip_prefix("/api/v1/")
                .is_some_and(|rest| words.iter().any(|word| rest.starts_with(word))),
            PathPattern::Prefix(prefix) => path.starts_with(prefix),
            PathPattern::Contains(text) => path.contains(text),
        }
    }
}

/// The platform paths still under a switch; a hit means the request belongs to an enableable
/// feature.
const OFFICIAL_SERVICE_PATH_RULES: [(OfficialServiceKey, &[PathPattern]); 2] = [
    (
        OfficialServiceKey::Marketplace,
        &[
            PathPattern::ApiPrefix(&["plugin", "marketplace", "scenes", "preview", "models"]),
            PathPattern::Prefix("/deps/"),
        ],
    ),
    (
        OfficialServiceKey::ClientConfig,
        &[PathPattern::ApiPrefix(&[
            "client",
            "configs",
            "bootstrap",
            "event",
            "releases",
            "manifest",
            "report",
            "remote-control",
            "server-info",
        ])],
    ),
];

/// The original path rules of removed features, kept as they were. Deleting them would make
/// these URLs fall into the vague "removed or unregistered" message, and callers could not tell
/// removal from registration gaps; keeping them points the block reason at the exact feature.
const REMOVED_OFFICIAL_SERVICE_PATH_RULES: [(RemovedOfficialServiceKey, &[PathPattern]); 5] = [
    (
        RemovedOfficialServiceKey::Account,
        &[PathPattern::ApiPrefix(&[
            "oauth",
            "login",
            "logout",
            "token",
            "authorize",
            "user",
            "users",
            "account",
            "customer",
            "organization",
            "client/claim",
        ])],
    ),
    (
        RemovedOfficialServiceKey::Feedback,
        &[PathPattern::ApiPrefix(&["feedback"])],
    ),
    (
        RemovedOfficialServiceKey::CodingPlan,
        &[PathPattern::ApiPrefix(&[
            "coding-plan",
            "subscription",
            "balance",
            "billing",
            "order",
            "orders",
            "claim",
            "enterprise",
            "pay",
            "usage",
            "zcode-plan",
        ])],
    ),
    (
        RemovedOfficialServiceKey::OfficialMcp,
        &[PathPattern::ApiPrefix(&["mcp"])],
    ),
    (
        RemovedOfficialServiceKey::OffPeak,
        &[
            PathPattern::ApiPrefix(&["off-peak"]),
            PathPattern::Contains("/off-peak"),
        ],
    ),
];

/// The feature an official URL belongs to; `None` means no registered feature: sharing and
/// unknown paths are always refused, only explicitly registered paths may pass.
///
/// The removed table must match first: account's `client/claim` would be swallowed by the
/// `client` prefix of clientConfig, and matching "kept table first" would let this plan claim
/// path through while clientConfig is on, against the audit invariant "URLs of removed features
/// are always blocked". The other paths of the two tables do not overlap.
pub fn resolve_official_service_for_url(input: &str) -> Option<AnyOfficialServiceKey> {
    let (host, url) = platform_host(input)?;
    let is_cdn = is_domain_or_subdomain(&host, "cdn-zcode.z.ai");
    let is_platform = is_domain_or_subdomain(&host, "zcode.z.ai");
    if !is_cdn && !is_platform {
        return None;
    }
    if is_cdn {
        return Some(AnyOfficialServiceKey::Service(
            OfficialServiceKey::Marketplace,
        ));
    }
    let path = url.pathname().to_lowercase();
    // Conversation sharing is removed: refused whatever the switches say.
    if path.split('/').any(|segment| segment == "share") {
        return None;
    }
    for (key, patterns) in &REMOVED_OFFICIAL_SERVICE_PATH_RULES {
        if patterns.iter().any(|pattern| pattern.matches(&path)) {
            return Some(AnyOfficialServiceKey::Removed(*key));
        }
    }
    for (key, patterns) in &OFFICIAL_SERVICE_PATH_RULES {
        if patterns.iter().any(|pattern| pattern.matches(&path)) {
            return Some(AnyOfficialServiceKey::Service(*key));
        }
    }
    None
}

/// The egress decision: non-platform URLs pass; platform URLs pass by feature switch, and
/// unregistered paths are always refused. A removed feature is always blocked: no switch can
/// open it.
pub fn should_block_official_platform_url(input: &str) -> bool {
    if !is_official_platform_url(input) {
        return false;
    }
    match resolve_official_service_for_url(input) {
        None | Some(AnyOfficialServiceKey::Removed(_)) => true,
        Some(AnyOfficialServiceKey::Service(key)) => !is_official_service_enabled(key),
    }
}

/// Fails for a platform URL while every feature is off.
pub fn assert_no_official_platform_url(input: &str) -> Result<(), SharedError> {
    if is_official_platform_url(input) {
        assert_official_platform_available()?;
    }
    Ok(())
}

/// The egress assertion: official URLs pass by feature switch; removed and unregistered paths
/// (including removed sharing) are always refused.
pub fn assert_official_platform_accessible(input: &str) -> Result<(), SharedError> {
    if !should_block_official_platform_url(input) {
        return Ok(());
    }
    match resolve_official_service_for_url(input) {
        Some(AnyOfficialServiceKey::Removed(key)) => Err(SharedError::message(format!(
            "\u{201c}{}\u{201d}功能已在 ZCodium 下线，该官方平台地址不能访问。反馈请访问 {ZCODIUM_ISSUES_URL}",
            removed_official_service_label(key)
        ))),
        Some(AnyOfficialServiceKey::Service(key)) => Err(SharedError::message(format!(
            "ZCodium 默认不连接官方平台，{} 功能未开启。可在设置的\u{201c}官方服务\u{201d}里打开；反馈请访问 {ZCODIUM_ISSUES_URL}",
            key.as_str()
        ))),
        None => Err(SharedError::message(format!(
            "该官方平台地址在 ZCodium 已下线或未登记，不能访问。反馈请访问 {ZCODIUM_ISSUES_URL}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn urls_resolve_to_features() {
        let cases = [
            (
                "https://cdn-zcode.z.ai/x",
                Some(AnyOfficialServiceKey::Service(
                    OfficialServiceKey::Marketplace,
                )),
            ),
            (
                "https://zcode.z.ai/api/v1/plugins",
                Some(AnyOfficialServiceKey::Service(
                    OfficialServiceKey::Marketplace,
                )),
            ),
            (
                "https://zcode.z.ai/deps/a",
                Some(AnyOfficialServiceKey::Service(
                    OfficialServiceKey::Marketplace,
                )),
            ),
            (
                "https://ZCODE.Z.AI./api/v1/configs",
                Some(AnyOfficialServiceKey::Service(
                    OfficialServiceKey::ClientConfig,
                )),
            ),
            (
                "https://zcode.z.ai/api/v1/client/claim",
                Some(AnyOfficialServiceKey::Removed(
                    RemovedOfficialServiceKey::Account,
                )),
            ),
            (
                "https://zcode.z.ai/api/v1/clientx",
                Some(AnyOfficialServiceKey::Service(
                    OfficialServiceKey::ClientConfig,
                )),
            ),
            (
                "https://zcode.z.ai/x/off-peak/y",
                Some(AnyOfficialServiceKey::Removed(
                    RemovedOfficialServiceKey::OffPeak,
                )),
            ),
            ("https://zcode.z.ai/api/v1/share/1", None),
            ("https://zcode.z.ai/unknown", None),
            ("https://example.com/api/v1/plugins", None),
            ("not a url", None),
        ];
        for (url, expected) in cases {
            assert_eq!(resolve_official_service_for_url(url), expected, "{url}");
        }
        assert!(is_official_platform_url("https://a.zcode.z.ai/"));
        assert!(!is_official_platform_url("https://zcode.z.ai.evil.com/"));
    }

    #[test]
    fn switches_normalize_and_project_to_the_environment() {
        let switches = normalize_official_service_switches(&json!({"marketplace": true,
            "clientConfig": "yes", "account": true}));
        assert_eq!(
            switches,
            OfficialServiceSwitches {
                marketplace: true,
                client_config: false
            }
        );
        assert_eq!(
            build_official_service_env_patch(&json!({"clientConfig": true})),
            vec![
                (
                    "ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE".to_owned(),
                    "0".to_owned()
                ),
                (
                    "ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG".to_owned(),
                    "1".to_owned()
                ),
            ]
        );
        let env = EnvRecord::from([(
            "ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE".to_owned(),
            " 1 ".to_owned(),
        )]);
        assert_eq!(
            read_official_service_switches_from_env(&env),
            PartialOfficialServiceSwitches {
                marketplace: Some(true),
                client_config: None
            }
        );
    }

    #[test]
    fn removed_features_always_fail() {
        assert!(!is_conversation_share_available());
        assert!(assert_conversation_share_removed().is_err());
        let message = assert_official_service_removed(RemovedOfficialServiceKey::CodingPlan)
            .expect_err("removed")
            .to_string();
        assert!(message.starts_with("\u{201c}官方套餐与额度\u{201d}功能已在 ZCodium 下线"));
        assert!(is_official_service_removed(AnyOfficialServiceKey::Removed(
            RemovedOfficialServiceKey::Feedback
        )));
        assert!(!is_official_service_removed(
            AnyOfficialServiceKey::Service(OfficialServiceKey::Marketplace)
        ));
        // Removed and unregistered platform URLs are blocked whatever the process switches say.
        assert!(should_block_official_platform_url(
            "https://zcode.z.ai/api/v1/feedback"
        ));
        assert!(should_block_official_platform_url(
            "https://zcode.z.ai/unknown"
        ));
        assert!(!should_block_official_platform_url(
            "https://api.example.com/v1"
        ));
        assert!(assert_official_platform_accessible("https://example.com/").is_ok());
        assert_eq!(
            assert_official_platform_accessible("https://zcode.z.ai/unknown")
                .expect_err("unregistered")
                .to_string(),
            format!(
                "该官方平台地址在 ZCodium 已下线或未登记，不能访问。反馈请访问 {ZCODIUM_ISSUES_URL}"
            )
        );
    }
}
