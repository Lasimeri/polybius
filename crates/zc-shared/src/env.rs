//! Port of `packages/shared/src/env.ts`: the build environment, the product flavor and the
//! build-time optional capabilities.
//!
//! Differences from the TypeScript:
//! - The bundler `define` constants (`__ZCODE_ENV__`, `__ZCODE_PRODUCT_FLAVOR__`,
//!   `__ZCODE_ARMS_RUM_ENDPOINT__`, `__ZCODE_TELEMETRY_REPORT_ENDPOINT__`,
//!   `__ZCODE_AUTO_UPDATE_ENABLED__`) are compile-time environment variables of the same names
//!   without the underscores (`ZCODE_ENV`, `ZCODE_PRODUCT_FLAVOR`, `ZCODE_ARMS_RUM_ENDPOINT`,
//!   `ZCODE_TELEMETRY_REPORT_ENDPOINT`, `ZCODE_AUTO_UPDATE_ENABLED`), like `version.rs`; unset
//!   means "not injected", with the same fallbacks as the TypeScript.
//! - The constants are evaluated at compile time, so they normalise their value with ASCII
//!   whitespace and ASCII case only; [`normalize_zcode_env`] and
//!   [`normalize_zcode_product_flavor`] do the full JavaScript `trim().toLowerCase()` for run
//!   time input. Build systems inject ASCII values, and the tests pin that both agree on them.
//! - `RUNTIME_ZCODE_DEBUG` (`process.env.ZCODE_DEBUG`) is read once, when first used.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;

use crate::runtime_env::ZCodeRuntimeEnv;

/// The backend environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeEnv {
    /// `"test"`
    Test,
    /// `"production"`
    Production,
}

impl ZCodeEnv {
    /// The name as written in the build configuration.
    pub const fn as_str(self) -> &'static str {
        match self {
            ZCodeEnv::Test => "test",
            ZCodeEnv::Production => "production",
        }
    }
}

/// The installer identity: decides the application name, the app id, the Electron data
/// directory and the update policy; a different axis from the backend environment [`ZCodeEnv`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeProductFlavor {
    /// `"production"`
    Production,
    /// `"preview"`
    Preview,
}

impl ZCodeProductFlavor {
    /// The name as written in the build configuration.
    pub const fn as_str(self) -> &'static str {
        match self {
            ZCodeProductFlavor::Production => "production",
            ZCodeProductFlavor::Preview => "preview",
        }
    }
}

/// The environment label the ARMS console recognises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArmsRumEnv {
    /// `"local"`
    Local,
    /// `"prod"`
    Prod,
}

/// The whitespace the build-time normalisation trims (the ASCII part of JavaScript's).
const fn is_ascii_js_whitespace(byte: u8) -> bool {
    matches!(byte, 0x09..=0x0d | 0x20)
}

/// `value?.trim().toLowerCase() === expected` for a build-time value (ASCII).
const fn define_is(value: Option<&str>, expected: &[u8]) -> bool {
    let Some(value) = value else {
        return false;
    };
    let mut bytes = value.as_bytes();
    while let [first, rest @ ..] = bytes {
        if !is_ascii_js_whitespace(*first) {
            break;
        }
        bytes = rest;
    }
    while let [rest @ .., last] = bytes {
        if !is_ascii_js_whitespace(*last) {
            break;
        }
        bytes = rest;
    }
    bytes.eq_ignore_ascii_case(expected)
}

const fn env_from_define(value: Option<&str>) -> ZCodeEnv {
    if define_is(value, b"production") {
        ZCodeEnv::Production
    } else {
        ZCodeEnv::Test
    }
}

const fn flavor_from_define(value: Option<&str>, zcode_env: ZCodeEnv) -> ZCodeProductFlavor {
    if define_is(value, b"production") {
        ZCodeProductFlavor::Production
    } else if define_is(value, b"preview") {
        ZCodeProductFlavor::Preview
    } else {
        match zcode_env {
            ZCodeEnv::Production => ZCodeProductFlavor::Production,
            ZCodeEnv::Test => ZCodeProductFlavor::Preview,
        }
    }
}

/// `"production"` (any case, surrounding space ignored) is production; everything else, an
/// absent value included, is test.
pub fn normalize_zcode_env(value: Option<&str>) -> ZCodeEnv {
    match value {
        Some(text) if text.trim_matches(is_js_whitespace).to_lowercase() == "production" => {
            ZCodeEnv::Production
        }
        _ => ZCodeEnv::Test,
    }
}

/// The backend environment of this build; `test` when the build did not inject one.
pub const ZCODE_ENV: ZCodeEnv = env_from_define(option_env!("ZCODE_ENV"));

/// The identity follows the backend environment by default (test is preview, production is
/// production). The desktop build injects preview explicitly with `ZCODE_PREVIEW_IDENTITY=1`,
/// which yields a Preview package that talks to the production backend; a bundle without the
/// define (web, CLI, tests) keeps the old single-axis semantics.
pub fn normalize_zcode_product_flavor(
    value: Option<&str>,
    zcode_env: ZCodeEnv,
) -> ZCodeProductFlavor {
    let normalized = value.map(|text| text.trim_matches(is_js_whitespace).to_lowercase());
    match normalized.as_deref() {
        Some("production") => ZCodeProductFlavor::Production,
        Some("preview") => ZCodeProductFlavor::Preview,
        _ => match zcode_env {
            ZCodeEnv::Production => ZCodeProductFlavor::Production,
            ZCodeEnv::Test => ZCodeProductFlavor::Preview,
        },
    }
}

/// The product flavor of this build.
pub const ZCODE_PRODUCT_FLAVOR: ZCodeProductFlavor =
    flavor_from_define(option_env!("ZCODE_PRODUCT_FLAVOR"), ZCODE_ENV);

/// The environment variable that carries the application version.
pub const ZCODE_APP_VERSION_ENV: &str = "ZCODE_APP_VERSION";

/// The environment variable that carries the build commit id.
pub const ZCODE_BUILD_COMMIT_ID_ENV: &str = "ZCODE_BUILD_COMMIT_ID";

// Runtime environment variables (not compiled in; read from the process environment at start).

/// Debug mode: the value is the inspect-brk port, for example `ZCODE_DEBUG=9230`.
pub static RUNTIME_ZCODE_DEBUG: LazyLock<Option<String>> = LazyLock::new(|| {
    std::env::var_os("ZCODE_DEBUG").map(|value| value.to_string_lossy().into_owned())
});

// Optional build-time capabilities (docs/desktop/build-time-optional-capabilities.md); all off
// when they are not injected.

/// The ARMS RUM report address; empty means the SDK starts with `enable=false` and reports
/// nothing.
pub const ZCODE_ARMS_RUM_ENDPOINT: &str = match option_env!("ZCODE_ARMS_RUM_ENDPOINT") {
    Some(endpoint) => endpoint,
    None => "",
};

/// The event report (data warehouse) address; empty means nothing is reported.
pub const ZCODE_TELEMETRY_REPORT_ENDPOINT: &str =
    match option_env!("ZCODE_TELEMETRY_REPORT_ENDPOINT") {
        Some(endpoint) => endpoint,
        None => "",
    };

/// Whether the desktop auto-update is on (the build injected `true`).
pub const ZCODE_AUTO_UPDATE_ENABLED: bool =
    define_is(option_env!("ZCODE_AUTO_UPDATE_ENABLED"), b"true");

fn arms_rum_env(runtime_env: ZCodeRuntimeEnv, zcode_env: ZCodeEnv) -> ArmsRumEnv {
    if runtime_env != ZCodeRuntimeEnv::Development && zcode_env == ZCodeEnv::Production {
        ArmsRumEnv::Prod
    } else {
        ArmsRumEnv::Local
    }
}

/// Maps the local run state and the compile-time [`ZCODE_ENV`] to the report environment label
/// the ARMS console recognises.
pub fn map_zcode_env_to_arms_rum_env(runtime_env: ZCodeRuntimeEnv) -> ArmsRumEnv {
    arms_rum_env(runtime_env, ZCODE_ENV)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_production_is_production() {
        let cases = [
            (Some("production"), ZCodeEnv::Production),
            (Some("  Production\n"), ZCodeEnv::Production),
            (Some("PRODUCTION"), ZCodeEnv::Production),
            (Some("test"), ZCodeEnv::Test),
            (Some("prod"), ZCodeEnv::Test),
            (Some(""), ZCodeEnv::Test),
            (None, ZCodeEnv::Test),
        ];
        for (value, expected) in cases {
            assert_eq!(normalize_zcode_env(value), expected, "{value:?}");
            assert_eq!(env_from_define(value), expected, "define {value:?}");
        }
        assert_eq!(
            normalize_zcode_env(Some("\u{a0}production\u{feff}")),
            ZCodeEnv::Production,
            "JavaScript trim strips non-ASCII whitespace"
        );
    }

    #[test]
    fn the_flavor_follows_its_value_then_the_environment() {
        let cases = [
            (
                Some("production"),
                ZCodeEnv::Test,
                ZCodeProductFlavor::Production,
            ),
            (
                Some(" Preview "),
                ZCodeEnv::Production,
                ZCodeProductFlavor::Preview,
            ),
            (Some("PREVIEW"), ZCodeEnv::Test, ZCodeProductFlavor::Preview),
            (
                Some("beta"),
                ZCodeEnv::Production,
                ZCodeProductFlavor::Production,
            ),
            (Some("beta"), ZCodeEnv::Test, ZCodeProductFlavor::Preview),
            (Some(""), ZCodeEnv::Test, ZCodeProductFlavor::Preview),
            (None, ZCodeEnv::Production, ZCodeProductFlavor::Production),
            (None, ZCodeEnv::Test, ZCodeProductFlavor::Preview),
        ];
        for (value, zcode_env, expected) in cases {
            assert_eq!(normalize_zcode_product_flavor(value, zcode_env), expected);
            assert_eq!(flavor_from_define(value, zcode_env), expected);
        }
    }

    #[test]
    fn the_constants_agree_with_the_run_time_normalisers() {
        assert_eq!(ZCODE_ENV, normalize_zcode_env(option_env!("ZCODE_ENV")));
        assert_eq!(
            ZCODE_PRODUCT_FLAVOR,
            normalize_zcode_product_flavor(option_env!("ZCODE_PRODUCT_FLAVOR"), ZCODE_ENV)
        );
        assert_eq!(
            ZCODE_AUTO_UPDATE_ENABLED,
            option_env!("ZCODE_AUTO_UPDATE_ENABLED") == Some("true")
        );
    }

    #[test]
    fn the_report_label_is_prod_only_for_a_production_build_outside_development() {
        let cases = [
            (
                ZCodeRuntimeEnv::Production,
                ZCodeEnv::Production,
                ArmsRumEnv::Prod,
            ),
            (
                ZCodeRuntimeEnv::Test,
                ZCodeEnv::Production,
                ArmsRumEnv::Prod,
            ),
            (
                ZCodeRuntimeEnv::Development,
                ZCodeEnv::Production,
                ArmsRumEnv::Local,
            ),
            (
                ZCodeRuntimeEnv::Production,
                ZCodeEnv::Test,
                ArmsRumEnv::Local,
            ),
            (
                ZCodeRuntimeEnv::Development,
                ZCodeEnv::Test,
                ArmsRumEnv::Local,
            ),
        ];
        for (runtime_env, zcode_env, expected) in cases {
            assert_eq!(arms_rum_env(runtime_env, zcode_env), expected);
        }
        assert_eq!(
            map_zcode_env_to_arms_rum_env(ZCodeRuntimeEnv::Development),
            ArmsRumEnv::Local
        );
    }

    fn json<T: Serialize>(value: &T) -> String {
        zc_json::stringify::stringify(value).expect("serializes")
    }

    #[test]
    fn names_serialize_as_the_typescript_strings() {
        assert_eq!(json(&ZCodeEnv::Production), r#""production""#);
        assert_eq!(json(&ZCodeProductFlavor::Preview), r#""preview""#);
        assert_eq!(json(&ArmsRumEnv::Prod), r#""prod""#);
        assert_eq!(ZCodeEnv::Test.as_str(), "test");
        assert_eq!(ZCodeProductFlavor::Production.as_str(), "production");
        assert_eq!(ZCODE_APP_VERSION_ENV, "ZCODE_APP_VERSION");
        assert_eq!(ZCODE_BUILD_COMMIT_ID_ENV, "ZCODE_BUILD_COMMIT_ID");
    }

    #[test]
    fn the_debug_port_is_the_process_environment_value() {
        assert_eq!(
            *RUNTIME_ZCODE_DEBUG,
            std::env::var_os("ZCODE_DEBUG").map(|value| value.to_string_lossy().into_owned())
        );
    }
}
