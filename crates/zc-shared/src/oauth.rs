//! Port of `packages/shared/src/oauth.ts`: the domain types of OAuth.
//!
//! Sensitive data (such as appSecret) and the default endpoints of providers may only live in
//! the provider modules of services, never in the shared layer.
//!
//! Differences from the TypeScript:
//! - `OAuthProviderId` is an open string (`"bigmodel" | "zai" | string`), so it is `String`.
//! - The discriminated unions are tagged enums. [`OAuthCallbackResult`] holds the three named
//!   result structs as newtype variants; the structs themselves carry no `kind` field (the enum
//!   writes it), and the inline `userInfo` type of the session result is [`UserInfo`] (the same
//!   shape).
//! - [`is_credential_decrypt_error`] takes the error as a JSON value; the `instanceof Error`
//!   branch of reading the message is the JSON `message` field.
//! - [`resolve_jwt_expiration`] takes `now` explicitly (the TypeScript default is `Date.now()`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_libs::codec::{Alphabet, Padding, base64_decode_strict};

/// The built-in BigModel provider id.
pub const BIGMODEL_PROVIDER_ID: &str = "bigmodel";

/// The built-in ZAI provider id.
pub const ZAI_PROVIDER_ID: &str = "zai";

/// The message prefix of a credential decryption failure.
pub const CREDENTIAL_DECRYPT_ERROR_PREFIX: &str = "凭据解密失败：";

/// The stable error code of a credential decryption failure.
pub const CREDENTIAL_DECRYPT_ERROR_CODE: &str = "ZCODE_CREDENTIAL_DECRYPT_FAILED";

/// Whether the error comes from a failed decryption of local credentials.
pub fn is_credential_decrypt_error(error: &Value) -> bool {
    let code = read_credential_error_code(error);
    if !code.is_empty() {
        return code == CREDENTIAL_DECRYPT_ERROR_CODE;
    }

    // Compatibility with historical errors and older payloads that lost the code across a
    // boundary; new errors should carry the stable code.
    read_credential_error_message(error).starts_with(CREDENTIAL_DECRYPT_ERROR_PREFIX)
}

/// `String(value ?? "")` for a JSON value.
fn js_string_or_empty(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => zc_json::number::to_js_string(number.as_f64().unwrap_or(f64::NAN)),
        Value::Array(items) => items
            .iter()
            .map(js_string_or_empty)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn read_credential_error_code(error: &Value) -> String {
    match error.as_object().and_then(|object| object.get("code")) {
        Some(code) => js_string_or_empty(code),
        None => String::new(),
    }
}

fn read_credential_error_message(error: &Value) -> String {
    match error.as_object().and_then(|object| object.get("message")) {
        Some(message) => js_string_or_empty(message),
        None => String::new(),
    }
}

/// The OAuth provider id: `"bigmodel"`, `"zai"` or any other provider string.
pub type OAuthProviderId = String;

/// Display metadata of a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthProviderMeta {
    /// The provider id.
    pub id: OAuthProviderId,
    /// The display name.
    pub display_name: String,
    /// Whether the provider is enabled.
    pub enabled: bool,
    /// The sort order.
    pub order: i64,
}

/// A request to start OAuth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthStartRequest {
    /// The provider.
    pub provider: OAuthProviderId,
}

/// The answer to starting OAuth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthStartResponse {
    /// The provider.
    pub provider: OAuthProviderId,
    /// The authorization URL to open.
    pub authorize_url: String,
    /// The state parameter.
    pub state: String,
}

/// The result of an app login callback (`kind: "session"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthSessionCallbackResult {
    /// The provider.
    pub provider: OAuthProviderId,
    /// The signed-in user.
    pub user_info: UserInfo,
}

/// The result of an OAuth deep link callback that carries only attribution parameters
/// (`kind: "attribution"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthAttributionCallbackResult {
    /// The provider.
    pub provider: OAuthProviderId,
    /// The attribution parameters.
    pub attribution: OAuthLoginAttribution,
}

/// A deep link that arrives late after polling already completed the same login
/// (`kind: "duplicate"`); the caller only ignores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthDuplicateCallbackResult {
    /// The provider.
    pub provider: OAuthProviderId,
}

/// The normalised result of an OAuth callback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum OAuthCallbackResult {
    /// `kind: "session"`
    #[serde(rename = "session")]
    Session(OAuthSessionCallbackResult),
    /// `kind: "attribution"`
    #[serde(rename = "attribution")]
    Attribution(OAuthAttributionCallbackResult),
    /// `kind: "duplicate"`
    #[serde(rename = "duplicate")]
    Duplicate(OAuthDuplicateCallbackResult),
}

/// The state registration main uses when it routes a deep link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthStateRegistration {
    /// The state parameter.
    pub state: String,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<OAuthProviderId>,
}

/// The normalised callback parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthCallbackParams {
    /// The state parameter.
    pub state: String,
    /// The authorization code.
    pub code: String,
    /// The attribution parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<OAuthLoginAttribution>,
}

/// The OAuth login attribution: from the relay page of the website or from a campaign link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthLoginAttribution {
    /// The channel id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    /// The UTM source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utm_source: Option<String>,
    /// The UTM campaign.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utm_campaign: Option<String>,
}

/// The normalised token set. Its debug text says of each token only whether it is there.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthTokenSet {
    /// The access token.
    pub access_token: String,
    /// The refresh token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// When the access token expires (ms since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// The ZCode JWT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zcode_jwt_token: Option<String>,
}

impl std::fmt::Debug for OAuthTokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use super::remote_target::presence;
        f.debug_struct("OAuthTokenSet")
            .field("access_token", &"present")
            .field("refresh_token", &presence(&self.refresh_token))
            .field("expires_at", &self.expires_at)
            .field("zcode_jwt_token", &presence(&self.zcode_jwt_token))
            .finish()
    }
}

/// A signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    /// The user id.
    pub id: String,
    /// The user name.
    pub username: String,
    /// The display name.
    pub display_name: String,
    /// The avatar URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
}

/// Why a cached session needs a new login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OAuthReauthenticationReason {
    /// `"jwt-expired"`
    JwtExpired,
}

/// The result of restoring a cached session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all_fields = "camelCase")]
pub enum OAuthCachedSessionRestoreResult {
    /// `status: "authenticated"`
    #[serde(rename = "authenticated")]
    Authenticated {
        /// The signed-in user.
        user_info: UserInfo,
    },
    /// `status: "signed-out"`
    #[serde(rename = "signed-out")]
    SignedOut,
    /// `status: "reauthentication-required"`
    #[serde(rename = "reauthentication-required")]
    ReauthenticationRequired {
        /// Why.
        reason: OAuthReauthenticationReason,
    },
}

/// The OAuth owner finished changing the session credentials; carries no profile and no token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OAuthSessionState {
    /// `"signed-in"`
    SignedIn,
    /// `"signed-out"`
    SignedOut,
}

/// The host tells the renderer, after it detects an invalid ZCode JWT, to show a confirmation
/// and restart.
pub const ZCODE_JWT_INVALID_BROADCAST_CHANNEL: &str = "auth:zcode-jwt-invalid";

/// The local lifetime of a JWT.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum JwtExpirationResult {
    /// `kind: "valid"`
    #[serde(rename = "valid")]
    Valid {
        /// When the token expires (ms since the epoch).
        expires_at: f64,
    },
    /// `kind: "expired"`
    #[serde(rename = "expired")]
    Expired {
        /// When the token expired (ms since the epoch).
        expires_at: f64,
    },
    /// `kind: "unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// `atob`: the forgiving base64 decode of the HTML standard (ASCII whitespace removed, up to two
/// trailing `=` removed when the length is a multiple of four, then a length of `4k + 1` or any
/// character outside the standard alphabet fails).
fn atob(text: &str) -> Option<Vec<u8>> {
    let mut data: String = text
        .chars()
        .filter(|char| !matches!(char, '\t' | '\n' | '\u{c}' | '\r' | ' '))
        .collect();
    if data.len().is_multiple_of(4) {
        for _ in 0..2 {
            if data.ends_with('=') {
                data.pop();
            }
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    base64_decode_strict(&data, Alphabet::Standard, Padding::Forbidden).ok()
}

/// Reads only the `exp` of a JWT to judge its local lifetime; no signature check. Historical or
/// non-standard tokens that cannot be proven expired stay compatible; the server decides final
/// validity. `clock_skew_ms` defaults to 30 s.
pub fn resolve_jwt_expiration(
    token: &str,
    now: i64,
    clock_skew_ms: Option<i64>,
) -> JwtExpirationResult {
    let clock_skew_ms = clock_skew_ms.unwrap_or(30_000);
    let Some(payload_segment) = token
        .split('.')
        .nth(1)
        .filter(|segment| !segment.is_empty())
    else {
        return JwtExpirationResult::Unknown;
    };

    let normalized = payload_segment.replace('-', "+").replace('_', "/");
    let padded_len = zc_json::utf16::len(&normalized).div_ceil(4) * 4;
    let mut padded = normalized.clone();
    while zc_json::utf16::len(&padded) < padded_len {
        padded.push('=');
    }
    let Some(bytes) = atob(&padded) else {
        return JwtExpirationResult::Unknown;
    };
    let decoded = String::from_utf8_lossy(&bytes);
    let text = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
    let Ok(payload) = serde_json::from_str::<Value>(text) else {
        return JwtExpirationResult::Unknown;
    };
    let Some(exp) = payload.get("exp").and_then(Value::as_f64) else {
        return JwtExpirationResult::Unknown;
    };
    if !exp.is_finite() || exp <= 0.0 {
        return JwtExpirationResult::Unknown;
    }

    let expires_at = exp * 1_000.0;
    if now as f64 + clock_skew_ms.max(0) as f64 >= expires_at {
        JwtExpirationResult::Expired { expires_at }
    } else {
        JwtExpirationResult::Valid { expires_at }
    }
}

/// The normalised user profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthUserProfile {
    /// The user id.
    pub id: String,
    /// The user name.
    pub username: String,
    /// The display name.
    pub display_name: String,
    /// The avatar URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    /// The raw profile of the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_profile: Option<Value>,
}

/// The scope of a logout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OAuthLogoutScope {
    /// `"active"`
    Active,
    /// `"all"`
    All,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn create_unsigned_jwt(payload: &Value) -> String {
        let encode = |value: &Value| {
            zc_libs::codec::base64url_encode(zc_json::stringify::to_string(value).as_bytes())
        };
        format!(
            "{}.{}.",
            encode(&json!({"alg": "none", "typ": "JWT"})),
            encode(payload)
        )
    }

    // From test/oauth.test.ts.
    #[test]
    fn recognizes_credential_decrypt_errors_by_stable_code() {
        assert!(is_credential_decrypt_error(&json!({
            "code": CREDENTIAL_DECRYPT_ERROR_CODE,
            "message": "serialized error without localized prefix"
        })));
    }

    #[test]
    fn keeps_the_legacy_message_fallback_only_without_a_code() {
        assert!(is_credential_decrypt_error(&json!({
            "message": format!("{CREDENTIAL_DECRYPT_ERROR_PREFIX}密钥不匹配或密文已损坏")
        })));
        assert!(!is_credential_decrypt_error(&json!({
            "code": "OTHER_ERROR",
            "message": format!("{CREDENTIAL_DECRYPT_ERROR_PREFIX}业务错误")
        })));
        assert!(is_credential_decrypt_error(&json!({
            "code": null,
            "message": format!("{CREDENTIAL_DECRYPT_ERROR_PREFIX}x")
        })));
        assert!(!is_credential_decrypt_error(&json!("text")));
    }

    #[test]
    fn reports_expired_and_valid_tokens_with_the_clock_skew() {
        let token = create_unsigned_jwt(&json!({"exp": 1_000}));
        assert_eq!(
            resolve_jwt_expiration(&token, 1_030_000, Some(30_000)),
            JwtExpirationResult::Expired {
                expires_at: 1_000_000.0
            }
        );
        let token = create_unsigned_jwt(&json!({"exp": 1_001}));
        assert_eq!(
            resolve_jwt_expiration(&token, 970_000, Some(30_000)),
            JwtExpirationResult::Valid {
                expires_at: 1_001_000.0
            }
        );
    }

    #[test]
    fn keeps_unprovable_tokens_compatible() {
        let cases = [
            "legacy-token".to_owned(),
            create_unsigned_jwt(&json!({"sub": "u-1"})),
            create_unsigned_jwt(&json!({"exp": "1"})),
            create_unsigned_jwt(&json!({"exp": -1})),
            "a.b.c".to_owned(),
            "a.!!!!.c".to_owned(),
        ];
        for token in cases {
            assert_eq!(
                resolve_jwt_expiration(&token, 1_000_000, Some(30_000)),
                JwtExpirationResult::Unknown,
                "{token}"
            );
        }
    }

    #[test]
    fn unions_serialize_with_their_tags() {
        let value = json!({
            "kind": "session",
            "provider": "zai",
            "userInfo": {"id": "1", "username": "u", "displayName": "U"}
        });
        let typed: OAuthCallbackResult = serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        let value = json!({"status": "reauthentication-required", "reason": "jwt-expired"});
        let typed: OAuthCachedSessionRestoreResult =
            serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        assert_eq!(
            serde_json::to_value(JwtExpirationResult::Valid { expires_at: 5.0 }).expect("ser"),
            json!({"kind": "valid", "expiresAt": 5.0})
        );
    }

    /// No original has this text: a failure names the case, never the invented secret.
    #[test]
    fn the_debug_text_of_a_token_set_holds_no_secret() {
        let mut tokens = OAuthTokenSet {
            access_token: "invented-access".to_string(),
            refresh_token: Some("invented-refresh".to_string()),
            expires_at: Some(5),
            zcode_jwt_token: Some("invented-jwt".to_string()),
        };
        let all = format!("{tokens:?}");
        tokens.refresh_token = None;
        tokens.zcode_jwt_token = None;
        let one = format!("{tokens:?}");
        let expected_all = "OAuthTokenSet { access_token: \"present\", \
                            refresh_token: \"present\", expires_at: Some(5), \
                            zcode_jwt_token: \"present\" }";
        let expected_one = "OAuthTokenSet { access_token: \"present\", \
                            refresh_token: \"absent\", expires_at: Some(5), \
                            zcode_jwt_token: \"absent\" }";
        let cases = [
            ("the access token", !all.contains("invented-access")),
            ("the refresh token", !all.contains("invented-refresh")),
            ("the JWT", !all.contains("invented-jwt")),
            ("the whole text", all == expected_all),
            ("two absent tokens", one == expected_one),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
