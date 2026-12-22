//! Port of `apps/zcode-cli/packages/adapters/src/plugins/plugin-components.ts`: the names and
//! descriptions of what a plugin brings along, for the details of a plugin. Files are only read.
//! A directory that is missing or a file without frontmatter is skipped or shown without a
//! description; one component never stops the list.

use std::collections::HashSet;

use serde_json::Value;
use zc_contracts::plugins::index::{
    PluginComponentGroup, PluginComponentItem, PluginComponentKind, PluginDiagnostic,
    PluginManifest,
};
use zc_json::number::is_js_whitespace;

use super::helpers::{directory_exists, read_directory, resolve_inside};
use super::hook_sources::list_plugin_hook_event_names;
use super::markdown_frontmatter::{MarkdownFrontmatter, read_markdown_frontmatter};
use super::mcp::load_plugin_mcp_server_definitions;
use super::types::LoadedPlugin;
use crate::skills::roots::{basename, dirname, join};
use crate::skills::scan::{ScanSkillFilesOptions, scan_skill_files_under_root_sync};

/// The components below a plugin root, by kind; a kind without any is left out. `manifest` is the
/// one the caller read (`None` when it could not be read). With `loaded` the hooks and servers
/// are read as the loader reads them and `diagnostics` takes what it reports.
pub fn enumerate_plugin_components(
    root_path: &str,
    manifest: Option<&PluginManifest>,
    loaded: Option<&LoadedPlugin>,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<PluginComponentGroup> {
    let agents = manifest.and_then(|manifest| manifest.agents.as_ref());
    let commands = manifest.and_then(|manifest| manifest.commands.as_ref());
    let skills = manifest.and_then(|manifest| manifest.skills.as_ref());
    // The root is the plugin's own directory, so the skill scan never follows links, whether or
    // not the plugin could be loaded.
    [
        (
            PluginComponentKind::Agent,
            collect_markdown_components(root_path, agents, "agents"),
        ),
        (
            PluginComponentKind::Command,
            collect_markdown_components(root_path, commands, "commands"),
        ),
        (
            PluginComponentKind::Skill,
            collect_skill_components(root_path, skills),
        ),
        (
            PluginComponentKind::Hook,
            collect_hook_components(manifest, loaded, diagnostics),
        ),
        (
            PluginComponentKind::Mcp,
            collect_mcp_components(manifest, loaded, diagnostics),
        ),
    ]
    .into_iter()
    .filter(|(_, items)| !items.is_empty())
    .map(|(kind, items)| PluginComponentGroup { kind, items })
    .collect()
}

fn item(name: String, description: Option<String>) -> PluginComponentItem {
    PluginComponentItem {
        name,
        description: description.filter(|description| !description.is_empty()),
    }
}

fn trimmed(text: &str) -> String {
    text.trim_matches(is_js_whitespace).to_string()
}

/// Commands and agents: the entries of the object form, then the `.md` files directly in the
/// default directory and in the declared ones.
fn collect_markdown_components(
    root_path: &str,
    manifest_field: Option<&Value>,
    default_dir: &str,
) -> Vec<PluginComponentItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    if let Some(Value::Object(declared)) = manifest_field {
        for (raw_name, raw_meta) in declared {
            let name = trimmed(raw_name);
            if name.is_empty() || !seen.insert(name.clone()) {
                continue;
            }
            let description = raw_meta.get("description").and_then(Value::as_str);
            items.push(item(name, description.map(trimmed)));
        }
    }
    for dir in collect_component_dirs(root_path, manifest_field, default_dir) {
        let Ok(entries) = read_directory(&dir) else {
            continue;
        };
        for (file_name, file_type) in entries {
            let Some(base_name) = file_name.strip_suffix(".md") else {
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let MarkdownFrontmatter { name, description } =
                read_markdown_frontmatter(&join(&dir, &file_name));
            let name = name.unwrap_or_else(|| base_name.to_string());
            if seen.insert(name.clone()) {
                items.push(item(name, description));
            }
        }
    }
    items
}

/// Skills: every `SKILL.md` below the default directory and the declared ones (a root that is
/// itself a skill counts as one). A file and a final name are taken once, so a declared root that
/// repeats the default one adds nothing.
fn collect_skill_components(
    root_path: &str,
    manifest_field: Option<&Value>,
) -> Vec<PluginComponentItem> {
    let mut items = Vec::new();
    let mut seen_files = HashSet::new();
    let mut seen_names = HashSet::new();
    let options = ScanSkillFilesOptions {
        follow_symbolic_links: false,
    };
    for dir in collect_component_dirs(root_path, manifest_field, "skills") {
        let Ok(skill_files) = scan_skill_files_under_root_sync(&dir, options) else {
            continue;
        };
        for skill_file in skill_files {
            if !seen_files.insert(skill_file.clone()) {
                continue;
            }
            let MarkdownFrontmatter { name, description } = read_markdown_frontmatter(&skill_file);
            let name = name.unwrap_or_else(|| basename(&dirname(&skill_file)));
            if seen_names.insert(name.clone()) {
                items.push(item(name, description));
            }
        }
    }
    items
}

/// Hooks: the names of the events, by the loader's rules when the plugin is loaded.
fn collect_hook_components(
    manifest: Option<&PluginManifest>,
    loaded: Option<&LoadedPlugin>,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<PluginComponentItem> {
    let names = match loaded {
        Some(loaded) => list_plugin_hook_event_names(loaded, diagnostics)
            .into_iter()
            .map(|event| event.as_str().to_string())
            .collect(),
        None => collect_inline_hook_events(manifest.and_then(|manifest| manifest.hooks.as_ref())),
    };
    names.into_iter().map(|name| item(name, None)).collect()
}

/// MCP servers: the names as they are declared, by the loader's rules when the plugin is loaded.
fn collect_mcp_components(
    manifest: Option<&PluginManifest>,
    loaded: Option<&LoadedPlugin>,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<PluginComponentItem> {
    let names: Vec<String> = match loaded {
        Some(loaded) => load_plugin_mcp_server_definitions(loaded, diagnostics)
            .keys()
            .map(|name| trimmed(name))
            .collect(),
        None => manifest
            .and_then(|manifest| manifest.mcp_servers.as_ref())
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|servers| servers.keys())
            .map(|name| trimmed(name))
            .collect(),
    };
    names
        .into_iter()
        .filter(|name| !name.is_empty())
        .map(|name| item(name, None))
        .collect()
}

fn collect_inline_hook_events(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Object(root)) = value else {
        return Vec::new();
    };
    let hooks = match root.get("hooks") {
        Some(Value::Object(hooks)) => hooks,
        _ => root,
    };
    let mut names: Vec<String> = Vec::new();
    for event in hooks.keys() {
        let name = trimmed(event);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The directories to look into: the default one when it is there, then the declared paths, each
/// once and only inside the root.
fn collect_component_dirs(
    root_path: &str,
    manifest_field: Option<&Value>,
    default_dir: &str,
) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    let mut add = |raw: &str| {
        let raw = raw.strip_prefix("./").unwrap_or(raw);
        if let Some(path) = resolve_inside(root_path, raw)
            && !dirs.contains(&path)
        {
            dirs.push(path);
        }
    };
    if directory_exists(&join(root_path, default_dir)) {
        add(default_dir);
    }
    match manifest_field {
        Some(Value::String(path)) => add(path),
        Some(Value::Array(paths)) => paths.iter().filter_map(Value::as_str).for_each(add),
        _ => {}
    }
    dirs
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::parts;

    fn sorted(mut groups: Vec<PluginComponentGroup>) -> Vec<PluginComponentGroup> {
        for group in &mut groups {
            group
                .items
                .sort_by(|left, right| left.name.cmp(&right.name));
        }
        groups
    }

    #[test]
    fn components_are_listed_as_the_original_lists_them() {
        for case in parts("components") {
            let root = &case.loaded.root_path;
            let manifest = Some(&case.loaded.manifest);
            let mut diagnostics = Vec::new();
            let groups =
                enumerate_plugin_components(root, manifest, Some(&case.loaded), &mut diagnostics);
            case.assert("components", &json!([sorted(groups), diagnostics]));
            let mut diagnostics = Vec::new();
            let groups = enumerate_plugin_components(root, manifest, None, &mut diagnostics);
            case.assert("componentsUnloaded", &json!([sorted(groups), diagnostics]));
            let mut diagnostics = Vec::new();
            let groups = enumerate_plugin_components(root, None, None, &mut diagnostics);
            case.assert("componentsBare", &json!([sorted(groups), diagnostics]));
        }
    }
}
