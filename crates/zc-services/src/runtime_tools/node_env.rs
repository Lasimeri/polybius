//! Port of `packages/services/src/runtime-tools/nodeEnv.ts`: whether this process runs as a
//! development build.
//!
//! `NODE_ENV` is a general variable of user shells and the Node ecosystem and never decides this:
//! only the runtime environment variable the app or the CLI sets does. `test` counts as normal
//! operation and opens no debug log. The environment is always passed in (the original defaults
//! to `process.env`).

use zc_shared::runtime_env::{EnvRecord, ZCodeRuntimeEnv, resolve_zcode_runtime_env};

/// `EffectiveNodeEnv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveNodeEnv {
    /// `"development"`
    Development,
    /// `"production"`
    Production,
}

/// `resolveEffectiveNodeEnv(env)`.
pub fn resolve_effective_node_env(env: &EnvRecord) -> EffectiveNodeEnv {
    match resolve_zcode_runtime_env(env, None) {
        ZCodeRuntimeEnv::Development => EffectiveNodeEnv::Development,
        ZCodeRuntimeEnv::Production | ZCodeRuntimeEnv::Test => EffectiveNodeEnv::Production,
    }
}

/// `isEffectiveDevelopmentNodeEnv(env)`.
pub fn is_effective_development_node_env(env: &EnvRecord) -> bool {
    resolve_effective_node_env(env) == EffectiveNodeEnv::Development
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_runtime_variable_decides() {
        let env =
            |name: &str, value: &str| EnvRecord::from([(name.to_string(), value.to_string())]);
        assert!(is_effective_development_node_env(&env(
            "ZCODE_RUNTIME_ENV",
            "development"
        )));
        assert!(!is_effective_development_node_env(&env(
            "ZCODE_RUNTIME_ENV",
            "test"
        )));
        assert!(!is_effective_development_node_env(&env(
            "NODE_ENV",
            "development"
        )));
    }
}
