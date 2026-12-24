//! Port of `apps/zcode-cli/packages/bootstrap/src/app/plugin-facade.ts` (112 lines): the plugins
//! of one session of the app.
//!
//! The session works on the configuration it was started with. What it switches or uninstalls
//! itself goes into its own copy of the two lists that decide about a plugin, or the next listing
//! would show the state of the start.
//!
//! DIFFERENCES OF FORM: `createPluginFacadeForApp`, which only picks three members of the app's
//! options, is the caller's [`PluginFacadeOptions`]; `ZCodePluginSetResult` of types.ts is
//! [`SetZCodePluginEnabledResult`], which has the same members.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::plugins::source_errors::PluginError;
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::plugins::index::{PluginLoadOutcome, ZCODE_OFFICIAL_PLUGIN_MARKETPLACE};
use zc_shared::runtime_env::EnvRecord;

use crate::plugins::{
    PluginSettingScope, ResolveZCodePluginsOptions, SetZCodePluginEnabledResult,
    UninstallZCodeMarketplacePluginInput, ZCodeInstalledPluginData, ZCodePluginsHost,
    list_zcode_plugins, set_zcode_plugin_enabled, uninstall_zcode_marketplace_plugin,
};

/// What a [`PluginFacade`] is made of.
pub struct PluginFacadeOptions {
    /// The configuration the session was started with.
    pub config_result: Arc<ConfigResult>,
    /// The app's environment (default: the process's).
    pub env: Option<EnvRecord>,
    /// Further directories of official plugins.
    pub official_plugin_roots: Vec<String>,
    /// The plugin storage (default: below the configured storage).
    pub plugin_storage_root: Option<String>,
    pub working_directory: String,
}

/// What uninstalling a plugin did (`ZCodePluginUninstallResult` of types.ts).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZCodePluginUninstallResult {
    /// `None` when the plugin was not installed, which is no error.
    pub removed: Option<ZCodeInstalledPluginData>,
}

struct SessionPlugins {
    enabled: JsRecord<bool>,
    suppressed_builtins: Vec<String>,
}

/// Lists the plugins of a session, switches and uninstalls them.
pub struct PluginFacade {
    options: PluginFacadeOptions,
    host: ZCodePluginsHost,
    session: Mutex<SessionPlugins>,
}

impl PluginFacade {
    /// The plugins of a session that starts with `options`.
    pub fn new(options: PluginFacadeOptions, host: ZCodePluginsHost) -> PluginFacade {
        let plugins = &options.config_result.config.plugins;
        let session = Mutex::new(SessionPlugins {
            enabled: plugins.enabled_plugins.clone(),
            suppressed_builtins: plugins.suppressed_builtins.clone(),
        });
        PluginFacade {
            options,
            host,
            session,
        }
    }

    /// The plugins as the session has them now.
    pub fn list_plugins(&self) -> Result<PluginLoadOutcome, PluginError> {
        list_zcode_plugins(&self.current_options(), &self.host)
    }

    /// Switches a plugin on or off, in the user's file and for this session.
    pub fn set_plugin_enabled(
        &self,
        plugin: &str,
        enabled: bool,
    ) -> Result<SetZCodePluginEnabledResult, PluginError> {
        let options = self.current_options();
        let scope = PluginSettingScope::User;
        let result = set_zcode_plugin_enabled(plugin, enabled, scope, &options, &self.host)?;
        let id = result.plugin.id.as_str();
        self.session().enabled.insert(id, result.enabled);
        Ok(result)
    }

    /// Uninstalls the plugin with the id `plugin`.
    pub fn uninstall_plugin(
        &self,
        plugin: &str,
    ) -> Result<ZCodePluginUninstallResult, PluginError> {
        let input = UninstallZCodeMarketplacePluginInput {
            plugin_id: Some(plugin),
            ..UninstallZCodeMarketplacePluginInput::default()
        };
        let options = self.current_options();
        let removed = uninstall_zcode_marketplace_plugin(&input, &options, &self.host)?;
        if let Some(removed) = &removed {
            let mut session = self.session();
            session.enabled.remove(&removed.id);
            // An official plugin counts as suppressed, or the bundled one of that id would be
            // found again.
            if removed.marketplace == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE
                && !session.suppressed_builtins.contains(&removed.id)
            {
                session.suppressed_builtins.push(removed.id.clone());
            }
        }
        Ok(ZCodePluginUninstallResult { removed })
    }

    fn session(&self) -> MutexGuard<'_, SessionPlugins> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn current_options(&self) -> ResolveZCodePluginsOptions {
        let start = &self.options.config_result;
        let mut config = start.config.clone();
        {
            let session = self.session();
            config.plugins.enabled_plugins = session.enabled.clone();
            config.plugins.suppressed_builtins = session.suppressed_builtins.clone();
        }
        ResolveZCodePluginsOptions {
            config_result: Some(Arc::new(ConfigResult {
                config_port: start.config_port.clone(),
                config,
                config_json: start.config_json.clone(),
                sources: start.sources.clone(),
            })),
            env: self.options.env.clone(),
            official_plugin_roots: self.options.official_plugin_roots.clone(),
            plugin_storage_root: self.options.plugin_storage_root.clone(),
            working_directory: Some(self.options.working_directory.clone()),
            ..ResolveZCodePluginsOptions::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_shared::project_names::PROJECT_DIR_NAME;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::scratch;
    use crate::plugins::tests::{mask, outcome_json, plugins_host, write_files};

    fn facade(row: &Value, root: &str) -> PluginFacade {
        let given = row["appOptions"].to_string().replace("SCRATCH", root);
        let mut given: Value = serde_json::from_str(&given).expect("options");
        let env = given.get("env").cloned().unwrap_or_else(|| json!({}));
        let working_directory = format!("{root}/work");
        let options = PluginFacadeOptions {
            config_result: Arc::new(create_config(&ConfigFactoryOptions {
                user_config_path: Some(format!("{root}/user/config.json")),
                working_directory: Some(working_directory.clone()),
                home: format!("{root}/home"),
                ..ConfigFactoryOptions::default()
            })),
            env: Some(serde_json::from_value(env).expect("an environment")),
            official_plugin_roots: serde_json::from_value(given["officialPluginRoots"].take())
                .unwrap_or_default(),
            plugin_storage_root: Some(format!("{root}/store")),
            working_directory,
        };
        PluginFacade::new(options, plugins_host(root))
    }

    /// Every row of plugin_facade_probe.out: a session with its value or error and the user's file
    /// after every step.
    #[test]
    fn a_session_keeps_its_own_state_of_the_plugins() {
        let record = include_str!("../../../../lanes/t23/plugin_facade_probe.out");
        let scratch = scratch("plugin-facade");
        let mut count = 0;
        for line in record.lines() {
            let row = line.replace("PROJECTDIR", PROJECT_DIR_NAME);
            let row: Value = serde_json::from_str(&row).expect("a JSON row");
            let root = scratch.join(row["case"].as_str().expect("a name"));
            write_files(&root, &row["files"]);
            let place = root.display().to_string();
            let facade = facade(&row, &place);
            let config_path = root.join("user/config.json");
            for (index, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                count += 1;
                let input = step["input"].as_str().unwrap_or_default();
                let set = |enabled| {
                    let result = facade.set_plugin_enabled(input, enabled);
                    result.map(|result| json!(result))
                };
                let result = match step["op"].as_str().expect("an operation") {
                    "list" => facade.list_plugins().map(outcome_json),
                    "on" => set(true),
                    "off" => set(false),
                    "uninstall" => facade.uninstall_plugin(input).map(|result| json!(result)),
                    "write" => {
                        std::fs::write(&config_path, input).expect("the file is written");
                        Ok(Value::Null)
                    }
                    other => panic!("no operation {other}"),
                };
                let (value, error) = match result {
                    Ok(value) => (value, Value::Null),
                    Err(error) => (Value::Null, json!(error.message)),
                };
                let config = json!(std::fs::read_to_string(&config_path).ok());
                for (part, own) in [("value", value), ("error", error), ("config", config)] {
                    let own: Value =
                        serde_json::from_str(&mask(&own.to_string(), &place)).expect("a value");
                    assert_eq!(own, step[part], "{} step {index}: {part}", row["case"]);
                }
            }
        }
        assert_eq!(count, 38);
    }
}
