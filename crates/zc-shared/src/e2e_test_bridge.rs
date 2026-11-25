//! Port of `packages/shared/src/e2e-test-bridge.ts`: whether the end-to-end test bridge may be
//! enabled.

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;

/// The two environment variables that gate the bridge.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2ETestBridgeEnvironment {
    /// `VITE_ZCODE_E2E_STORE_BRIDGE`: the dedicated build flag.
    #[serde(
        rename = "VITE_ZCODE_E2E_STORE_BRIDGE",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub vite_zcode_e2e_store_bridge: Option<String>,
    /// `ZCODE_E2E_RUN_ID`: the run id of the real test runner.
    #[serde(
        rename = "ZCODE_E2E_RUN_ID",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub zcode_e2e_run_id: Option<String>,
}

/// The E2E capabilities of main / preload must hit both the dedicated build flag and a real
/// runner run id. `ZCODE_ENV=test` is only a product environment and must not widen what the
/// renderer can read.
pub fn should_enable_e2e_test_bridge(env: &E2ETestBridgeEnvironment) -> bool {
    env.vite_zcode_e2e_store_bridge.as_deref() == Some("1")
        && env
            .zcode_e2e_run_id
            .as_deref()
            .is_some_and(|run_id| !run_id.trim_matches(is_js_whitespace).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(flag: Option<&str>, run_id: Option<&str>) -> E2ETestBridgeEnvironment {
        E2ETestBridgeEnvironment {
            vite_zcode_e2e_store_bridge: flag.map(str::to_owned),
            zcode_e2e_run_id: run_id.map(str::to_owned),
        }
    }

    #[test]
    fn needs_both_the_flag_and_a_run_id() {
        let cases = [
            (Some("1"), Some("run-1"), true),
            (Some("1"), Some("  \u{feff}"), false),
            (Some("1"), None, false),
            (Some("true"), Some("run-1"), false),
            (None, Some("run-1"), false),
        ];
        for (flag, run_id, expected) in cases {
            assert_eq!(should_enable_e2e_test_bridge(&env(flag, run_id)), expected);
        }
    }
}
