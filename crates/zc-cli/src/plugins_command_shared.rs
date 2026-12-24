//! Port of `apps/zcode-cli/packages/cli/src/plugins-command-shared.ts` (143 lines): what the
//! commands of `plugins` share.
//!
//! RECORDED DEVIATION (R-T23-23): when the terminal's input ends before a whole line, the question
//! of `plugins uninstall` never gets an answer in the original (it does not come back). Here an
//! ended input confirms nothing, also after a part of a line: the command says that it aborted and
//! ends with status 0.
//!
//! Differences from the TypeScript:
//! - The ten functions of the bootstrap package (`BOOTSTRAP_EXPORTS`, `resolveDep`) are the
//!   [`PluginsPort`]; [`BootstrapPlugins`] has the real ones.
//! - `PluginsUsageError` and every other error are the two variants of [`PluginsCommandError`].
//! - The terminal itself edits the answered line; Node's readline does that on its own when the
//!   standard output is a terminal, and draws the question again then.
//! - The commands get no logger and no project configuration path (`RunDependencies` has neither;
//!   the original's entry gives none).
//! - `error.stack` of `--verbose` has no counterpart: `reportPluginsError` is `report_error` of
//!   cli_types.rs.

use std::io::{ErrorKind, Read};

use zc_adapters::plugins::source_errors::PluginError;
use zc_bootstrap::plugins::{
    AddZCodeMarketplaceInput, InstallZCodeMarketplacePluginInput, PluginSettingScope,
    ResolveZCodePluginsOptions, SetZCodePluginEnabledResult, UninstallZCodeMarketplacePluginInput,
    ZCodeInstalledPluginData, ZCodeMarketplaceSummaryData, ZCodeMarketplaceUpdateData,
    ZCodePluginInstallData, ZCodePluginUpdateData, ZCodePluginsHost, ZCodePluginsOverviewData,
    add_zcode_plugin_marketplace, get_zcode_plugins_overview, install_zcode_marketplace_plugin,
    list_zcode_plugins, remove_zcode_plugin_marketplace, set_zcode_plugin_enabled,
    uninstall_zcode_marketplace_plugin, update_zcode_marketplace_plugin,
    update_zcode_plugin_marketplace, validate_zcode_plugin_path,
};
use zc_contracts::plugins::index::{PluginDiagnostic, PluginDiagnosticSeverity, PluginLoadOutcome};
use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;

use crate::cli_types::{CliContext, RunDependencies};

type Options = ResolveZCodePluginsOptions;

/// `BOOTSTRAP_EXPORTS`: the functions of the bootstrap package the commands call.
pub trait PluginsPort {
    /// `addZCodePluginMarketplace`.
    fn add_marketplace(
        &self,
        source: &str,
        sparse_paths: &[String],
        options: &Options,
    ) -> Result<ZCodeMarketplaceSummaryData, PluginError>;
    /// `getZCodePluginsOverview`.
    fn overview(&self, options: &Options) -> Result<ZCodePluginsOverviewData, PluginError>;
    /// `installZCodeMarketplacePlugin`. The original hands a scope over and never reads it.
    fn install(
        &self,
        marketplace: &str,
        plugin_name: &str,
        scope: PluginSettingScope,
        options: &Options,
    ) -> Result<ZCodePluginInstallData, PluginError>;
    /// `listZCodePlugins`.
    fn list(&self, options: &Options) -> Result<PluginLoadOutcome, PluginError>;
    /// `removeZCodePluginMarketplace`.
    fn remove_marketplace(&self, marketplace: &str, options: &Options) -> Result<(), PluginError>;
    /// `setZCodePluginEnabled`.
    fn set_enabled(
        &self,
        plugin: &str,
        enabled: bool,
        scope: Option<PluginSettingScope>,
        options: &Options,
    ) -> Result<SetZCodePluginEnabledResult, PluginError>;
    /// `uninstallZCodeMarketplacePlugin`.
    fn uninstall(
        &self,
        plugin_id: &str,
        keep_data: bool,
        options: &Options,
    ) -> Result<Option<ZCodeInstalledPluginData>, PluginError>;
    /// `updateZCodePluginMarketplace`.
    fn update_marketplace(
        &self,
        marketplace: Option<&str>,
        options: &Options,
    ) -> Result<ZCodeMarketplaceUpdateData, PluginError>;
    /// `updateZCodeMarketplacePlugin`.
    fn update(
        &self,
        plugin_id: &str,
        options: &Options,
    ) -> Result<ZCodePluginUpdateData, PluginError>;
    /// `validateZCodePluginPath`.
    fn validate(&self, path: &str, options: &Options)
    -> Result<Vec<PluginDiagnostic>, PluginError>;
}

/// The functions of the bootstrap package.
pub struct BootstrapPlugins(pub ZCodePluginsHost);

impl PluginsPort for BootstrapPlugins {
    fn add_marketplace(
        &self,
        source: &str,
        sparse_paths: &[String],
        options: &Options,
    ) -> Result<ZCodeMarketplaceSummaryData, PluginError> {
        let input = AddZCodeMarketplaceInput {
            source,
            sparse_paths,
            ..AddZCodeMarketplaceInput::default()
        };
        add_zcode_plugin_marketplace(&input, options, &self.0, &CancelToken::new())
    }

    fn overview(&self, options: &Options) -> Result<ZCodePluginsOverviewData, PluginError> {
        get_zcode_plugins_overview(options, &self.0)
    }

    fn install(
        &self,
        marketplace: &str,
        plugin_name: &str,
        _scope: PluginSettingScope,
        options: &Options,
    ) -> Result<ZCodePluginInstallData, PluginError> {
        let input = InstallZCodeMarketplacePluginInput {
            marketplace,
            plugin_name,
            ..InstallZCodeMarketplacePluginInput::default()
        };
        install_zcode_marketplace_plugin(&input, options, &self.0, &CancelToken::new())
    }

    fn list(&self, options: &Options) -> Result<PluginLoadOutcome, PluginError> {
        list_zcode_plugins(options, &self.0)
    }

    fn remove_marketplace(&self, marketplace: &str, options: &Options) -> Result<(), PluginError> {
        remove_zcode_plugin_marketplace(marketplace, options, &self.0)
    }

    fn set_enabled(
        &self,
        plugin: &str,
        enabled: bool,
        scope: Option<PluginSettingScope>,
        options: &Options,
    ) -> Result<SetZCodePluginEnabledResult, PluginError> {
        set_zcode_plugin_enabled(plugin, enabled, scope.unwrap_or_default(), options, &self.0)
    }

    fn uninstall(
        &self,
        plugin_id: &str,
        keep_data: bool,
        options: &Options,
    ) -> Result<Option<ZCodeInstalledPluginData>, PluginError> {
        let input = UninstallZCodeMarketplacePluginInput {
            plugin_id: Some(plugin_id),
            keep_data,
            ..UninstallZCodeMarketplacePluginInput::default()
        };
        uninstall_zcode_marketplace_plugin(&input, options, &self.0)
    }

    fn update_marketplace(
        &self,
        marketplace: Option<&str>,
        options: &Options,
    ) -> Result<ZCodeMarketplaceUpdateData, PluginError> {
        update_zcode_plugin_marketplace(marketplace, options, &self.0, &CancelToken::new())
    }

    fn update(
        &self,
        plugin_id: &str,
        options: &Options,
    ) -> Result<ZCodePluginUpdateData, PluginError> {
        update_zcode_marketplace_plugin(plugin_id, options, &self.0, &CancelToken::new())
    }

    fn validate(
        &self,
        path: &str,
        options: &Options,
    ) -> Result<Vec<PluginDiagnostic>, PluginError> {
        Ok(validate_zcode_plugin_path(
            path,
            options,
            &self.0,
            &CancelToken::new(),
        ))
    }
}

/// `PluginsCommandFlags`: the options only `plugins` has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginsCommandFlags {
    /// `--all`.
    pub all: bool,
    /// `--available`.
    pub available: bool,
    /// `--keep-data`.
    pub keep_data: bool,
    /// `--scope`.
    pub scope: Option<String>,
    /// `--sparse`, each one.
    pub sparse: Vec<String>,
}

/// Why a command did not run to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginsCommandError {
    /// `PluginsUsageError`: the text (it may be empty), then the usage.
    Usage(String),
    /// Any other error.
    Failed(String),
}

impl From<PluginError> for PluginsCommandError {
    fn from(error: PluginError) -> PluginsCommandError {
        PluginsCommandError::Failed(error.message)
    }
}

/// `new PluginsUsageError(message)`.
pub(crate) fn usage_error<T>(message: impl Into<String>) -> Result<T, PluginsCommandError> {
    Err(PluginsCommandError::Usage(message.into()))
}

pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `requireOne(rest)`: the only argument, trimmed.
pub fn require_one(rest: &[String]) -> Result<&str, PluginsCommandError> {
    match rest {
        [value] if !js_trim(value).is_empty() => Ok(js_trim(value)),
        _ => usage_error(""),
    }
}

/// `baseOptions(deps)`.
pub fn base_options(deps: &RunDependencies) -> ResolveZCodePluginsOptions {
    ResolveZCodePluginsOptions {
        env: Some(deps.env.clone()),
        skip_user_config: deps.skip_user_config,
        user_config_path: deps.user_config_path.clone(),
        working_directory: Some(deps.working_directory()),
        ..ResolveZCodePluginsOptions::default()
    }
}

/// `resolveScope(value)`.
pub fn resolve_scope(
    value: Option<&str>,
) -> Result<Option<PluginSettingScope>, PluginsCommandError> {
    match value {
        None => Ok(None),
        Some("user") => Ok(Some(PluginSettingScope::User)),
        Some("project") => Ok(Some(PluginSettingScope::Workspace)),
        Some("local") => usage_error("Scope 'local' is not supported by zcode. Use: user, project"),
        Some(value) => usage_error(format!("Invalid scope '{value}'. Use: user, project")),
    }
}

/// `splitPluginIdentifier(value)`: the name, and the marketplace after the last `@` when both have
/// a text.
pub fn split_plugin_identifier(value: &str) -> (&str, Option<&str>) {
    match value.rsplit_once('@') {
        Some((name, marketplace)) if !name.is_empty() && !marketplace.is_empty() => {
            (name, Some(marketplace))
        }
        _ => (value, None),
    }
}

/// `hasErrors(diagnostics)`.
pub fn has_errors(diagnostics: &[PluginDiagnostic]) -> bool {
    let mut diagnostics = diagnostics.iter();
    diagnostics.any(|diagnostic| diagnostic.severity == PluginDiagnosticSeverity::Error)
}

/// `resolveLoadedPluginId(deps, identifier)`: a bare name must be that of exactly one loaded
/// plugin.
pub fn resolve_loaded_plugin_id(
    deps: &RunDependencies,
    port: &dyn PluginsPort,
    identifier: &str,
) -> Result<String, PluginsCommandError> {
    if split_plugin_identifier(identifier).1.is_some() {
        return Ok(identifier.to_string());
    }
    let mut ids: Vec<String> = port
        .list(&base_options(deps))?
        .plugins
        .into_iter()
        .filter(|plugin| plugin.name == identifier)
        .map(|plugin| plugin.id)
        .collect();
    match ids.len() {
        0 => Err(PluginsCommandError::Failed(format!(
            "Plugin not found: {identifier}"
        ))),
        1 => Ok(ids.remove(0)),
        _ => Err(ambiguous_plugin_error(&ids)),
    }
}

/// `ambiguousPluginError(ids)`.
pub fn ambiguous_plugin_error(ids: &[String]) -> PluginsCommandError {
    PluginsCommandError::Failed(format!(
        "Plugin name is ambiguous, use <plugin>@<marketplace>: {}",
        ids.join(", ")
    ))
}

/// `confirmUninstall(ctx, pluginId)`: asks on the standard output and reads one line.
pub fn confirm_uninstall(ctx: &CliContext, plugin_id: &str) -> bool {
    (ctx.stdout)(&format!("Uninstall {plugin_id}? [y/N] "));
    let mut stdin = ctx
        .stdin
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    read_line(&mut **stdin).is_some_and(|line| {
        let answer = js_trim(&line);
        answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
    })
}

/// One line without its end, as Node's readline ends lines; none when the input ends before.
fn read_line(input: &mut (impl Read + ?Sized)) -> Option<String> {
    const ENDS: [&str; 4] = ["\n", "\r", "\u{2028}", "\u{2029}"];
    let mut line = Vec::new();
    let mut byte = [0];
    loop {
        match input.read(&mut byte) {
            Ok(0) => return None,
            Ok(_) => line.push(byte[0]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
        if let Some(end) = ENDS.iter().find(|end| line.ends_with(end.as_bytes())) {
            line.truncate(line.len() - end.len());
            return Some(String::from_utf8_lossy(&line).into_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_types::tests::recording_context;

    /// The rows `uninstall-asked ...` of plugins_command_probe.out that got an answer.
    #[test]
    fn only_a_whole_line_with_yes_confirms() {
        for (terminal, confirmed) in [
            ("y\n", true),
            ("YES\r\n", true),
            (" yEs \n", true),
            ("\u{feff}y \n", true),
            ("n\ny\n", false),
            ("\n", false),
            ("yep\n", false),
        ] {
            let (ctx, written) = recording_context(Vec::new(), Some(terminal));
            assert_eq!(confirm_uninstall(&ctx, "a@m"), confirmed, "{terminal:?}");
            assert_eq!(written(), ["Uninstall a@m? [y/N] ", ""]);
        }
    }

    /// The rows `install-name ...`.
    #[test]
    fn an_identifier_is_split_at_its_last_at_sign() {
        for (value, expected) in [
            ("c", ("c", None)),
            ("@m", ("@m", None)),
            ("a@", ("a@", None)),
            ("a@b@m", ("a@b", Some("m"))),
        ] {
            assert_eq!(split_plugin_identifier(value), expected);
        }
    }

    /// The rows `usage install ...` and `scope ...`.
    #[test]
    fn arguments_and_scopes_are_checked() {
        let args = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        assert_eq!(require_one(&args(&[" a@m "])), Ok("a@m"));
        for wrong in [&[][..], &[""], &[" \u{feff}"], &["a", "b"]] {
            assert_eq!(require_one(&args(wrong)), usage_error(""), "{wrong:?}");
        }
        assert_eq!(resolve_scope(None), Ok(None));
        assert_eq!(
            resolve_scope(Some("project")),
            Ok(Some(PluginSettingScope::Workspace))
        );
        assert_eq!(
            resolve_scope(Some("")),
            usage_error("Invalid scope ''. Use: user, project")
        );
    }
}
