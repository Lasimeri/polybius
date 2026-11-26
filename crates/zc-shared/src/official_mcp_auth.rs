//! Port of `packages/shared/src/official-mcp-auth.ts`: shared constants and types of the
//! authentication of ZCode's official server MCPs.
//!
//! They live in shared because the header set has two consumers in different packages: the
//! services side produces identity headers; the CLI adapters side (plugin parser and MCP
//! adapter) intercepts reserved headers. Both must share one source, or a new identity header
//! misses the deny list and a static header can override the credential.
//!
//! Differences from the TypeScript: `Record<string, string>` headers are ordered
//! `(name, value)` pairs; the registry's `isTrusted` blocks, and the origin resolver returns a
//! `Result` (an `Err` is the thrown resolver error).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

use crate::errors::SharedError;

/// The only valid `auth.type` in `.mcp.json`; case-sensitive, no aliases.
pub const ZCODE_OFFICIAL_MCP_AUTH_TYPE: &str = "zcode_official";

/// The only valid provider of the first phase. A later short-lived token gets a new provider
/// value; this value keeps its meaning.
pub const ZCODE_OFFICIAL_MCP_AUTH_PROVIDER_JWT_TOKEN: &str = "jwt_token";

/// The header names of `OFFICIAL_MCP_AUTH_HEADER_NAMES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfficialMcpAuthHeaderNames {
    /// `"Authorization"`
    pub authorization: &'static str,
    /// `"X-Bigmodel-Authorization"`
    pub coding_plan_authorization: &'static str,
    /// `"Bigmodel-Target-Type"`
    pub target_type: &'static str,
    /// `"Bigmodel-Organization"`
    pub organization: &'static str,
    /// `"Bigmodel-Project"`
    pub project: &'static str,
}

/// Official MCPs use two independent credentials: the user identity and the plan identity.
/// `codingPlanAuthorization` must carry the MaaS login JWT; a Coding Plan business API key must
/// not replace it. The server checks the `customer_id` in the JWT against the current user.
pub const OFFICIAL_MCP_AUTH_HEADER_NAMES: OfficialMcpAuthHeaderNames = OfficialMcpAuthHeaderNames {
    authorization: "Authorization",
    coding_plan_authorization: "X-Bigmodel-Authorization",
    target_type: "Bigmodel-Target-Type",
    organization: "Bigmodel-Organization",
    project: "Bigmodel-Project",
};

/// The key under which a stdio official MCP carries the identity headers in `params._meta` of
/// every outgoing request and notification.
///
/// This is a **cross-language protocol constant** with the plugin process: the plugin side
/// (for example a plugin's Python server) reads the same string. Renaming it breaks every
/// published plugin, a breaking protocol change. The namespace prefix `com.zcode/` follows the
/// existing `com.zcode/request-context`.
pub const OFFICIAL_MCP_AUTH_META_KEY: &str = "com.zcode/official-mcp-auth";

/// Reserved headers that static plugin `headers` must not contain (lower case, compared
/// case-insensitively).
///
/// Identity headers: so static plugin configuration cannot forge or override credentials.
/// Protocol headers (`mcp-session-id` / `mcp-protocol-version`): when the SDK assembles request
/// headers, `requestInit.headers` wins over protocol headers, so static configuration could
/// override the session id; they are forbidden too.
///
/// `x-coding-plan-api-key` is no longer sent by the client (it moved to the MaaS JWT channel)
/// but **must stay on the deny list**: the server channel still works
/// (`credential := cmp.Or(Authorization, APIKey)`), and allowing it would let a plugin bring its
/// own Coding Plan credential in a static header and pose as the official endpoint. It is
/// listed explicitly rather than derived from the header table precisely because the table no
/// longer has it.
pub const OFFICIAL_MCP_RESERVED_HEADER_NAMES: [&str; 8] = [
    "authorization",
    "x-bigmodel-authorization",
    "bigmodel-target-type",
    "bigmodel-organization",
    "bigmodel-project",
    "x-coding-plan-api-key",
    "mcp-session-id",
    "mcp-protocol-version",
];

/// Whether `name` is a reserved header, case-insensitively.
pub fn is_official_mcp_reserved_header_name(name: &str) -> bool {
    OFFICIAL_MCP_RESERVED_HEADER_NAMES
        .contains(&name.trim_matches(is_js_whitespace).to_lowercase().as_str())
}

/// The reserved headers a static header record contains (lower case, deduplicated, sorted);
/// empty when none.
pub fn find_official_mcp_reserved_headers(headers: Option<&[(String, String)]>) -> Vec<String> {
    let Some(headers) = headers else {
        return Vec::new();
    };
    let mut hits: Vec<String> = Vec::new();
    for (name, _) in headers {
        let normalized = name.trim_matches(is_js_whitespace).to_lowercase();
        if OFFICIAL_MCP_RESERVED_HEADER_NAMES.contains(&normalized.as_str())
            && !hits.contains(&normalized)
        {
            hits.push(normalized);
        }
    }
    hits.sort();
    hits
}

/// The values of the server's `Bigmodel-Target-Type` (the `CodingPlanTargetType` of
/// zcode-server).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum OfficialMcpTargetType {
    /// `"PERSONAL"`
    Personal,
    /// `"TEAM"`
    Team,
}

/// The port / protocol level failures (the two kinds that "send no request"). Network level
/// failures (401 / 403 / 3xx) are classified by the MCP adapter after the response, outside
/// this list.
pub const OFFICIAL_MCP_AUTH_FAILURE_REASONS: [OfficialMcpAuthFailureReason; 2] = [
    OfficialMcpAuthFailureReason::OfficialAuthUnavailable,
    OfficialMcpAuthFailureReason::OfficialAuthPlanRequired,
];

/// One of [`OFFICIAL_MCP_AUTH_FAILURE_REASONS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialMcpAuthFailureReason {
    /// `"official_auth_unavailable"`
    OfficialAuthUnavailable,
    /// `"official_auth_plan_required"`
    OfficialAuthPlanRequired,
}

impl OfficialMcpAuthFailureReason {
    /// The reason as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            OfficialMcpAuthFailureReason::OfficialAuthUnavailable => "official_auth_unavailable",
            OfficialMcpAuthFailureReason::OfficialAuthPlanRequired => "official_auth_plan_required",
        }
    }
}

/// The port failures: [`OFFICIAL_MCP_AUTH_FAILURE_REASONS`] plus an untrusted origin.
pub const OFFICIAL_MCP_AUTH_PORT_FAILURE_REASONS: [OfficialMcpAuthPortFailureReason; 3] = [
    OfficialMcpAuthPortFailureReason::OfficialAuthUnavailable,
    OfficialMcpAuthPortFailureReason::OfficialAuthPlanRequired,
    OfficialMcpAuthPortFailureReason::OfficialMcpOriginUntrusted,
];

/// One of [`OFFICIAL_MCP_AUTH_PORT_FAILURE_REASONS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialMcpAuthPortFailureReason {
    /// `"official_auth_unavailable"`
    OfficialAuthUnavailable,
    /// `"official_auth_plan_required"`
    OfficialAuthPlanRequired,
    /// `"official_mcp_origin_untrusted"`
    OfficialMcpOriginUntrusted,
}

impl OfficialMcpAuthPortFailureReason {
    /// The reason as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            OfficialMcpAuthPortFailureReason::OfficialAuthUnavailable => {
                "official_auth_unavailable"
            }
            OfficialMcpAuthPortFailureReason::OfficialAuthPlanRequired => {
                "official_auth_plan_required"
            }
            OfficialMcpAuthPortFailureReason::OfficialMcpOriginUntrusted => {
                "official_mcp_origin_untrusted"
            }
        }
    }
}

/// The full failure classification of the MCP adapter, including network results. Only for
/// record status and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialMcpAuthFailureKind {
    /// `"official_auth_unavailable"`
    OfficialAuthUnavailable,
    /// `"official_auth_plan_required"`
    OfficialAuthPlanRequired,
    /// `"official_mcp_origin_untrusted"`
    OfficialMcpOriginUntrusted,
    /// `"official_auth_rejected"`
    OfficialAuthRejected,
    /// `"official_auth_forbidden"`
    OfficialAuthForbidden,
    /// `"official_auth_redirect_blocked"`
    OfficialAuthRedirectBlocked,
}

// The official MCP trust decision. It lives in shared rather than in the CLI bootstrap
// because it has two consumers in packages that cannot see each other:
//   - apps/zcode-cli/packages/adapters: the local check before a request goes out;
//   - packages/services (host): the second check at the identity authority boundary (it only
//     depends on @zcode/shared and cannot import the CLI packages).
// A single source is a hard requirement: two diverging decisions would let one side through
// while the other rejects.

/// Normalizes an origin: it must be https, without username / password. Credential-bearing
/// URLs are rejected because the origin of `https://user:pass@a.example` is
/// `https://a.example`, so comparing origins alone would let it through.
fn normalize_https_origin(candidate: &str) -> Option<String> {
    let url = Url::parse(candidate).ok()?;
    if !url.username().is_empty() || !url.password().is_empty() {
        return None;
    }
    (url.scheme() == "https").then(|| url.origin())
}

fn normalize_loopback_origin(candidate: &str) -> Option<String> {
    let url = Url::parse(candidate).ok()?;
    if !url.username().is_empty() || !url.password().is_empty() {
        return None;
    }
    let loopback = matches!(url.hostname(), "127.0.0.1" | "localhost" | "[::1]");
    (url.scheme() == "http" && loopback).then(|| url.origin())
}

/// The environment variable of the local self-test switch.
pub const OFFICIAL_MCP_DEV_TRUSTED_ORIGINS_ENV: &str = "ZCODE_OFFICIAL_MCP_DEV_TRUSTED_ORIGINS";

/// The real workspace identity the host injects at spawn; only for isolation / audit, never for
/// running files.
pub const ZCODE_WORKSPACE_IDENTITY_ENV: &str = "ZCODE_WORKSPACE_IDENTITY";

/// A safe log summary of identity headers: header names, team pairing and the target type,
/// never a value.
pub fn summarize_official_mcp_identity_headers(headers: &[(String, String)]) -> Map<String, Value> {
    let mut lower: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        let key = name.to_lowercase();
        match lower.iter_mut().find(|(existing, _)| *existing == key) {
            Some(entry) => entry.1 = value.clone(),
            None => lower.push((key, value.clone())),
        }
    }
    let has = |key: &str| lower.iter().any(|(name, _)| name == key);
    let organization = has("bigmodel-organization");
    let project = has("bigmodel-project");
    let mut names: Vec<String> = lower.iter().map(|(name, _)| name.clone()).collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let mut summary = Map::new();
    summary.insert(
        "identityHeaderNames".to_owned(),
        Value::Array(names.into_iter().map(Value::String).collect()),
    );
    summary.insert(
        "identityOrganizationPresent".to_owned(),
        Value::Bool(organization),
    );
    summary.insert("identityProjectPresent".to_owned(), Value::Bool(project));
    summary.insert(
        "identityTeamPaired".to_owned(),
        Value::Bool(organization == project),
    );
    if let Some((_, target_type)) = lower
        .iter()
        .find(|(name, value)| name == "bigmodel-target-type" && !value.is_empty())
    {
        summary.insert(
            "identityTargetType".to_owned(),
            Value::String(target_type.clone()),
        );
    }
    summary
}

/// Why a trust decision came out as it did (for logs only, never for flow control).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfficialMcpTrustDetail {
    /// `"ok"`
    Ok,
    /// `"invalid_input"`
    InvalidInput,
    /// `"origin_mismatch"`
    OriginMismatch,
    /// `"zcode_origin_unresolved"`
    ZcodeOriginUnresolved,
}

/// A trust decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficialMcpTrustResult {
    /// Whether the origin is trusted.
    pub trusted: bool,
    /// The readable reason of a rejection, for logs only, not for flow control.
    pub detail: OfficialMcpTrustDetail,
}

/// The input of [`is_official_mcp_origin_trusted`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IsOfficialMcpOriginTrustedInput {
    /// The raw value of the local self-test switch (usually from the environment); it only
    /// opens http loopback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_trusted_origins_raw: Option<String>,
    /// The target origin.
    pub origin: String,
    /// The plugin that declares the MCP. **Not part of the trust decision**; only for logs and
    /// for the ownership of credential resolution, so logs can answer "which plugin asks for
    /// credentials".
    pub plugin_id: String,
    /// The current ZCode API origin, resolved by the caller in its own way.
    pub zcode_api_origin: Option<String>,
}

fn decision(trusted: bool, detail: OfficialMcpTrustDetail) -> OfficialMcpTrustResult {
    OfficialMcpTrustResult { trusted, detail }
}

/// Checks the credential target of an official MCP: the HTTPS origin must equal the runtime
/// ZCode API origin, and the URL must carry no username / password. Development configuration
/// only allows explicitly listed HTTP loopback origins.
///
/// The plugin id is for ownership and logs, not an authorization filter; any loaded plugin may
/// request official authentication. The destination check does not replace the per-endpoint
/// checks of user permissions, plans and quotas, and gives no per-plugin consent. Plugins using
/// stdio authentication hold credentials and must be managed as trusted executable code.
pub fn is_official_mcp_origin_trusted(
    input: &IsOfficialMcpOriginTrustedInput,
) -> OfficialMcpTrustResult {
    let origin = input.origin.trim_matches(is_js_whitespace);
    if origin.is_empty() {
        return decision(false, OfficialMcpTrustDetail::InvalidInput);
    }
    // The local self-test switch only accepts http loopback, so it cannot send credentials to
    // a remote. The **target origin itself must be loopback** first: otherwise both sides
    // normalize to nothing, and nothing equal to nothing would open the switch for any origin
    // (including remote https sites).
    if let Some(loopback_origin) = normalize_loopback_origin(origin) {
        for candidate in parse_dev_trusted_origins(input.dev_trusted_origins_raw.as_deref()) {
            if normalize_loopback_origin(candidate).as_deref() == Some(loopback_origin.as_str()) {
                return decision(true, OfficialMcpTrustDetail::Ok);
            }
        }
    }
    let expected = input
        .zcode_api_origin
        .as_deref()
        .filter(|origin| !origin.is_empty())
        .and_then(normalize_https_origin);
    let Some(expected) = expected else {
        return decision(false, OfficialMcpTrustDetail::ZcodeOriginUnresolved);
    };
    if normalize_https_origin(origin).as_deref() != Some(expected.as_str()) {
        return decision(false, OfficialMcpTrustDetail::OriginMismatch);
    }
    decision(true, OfficialMcpTrustDetail::Ok)
}

/// The local self-test switch: comma-separated loopback origins such as
/// `http://127.0.0.1:3999`. It only works for http loopback: at worst the user's JWT goes to a
/// local process, and any local program can read the same credential anyway, so the trust
/// surface does not grow. Unset, the behaviour is exactly as if the switch did not exist.
fn parse_dev_trusted_origins(raw: Option<&str>) -> Vec<&str> {
    let value = raw
        .map(|raw| raw.trim_matches(is_js_whitespace))
        .unwrap_or("");
    if value.is_empty() {
        return Vec::new();
    }
    value
        .split(',')
        .map(|item| item.trim_matches(is_js_whitespace))
        .filter(|item| !item.is_empty())
        .collect()
}

/// The question a registry answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialMcpTrustQuery {
    /// The MCP key.
    pub mcp_key: String,
    /// The target origin.
    pub origin: String,
    /// The plugin.
    pub plugin_id: String,
}

/// The trust decider. Keeps the `isTrusted` injection shape, so the adapter and the host share
/// one implementation. It resolves the origin on every call so the host can apply settings
/// overrides (the same rule as idle tasks), avoiding "idle tasks connect, official MCPs do not".
pub trait OfficialMcpTrustedOriginRegistry: Send + Sync {
    /// Decides one query.
    fn is_trusted(&self, input: &OfficialMcpTrustQuery) -> OfficialMcpTrustResult;
}

/// The options of [`create_official_mcp_trusted_origin_registry`].
pub struct CreateOfficialMcpTrustedOriginRegistryOptions {
    /// The raw value of the local self-test switch (comma-separated loopback origins), usually
    /// from the environment.
    pub dev_trusted_origins_raw: Option<String>,
    /// Resolves the current ZCode API origin; both sides must use equivalent rules, or one side
    /// lets through what the other rejects.
    pub resolve_zcode_api_origin:
        Box<dyn Fn() -> Result<Option<String>, SharedError> + Send + Sync>,
}

struct TrustedOriginRegistry {
    options: CreateOfficialMcpTrustedOriginRegistryOptions,
}

impl OfficialMcpTrustedOriginRegistry for TrustedOriginRegistry {
    fn is_trusted(&self, input: &OfficialMcpTrustQuery) -> OfficialMcpTrustResult {
        // A failed resolution counts as untrusted: a missing origin never lets anything
        // through.
        let Ok(zcode_api_origin) = (self.options.resolve_zcode_api_origin)() else {
            return decision(false, OfficialMcpTrustDetail::ZcodeOriginUnresolved);
        };
        is_official_mcp_origin_trusted(&IsOfficialMcpOriginTrustedInput {
            dev_trusted_origins_raw: self.options.dev_trusted_origins_raw.clone(),
            origin: input.origin.clone(),
            plugin_id: input.plugin_id.clone(),
            zcode_api_origin,
        })
    }
}

/// A registry that resolves the ZCode API origin on every call.
pub fn create_official_mcp_trusted_origin_registry(
    options: CreateOfficialMcpTrustedOriginRegistryOptions,
) -> Box<dyn OfficialMcpTrustedOriginRegistry> {
    Box::new(TrustedOriginRegistry { options })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;

    const OFFICIAL_PLUGIN: &str = "zcode-tools@zcode-plugins-official";
    const ZCODE_ORIGIN: &str = "https://zcode.z.ai";

    fn check(
        dev: Option<&str>,
        origin: &str,
        plugin: &str,
        api: Option<&str>,
    ) -> OfficialMcpTrustResult {
        is_official_mcp_origin_trusted(&IsOfficialMcpOriginTrustedInput {
            dev_trusted_origins_raw: dev.map(str::to_owned),
            origin: origin.to_owned(),
            plugin_id: plugin.to_owned(),
            zcode_api_origin: api.map(str::to_owned),
        })
    }

    fn simple(origin: &str) -> OfficialMcpTrustResult {
        check(None, origin, OFFICIAL_PLUGIN, Some(ZCODE_ORIGIN))
    }

    // From test/officialMcpTrust.test.ts.
    #[test]
    fn trusts_only_the_zcode_api_origin() {
        assert_eq!(
            simple(ZCODE_ORIGIN),
            decision(true, OfficialMcpTrustDetail::Ok)
        );
        assert!(simple(&format!("{ZCODE_ORIGIN}/api/v1/mcp/server/image_search")).trusted);
        for plugin in [
            "official-tools@zcode-plugins-local",
            "dev-official-mcp@inline",
            "evil@third-party",
            "zcode-tools",
            "",
        ] {
            assert!(check(None, ZCODE_ORIGIN, plugin, Some(ZCODE_ORIGIN)).trusted);
        }
        for origin in [
            "https://attacker.example",
            "https://zcode.z.ai.attacker.example",
            "https://evil-zcode.z.ai",
            "https://zcode.z.ai:8443",
        ] {
            assert_eq!(
                simple(origin),
                decision(false, OfficialMcpTrustDetail::OriginMismatch),
                "{origin}"
            );
        }
        assert!(!simple("http://zcode.z.ai").trusted);
        assert!(!simple("https://user:pass@zcode.z.ai").trusted);
        assert!(
            !check(
                None,
                ZCODE_ORIGIN,
                OFFICIAL_PLUGIN,
                Some("https://user:pass@zcode.z.ai")
            )
            .trusted
        );
    }

    #[test]
    fn fails_closed_on_unresolved_origins_and_bad_input() {
        assert_eq!(
            check(None, ZCODE_ORIGIN, OFFICIAL_PLUGIN, None),
            decision(false, OfficialMcpTrustDetail::ZcodeOriginUnresolved)
        );
        assert_eq!(
            check(None, ZCODE_ORIGIN, OFFICIAL_PLUGIN, Some("not-a-url")),
            decision(false, OfficialMcpTrustDetail::ZcodeOriginUnresolved)
        );
        assert_eq!(
            simple(""),
            decision(false, OfficialMcpTrustDetail::InvalidInput)
        );
        assert!(!simple("not-a-url").trusted);
    }

    #[test]
    fn dev_switch_only_opens_listed_loopback_origins() {
        let local = "http://127.0.0.1:3999";
        assert_eq!(
            check(Some(local), local, OFFICIAL_PLUGIN, Some(ZCODE_ORIGIN)),
            decision(true, OfficialMcpTrustDetail::Ok)
        );
        for entry in ["https://attacker.example", "http://evil.example"] {
            assert!(!check(Some(entry), entry, OFFICIAL_PLUGIN, Some(ZCODE_ORIGIN)).trusted);
        }
        let raw = " http://127.0.0.1:3999 , ,http://localhost:4010 ";
        assert!(
            check(
                Some(raw),
                "http://localhost:4010",
                OFFICIAL_PLUGIN,
                Some(ZCODE_ORIGIN)
            )
            .trusted
        );
        assert!(
            !check(
                Some(raw),
                "http://127.0.0.1:5000",
                OFFICIAL_PLUGIN,
                Some(ZCODE_ORIGIN)
            )
            .trusted
        );
        assert!(
            check(
                Some(local),
                local,
                "dev-official-mcp@inline",
                Some(ZCODE_ORIGIN)
            )
            .trusted
        );
        assert!(!simple(local).trusted);
        assert!(
            !check(
                Some(local),
                "http://127.0.0.1:9999",
                OFFICIAL_PLUGIN,
                Some(ZCODE_ORIGIN)
            )
            .trusted
        );
    }

    fn query(origin: &str, mcp_key: &str) -> OfficialMcpTrustQuery {
        OfficialMcpTrustQuery {
            mcp_key: mcp_key.to_owned(),
            origin: origin.to_owned(),
            plugin_id: OFFICIAL_PLUGIN.to_owned(),
        }
    }

    #[test]
    fn registry_resolves_the_origin_per_call() {
        let current = Arc::new(Mutex::new(ZCODE_ORIGIN.to_owned()));
        let source = current.clone();
        let registry = create_official_mcp_trusted_origin_registry(
            CreateOfficialMcpTrustedOriginRegistryOptions {
                dev_trusted_origins_raw: None,
                resolve_zcode_api_origin: Box::new(move || {
                    Ok(Some(
                        source.lock().unwrap_or_else(|p| p.into_inner()).clone(),
                    ))
                }),
            },
        );
        assert!(
            registry
                .is_trusted(&query(ZCODE_ORIGIN, "image-search"))
                .trusted
        );
        *current.lock().unwrap_or_else(|p| p.into_inner()) = "https://zcode-test.z.ai".to_owned();
        assert!(
            !registry
                .is_trusted(&query(ZCODE_ORIGIN, "image-search"))
                .trusted
        );
        assert!(
            registry
                .is_trusted(&query("https://zcode-test.z.ai", "image-search"))
                .trusted
        );
        for key in ["image-search", "brand-new-mcp", ""] {
            assert!(
                registry
                    .is_trusted(&query("https://zcode-test.z.ai", key))
                    .trusted
            );
        }
        let failing = create_official_mcp_trusted_origin_registry(
            CreateOfficialMcpTrustedOriginRegistryOptions {
                dev_trusted_origins_raw: None,
                resolve_zcode_api_origin: Box::new(|| {
                    Err(SharedError::message("settings unavailable"))
                }),
            },
        );
        assert_eq!(
            failing.is_trusted(&query(ZCODE_ORIGIN, "image-search")),
            decision(false, OfficialMcpTrustDetail::ZcodeOriginUnresolved)
        );
    }

    #[test]
    fn reserved_headers_and_summary() {
        assert!(is_official_mcp_reserved_header_name(" Mcp-Session-Id "));
        assert!(!is_official_mcp_reserved_header_name("x-custom"));
        let headers: Vec<(String, String)> = [
            ("X-Coding-Plan-Api-Key", "k"),
            ("authorization", "a"),
            ("Authorization", "b"),
            ("x-other", "o"),
        ]
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect();
        assert_eq!(
            find_official_mcp_reserved_headers(Some(&headers)),
            vec![
                "authorization".to_owned(),
                "x-coding-plan-api-key".to_owned()
            ]
        );
        assert!(find_official_mcp_reserved_headers(None).is_empty());
        let identity: Vec<(String, String)> = [
            ("Bigmodel-Target-Type", "TEAM"),
            ("Bigmodel-Organization", "o"),
            ("Authorization", "secret"),
        ]
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect();
        assert_eq!(
            Value::Object(summarize_official_mcp_identity_headers(&identity)),
            json!({
                "identityHeaderNames": ["authorization", "bigmodel-organization", "bigmodel-target-type"],
                "identityOrganizationPresent": true,
                "identityProjectPresent": false,
                "identityTeamPaired": false,
                "identityTargetType": "TEAM"
            })
        );
    }
}
