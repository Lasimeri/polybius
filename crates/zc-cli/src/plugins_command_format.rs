//! Port of `apps/zcode-cli/packages/cli/src/plugins-command-format.ts` (196 lines): the texts and
//! the JSON forms of the `plugins` commands.

use serde::Serialize;
use serde_json::{Value, json};
use zc_adapters::plugins::marketplace::MarketplaceSource;
use zc_bootstrap::plugins::{
    SetZCodePluginEnabledResult, ZCodeAvailablePluginData, ZCodeInstalledPluginData,
    ZCodeMarketplaceSummaryData,
};
use zc_contracts::plugins::index::{
    PluginDiagnostic, PluginDiagnosticSeverity, PluginHookDetail, PluginLoadOutcome, PluginMetadata,
};
use zc_core::output::format_json;
use zc_json::number::to_js_string;
use zc_shared_types::index::GlobalOptions;

use crate::cli_types::{CliContext, filled, json_object};

/// `writeWarnings(ctx, diagnostics)`.
pub fn write_warnings(ctx: &CliContext, diagnostics: &[PluginDiagnostic]) {
    let warnings: Vec<PluginDiagnostic> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity != PluginDiagnosticSeverity::Error)
        .cloned()
        .collect();
    if !warnings.is_empty() {
        (ctx.stderr)(&format_diagnostic_lines(&warnings));
    }
}

/// `formatDiagnosticLines(diagnostics)`.
pub fn format_diagnostic_lines(diagnostics: &[PluginDiagnostic]) -> String {
    let lines = diagnostics.iter().map(format_diagnostic_line);
    lines.map(|line| format!("{line}\n")).collect()
}

/// The text a value of a closed set of texts has.
fn name_of(value: impl Serialize) -> String {
    js_string(&json!(value))
}

/// `String(value)` for a JSON value.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value
            .as_f64()
            .map_or_else(|| value.to_string(), to_js_string),
        Value::String(value) => value.clone(),
        Value::Array(values) => {
            let texts = values.iter().map(|value| match value {
                Value::Null => String::new(),
                value => js_string(value),
            });
            texts.collect::<Vec<_>>().join(",")
        }
        Value::Object(_) => "[object Object]".to_string(),
    }
}

fn format_diagnostic_line(diagnostic: &PluginDiagnostic) -> String {
    let location = filled(&diagnostic.path).map(|path| format!(" ({path})"));
    let plugin = filled(&diagnostic.plugin_id).map(|id| format!(" {id}"));
    format!(
        "- [{}]{} {}: {}{}",
        name_of(diagnostic.severity),
        plugin.unwrap_or_default(),
        name_of(diagnostic.code),
        diagnostic.message,
        location.unwrap_or_default()
    )
}

/// `formatHumanPluginList(outcome, options)`.
pub fn format_human_plugin_list(outcome: &PluginLoadOutcome, options: &GlobalOptions) -> String {
    if outcome.plugins.is_empty() {
        return "No plugins found.\n".to_string();
    }
    let mut lines = vec![format!("Plugins ({})", outcome.plugins.len())];
    for plugin in &outcome.plugins {
        let mcp = match plugin.mcp_server_names.as_slice() {
            [] => "none".to_string(),
            names => names.join(", "),
        };
        lines.push(format!("- {} [{}]", plugin.id, state_of(plugin.enabled)));
        lines.push(format!(
            "  {}/{}: {}",
            name_of(plugin.source),
            plugin.marketplace,
            plugin.root_path
        ));
        lines.push(format!(
            "  skills: {}, commands: {}, hooks: {}, mcp: {mcp}",
            plugin.skill_count,
            plugin.command_root_count,
            plugin.hook_details.len()
        ));
    }
    if options.verbose && !outcome.diagnostics.is_empty() {
        lines.push(String::new());
        lines.push(format!("Diagnostics ({})", outcome.diagnostics.len()));
        lines.extend(outcome.diagnostics.iter().map(format_diagnostic_line));
    }
    format!("{}\n", lines.join("\n"))
}

/// `enabled ? "enabled" : "disabled"`.
pub(crate) fn state_of(enabled: bool) -> &'static str {
    if enabled { "enabled" } else { "disabled" }
}

/// `formatHumanAvailableList(plugins)`.
pub fn format_human_available_list(plugins: &[ZCodeAvailablePluginData]) -> String {
    if plugins.is_empty() {
        return "No plugins available from configured marketplaces.\n".to_string();
    }
    let mut lines = vec![format!("Available plugins ({})", plugins.len())];
    for plugin in plugins {
        let version = filled(&plugin.version).map(|version| format!(" {version}"));
        let state = if plugin.installed {
            "installed"
        } else {
            "not installed"
        };
        lines.push(format!(
            "- {}{} [{state}]",
            plugin.id,
            version.unwrap_or_default()
        ));
        lines.extend(filled(&plugin.description).map(|description| format!("  {description}")));
    }
    format!("{}\n", lines.join("\n"))
}

/// `formatHumanMarketplaceList(marketplaces)`.
pub fn format_human_marketplace_list(marketplaces: &[ZCodeMarketplaceSummaryData]) -> String {
    if marketplaces.is_empty() {
        return "No marketplaces configured.\n".to_string();
    }
    let mut lines = vec![format!("Marketplaces ({})", marketplaces.len())];
    for marketplace in marketplaces {
        let official = if marketplace.is_official {
            " [official]"
        } else {
            ""
        };
        lines.push(format!(
            "- {}{official}: {} plugins",
            marketplace.id,
            plugin_count(marketplace)
        ));
        lines.push(format!(
            "  source: {}",
            format_marketplace_source(&marketplace.source)
        ));
        if let Some(failure) = &marketplace.refresh_failure {
            lines.push(format!(
                "  last refresh failed: {}",
                js_string(&failure.message)
            ));
        }
    }
    format!("{}\n", lines.join("\n"))
}

/// The number of plugins of a marketplace as a text.
pub(crate) fn plugin_count(marketplace: &ZCodeMarketplaceSummaryData) -> String {
    js_string(&marketplace.plugin_count)
}

fn format_marketplace_source(source: &MarketplaceSource) -> String {
    let text = |key: &str| source.get(key).and_then(Value::as_str);
    let kind = text("source").unwrap_or("unknown");
    // The first member that is a text counts, also when it is empty.
    match ["url", "repo", "path", "package"]
        .into_iter()
        .find_map(text)
    {
        None | Some("") => kind.to_string(),
        Some(locator) => format!("{kind} {locator}"),
    }
}

/// `formatHumanPluginSet(result)`.
pub fn format_human_plugin_set(result: &SetZCodePluginEnabledResult) -> String {
    let verb = if result.enabled {
        "Enabled"
    } else {
        "Disabled"
    };
    format!("{verb} plugin {} in {}\n", result.plugin.id, result.path)
}

/// `formatHumanPluginUninstall(removed, target)`.
pub fn format_human_plugin_uninstall(
    removed: Option<&ZCodeInstalledPluginData>,
    target: &str,
) -> String {
    match removed {
        None => format!("Plugin not installed: {target}\n"),
        Some(removed) => format!("Uninstalled plugin {}\n", removed.id),
    }
}

/// `formatPluginSetJson(result)`.
pub fn format_plugin_set_json(result: &SetZCodePluginEnabledResult) -> String {
    format_json(&json!({
        "enabled": result.enabled,
        "path": result.path,
        "plugin": format_plugin_json(&result.plugin, &[]),
    }))
}

/// `formatPluginJson(plugin, diagnostics)`: with the diagnostics that name the plugin.
pub fn format_plugin_json(plugin: &PluginMetadata, diagnostics: &[PluginDiagnostic]) -> Value {
    let own = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.plugin_id.as_ref() == Some(&plugin.id));
    let hooks = plugin.hook_details.iter().map(format_hook_detail_json);
    json_object([
        ("commandRootCount", Some(json!(plugin.command_root_count))),
        ("dataPath", Some(json!(plugin.data_path))),
        ("enabled", Some(json!(plugin.enabled))),
        ("id", Some(json!(plugin.id))),
        ("manifestPath", Some(json!(plugin.manifest_path))),
        ("marketplace", Some(json!(plugin.marketplace))),
        (
            "declaredMcpServerNames",
            Some(json!(plugin.declared_mcp_server_names)),
        ),
        ("mcpServerNames", Some(json!(plugin.mcp_server_names))),
        ("hookDetails", Some(hooks.collect())),
        ("name", Some(json!(plugin.name))),
        ("rootPath", Some(json!(plugin.root_path))),
        ("skillCount", Some(json!(plugin.skill_count))),
        ("skillRootCount", Some(json!(plugin.skill_root_count))),
        ("source", Some(json!(plugin.source))),
        (
            "diagnostics",
            Some(own.map(format_diagnostic_json).collect()),
        ),
        ("description", filled(&plugin.description).map(Value::from)),
        ("version", filled(&plugin.version).map(Value::from)),
    ])
}

/// `formatAvailablePluginJson(plugin)`.
pub fn format_available_plugin_json(plugin: &ZCodeAvailablePluginData) -> Value {
    json_object([
        ("id", Some(json!(plugin.id))),
        ("installed", Some(json!(plugin.installed))),
        ("marketplace", Some(json!(plugin.marketplace))),
        ("name", Some(json!(plugin.name))),
        (
            "componentTypes",
            plugin.component_types.as_ref().map(|types| json!(types)),
        ),
        ("description", filled(&plugin.description).map(Value::from)),
        ("version", filled(&plugin.version).map(Value::from)),
    ])
}

/// `formatInstalledPluginJson(plugin)`.
pub fn format_installed_plugin_json(plugin: &ZCodeInstalledPluginData) -> Value {
    json_object([
        ("enabled", Some(json!(plugin.enabled))),
        ("id", Some(json!(plugin.id))),
        ("marketplace", Some(json!(plugin.marketplace))),
        ("name", Some(json!(plugin.name))),
        ("scope", plugin.scope.as_ref().map(|scope| json!(scope))),
        (
            "componentTypes",
            plugin.component_types.as_ref().map(|types| json!(types)),
        ),
        ("description", filled(&plugin.description).map(Value::from)),
        ("installPath", filled(&plugin.install_path).map(Value::from)),
        ("installedAt", filled(&plugin.installed_at).map(Value::from)),
        ("version", filled(&plugin.version).map(Value::from)),
    ])
}

/// `formatMarketplaceJson(marketplace)`.
pub fn format_marketplace_json(marketplace: &ZCodeMarketplaceSummaryData) -> Value {
    json_object([
        ("id", Some(json!(marketplace.id))),
        ("isOfficial", Some(json!(marketplace.is_official))),
        ("name", Some(json!(marketplace.name))),
        ("pluginCount", Some(marketplace.plugin_count.clone())),
        ("source", Some(json!(marketplace.source))),
        (
            "description",
            filled(&marketplace.description).map(Value::from),
        ),
        (
            "lastUpdated",
            filled(&marketplace.last_updated).map(Value::from),
        ),
        (
            "refreshFailure",
            marketplace
                .refresh_failure
                .as_ref()
                .map(|failure| json!(failure)),
        ),
    ])
}

fn format_hook_detail_json(hook: &PluginHookDetail) -> Value {
    // The contract's own form leaves the absent members out; only the order is this one's.
    let form = json!(hook);
    json_object(
        [
            "command",
            "event",
            "runnable",
            "sourcePath",
            "type",
            "args",
            "async",
            "matcher",
            "shell",
            "statusMessage",
            "timeout",
            "timeoutMs",
        ]
        .map(|key| (key, form.get(key).cloned())),
    )
}

/// `formatDiagnosticJson(diagnostic)`.
pub fn format_diagnostic_json(diagnostic: &PluginDiagnostic) -> Value {
    json_object([
        ("code", Some(json!(diagnostic.code))),
        ("message", Some(json!(diagnostic.message))),
        ("severity", Some(json!(diagnostic.severity))),
        ("path", filled(&diagnostic.path).map(Value::from)),
        ("pluginId", filled(&diagnostic.plugin_id).map(Value::from)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sources of the row `marketplace-list` of plugins_command_probe.out.
    #[test]
    fn a_source_is_its_kind_and_its_first_text() {
        for (source, expected) in [
            (json!({ "source": "github", "repo": "o/r" }), "github o/r"),
            (
                json!({ "source": "npm", "package": "pkg", "version": "1" }),
                "npm pkg",
            ),
            (
                json!({ "source": "git", "repo": "", "path": "/x", "url": "git@h:r" }),
                "git git@h:r",
            ),
            (json!({ "source": "git", "url": "", "repo": "o/r" }), "git"),
            (json!({ "kind": "x" }), "unknown"),
            (json!({ "source": 1, "url": 2, "repo": "r" }), "unknown r"),
        ] {
            let source: MarketplaceSource = serde_json::from_value(source).expect("a source");
            assert_eq!(format_marketplace_source(&source), expected);
        }
    }

    /// The lines of the row `list-orphans`.
    #[test]
    fn a_diagnostic_line_leaves_empty_members_out() {
        let diagnostics: Vec<PluginDiagnostic> = serde_json::from_value(json!([
            { "code": "plugin_root_not_found", "severity": "error", "message": "not there", "pluginId": "gone@m", "path": "/p/gone" },
            { "code": "plugin_root_not_found", "severity": "error", "message": "nobody's", "pluginId": "", "path": "" },
        ]))
        .expect("diagnostics");
        assert_eq!(
            format_diagnostic_lines(&diagnostics),
            "- [error] gone@m plugin_root_not_found: not there (/p/gone)\n- [error] plugin_root_not_found: nobody's\n"
        );
    }
}
