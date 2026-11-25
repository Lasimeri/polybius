//! Port of `packages/shared/src/serviceAuthority.ts`: which process owns the services.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;

use crate::runtime_env::EnvRecord;

/// The environment variable that names the authority mode.
pub const SERVICE_AUTHORITY_MODE_ENV: &str = "ZCODE_SERVICE_AUTHORITY_MODE";

/// Every authority mode (`serviceAuthorityModes`), in the order of the TypeScript tuple.
pub const SERVICE_AUTHORITY_MODES: [ServiceAuthorityMode; 3] = [
    ServiceAuthorityMode::DesktopLocal,
    ServiceAuthorityMode::DesktopAttachedRemote,
    ServiceAuthorityMode::StandaloneServer,
];

/// One of [`SERVICE_AUTHORITY_MODES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceAuthorityMode {
    /// `"desktop-local"`
    DesktopLocal,
    /// `"desktop-attached-remote"`
    DesktopAttachedRemote,
    /// `"standalone-server"`
    StandaloneServer,
}

impl ServiceAuthorityMode {
    /// The mode as written in the environment.
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceAuthorityMode::DesktopLocal => "desktop-local",
            ServiceAuthorityMode::DesktopAttachedRemote => "desktop-attached-remote",
            ServiceAuthorityMode::StandaloneServer => "standalone-server",
        }
    }

    /// The mode named `text`, if it is one.
    pub fn parse(text: &str) -> Option<ServiceAuthorityMode> {
        SERVICE_AUTHORITY_MODES
            .into_iter()
            .find(|mode| mode.as_str() == text)
    }
}

/// True when `value` is the string of an authority mode.
pub fn is_service_authority_mode(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| ServiceAuthorityMode::parse(text).is_some())
}

/// The result of [`parse_service_authority_mode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedServiceAuthorityMode {
    /// The mode, when the variable holds a valid one.
    pub mode: Option<ServiceAuthorityMode>,
    /// The trimmed raw value, when it is set but not a valid mode.
    pub invalid_raw_value: Option<String>,
}

/// Reads [`SERVICE_AUTHORITY_MODE_ENV`] from `env`.
pub fn parse_service_authority_mode(env: &EnvRecord) -> ParsedServiceAuthorityMode {
    let raw_value = env
        .get(SERVICE_AUTHORITY_MODE_ENV)
        .map(|value| value.trim_matches(is_js_whitespace))
        .unwrap_or("");
    if raw_value.is_empty() {
        return ParsedServiceAuthorityMode {
            mode: None,
            invalid_raw_value: None,
        };
    }
    match ServiceAuthorityMode::parse(raw_value) {
        Some(mode) => ParsedServiceAuthorityMode {
            mode: Some(mode),
            invalid_raw_value: None,
        },
        None => ParsedServiceAuthorityMode {
            mode: None,
            invalid_raw_value: Some(raw_value.to_owned()),
        },
    }
}

/// Every mode except `desktop-attached-remote` reads providers from the registry source.
pub fn should_use_provider_registry_source_for_authority_mode(
    mode: Option<ServiceAuthorityMode>,
) -> bool {
    mode != Some(ServiceAuthorityMode::DesktopAttachedRemote)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn env(value: &str) -> EnvRecord {
        EnvRecord::from([(SERVICE_AUTHORITY_MODE_ENV.to_owned(), value.to_owned())])
    }

    // From test/serviceAuthority.test.ts.
    #[test]
    fn parses_desktop_attached_remote() {
        assert_eq!(
            parse_service_authority_mode(&env("desktop-attached-remote")),
            ParsedServiceAuthorityMode {
                mode: Some(ServiceAuthorityMode::DesktopAttachedRemote),
                invalid_raw_value: None,
            }
        );
    }

    #[test]
    fn reports_an_invalid_value() {
        assert_eq!(
            parse_service_authority_mode(&env("remote-but-not-valid")),
            ParsedServiceAuthorityMode {
                mode: None,
                invalid_raw_value: Some("remote-but-not-valid".to_owned()),
            }
        );
    }

    #[test]
    fn blank_and_registry_rules() {
        assert_eq!(
            parse_service_authority_mode(&env("  ")),
            ParsedServiceAuthorityMode {
                mode: None,
                invalid_raw_value: None,
            }
        );
        assert!(is_service_authority_mode(&json!("standalone-server")));
        assert!(!is_service_authority_mode(&json!(1)));
        assert!(should_use_provider_registry_source_for_authority_mode(None));
        assert!(!should_use_provider_registry_source_for_authority_mode(
            Some(ServiceAuthorityMode::DesktopAttachedRemote)
        ));
    }
}
