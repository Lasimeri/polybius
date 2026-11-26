//! Port of `packages/provider-node/src/runtime-paths.ts`: the environment variables that hand the
//! provider configuration file paths from the host process to a worker process, and the
//! functions that write and read them.
//!
//! Differences from the TypeScript: the environment is passed in as a lookup closure (the
//! TypeScript passes a `Record<string, string | undefined>`), so the function stays pure and
//! tests need no process environment; the error is a `String` message (the TypeScript throws
//! `Error`).

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;

/// The environment variable that holds the path of the ZCode Built-in provider configuration file.
pub const ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV: &str = "ZCODE_BUILTIN_PROVIDER_CONFIG_FILE";

/// The environment variable that holds the path of the bundled ZCode Built-in provider
/// configuration file.
pub const ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV: &str =
    "ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE";

/// The environment variable that holds the path of the personal provider configuration file.
pub const ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV: &str = "ZCODE_PERSONAL_PROVIDER_CONFIG_FILE";

/// The file name of the personal provider configuration inside the configuration directory.
pub const PERSONAL_PROVIDER_CONFIG_FILE_NAME: &str = "provider_config.json";

/// The two configuration files a node provider runtime reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeProviderRuntimePaths {
    /// The ZCode Built-in configuration file.
    pub zcode_builtin_file_path: String,
    /// The personal configuration file.
    pub personal_file_path: String,
}

/// The environment entries (name and value, in this order) that carry `paths` to another process.
pub fn create_node_provider_runtime_path_env(
    paths: &NodeProviderRuntimePaths,
) -> Map<String, Value> {
    let mut env = Map::new();
    env.insert(
        ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV.to_string(),
        Value::String(paths.zcode_builtin_file_path.clone()),
    );
    env.insert(
        ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV.to_string(),
        Value::String(paths.personal_file_path.clone()),
    );
    env
}

/// Reads both paths from the environment (`env` answers one variable name).
///
/// `Ok(None)` when neither variable holds a non-blank value; an error when only one does.
pub fn resolve_node_provider_runtime_paths(
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<NodeProviderRuntimePaths>, String> {
    let read = |name: &str| {
        env(name)
            .map(|value| value.trim_matches(is_js_whitespace).to_string())
            .filter(|value| !value.is_empty())
    };
    let zcode_builtin_file_path = read(ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV);
    let personal_file_path = read(ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV);
    match (zcode_builtin_file_path, personal_file_path) {
        (None, None) => Ok(None),
        (Some(zcode_builtin_file_path), Some(personal_file_path)) => {
            Ok(Some(NodeProviderRuntimePaths {
                zcode_builtin_file_path,
                personal_file_path,
            }))
        }
        _ => Err("ZCode Built-in 与 Personal Provider Config 路径必须同时提供".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup<'a>(entries: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            entries
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn env_carries_both_paths_in_order() {
        let env = create_node_provider_runtime_path_env(&NodeProviderRuntimePaths {
            zcode_builtin_file_path: "/b.json".to_string(),
            personal_file_path: "/p.json".to_string(),
        });
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(env)),
            r#"{"ZCODE_BUILTIN_PROVIDER_CONFIG_FILE":"/b.json","ZCODE_PERSONAL_PROVIDER_CONFIG_FILE":"/p.json"}"#
        );
    }

    #[test]
    fn no_variable_means_no_paths() {
        assert_eq!(resolve_node_provider_runtime_paths(&lookup(&[])), Ok(None));
        let blank = [
            (ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV, "  "),
            (ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV, ""),
        ];
        assert_eq!(
            resolve_node_provider_runtime_paths(&lookup(&blank)),
            Ok(None)
        );
    }

    #[test]
    fn both_variables_are_trimmed() {
        let env = [
            (ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV, " /b.json\n"),
            (ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV, "\t/p.json"),
        ];
        assert_eq!(
            resolve_node_provider_runtime_paths(&lookup(&env)),
            Ok(Some(NodeProviderRuntimePaths {
                zcode_builtin_file_path: "/b.json".to_string(),
                personal_file_path: "/p.json".to_string(),
            }))
        );
    }

    #[test]
    fn one_variable_alone_is_an_error() {
        for name in [
            ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV,
            ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV,
        ] {
            let env = [(name, "/x.json")];
            assert_eq!(
                resolve_node_provider_runtime_paths(&lookup(&env)),
                Err("ZCode Built-in 与 Personal Provider Config 路径必须同时提供".to_string())
            );
        }
    }
}
