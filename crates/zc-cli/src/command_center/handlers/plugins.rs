//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/plugins.ts` (206 lines):
//! `/plugins`.
//!
//! `localeCompare` is the comparison of tool names (zc-core tool/search/exposure.rs).

use zc_contracts::plugins::index::PluginMetadata;
use zc_core::tool::search::exposure::locale_compare;
use zc_i18n::locale::locale_tag;
use zc_shared::plugin_display_name::{PluginDisplayNameInput, resolve_plugin_display_name};
use zc_shared::zcode_protocol::index::ZCodePluginStoreListing;
use zc_tui::types::{
    TuiSelection, TuiSelectionItem, TuiSelectionPending, TuiSelectionPlacement,
    TuiSubmitPromptResult,
};

use crate::command_center::types::{
    CommandCenterApp, CommandCenterDeps, CommandCenterPluginListOutcome,
};
use crate::command_center::utils::{split_args, wire_name};

const PLUGINS_COMMAND_USAGE: &str =
    "Usage: /plugins [list|enable <plugin>|disable <plugin>|uninstall <plugin> --force]";
const ENABLED_MARK: &str = "\u{2713}";
const DISABLED_MARK: &str = "\u{25cb}";

/// `handlePluginsCommand(args, deps)`.
pub fn handle_plugins_command(
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    let tokens = split_args(args);
    let action = tokens.first().map_or("list", String::as_str);
    match action {
        "list" | "status" => {
            let Some(list) = &app.list_plugins else {
                return Ok(unavailable(deps));
            };
            let outcome = list()?;
            Ok(TuiSubmitPromptResult {
                selection: Some(build_plugins_selection(&outcome, None, locale(deps))),
                ..deps.respond(format_plugins_panel_response(&outcome))
            })
        }
        "enable" | "disable" => {
            let [_, plugin] = &tokens[..] else {
                return Ok(deps.respond(PLUGINS_COMMAND_USAGE));
            };
            let (Some(set_enabled), Some(list)) = (&app.set_plugin_enabled, &app.list_plugins)
            else {
                return Ok(unavailable(deps));
            };
            let updated = set_enabled((plugin.clone(), action == "enable"))
                .and_then(|result| Ok((result, list()?)));
            Ok(match updated {
                Ok((result, outcome)) => {
                    let verb = if result.enabled {
                        "Enabled"
                    } else {
                        "Disabled"
                    };
                    let id = &result.plugin.id;
                    TuiSubmitPromptResult {
                        selection: Some(build_plugins_selection(&outcome, Some(id), locale(deps))),
                        ..deps.respond(format!(
                            "{verb} plugin {id}. Changes apply to new sessions."
                        ))
                    }
                }
                Err(message) => {
                    deps.respond(format!("Unable to update plugin {plugin}: {message}"))
                }
            })
        }
        "uninstall" => Ok(uninstall(&tokens[1..], deps, &app)),
        _ => Ok(deps.respond(PLUGINS_COMMAND_USAGE)),
    }
}

/// `handlePluginsUninstall(tokens, deps, app)`: a slash command cannot ask, so `--force` is the
/// user's yes to a step that removes files.
fn uninstall(
    rest: &[String],
    deps: &CommandCenterDeps,
    app: &CommandCenterApp,
) -> TuiSubmitPromptResult {
    let is_force = |token: &str| token == "--force" || token == "-f";
    let force = rest.iter().any(|token| is_force(token));
    let plugin = rest.iter().find(|token| !is_force(token));
    // A name given twice is no extra word, as in the original.
    let extras = rest
        .iter()
        .any(|token| !is_force(token) && Some(token) != plugin);
    let Some(plugin) = plugin.filter(|_| !extras) else {
        return deps.respond(PLUGINS_COMMAND_USAGE);
    };
    let Some(uninstall) = &app.uninstall_plugin else {
        return unavailable(deps);
    };
    if !force {
        return deps.respond(format!(
            "Uninstalling {plugin} removes its cache, data, and saved config. Re-run with: /plugins uninstall {plugin} --force"
        ));
    }
    let removed = uninstall(plugin.clone()).and_then(|result| {
        let outcome = match &app.list_plugins {
            Some(list) => Some(list()?),
            None => None,
        };
        Ok((result, outcome))
    });
    match removed {
        Ok((result, outcome)) => TuiSubmitPromptResult {
            selection: outcome.map(|outcome| build_plugins_selection(&outcome, None, locale(deps))),
            ..deps.respond(match result.removed {
                Some(removed) => format!(
                    "Uninstalled plugin {}. Changes apply to new sessions.",
                    removed.id
                ),
                None => format!("Plugin not installed: {plugin}"),
            })
        },
        Err(message) => deps.respond(format!("Unable to uninstall plugin {plugin}: {message}")),
    }
}

fn locale(deps: &CommandCenterDeps) -> &'static str {
    deps.locale().map_or("en-US", locale_tag)
}

fn unavailable(deps: &CommandCenterDeps) -> TuiSubmitPromptResult {
    deps.respond("Plugin management is not available in this client.")
}

fn build_plugins_selection(
    outcome: &CommandCenterPluginListOutcome,
    selected_plugin_id: Option<&str>,
    locale: &str,
) -> TuiSelection {
    let mut plugins: Vec<&PluginMetadata> = outcome.plugins.iter().collect();
    plugins.sort_by(|left, right| locale_compare(&left.id, &right.id));
    let selected = plugins
        .iter()
        .position(|plugin| Some(plugin.id.as_str()) == selected_plugin_id)
        .unwrap_or(0);
    TuiSelection {
        empty_message: "No plugins found.".to_string(),
        filterable: None,
        help: Some("Type to filter, Up/Down choose, Enter toggles, Esc closes".to_string()),
        items: plugins
            .iter()
            .map(|plugin| selection_item(outcome, plugin, locale))
            .collect(),
        placement: Some(TuiSelectionPlacement::Composer),
        prompt: "Choose a plugin to toggle.".to_string(),
        selected_index: i64::try_from(selected).ok(),
        title: "Plugins".to_string(),
    }
}

fn selection_item(
    outcome: &CommandCenterPluginListOutcome,
    plugin: &PluginMetadata,
    locale: &str,
) -> TuiSelectionItem {
    // The contracts and the protocol each have the listing type; the wire form is one.
    let listing: Option<ZCodePluginStoreListing> = outcome
        .plugin_listings_by_id
        .as_ref()
        .and_then(|listings| listings.get(&plugin.id))
        .and_then(|listing| serde_json::to_value(listing).ok())
        .and_then(|listing| serde_json::from_value(listing).ok());
    let display_name = resolve_plugin_display_name(
        PluginDisplayNameInput {
            name: &plugin.name,
            listing: listing.as_ref(),
        },
        locale,
    );
    let (command, verb, mark) = if plugin.enabled {
        ("disable", "Disabling", ENABLED_MARK)
    } else {
        ("enable", "Enabling", DISABLED_MARK)
    };
    let mut keywords = vec![
        plugin.id.clone(),
        plugin.name.clone(),
        display_name.clone(),
        plugin.marketplace.clone(),
        wire_name(&plugin.source),
        plugin.description.clone().unwrap_or_default(),
    ];
    keywords.extend(plugin.mcp_server_names.iter().cloned());
    TuiSelectionItem {
        command: format!("/plugins {command} {}", plugin.id),
        disabled_reason: None,
        id: plugin.id.clone(),
        input: None,
        keywords,
        meta: Some(plugin_meta(plugin)),
        pending: Some(TuiSelectionPending {
            primary: format!("{verb} {display_name}"),
            secondary: Some(plugin.id.clone()),
            status: Some(format!("{verb} plugin...")),
            ..TuiSelectionPending::default()
        }),
        primary: format!("{mark} {display_name}"),
        secondary: Some(plugin.id.clone()),
    }
}

fn plugin_meta(plugin: &PluginMetadata) -> String {
    let version = match plugin.version.as_deref() {
        Some(version) if !version.is_empty() => format!("v{version}"),
        _ => "unversioned".to_string(),
    };
    let mcp = if plugin.mcp_server_names.is_empty() {
        "no mcp".to_string()
    } else {
        plugin.mcp_server_names.join(",")
    };
    [
        if plugin.enabled {
            "enabled"
        } else {
            "disabled"
        }
        .to_string(),
        format!("{}/{}", wire_name(&plugin.source), plugin.marketplace),
        version,
        format!("{} skill", plugin.skill_count),
        format!("{} command", plugin.command_root_count),
        mcp,
    ]
    .join(" | ")
}

fn format_plugins_panel_response(outcome: &CommandCenterPluginListOutcome) -> String {
    if outcome.plugins.is_empty() {
        return "No plugins found.".to_string();
    }
    let enabled = outcome
        .plugins
        .iter()
        .filter(|plugin| plugin.enabled)
        .count();
    format!(
        "Plugins: {enabled}/{} enabled. Changes apply to new sessions.",
        outcome.plugins.len()
    )
}
