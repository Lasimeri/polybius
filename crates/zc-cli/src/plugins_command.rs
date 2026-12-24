//! Port of `apps/zcode-cli/packages/cli/src/plugins-command.ts` (400 lines): the command
//! `plugins`, also called `plugin`.
//!
//! RECORDED DEVIATION (R-T23-23): `plugins uninstall` without `--force` at a terminal whose input
//! ends before a whole line says that it aborted and ends with status 0; the original never comes
//! back (plugins_command_shared.rs).
//!
//! Difference from the TypeScript: `error.stack` of `--verbose` has no counterpart.

use serde_json::{Value, json};
use zc_bootstrap::plugins::{
    PluginSettingScope, SetZCodePluginEnabledResult, ZCodePluginInstallData,
};
use zc_contracts::plugins::index::{PluginDiagnostic, PluginDiagnosticSeverity, PluginMetadata};
use zc_core::output::format_json;
use zc_shared_types::index::GlobalOptions;

use crate::cli_types::{CliContext, RunDependencies, filled, json_object, report_error};
use crate::plugins_command_format::{
    format_available_plugin_json, format_diagnostic_json, format_diagnostic_lines,
    format_human_available_list, format_human_plugin_list, format_human_plugin_set,
    format_human_plugin_uninstall, format_installed_plugin_json, format_plugin_json,
    format_plugin_set_json, state_of, write_warnings,
};
use crate::plugins_command_shared::{
    BootstrapPlugins, PluginsCommandError, PluginsCommandFlags, PluginsPort,
    ambiguous_plugin_error, base_options, confirm_uninstall, has_errors, require_one,
    resolve_loaded_plugin_id, resolve_scope, split_plugin_identifier, usage_error,
};
use crate::plugins_marketplace_command::run_marketplace_command;

const PLUGINS_COMMAND_USAGE: &str = "Usage: zcode plugins <command> [options]

Commands:
  list [--json] [--available]                  List installed plugins; --available also lists the marketplace catalog
  install <plugin>[@marketplace] [-s <scope>]  Install a plugin from a known marketplace
  uninstall <plugin> [-s <scope>] [--keep-data] [--force]
                                               Uninstall a plugin (--keep-data keeps its data directory)
  enable <plugin> [-s <scope>]                 Enable a plugin
  disable [plugin] [-a|--all] [-s <scope>]     Disable a plugin, or every enabled plugin with --all
  update <plugin> [-s <scope>]                 Update a plugin to the latest marketplace version
  validate <path>                              Validate a plugin or marketplace manifest
  marketplace add <source> [--scope <scope>] [--sparse <path>]
                                               Add a marketplace from a URL, path, or GitHub repo
  marketplace list [--json]                    List configured marketplaces
  marketplace remove <name>                    Remove a configured marketplace
  marketplace update [name]                    Refresh one marketplace, or all when omitted

Scopes: user (default), project. `zcode plugin` is an alias of `zcode plugins`.";

type Outcome = Result<i32, PluginsCommandError>;

/// What every subcommand gets.
struct Run<'a> {
    ctx: &'a CliContext,
    options: &'a GlobalOptions,
    deps: &'a RunDependencies,
    flags: &'a PluginsCommandFlags,
    port: &'a dyn PluginsPort,
}

/// `runPluginsCommand(ctx, options, deps, args, flags)`: the exit status.
pub fn run_plugins_command(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    args: &[String],
    flags: &PluginsCommandFlags,
) -> i32 {
    let port = BootstrapPlugins(deps.plugins_host());
    run_plugins_command_with(ctx, options, deps, args, flags, &port)
}

/// [`run_plugins_command`] with the functions of the bootstrap package given.
pub fn run_plugins_command_with(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    args: &[String],
    flags: &PluginsCommandFlags,
    port: &dyn PluginsPort,
) -> i32 {
    let run = Run {
        ctx,
        options,
        deps,
        flags,
        port,
    };
    match run.dispatch(args) {
        Ok(status) => status,
        Err(PluginsCommandError::Usage(message)) => {
            let line_end = if message.is_empty() { "" } else { "\n" };
            (ctx.stderr)(&format!("{message}{line_end}{PLUGINS_COMMAND_USAGE}\n"));
            1
        }
        Err(PluginsCommandError::Failed(message)) => report_error(ctx, &message),
    }
}

fn collect<T>(items: &[T], form: impl Fn(&T) -> Value) -> Value {
    items.iter().map(form).collect()
}

impl Run<'_> {
    fn dispatch(&self, args: &[String]) -> Outcome {
        let (subcommand, rest) = match args {
            [subcommand, rest @ ..] => (subcommand.as_str(), rest),
            [] => ("list", args),
        };
        match subcommand {
            "list" if !rest.is_empty() => usage_error(""),
            "list" => self.list(),
            "install" => self.install(require_one(rest)?),
            "uninstall" => self.uninstall(require_one(rest)?),
            "enable" => self.set(require_one(rest)?, true),
            "disable" => self.disable(rest),
            "update" => self.update(require_one(rest)?),
            "validate" => self.validate(require_one(rest)?),
            "marketplace" => run_marketplace_command(
                self.ctx,
                self.options,
                self.deps,
                self.flags,
                rest,
                self.port,
            ),
            other => usage_error(format!("Unknown plugins command: {other}")),
        }
    }

    fn write(&self, text: &str) {
        (self.ctx.stdout)(text);
    }

    fn write_error(&self, text: &str) {
        (self.ctx.stderr)(text);
    }

    /// `resolveScope(flags.scope)`.
    fn scope(&self) -> Result<Option<PluginSettingScope>, PluginsCommandError> {
        resolve_scope(self.flags.scope.as_deref())
    }

    /// `runPluginsListCommand`.
    fn list(&self) -> Outcome {
        let base = base_options(self.deps);
        let outcome = self.port.list(&base)?;
        let installed = || {
            collect(&outcome.plugins, |plugin| {
                format_plugin_json(plugin, &outcome.diagnostics)
            })
        };
        if !self.flags.available {
            self.write(&if self.options.json {
                format_json(&installed())
            } else {
                format_human_plugin_list(&outcome, self.options)
            });
            // An error that belongs to no listed plugin (its id is that of a marketplace, or
            // empty) must not get lost.
            let known = |id: &str| outcome.plugins.iter().any(|plugin| plugin.id == id);
            let orphaned: Vec<PluginDiagnostic> = outcome
                .diagnostics
                .iter()
                .filter(|diagnostic| {
                    diagnostic.severity == PluginDiagnosticSeverity::Error
                        && !filled(&diagnostic.plugin_id).is_some_and(known)
                })
                .cloned()
                .collect();
            if orphaned.is_empty() {
                return Ok(0);
            }
            self.write_error(&format_diagnostic_lines(&orphaned));
            return Ok(1);
        }
        let overview = self.port.overview(&base)?;
        if self.options.json {
            let diagnostics = outcome.diagnostics.iter().chain(&overview.diagnostics);
            self.write(&format_json(&json!({
                "installed": installed(),
                "available": collect(&overview.available_plugins, format_available_plugin_json),
                "diagnostics": diagnostics.map(format_diagnostic_json).collect::<Value>(),
            })));
            return Ok(0);
        }
        self.write(&format!(
            "{}\n{}",
            format_human_plugin_list(&outcome, self.options),
            format_human_available_list(&overview.available_plugins)
        ));
        Ok(0)
    }

    /// `runPluginsInstallCommand`.
    fn install(&self, identifier: &str) -> Outcome {
        let scope = self.scope()?.unwrap_or(PluginSettingScope::User);
        let base = base_options(self.deps);
        let (name, marketplace) = split_plugin_identifier(identifier);
        let marketplace = match marketplace {
            Some(marketplace) => marketplace.to_string(),
            None => {
                let mut matches = self.port.overview(&base)?.available_plugins;
                matches.retain(|plugin| plugin.name == name);
                match matches.as_slice() {
                    [] => {
                        return Err(PluginsCommandError::Failed(format!(
                            "Plugin not found in any marketplace: {name}"
                        )));
                    }
                    [plugin] => plugin.marketplace.clone(),
                    several => {
                        let ids: Vec<String> =
                            several.iter().map(|plugin| plugin.id.clone()).collect();
                        return Err(ambiguous_plugin_error(&ids));
                    }
                }
            }
        };
        let result = self.port.install(&marketplace, name, scope, &base)?;
        Ok(self.report_install_outcome(&result, &format!("{name}@{marketplace}")))
    }

    /// `runPluginsUpdateCommand`.
    fn update(&self, identifier: &str) -> Outcome {
        self.scope()?;
        let plugin_id = resolve_loaded_plugin_id(self.deps, self.port, identifier)?;
        let result = self.port.update(&plugin_id, &base_options(self.deps))?;
        let (previous, change) = (&result.previous_version, &result.install);
        let mut installed = change.installed_plugins.iter();
        let current = installed.find(|plugin| plugin.id == plugin_id);
        let version = current.and_then(|plugin| filled(&plugin.version));
        let failed = has_errors(&change.diagnostics);
        if self.options.json {
            self.write(&format_json(&json_object([
                ("pluginId", Some(json!(plugin_id))),
                ("ok", Some(json!(!failed))),
                ("previousVersion", Some(json!(previous))),
                ("version", version.map(Value::from)),
                (
                    "installed",
                    Some(collect(
                        &change.installed_plugins,
                        format_installed_plugin_json,
                    )),
                ),
                (
                    "diagnostics",
                    Some(collect(&change.diagnostics, format_diagnostic_json)),
                ),
            ])));
            return Ok(i32::from(failed));
        }
        if failed {
            self.write_error(&format!(
                "Failed to update plugin {plugin_id}\n{}",
                format_diagnostic_lines(&change.diagnostics)
            ));
            return Ok(1);
        }
        self.write(&match version {
            Some(version) if version == previous => {
                format!("Plugin {plugin_id} is already up to date ({version}).\n")
            }
            _ => {
                let previous = match previous.as_str() {
                    "" => "unknown",
                    previous => previous,
                };
                let version = version.unwrap_or("unknown");
                format!(
                    "Updated plugin {plugin_id} from {previous} to {version}. Restart zcode to apply.\n"
                )
            }
        });
        write_warnings(self.ctx, &change.diagnostics);
        Ok(0)
    }

    /// `reportInstallOutcome`.
    fn report_install_outcome(&self, result: &ZCodePluginInstallData, plugin_id: &str) -> i32 {
        let failed = has_errors(&result.diagnostics);
        if self.options.json {
            self.write(&format_json(&json!({
                "pluginId": plugin_id,
                "ok": !failed,
                "installed": collect(&result.installed_plugins, format_installed_plugin_json),
                "dependencyClosure": result.dependency_closure,
                "diagnostics": collect(&result.diagnostics, format_diagnostic_json),
            })));
            return i32::from(failed);
        }
        if failed {
            self.write_error(&format!(
                "Failed to install plugin {plugin_id}\n{}",
                format_diagnostic_lines(&result.diagnostics)
            ));
            return 1;
        }
        for plugin in &result.installed_plugins {
            let version = filled(&plugin.version).map(|version| format!(" ({version})"));
            self.write(&format!(
                "Installed plugin {}{} [{}]\n",
                plugin.id,
                version.unwrap_or_default(),
                state_of(plugin.enabled)
            ));
        }
        write_warnings(self.ctx, &result.diagnostics);
        0
    }

    /// `runPluginsSetCommand`.
    fn set(&self, plugin: &str, enabled: bool) -> Outcome {
        let scope = self.scope()?;
        let base = base_options(self.deps);
        let result = self.port.set_enabled(plugin, enabled, scope, &base)?;
        self.write(&if self.options.json {
            format_plugin_set_json(&result)
        } else {
            format_human_plugin_set(&result)
        });
        Ok(0)
    }

    /// `runPluginsDisableCommand`.
    fn disable(&self, rest: &[String]) -> Outcome {
        if !self.flags.all {
            if rest.is_empty() {
                return usage_error(
                    "Please specify a plugin name or use --all to disable all plugins",
                );
            }
            return self.set(require_one(rest)?, false);
        }
        if !rest.is_empty() {
            return usage_error("Cannot use --all with a specific plugin");
        }
        if self.flags.scope.is_some() {
            return usage_error("Cannot use --scope with --all");
        }
        self.disable_all()
    }

    /// The part of `runPluginsDisableCommand` for `--all`.
    fn disable_all(&self) -> Outcome {
        /// A plugin that was on, and what switching it off did or its error text.
        type Entry = (PluginMetadata, Result<SetZCodePluginEnabledResult, String>);
        let base = base_options(self.deps);
        let mut entries: Vec<Entry> = Vec::new();
        for plugin in self.port.list(&base)?.plugins {
            if plugin.enabled {
                let result = self.port.set_enabled(&plugin.id, false, None, &base);
                entries.push((plugin, result.map_err(|error| error.message)));
            }
        }
        // The user's file was written; a layer above it may still switch a plugin on.
        let mut still_enabled = self.port.list(&base)?.plugins;
        still_enabled.retain(|plugin| plugin.enabled);
        let still_enabled = |id: &str| still_enabled.iter().any(|plugin| plugin.id == id);
        // An empty error text counts as none, as in the original.
        let error_of = |entry: &Entry| entry.1.clone().err().filter(|error| !error.is_empty());
        let has_failed = |entry: &Entry| error_of(entry).is_some() || still_enabled(&entry.0.id);
        let status = i32::from(entries.iter().any(has_failed));
        if self.options.json {
            self.write(&format_json(&collect(&entries, |entry| {
                let (plugin, result) = entry;
                let result = result.as_ref().ok();
                let enabled = result.map_or(plugin.enabled, |result| result.enabled);
                let after = result.map_or(plugin, |result| &result.plugin);
                json_object([
                    ("enabled", Some(json!(enabled))),
                    ("effectiveEnabled", Some(json!(still_enabled(&plugin.id)))),
                    ("path", Some(json!(result.map(|result| &result.path)))),
                    ("plugin", Some(format_plugin_json(after, &[]))),
                    ("error", error_of(entry).map(Value::from)),
                ])
            })));
            return Ok(status);
        }
        if entries.is_empty() {
            self.write("No enabled plugins.\n");
            return Ok(0);
        }
        for entry in entries.iter().filter(|entry| !has_failed(entry)) {
            if let Ok(result) = &entry.1 {
                self.write(&format_human_plugin_set(result));
            }
        }
        for entry in entries.iter().filter(|entry| has_failed(entry)) {
            let id = &entry.0.id;
            self.write_error(&match error_of(entry) {
                Some(error) => format!("Failed to disable plugin {id}: {error}\n"),
                None => format!(
                    "Warning: plugin {id} is still enabled by a higher-priority config layer (project/workspace); disable it there with --scope project.\n"
                ),
            });
        }
        Ok(status)
    }

    /// `runPluginsUninstallCommand`.
    fn uninstall(&self, identifier: &str) -> Outcome {
        self.scope()?;
        let target = resolve_loaded_plugin_id(self.deps, self.port, identifier)?;
        // Uninstalling cannot be undone: a terminal is asked, anything else needs `--force`.
        if !self.options.force {
            let is_tty = {
                let stdin = self.ctx.stdin.lock();
                stdin
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .is_tty()
            };
            if !is_tty {
                self.write_error(&format!(
                    "Refusing to uninstall {target} without confirmation. Re-run with --force in a non-interactive shell.\n"
                ));
                return Ok(1);
            }
            if !confirm_uninstall(self.ctx, &target) {
                self.write(&format!("Aborted. {target} was not uninstalled.\n"));
                return Ok(0);
            }
        }
        let keep_data = self.flags.keep_data;
        let removed = self
            .port
            .uninstall(&target, keep_data, &base_options(self.deps))?;
        let removed = removed.as_ref();
        self.write(&if self.options.json {
            let id = removed.map_or(&target, |removed| &removed.id);
            format_json(&json_object([
                ("pluginId", Some(json!(id))),
                ("removed", Some(json!(removed.is_some()))),
                ("keptData", keep_data.then_some(Value::Bool(true))),
                ("plugin", removed.map(format_installed_plugin_json)),
            ]))
        } else {
            format_human_plugin_uninstall(removed, &target)
        });
        Ok(i32::from(removed.is_none()))
    }

    /// `runPluginsValidateCommand`.
    fn validate(&self, path: &str) -> Outcome {
        let diagnostics = self.port.validate(path, &base_options(self.deps))?;
        let failed = has_errors(&diagnostics);
        if self.options.json {
            self.write(&format_json(&json!({
                "path": path,
                "ok": !failed,
                "diagnostics": collect(&diagnostics, format_diagnostic_json),
            })));
            return Ok(i32::from(failed));
        }
        if failed {
            self.write_error(&format!(
                "Plugin manifest is invalid: {path}\n{}",
                format_diagnostic_lines(&diagnostics)
            ));
            return Ok(1);
        }
        self.write(&format!("Plugin manifest is valid: {path}\n"));
        write_warnings(self.ctx, &diagnostics);
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde::de::DeserializeOwned;
    use zc_adapters::plugins::source_errors::PluginError;
    use zc_bootstrap::plugins::{
        ResolveZCodePluginsOptions, ZCodeInstalledPluginData, ZCodeMarketplaceSummaryData,
        ZCodeMarketplaceUpdateData, ZCodePluginUpdateData, ZCodePluginsOverviewData,
    };
    use zc_contracts::plugins::index::PluginLoadOutcome;

    use super::*;
    use crate::cli_types::tests::recording_context;

    type Options = ResolveZCodePluginsOptions;

    /// The bootstrap functions of one recorded row: its answers, and the calls they got.
    struct Recorded {
        answers: Value,
        calls: RefCell<Vec<Value>>,
    }

    impl Recorded {
        /// The answer to the next call of `function`, the last one again when there is no further.
        fn answer<T: DeserializeOwned>(
            &self,
            function: &str,
            input: Value,
            options: &Options,
        ) -> Result<T, PluginError> {
            let mut calls = self.calls.borrow_mut();
            let earlier = calls.iter().filter(|call| call[0] == function).count();
            let mut call = json!({ "workingDirectory": options.working_directory });
            if options.skip_user_config {
                call["skipUserConfig"] = json!(true);
            }
            if let Some(path) = &options.user_config_path {
                call["userConfigPath"] = json!(path);
            }
            for (key, value) in input.as_object().expect("an input") {
                call[key] = value.clone();
            }
            calls.push(json!([function, call]));
            let answers = self.answers[function].as_array().expect("answers");
            let answer = &answers[earlier.min(answers.len() - 1)];
            for thrown in ["error", "text"] {
                if let Some(text) = answer.get(thrown) {
                    return Err(PluginError::new(text.as_str().expect("a text")));
                }
            }
            Ok(serde_json::from_value(answer.clone()).expect("an answer"))
        }
    }

    fn scope_name(scope: PluginSettingScope) -> &'static str {
        match scope {
            PluginSettingScope::User => "user",
            PluginSettingScope::Workspace => "workspace",
        }
    }

    impl PluginsPort for Recorded {
        fn add_marketplace(
            &self,
            source: &str,
            sparse_paths: &[String],
            options: &Options,
        ) -> Result<ZCodeMarketplaceSummaryData, PluginError> {
            let mut input = json!({ "source": source });
            if !sparse_paths.is_empty() {
                input["sparsePaths"] = json!(sparse_paths);
            }
            self.answer("addMarketplace", input, options)
        }

        fn overview(&self, options: &Options) -> Result<ZCodePluginsOverviewData, PluginError> {
            self.answer("getPluginsOverview", json!({}), options)
        }

        fn install(
            &self,
            marketplace: &str,
            plugin_name: &str,
            scope: PluginSettingScope,
            options: &Options,
        ) -> Result<ZCodePluginInstallData, PluginError> {
            let input = json!({
                "marketplace": marketplace,
                "pluginName": plugin_name,
                "scope": scope_name(scope),
            });
            self.answer("installPlugin", input, options)
        }

        fn list(&self, options: &Options) -> Result<PluginLoadOutcome, PluginError> {
            let answer: Value = self.answer("listPlugins", json!({}), options)?;
            Ok(PluginLoadOutcome {
                command_roots: Vec::new(),
                diagnostics: serde_json::from_value(answer["diagnostics"].clone()).expect("a list"),
                hooks: Default::default(),
                mcp_servers: Default::default(),
                plugin_listings_by_id: None,
                plugins: serde_json::from_value(answer["plugins"].clone()).expect("plugins"),
                skill_roots: Vec::new(),
            })
        }

        fn remove_marketplace(
            &self,
            marketplace: &str,
            options: &Options,
        ) -> Result<(), PluginError> {
            let input = json!({ "marketplace": marketplace });
            self.answer::<Value>("removeMarketplace", input, options)
                .map(|_| ())
        }

        fn set_enabled(
            &self,
            plugin: &str,
            enabled: bool,
            scope: Option<PluginSettingScope>,
            options: &Options,
        ) -> Result<SetZCodePluginEnabledResult, PluginError> {
            let mut input = json!({ "enabled": enabled, "plugin": plugin });
            if let Some(scope) = scope {
                input["scope"] = json!(scope_name(scope));
            }
            self.answer("setPluginEnabled", input, options)
        }

        fn uninstall(
            &self,
            plugin_id: &str,
            keep_data: bool,
            options: &Options,
        ) -> Result<Option<ZCodeInstalledPluginData>, PluginError> {
            let mut input = json!({ "pluginId": plugin_id });
            if keep_data {
                input["keepData"] = json!(true);
            }
            self.answer("uninstallPlugin", input, options)
        }

        fn update_marketplace(
            &self,
            marketplace: Option<&str>,
            options: &Options,
        ) -> Result<ZCodeMarketplaceUpdateData, PluginError> {
            let mut input = json!({});
            if let Some(marketplace) = marketplace {
                input["marketplace"] = json!(marketplace);
            }
            self.answer("updateMarketplace", input, options)
        }

        fn update(
            &self,
            plugin_id: &str,
            options: &Options,
        ) -> Result<ZCodePluginUpdateData, PluginError> {
            self.answer("updatePlugin", json!({ "pluginId": plugin_id }), options)
        }

        fn validate(
            &self,
            path: &str,
            options: &Options,
        ) -> Result<Vec<PluginDiagnostic>, PluginError> {
            self.answer("validatePluginPath", json!({ "path": path }), options)
        }
    }

    /// The rows of the record: those that ended, or those that never came back.
    fn rows(pending: bool) -> Vec<Value> {
        include_str!("../../../lanes/t23/plugins_command_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row"))
            .filter(|row: &Value| (row["exit"] == "pending") == pending)
            .collect()
    }

    /// Runs the command line of a row: `[exit, stdout, stderr, calls]`.
    fn run(row: &Value) -> Value {
        let recorded = Recorded {
            answers: row["answers"].clone(),
            calls: RefCell::default(),
        };
        let args: Vec<String> = serde_json::from_value(row["args"].clone()).expect("args");
        let (ctx, written) = recording_context(args.clone(), row["stdin"].as_str());
        let options = GlobalOptions {
            force: row["options"]["force"] == true,
            json: row["options"]["json"] == true,
            verbose: row["options"]["verbose"] == true,
            ..GlobalOptions::default()
        };
        let given = &row["flags"];
        let flags = PluginsCommandFlags {
            all: given["all"] == true,
            available: given["available"] == true,
            keep_data: given["keepData"] == true,
            scope: given["scope"].as_str().map(str::to_string),
            sparse: serde_json::from_value(given["sparse"].clone()).unwrap_or_default(),
        };
        let deps = RunDependencies {
            cwd: Some("/w/project".to_string()),
            user_config_path: row["deps"]["userConfigPath"].as_str().map(str::to_string),
            skip_user_config: row["deps"]["skipUserConfig"] == true,
            ..RunDependencies::default()
        };
        let exit = run_plugins_command_with(&ctx, &options, &deps, &args, &flags, &recorded);
        let [stdout, stderr] = written();
        json!([exit, stdout, stderr, recorded.calls.into_inner()])
    }

    #[test]
    fn the_recorded_command_lines_answer_as_the_original() {
        let rows = rows(false);
        assert_eq!(rows.len(), 189);
        for row in rows {
            // The port has no stack.
            let stderr = row["stderr"].as_str().expect("a text");
            let stderr = stderr.replace("Error: it broke\nSTACK\n", "");
            let expected = json!([row["exit"], row["stdout"], stderr, row["calls"]]);
            assert_eq!(run(&row), expected, "{}", row["case"]);
        }
    }

    /// R-T23-23: the original never comes back from these two rows.
    #[test]
    fn an_input_that_ends_before_a_whole_line_confirms_nothing_unlike_the_original() {
        let rows = rows(true);
        assert_eq!(rows.len(), 2);
        for row in rows {
            let asked = row["stdout"].as_str().expect("the question");
            let stdout = format!("{asked}Aborted. a@m was not uninstalled.\n");
            assert_eq!(run(&row), json!([0, stdout, "", []]), "{}", row["case"]);
        }
    }
}
