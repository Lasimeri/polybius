//! Port of `apps/zcode-cli/packages/cli/src/main.ts` (144 lines): the entry of the original's
//! command line.
//!
//! Differences from the TypeScript:
//! - The environment is a value handed on, not the variables of the process.
//! - The program is not a script under node: the interception of runtime warnings, the console
//!   boundary and the exit watchdog have no counterpart (this process ends when `main` returns,
//!   whatever its threads do).
//!
//! - The data root initializer adopts a root without a marker file (ruling R-ROOT-5, see
//!   zc_services::data_root::initializer).
//!
//! PARTIAL: the protocol, plugin host, storage migration and terminal interface parts and the
//! bundled runtime tools (sea-runtime-tools.ts) wait for their files; run.rs answers those
//! commands.

use zc_services::data_root::initializer::{
    InitializeDataRootInput, initialize_data_root_non_interactive,
    resolve_data_root_action_from_env,
};
use zc_shared::data_root::DataRootManifestCreatedBy;
use zc_shared::env_names::read_external_env_var;
use zc_shared_types::index::RunContext;

use crate::cli_types::{CliContext, RunDependencies};
use crate::env::{CliEnv, apply_cli_runtime_env_sanitization};
use crate::process_name::{set_cli_process_title, set_process_title};
use crate::provider_runtime_env::{
    PrepareCliProviderRuntimeEnvOptions, prepare_cli_provider_runtime_env,
};
use crate::run::{VERSION, run};

/// What the entry reads from the process.
pub struct CliMainInput {
    /// `process.argv.slice(2)`.
    pub argv: Vec<String>,
    /// `process.env` (captured with `zc_shared::port_env::process_env`).
    pub env: CliEnv,
    /// `os.homedir()`.
    pub home: String,
    /// The bundled ZCode Built-in release (the asset of the original's single executable).
    pub bundled_release: String,
}

/// `main()`: the exit status.
pub fn main_(input: CliMainInput) -> i32 {
    let context = CliContext::from(RunContext::process(input.argv.clone()));
    // Every command may read the data directory, so its root comes first. The command line has
    // no decision window: the action of the environment decides.
    let data_root = initialize_data_root_non_interactive(
        &InitializeDataRootInput {
            base_dir: Some(
                read_external_env_var(&input.env, "ZCODE_DATA_BASE_DIR")
                    .unwrap_or_else(|| input.home.clone()),
            ),
            created_by: DataRootManifestCreatedBy::Cli,
            app_version: VERSION.to_string(),
        },
        resolve_data_root_action_from_env(
            input
                .env
                .get("ZCODIUM_DATA_ROOT_ACTION")
                .map(String::as_str),
        ),
    );
    if let Err(message) = data_root {
        // Without a legitimate data root no command can work safely.
        (context.stderr)(&format!(
            "[zcode] data root initialization failed: {message}\n"
        ));
        return 1;
    }
    let program = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let process_argv = vec![program.clone(), program];
    set_cli_process_title(set_process_title);
    let mut env = input.env;
    apply_cli_runtime_env_sanitization(&mut env, &process_argv, &input.home);
    let provider_env = prepare_cli_provider_runtime_env(&PrepareCliProviderRuntimeEnvOptions {
        argv: &input.argv,
        env: &env,
        data_base_dir: None,
        home: &input.home,
        bundled_release: Some(&input.bundled_release),
    });
    match provider_env {
        Ok(provider_env) => env.extend(provider_env),
        Err(message) => {
            (context.stderr)(&format!("{message}\n"));
            return 1;
        }
    }
    run(
        &context,
        &RunDependencies {
            env,
            home: input.home,
            process_argv,
            ..RunDependencies::default()
        },
    )
}
