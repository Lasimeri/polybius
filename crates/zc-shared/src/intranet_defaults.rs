//! Port of `packages/shared/src/intranetDefaults.ts`: the self-hosted mirror machine and the
//! URLs derived from it.
//!
//! The module-level constants computed from the process environment at load time are
//! `LazyLock` statics here, computed on first use from the environment of the process.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;

use crate::errors::SharedError;

/// The mirror host when none is configured: none.
pub const DEFAULT_INTRANET_MACHINE_HOST: &str = "";

/// The environment variables this module reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntranetEnv {
    /// `INTRANET_MACHINE_HOST`
    #[serde(
        rename = "INTRANET_MACHINE_HOST",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub intranet_machine_host: Option<String>,
    /// `ZCODE_DEPS_BASE_URL`
    #[serde(
        rename = "ZCODE_DEPS_BASE_URL",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub zcode_deps_base_url: Option<String>,
    /// `ZCODIUM_DEPS_BASE_URL`
    #[serde(
        rename = "ZCODIUM_DEPS_BASE_URL",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub zcodium_deps_base_url: Option<String>,
}

fn read_process_env() -> IntranetEnv {
    IntranetEnv {
        intranet_machine_host: std::env::var("INTRANET_MACHINE_HOST").ok(),
        zcode_deps_base_url: crate::port_env::process_var("ZCODE_DEPS_BASE_URL"),
        zcodium_deps_base_url: crate::port_env::process_var("ZCODIUM_DEPS_BASE_URL"),
    }
}

/// `value?.trim() || undefined`.
fn non_blank(value: Option<&String>) -> Option<&str> {
    value
        .map(|text| text.trim_matches(is_js_whitespace))
        .filter(|text| !text.is_empty())
}

/// The mirror machine address. It is read from `INTRANET_MACHINE_HOST` in one place only, so
/// no hard-coded copy is missed when it changes. `env` defaults to the process environment.
pub fn resolve_intranet_machine_host(env: Option<&IntranetEnv>) -> String {
    let owned;
    let env = match env {
        Some(env) => env,
        None => {
            owned = read_process_env();
            &owned
        }
    };
    non_blank(env.intranet_machine_host.as_ref())
        .unwrap_or(DEFAULT_INTRANET_MACHINE_HOST)
        .to_owned()
}

/// The mirror machine of this process.
pub static INTRANET_MACHINE_HOST: LazyLock<String> =
    LazyLock::new(|| resolve_intranet_machine_host(None));
/// The port of the asset service on the mirror machine.
pub const INTRANET_ASSET_SERVICE_PORT: u16 = 12345;
/// The asset base URL, empty without a mirror machine.
pub static INTRANET_ASSET_BASE_URL: LazyLock<String> = LazyLock::new(|| {
    if INTRANET_MACHINE_HOST.is_empty() {
        String::new()
    } else {
        format!(
            "http://{}:{INTRANET_ASSET_SERVICE_PORT}/zcode",
            *INTRANET_MACHINE_HOST
        )
    }
});
/// The dependency base URL, empty without a mirror machine.
pub static INTRANET_DEPS_BASE_URL: LazyLock<String> = LazyLock::new(|| {
    if INTRANET_ASSET_BASE_URL.is_empty() {
        String::new()
    } else {
        format!("{}/deps", *INTRANET_ASSET_BASE_URL)
    }
});
/// The port of the probe service on the mirror machine.
pub const INTRANET_PROBE_SERVICE_PORT: u16 = 3850;
/// The path of the probe service.
pub const INTRANET_PROBE_SERVICE_PATH: &str = "/api/intranet/probe";
/// The probe service URL, empty without a mirror machine.
pub static INTRANET_PROBE_SERVICE_URL: LazyLock<String> = LazyLock::new(|| {
    if INTRANET_MACHINE_HOST.is_empty() {
        String::new()
    } else {
        format!(
            "http://{}:{INTRANET_PROBE_SERVICE_PORT}{INTRANET_PROBE_SERVICE_PATH}",
            *INTRANET_MACHINE_HOST
        )
    }
});

/// The base URL internal dependencies are downloaded from: `ZCODIUM_DEPS_BASE_URL` or
/// `ZCODE_DEPS_BASE_URL` without trailing slashes, else the mirror machine. `env` defaults to
/// the process environment.
pub fn resolve_intranet_deps_base_url(env: Option<&IntranetEnv>) -> Result<String, SharedError> {
    let owned;
    let env = match env {
        Some(env) => env,
        None => {
            owned = read_process_env();
            &owned
        }
    };
    let deps_base_url = non_blank(env.zcodium_deps_base_url.as_ref())
        .or_else(|| non_blank(env.zcode_deps_base_url.as_ref()));
    if let Some(deps_base_url) = deps_base_url {
        return Ok(deps_base_url.trim_end_matches('/').to_owned());
    }
    let host = resolve_intranet_machine_host(Some(env));
    if host.is_empty() {
        return Err(SharedError::message(
            "Configure ZCODE_DEPS_BASE_URL or INTRANET_MACHINE_HOST in .env before downloading internal dependencies",
        ));
    }
    Ok(format!(
        "http://{host}:{INTRANET_ASSET_SERVICE_PORT}/zcode/deps"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(host: Option<&str>, zcode: Option<&str>, zcodium: Option<&str>) -> IntranetEnv {
        IntranetEnv {
            intranet_machine_host: host.map(str::to_owned),
            zcode_deps_base_url: zcode.map(str::to_owned),
            zcodium_deps_base_url: zcodium.map(str::to_owned),
        }
    }

    #[test]
    fn host_is_trimmed_and_defaults_to_empty() {
        assert_eq!(
            resolve_intranet_machine_host(Some(&env(Some(" 10.0.0.2 "), None, None))),
            "10.0.0.2"
        );
        assert_eq!(
            resolve_intranet_machine_host(Some(&env(Some("  "), None, None))),
            ""
        );
    }

    #[test]
    fn deps_url_prefers_zcodium_then_zcode_then_the_host() {
        assert_eq!(
            resolve_intranet_deps_base_url(Some(&env(
                Some("h"),
                Some("https://a/deps/"),
                Some(" https://b/deps// ")
            )))
            .expect("resolved"),
            "https://b/deps"
        );
        assert_eq!(
            resolve_intranet_deps_base_url(Some(&env(Some("h"), Some("https://a/x/"), Some(""))))
                .expect("resolved"),
            "https://a/x"
        );
        assert_eq!(
            resolve_intranet_deps_base_url(Some(&env(Some("h"), None, None))).expect("resolved"),
            "http://h:12345/zcode/deps"
        );
        let error =
            resolve_intranet_deps_base_url(Some(&env(None, None, None))).expect_err("no host");
        assert!(
            error
                .to_string()
                .starts_with("Configure ZCODE_DEPS_BASE_URL")
        );
    }
}
