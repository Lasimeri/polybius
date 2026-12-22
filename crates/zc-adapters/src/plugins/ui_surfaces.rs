//! Port of `apps/zcode-cli/packages/adapters/src/plugins/ui-surfaces.ts`: the panels a manifest
//! declares in `ui.surfaces[]`.
//!
//! Every entry is checked by itself: an invalid one is dropped with a `plugin_manifest_invalid`
//! diagnostic and the other panels and components stay. `server` must be a key of the manifest's
//! `mcpServers`; its name at run time is `plugin:<name>:<server>`, the rule of `mcp.rs`.

use std::collections::HashSet;

use serde_json::Value;
use zc_contracts::plugins::index::{
    PluginDiagnostic, PluginDiagnosticCode, PluginDiagnosticSeverity, PluginUiSurfaceAvailability,
    PluginUiSurfaceDefinition, PluginUiSurfaceTitle,
};
use zc_json::number::is_js_whitespace;
use zc_json::utf16;
use zc_shared::mcp_apps::contract::{MCP_APPS_RESOURCE_URI_MAX_CHARS, MCP_APPS_UI_RESOURCE_SCHEME};
use zc_shared::mcp_apps::tool_meta::read_surface_id;

use super::hook_sources::diagnostic;
use super::types::LoadedPlugin;

const SURFACE_TITLE_MAX_CHARS: usize = 200;
const SURFACE_ICON_MAX_CHARS: usize = 2048;
const SUPPORTED_AVAILABILITY: &str = "session";

/// The valid panels of a manifest.
pub fn parse_plugin_ui_surfaces(
    loaded: &LoadedPlugin,
    declared_mcp_server_names: &[String],
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<PluginUiSurfaceDefinition> {
    let Some(ui) = &loaded.manifest.ui else {
        return Vec::new();
    };
    let mut invalid = |message: String| {
        diagnostics.push(diagnostic(
            loaded,
            PluginDiagnosticCode::PluginManifestInvalid,
            format!("Plugin ui.surfaces: {message}"),
            &loaded.manifest_path,
            PluginDiagnosticSeverity::Warning,
        ));
    };
    let Value::Object(ui) = ui else {
        invalid("`ui` must be an object".to_string());
        return Vec::new();
    };
    let raw_surfaces = match ui.get("surfaces") {
        None => return Vec::new(),
        Some(Value::Array(raw_surfaces)) => raw_surfaces,
        Some(_) => {
            invalid("`ui.surfaces` must be an array".to_string());
            return Vec::new();
        }
    };
    let mut surfaces = Vec::new();
    let mut seen = HashSet::new();
    for (index, raw) in raw_surfaces.iter().enumerate() {
        let mut surface = match parse_surface(raw, declared_mcp_server_names) {
            Ok(surface) => surface,
            Err(message) => {
                invalid(format!("[{index}] {message}"));
                continue;
            }
        };
        if !seen.insert(surface.id.clone()) {
            invalid(format!("[{index}] duplicate surface id \"{}\"", surface.id));
            continue;
        }
        surface.server = format!(
            "plugin:{}:{}",
            loaded.manifest.name, surface.declared_server
        );
        surfaces.push(surface);
    }
    surfaces
}

/// One entry; the error is the text of its diagnostic. `server` is filled in by the caller. The
/// manifest's retired `widgetStateVisibility` is ignored like any unknown member.
fn parse_surface(
    raw: &Value,
    declared_mcp_server_names: &[String],
) -> Result<PluginUiSurfaceDefinition, String> {
    let Value::Object(raw) = raw else {
        return Err("entry must be an object".to_string());
    };
    let trimmed = |key: &str| {
        raw.get(key)
            .and_then(Value::as_str)
            .map(|text| text.trim_matches(is_js_whitespace))
            .unwrap_or_default()
    };
    let Some(id) = read_surface_id(raw.get("id")) else {
        return Err(
            "`id` must match [A-Za-z0-9][A-Za-z0-9_.-]* and be at most 128 chars".to_string(),
        );
    };
    let Some(title) = read_title(raw.get("title")) else {
        // The arrow is the original's character (ui-surfaces.ts line 77).
        return Err(format!(
            "\"{id}\": `title` must be a non-empty string or a locale \u{2192} string map"
        ));
    };
    let declared_server = trimmed("server");
    if declared_server.is_empty()
        || !declared_mcp_server_names
            .iter()
            .any(|name| name == declared_server)
    {
        return Err(format!(
            "\"{id}\": `server` must name a server declared in mcpServers"
        ));
    }
    let resource_uri = trimmed("resourceUri");
    if !resource_uri.starts_with(MCP_APPS_UI_RESOURCE_SCHEME)
        || utf16::len(resource_uri) > MCP_APPS_RESOURCE_URI_MAX_CHARS
    {
        return Err(format!(
            "\"{id}\": `resourceUri` must start with ui:// and be at most 2048 chars"
        ));
    }
    if raw.get("availability").and_then(Value::as_str) != Some(SUPPORTED_AVAILABILITY) {
        return Err(format!("\"{id}\": `availability` must be \"session\""));
    }
    let icon = trimmed("icon");
    Ok(PluginUiSurfaceDefinition {
        id,
        title,
        icon: (!icon.is_empty()).then(|| first_units(icon, SURFACE_ICON_MAX_CHARS)),
        server: String::new(),
        declared_server: declared_server.to_string(),
        resource_uri: resource_uri.to_string(),
        availability: PluginUiSurfaceAvailability::Session,
    })
}

fn read_title(value: Option<&Value>) -> Option<PluginUiSurfaceTitle> {
    let text = |value: &Value| {
        let trimmed = value.as_str()?.trim_matches(is_js_whitespace);
        (!trimmed.is_empty()).then(|| first_units(trimmed, SURFACE_TITLE_MAX_CHARS))
    };
    match value? {
        title @ Value::String(_) => text(title).map(PluginUiSurfaceTitle::Text),
        Value::Object(locales) => {
            let entries: Vec<(String, String)> = locales
                .iter()
                .filter_map(|(locale, title)| Some((locale.clone(), text(title)?)))
                .collect();
            (!entries.is_empty())
                .then(|| PluginUiSurfaceTitle::Localized(entries.into_iter().collect()))
        }
        _ => None,
    }
}

/// `text.slice(0, length)`.
fn first_units(text: &str, length: usize) -> String {
    utf16::slice(text, 0, i64::try_from(length).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::parts;
    use crate::plugins::mcp::load_plugin_mcp_server_definitions;

    #[test]
    fn panels_are_read_as_the_original_reads_them() {
        for case in parts("surfaces") {
            let names: Vec<String> =
                load_plugin_mcp_server_definitions(&case.loaded, &mut Vec::new())
                    .keys()
                    .cloned()
                    .collect();
            let mut diagnostics = Vec::new();
            let surfaces = parse_plugin_ui_surfaces(&case.loaded, &names, &mut diagnostics);
            case.assert("surfaces", &json!([surfaces, diagnostics]));
        }
    }
}
