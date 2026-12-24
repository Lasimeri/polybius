//! Port of `apps/zcode-cli/packages/bootstrap/src/custom-commands.ts` (104 lines): the custom
//! commands of a workspace, those of its plugins included.
//!
//! DIFFERENCES OF FORM: what the original takes from its process is [`ZCodePluginsHost`]; an
//! error of the plugins becomes a [`PortError`] with the same text.
//!
//! READ, NOT PROBED: an error while the plugins are found (no reachable fault of the storage or of
//! a file makes the original throw there).

use std::sync::Arc;

use serde::Serialize;
use zc_adapters::commands::index::{
    NodeCustomCommandAdapter, NodeCustomCommandAdapterOptions, create_node_custom_command_adapter,
};
use zc_adapters::commands::roots::CustomCommandRootResolutionOptions;
use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
use zc_adapters::skills::roots::resolve_path;
use zc_contracts::commands::index::{
    CustomCommandContent, CustomCommandDiagnostic, CustomCommandDiscoverRequest,
    CustomCommandLoadOutcome, CustomCommandLoadRequest, CustomCommandOperationOptions,
    CustomCommandPort,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::logging::logger::Logger;
use zc_rt::CancelToken;
use zc_shared::runtime_env::EnvRecord;

use crate::plugins::{ResolveZCodePluginsOptions, ZCodePluginsHost, resolve_zcode_plugins};
use crate::skill_command_overrides::collect_disabled_paths;
use crate::slash_command_surface::normalize_zcode_slash_command_name;

/// Where the commands are looked for; every member has a default.
#[derive(Clone, Default)]
pub struct ListZCodeCustomCommandsOptions {
    /// The environment (default: the process's).
    pub env: Option<EnvRecord>,
    /// The home directory of the user's commands (default: the user's).
    pub home_directory: Option<String>,
    pub logger: Option<Arc<dyn Logger>>,
    /// An explicit project configuration file.
    pub project_config_path: Option<String>,
    /// Leaves the user's configuration out.
    pub skip_user_config: bool,
    /// The user's configuration file.
    pub user_config_path: Option<String>,
    /// The workspace (default: the working directory).
    pub working_directory: Option<String>,
    /// Further workspaces of the session.
    pub additional_directories: Option<Vec<String>>,
}

/// A command with what went wrong while the commands were read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZCodeCustomCommandInspection {
    pub command: CustomCommandContent,
    pub diagnostics: Vec<CustomCommandDiagnostic>,
}

struct Discovery {
    adapter: NodeCustomCommandAdapter,
    working_directory: String,
}

impl Discovery {
    fn new(
        options: &ListZCodeCustomCommandsOptions,
        host: &ZCodePluginsHost,
    ) -> Result<Discovery, PortError> {
        let working_directory = resolve_path(
            &host.marketplaces.cwd,
            options.working_directory.as_deref().unwrap_or_default(),
        );
        let env = options.env.as_ref().unwrap_or(&host.marketplaces.env);
        let env = env.iter();
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            env: env
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            project_config_path: options.project_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            skip_user_config: options.skip_user_config,
            user_config_path: options.user_config_path.clone(),
            home: host.home.clone(),
            ..ConfigFactoryOptions::default()
        }));
        let plugin_options = ResolveZCodePluginsOptions {
            config_result: Some(config_result.clone()),
            env: options.env.clone(),
            logger: options.logger.clone(),
            project_config_path: options.project_config_path.clone(),
            skip_user_config: options.skip_user_config,
            user_config_path: options.user_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            ..ResolveZCodePluginsOptions::default()
        };
        let plugins = resolve_zcode_plugins(&plugin_options, host)
            .map_err(|error| PortError::failed(error.message))?;
        let home_directory = options.home_directory.clone();
        let overrides = &config_result.config.command_overrides;
        let adapter = create_node_custom_command_adapter(NodeCustomCommandAdapterOptions {
            roots: CustomCommandRootResolutionOptions {
                additional_directories: options.additional_directories.clone(),
                extra_resolved_roots: Some(plugins.command_roots),
                home_directory: home_directory.or_else(|| Some(host.home.clone())),
                ..CustomCommandRootResolutionOptions::default()
            },
            disabled_paths: Some(collect_disabled_paths(Some(overrides))),
        });
        Ok(Discovery {
            adapter,
            working_directory,
        })
    }

    fn discover(&self) -> Result<CustomCommandLoadOutcome, PortError> {
        let request = CustomCommandDiscoverRequest {
            roots: None,
            trace: None,
            working_directory: self.working_directory.clone(),
        };
        let options = CustomCommandOperationOptions::default();
        self.adapter
            .discover_commands(&request, &options, &CancelToken::new())
    }

    fn load(&self, name: &str) -> Result<CustomCommandContent, PortError> {
        let request = CustomCommandLoadRequest {
            max_bytes: None,
            name: name.to_string(),
            roots: None,
            trace: None,
            working_directory: self.working_directory.clone(),
        };
        let options = CustomCommandOperationOptions::default();
        self.adapter
            .load_command(&request, &options, &CancelToken::new())
    }
}

/// The custom commands and what went wrong while they were read.
pub fn list_zcode_custom_commands(
    options: &ListZCodeCustomCommandsOptions,
    host: &ZCodePluginsHost,
) -> Result<CustomCommandLoadOutcome, PortError> {
    Discovery::new(options, host)?.discover()
}

/// One command with its text and the diagnostics of all.
pub fn inspect_zcode_custom_command(
    name: &str,
    options: &ListZCodeCustomCommandsOptions,
    host: &ZCodePluginsHost,
) -> Result<ZCodeCustomCommandInspection, PortError> {
    let discovery = Discovery::new(options, host)?;
    let outcome = discovery.discover()?;
    let normalized = normalize_zcode_slash_command_name(name);
    let mut commands = outcome.commands.iter();
    if !commands.any(|command| command.name == normalized) {
        return Err(PortError::failed(format!(
            "Custom command not found: {name}"
        )));
    }
    Ok(ZCodeCustomCommandInspection {
        command: discovery.load(&normalized)?,
        diagnostics: outcome.diagnostics,
    })
}

/// One command with its text.
pub fn load_zcode_custom_command(
    name: &str,
    options: &ListZCodeCustomCommandsOptions,
    host: &ZCodePluginsHost,
) -> Result<CustomCommandContent, PortError> {
    Discovery::new(options, host)?.load(&normalize_zcode_slash_command_name(name))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
    use zc_shared::project_names::PROJECT_DIR_NAME;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::scratch;
    use crate::custom_command_prompt::resolve_zcode_custom_command_prompt;
    use crate::plugins::tests::{plugins_host, write_files};

    fn options_of(row: &Value, root: &str) -> ListZCodeCustomCommandsOptions {
        let given = row["options"].to_string().replace("SCRATCH", root);
        let given: Value = serde_json::from_str(&given).expect("options");
        // A member that is null in the record is left out; one that is missing has the default.
        let text = |key: &str, default: Option<String>| match given.get(key) {
            Some(value) => value.as_str().map(str::to_string),
            None => default,
        };
        let directories = given.get("additionalDirectories").cloned();
        ListZCodeCustomCommandsOptions {
            env: Some(EnvRecord::new()),
            home_directory: Some(format!("{root}/home")),
            logger: None,
            project_config_path: text("projectConfigPath", None),
            skip_user_config: given.get("skipUserConfig") == Some(&json!(true)),
            user_config_path: Some(format!("{root}/user/config.json")),
            working_directory: text("workingDirectory", Some(format!("{root}/work"))),
            additional_directories: directories
                .map(|directories| serde_json::from_value(directories).expect("a list")),
        }
    }

    /// Every row of custom_commands_probe.out, the steps `prompt` of custom_command_prompt.rs
    /// included.
    #[test]
    fn commands_are_found_loaded_and_expanded_as_in_the_original() {
        let record = include_str!("../../../lanes/t23/custom_commands_probe.out");
        let scratch = scratch("custom-commands");
        let mut count = 0;
        for line in record.lines() {
            let row = line
                .replace("PROJECTDIR", PROJECT_DIR_NAME)
                .replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME);
            let row: Value = serde_json::from_str(&row).expect("a JSON row");
            let root = scratch.join(row["case"].as_str().expect("a name"));
            write_files(&root, &row["files"]);
            let place = root.display().to_string();
            let (options, host) = (options_of(&row, &place), plugins_host(&place));
            for (index, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                count += 1;
                let input = step["input"].as_str().unwrap_or_default();
                let result = match step["op"].as_str().expect("an operation") {
                    "list" => list_zcode_custom_commands(&options, &host).map(|value| json!(value)),
                    "inspect" => inspect_zcode_custom_command(input, &options, &host)
                        .map(|value| json!(value)),
                    "load" => {
                        load_zcode_custom_command(input, &options, &host).map(|value| json!(value))
                    }
                    "prompt" => resolve_zcode_custom_command_prompt(input, &options, &host)
                        .map(|value| json!(value)),
                    other => panic!("no operation {other}"),
                };
                let (value, error) = match result {
                    Ok(value) => (value, Value::Null),
                    Err(error) => (Value::Null, json!(error.message())),
                };
                for (part, own) in [("value", value), ("error", error)] {
                    let own: Value =
                        serde_json::from_str(&own.to_string().replace(&place, "SCRATCH"))
                            .expect("a value");
                    assert_eq!(own, step[part], "{} step {index}: {part}", row["case"]);
                }
            }
        }
        assert_eq!(count, 68);
    }
}
