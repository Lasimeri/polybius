//! Port of `apps/zcode-cli/packages/cli/src/provider-runtime-env.ts` (146 lines): locating the
//! provider configuration files of the environment for every CLI entry that runs core or
//! writes a model selection.
//!
//! Differences from the TypeScript:
//! - The program is one binary, like the original's single executable application (SEA): the
//!   bundled ZCode Built-in release is passed in as text (`bundled_release`, the binary's
//!   embedded copy of `config/provider/zcode-builtin.json`) and materialized into
//!   `<data base>/<data root>/v2` exactly as the original's SEA branch does
//!   (`materializeZCodeBuiltinProviderConfig`). The non-SEA branch (a file beside the entry
//!   script) has no counterpart; without a bundled release the error names the missing input.
//! - `createCliProviderRefreshReporter` prints the built-in refresh events; no remote refresh
//!   exists in this build (the original's de-Zhipu CLI also stopped the CDN source), so it is
//!   not ported.

use zc_provider_node::runtime_paths::{
    PERSONAL_PROVIDER_CONFIG_FILE_NAME, ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV,
    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV, ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV,
};
use zc_provider_node::zcode_builtin_provider_config_materializer::{
    MaterializeZCodeBuiltinProviderConfigOptions, materialize_zcode_builtin_provider_config,
};
use zc_rt::CancelToken;
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::env_names::read_external_env_var;
use zc_shared::runtime_env::EnvRecord;

/// `SEA_ZCODE_BUILTIN_PROVIDER_CONFIG_ASSET_KEY`.
pub const SEA_ZCODE_BUILTIN_PROVIDER_CONFIG_ASSET_KEY: &str = "zcode-provider/zcode-builtin.json";

/// `PrepareCliProviderRuntimeEnvOptions`.
pub struct PrepareCliProviderRuntimeEnvOptions<'a> {
    /// `argv`.
    pub argv: &'a [String],
    /// `env`.
    pub env: &'a EnvRecord,
    /// `dataBaseDir`: `ZCODE_DATA_BASE_DIR` or the home directory when `None`.
    pub data_base_dir: Option<String>,
    /// The home directory (`os.homedir()`).
    pub home: &'a str,
    /// The embedded ZCode Built-in release (the SEA asset).
    pub bundled_release: Option<&'a str>,
}

/// `prepareCliProviderRuntimeEnv(options)`: the three environment variables that locate the
/// provider configuration of this environment (none when the command needs no provider
/// runtime).
pub fn prepare_cli_provider_runtime_env(
    options: &PrepareCliProviderRuntimeEnvOptions<'_>,
) -> Result<Vec<(String, String)>, String> {
    if !requires_provider_runtime(options.argv) {
        return Ok(Vec::new());
    }
    let trimmed = |name: &str| {
        options
            .env
            .get(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let explicit_zcode_builtin = trimmed(ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV);
    let explicit_personal = trimmed(ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV);
    let data_base_dir = options
        .data_base_dir
        .clone()
        .or_else(|| read_external_env_var(options.env, "ZCODE_DATA_BASE_DIR"))
        .unwrap_or_else(|| options.home.to_string());
    if let (Some(builtin), Some(personal)) = (&explicit_zcode_builtin, &explicit_personal) {
        return Ok(vec![
            (
                ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV.to_string(),
                builtin.clone(),
            ),
            (
                ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV.to_string(),
                personal.clone(),
            ),
        ]);
    }
    let environment_config_root = format!("{data_base_dir}/{ZCODE_DATA_ROOT_DIR_NAME}/v2");
    let zcode_builtin_file_path = match explicit_zcode_builtin {
        Some(path) => path,
        None => {
            let content = options.bundled_release.ok_or_else(|| {
                "无法定位 CLI ZCode Built-in Provider Config：this build carries no bundled release"
                    .to_string()
            })?;
            materialize_zcode_builtin_provider_config(
                &MaterializeZCodeBuiltinProviderConfigOptions {
                    environment_config_root: environment_config_root.clone(),
                    content: content.to_string(),
                },
                &CancelToken::new(),
            )
            .map_err(|error| error.to_string())?
        }
    };
    let personal_file_path = explicit_personal.unwrap_or_else(|| {
        format!("{environment_config_root}/{PERSONAL_PROVIDER_CONFIG_FILE_NAME}")
    });
    Ok(vec![
        (
            ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV.to_string(),
            zcode_builtin_file_path.clone(),
        ),
        (
            ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE_ENV.to_string(),
            zcode_builtin_file_path,
        ),
        (
            ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV.to_string(),
            personal_file_path,
        ),
    ])
}

/// `requiresProviderRuntime(argv)`.
fn requires_provider_runtime(argv: &[String]) -> bool {
    if argv
        .iter()
        .any(|arg| matches!(arg.as_str(), "--help" | "-h" | "--version" | "-v"))
    {
        return false;
    }
    if argv.iter().any(|arg| {
        arg == "--prompt"
            || arg.starts_with("--prompt=")
            || arg == "--target"
            || arg.starts_with("--target=")
    }) {
        return true;
    }
    match argv.first() {
        None => true,
        Some(command) if command.starts_with('-') => true,
        Some(command) => matches!(
            command.as_str(),
            "tui" | "app-server" | "agent-server" | "login" | "logout"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn the_provider_runtime_is_needed_by_prompt_and_runtime_commands() {
        assert!(requires_provider_runtime(&argv(&["-p", "x"])));
        assert!(requires_provider_runtime(&argv(&[])));
        assert!(requires_provider_runtime(&argv(&["tui"])));
        assert!(!requires_provider_runtime(&argv(&["skills", "list"])));
        assert!(!requires_provider_runtime(&argv(&["-p", "x", "--help"])));
    }

    #[test]
    fn explicit_paths_win_and_other_commands_get_nothing() {
        let mut env = EnvRecord::new();
        env.insert(
            ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV.to_string(),
            " /b.json ".to_string(),
        );
        env.insert(
            ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV.to_string(),
            "/p.json".to_string(),
        );
        let args = argv(&["-p", "x"]);
        let prepared = prepare_cli_provider_runtime_env(&PrepareCliProviderRuntimeEnvOptions {
            argv: &args,
            env: &env,
            data_base_dir: None,
            home: "/nonexistent-home",
            bundled_release: None,
        });
        assert_eq!(
            prepared,
            Ok(vec![
                (
                    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV.to_string(),
                    "/b.json".to_string()
                ),
                (
                    ZCODE_PERSONAL_PROVIDER_CONFIG_FILE_ENV.to_string(),
                    "/p.json".to_string()
                ),
            ])
        );
        let other = argv(&["doctor"]);
        assert_eq!(
            prepare_cli_provider_runtime_env(&PrepareCliProviderRuntimeEnvOptions {
                argv: &other,
                env: &env,
                data_base_dir: None,
                home: "/nonexistent-home",
                bundled_release: None,
            }),
            Ok(Vec::new())
        );
    }
}
