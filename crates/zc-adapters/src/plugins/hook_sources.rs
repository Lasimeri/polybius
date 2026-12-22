//! Port of `apps/zcode-cli/packages/adapters/src/plugins/hook-sources.ts`: where the hooks of a
//! plugin are declared. One reading of `hooks/hooks.json` and of the manifest's `hooks` for the
//! details that are shown and for the loader that runs them.

use std::collections::HashSet;

use serde_json::Value;
use zc_contracts::hooks::index::HookEventName;
use zc_contracts::plugins::index::{
    PluginDiagnostic, PluginDiagnosticCode, PluginDiagnosticSeverity,
};

use super::helpers::{file_exists, read_text, resolve_inside};
use super::types::LoadedPlugin;
use crate::config::file_config_adapter::js_json_parse;
use crate::skills::roots::join;

/// The hooks file every plugin may have.
pub const STANDARD_HOOKS_PATH: &str = "hooks/hooks.json";

/// One declaration of hooks.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginHookSource {
    /// The declared value.
    pub raw_hooks: Value,
    /// The file it stands in.
    pub source_path: String,
    /// The hooks are the member `hooks` of the value.
    pub wrapper: bool,
}

/// The hook declarations of a plugin: the standard file, then the entries of the manifest.
pub fn list_plugin_hook_sources(
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<PluginHookSource> {
    let mut sources = Vec::new();
    let mut loaded_hook_paths = HashSet::new();
    let standard_hooks_path = join(&loaded.root_path, STANDARD_HOOKS_PATH);
    if file_exists(&standard_hooks_path)
        && let Some(source) = load_plugin_hook_source(loaded, &standard_hooks_path, diagnostics)
    {
        sources.push(source);
        loaded_hook_paths.insert(realpath_or_self(&standard_hooks_path));
    }

    let Some(manifest_hooks) = &loaded.manifest.hooks else {
        return sources;
    };
    let hook_specs = match manifest_hooks {
        Value::Array(specs) => specs.as_slice(),
        spec => std::slice::from_ref(spec),
    };
    for hook_spec in hook_specs {
        let Value::String(hook_path) = hook_spec else {
            sources.push(PluginHookSource {
                raw_hooks: hook_spec.clone(),
                source_path: loaded.manifest_path.clone(),
                wrapper: false,
            });
            continue;
        };
        let mut report = |code, message: String, path: &str, severity| {
            diagnostics.push(diagnostic(loaded, code, message, path, severity));
        };
        let Some(hook_file_path) = resolve_inside(&loaded.root_path, hook_path) else {
            report(
                PluginDiagnosticCode::PluginComponentPathInvalid,
                format!("Plugin hooks path escapes plugin root: {hook_path}"),
                &loaded.manifest_path,
                PluginDiagnosticSeverity::Error,
            );
            continue;
        };
        if !file_exists(&hook_file_path) {
            report(
                PluginDiagnosticCode::PluginHookReadFailed,
                format!("Plugin hooks file not found: {hook_path}"),
                &hook_file_path,
                PluginDiagnosticSeverity::Error,
            );
            continue;
        }
        let real_path = realpath_or_self(&hook_file_path);
        if loaded_hook_paths.contains(&real_path) {
            report(
                PluginDiagnosticCode::PluginHookInvalid,
                format!("Duplicate plugin hooks file ignored: {hook_path}"),
                &hook_file_path,
                PluginDiagnosticSeverity::Warning,
            );
            continue;
        }
        if let Some(source) = load_plugin_hook_source(loaded, &hook_file_path, diagnostics) {
            sources.push(source);
            loaded_hook_paths.insert(real_path);
        }
    }
    sources
}

/// The names of the events a plugin has hooks for, for the details of a plugin; no hook that
/// could run is built.
pub fn list_plugin_hook_event_names(
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<HookEventName> {
    let mut event_names = Vec::new();
    for source in list_plugin_hook_sources(loaded, diagnostics) {
        let hooks_root = if source.wrapper {
            source.raw_hooks.get("hooks")
        } else {
            Some(&source.raw_hooks)
        };
        let Some(Value::Object(hooks_root)) = hooks_root else {
            let message = if source.wrapper {
                "Plugin hooks file must contain a hooks object"
            } else {
                "Plugin manifest hooks entry must be an object, a path, or an array"
            };
            diagnostics.push(diagnostic(
                loaded,
                PluginDiagnosticCode::PluginHookInvalid,
                message.to_string(),
                &source.source_path,
                PluginDiagnosticSeverity::Error,
            ));
            continue;
        };
        for event_name in hooks_root.keys() {
            let Some(event) = hook_event_name(event_name) else {
                diagnostics.push(diagnostic(
                    loaded,
                    PluginDiagnosticCode::PluginHookUnsupportedEvent,
                    format!(
                        "Plugin hook event is not supported by this ZCode runtime: {event_name}"
                    ),
                    &source.source_path,
                    PluginDiagnosticSeverity::Warning,
                ));
                continue;
            };
            if !event_names.contains(&event) {
                event_names.push(event);
            }
        }
    }
    event_names
}

/// The event of a name, `None` for a name this runtime does not have.
pub fn hook_event_name(name: &str) -> Option<HookEventName> {
    [
        HookEventName::SessionStart,
        HookEventName::UserPromptSubmit,
        HookEventName::PreToolUse,
        HookEventName::PermissionRequest,
        HookEventName::PostToolUse,
        HookEventName::PostToolUseFailure,
        HookEventName::Stop,
    ]
    .into_iter()
    .find(|event| event.as_str() == name)
}

fn load_plugin_hook_source(
    loaded: &LoadedPlugin,
    path: &str,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Option<PluginHookSource> {
    let parsed = read_text(path)
        .map_err(|error| error.message)
        .and_then(|text| js_json_parse(&text));
    match parsed {
        Ok(raw_hooks) => Some(PluginHookSource {
            raw_hooks,
            source_path: path.to_string(),
            wrapper: true,
        }),
        Err(message) => {
            diagnostics.push(diagnostic(
                loaded,
                PluginDiagnosticCode::PluginHookReadFailed,
                message,
                path,
                PluginDiagnosticSeverity::Error,
            ));
            None
        }
    }
}

/// A diagnostic about `loaded`.
pub(crate) fn diagnostic(
    loaded: &LoadedPlugin,
    code: PluginDiagnosticCode,
    message: String,
    path: &str,
    severity: PluginDiagnosticSeverity,
) -> PluginDiagnostic {
    PluginDiagnostic {
        code,
        message,
        path: Some(path.to_string()),
        plugin_id: Some(loaded.id.clone()),
        severity,
    }
}

fn realpath_or_self(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|real| real.display().to_string())
        .unwrap_or_else(|_| path.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::parts;

    #[test]
    fn hook_declarations_are_found_as_the_original_finds_them() {
        for case in parts("hooks") {
            let mut diagnostics = Vec::new();
            let sources: Vec<Value> = list_plugin_hook_sources(&case.loaded, &mut diagnostics)
                .into_iter()
                .map(|source| {
                    json!({
                        "rawHooks": source.raw_hooks,
                        "sourcePath": source.source_path,
                        "wrapper": source.wrapper,
                    })
                })
                .collect();
            case.assert("hookSources", &json!([sources, diagnostics]));
            let mut diagnostics = Vec::new();
            let events = list_plugin_hook_event_names(&case.loaded, &mut diagnostics);
            case.assert("hookEvents", &json!([events, diagnostics]));
        }
    }
}
