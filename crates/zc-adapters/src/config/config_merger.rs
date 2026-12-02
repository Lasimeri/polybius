//! Port of `apps/zcode-cli/packages/adapters/src/config/config-merger.ts`: merges configuration
//! patches by scope priority.
//!
//! THE OBJECT-REPLACEMENT QUIRK IS KEPT (the coordinator's answer 3): `mergeConfigs` runs
//! `Object.assign(result, config)` before its "deep merge" of each section, so the section of
//! the result already IS the higher layer's section when it is spread over itself. A higher
//! layer that names an object key (`permission`, `storage`, `network`, `ui`, ...) therefore
//! replaces the whole object, and every field it does not name falls back to the default, not
//! to the lower layer. Only `plugins` (dirs, enabled plugins, marketplaces, options) and `hooks`
//! (events appended per event) really merge, because they start from the value saved before
//! the assignment; `mcp.servers` merges by server name in the factory
//! (`resolve_effective_mcp_servers`), not here. Pinned by `lanes/t4/config_probe.ts` (the
//! `merge-*`, `layers-*` and `project-four-files` cases).
//!
//! Differences from the TypeScript: patches are JavaScript objects (`serde_json::Value`), and
//! the spread operator is [`spread`].

use serde_json::{Map, Value};
use zc_contracts::config::index::ConfigScope;
use zc_json::stringify::js_entries;

use super::schema::is_truthy;

/// A configuration patch with the scope it came from and that scope's priority.
#[derive(Debug, Clone, PartialEq)]
pub struct PrioritizedConfig {
    /// The `RuntimeConfigPatch` (a JSON object).
    pub config: Value,
    pub scope: ConfigScope,
    pub priority: i64,
}

/// `{...a, ...b, ...}`: the own keys of each object operand in JavaScript order, a later operand
/// overwriting the value of an earlier key in place; an absent or non-object operand adds
/// nothing.
pub(crate) fn spread(parts: &[Option<&Value>]) -> Map<String, Value> {
    let mut out = Map::new();
    for part in parts {
        if let Some(Value::Object(map)) = part {
            for (key, value) in js_entries(map) {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

fn get<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    value.and_then(|value| value.get(key))
}

/// Merges configuration patches: lower priority first, a higher priority applied last (the
/// sort is stable, so equal priorities keep their order).
pub fn merge_configs(configs: &[PrioritizedConfig]) -> Value {
    let mut sorted: Vec<&PrioritizedConfig> = configs.iter().collect();
    sorted.sort_by_key(|config| config.priority);

    let mut result = Map::new();

    for prioritized in sorted {
        let empty = Map::new();
        let input = prioritized.config.as_object().unwrap_or(&empty);
        let config: Map<String, Value> =
            if prioritized.scope == ConfigScope::Project && is_truthy(input.get("plugins")) {
                // Marketplaces are directory settings of the host user's inventory, not of a
                // workspace: the schema still accepts them in old project files, but they must
                // not reach the merged configuration.
                let mut project_plugins = spread(&[input.get("plugins")]);
                project_plugins.shift_remove("extraKnownMarketplaces");
                let mut config = input.clone();
                config.insert("plugins".to_owned(), Value::Object(project_plugins));
                config
            } else {
                input.clone()
            };
        let previous_hooks = result.get("hooks").cloned();
        let previous_plugins = result.get("plugins").cloned();
        // Object.assign(result, config)
        for (key, value) in js_entries(&config) {
            result.insert(key.clone(), value.clone());
        }

        // "Deep merge" of the nested objects (a self-merge after the assignment: the quirk).
        for key in [
            "modelStream",
            "permission",
            "storage",
            "network",
            "features",
            "memory",
        ] {
            if is_truthy(config.get(key)) {
                let merged = spread(&[result.get(key), config.get(key)]);
                result.insert(key.to_owned(), Value::Object(merged));
            }
        }
        if is_truthy(config.get("mcp")) {
            let mut merged = spread(&[result.get("mcp"), config.get("mcp")]);
            let servers = spread(&[
                get(result.get("mcp"), "servers"),
                get(config.get("mcp"), "servers"),
            ]);
            merged.insert("servers".to_owned(), Value::Object(servers));
            result.insert("mcp".to_owned(), Value::Object(merged));
        }
        if is_truthy(config.get("plugins")) {
            // Workspace and user plugin settings share one configuration: a later `plugins`
            // object must not replace the earlier one, or a workspace that names one plugin
            // would drop the user's other enabled plugins and options. The merge starts from
            // the value saved before Object.assign.
            let next = config.get("plugins");
            let previous = previous_plugins.as_ref();
            let mut merged = spread(&[previous, next]);
            if let Some(Value::Array(dirs)) = get(next, "dirs") {
                let mut union: Vec<Value> = Vec::new();
                let earlier = get(previous, "dirs").and_then(Value::as_array);
                for dir in earlier.into_iter().flatten().chain(dirs.iter()) {
                    if !union.contains(dir) {
                        union.push(dir.clone());
                    }
                }
                merged.insert("dirs".to_owned(), Value::Array(union));
            }
            for key in ["enabledPlugins", "extraKnownMarketplaces"] {
                if is_truthy(get(next, key)) {
                    let entries = spread(&[get(previous, key), get(next, key)]);
                    merged.insert(key.to_owned(), Value::Object(entries));
                }
            }
            if let Some(Value::Object(options)) = get(next, "options") {
                let current = get(previous, "options").and_then(Value::as_object);
                merged.insert(
                    "options".to_owned(),
                    Value::Object(merge_plugin_options(current, options)),
                );
            }
            result.insert("plugins".to_owned(), Value::Object(merged));
        }
        for key in [
            "skills",
            "skillOverrides",
            "commandOverrides",
            "logging",
            "toolConcurrency",
            "modelAnomalyGuard",
        ] {
            if is_truthy(config.get(key)) {
                let merged = spread(&[result.get(key), config.get(key)]);
                result.insert(key.to_owned(), Value::Object(merged));
            }
        }
        if let Some(hooks) = config.get("hooks").filter(|hooks| is_truthy(Some(hooks))) {
            result.insert(
                "hooks".to_owned(),
                merge_hooks_config(previous_hooks.as_ref(), hooks),
            );
        }
        if is_truthy(config.get("ui")) {
            let merged = spread(&[result.get("ui"), config.get("ui")]);
            result.insert("ui".to_owned(), Value::Object(merged));
        }
    }

    Value::Object(result)
}

fn merge_plugin_options(
    current: Option<&Map<String, Value>>,
    next: &Map<String, Value>,
) -> Map<String, Value> {
    let mut merged = current.cloned().unwrap_or_default();
    for (plugin_id, options) in js_entries(next) {
        let combined = spread(&[merged.get(plugin_id), Some(options)]);
        merged.insert(plugin_id.clone(), Value::Object(combined));
    }
    merged
}

/// Project hooks must not replace user hooks as a whole, and an empty project
/// `enabled: false` must not turn user hooks off: each file controls only its own events, which
/// are appended only when that source is enabled; the effective `enabled` is true when any
/// source enables hooks.
fn merge_hooks_config(current: Option<&Value>, next: &Value) -> Value {
    let mut events = spread(&[get(current, "events")]);
    if next.get("enabled") != Some(&Value::Bool(false))
        && let Some(Value::Object(next_events)) = next.get("events")
    {
        for (event_name, matchers) in js_entries(next_events) {
            if !is_truthy(Some(matchers)) {
                continue;
            }
            let mut combined: Vec<Value> = events
                .get(event_name)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            combined.extend(matchers.as_array().into_iter().flatten().cloned());
            events.insert(event_name.clone(), Value::Array(combined));
        }
    }
    let mut merged = spread(&[current, Some(next)]);
    let enabled = get(current, "enabled") == Some(&Value::Bool(true))
        || next.get("enabled") == Some(&Value::Bool(true));
    merged.insert("enabled".to_owned(), Value::Bool(enabled));
    merged.insert("events".to_owned(), Value::Object(events));
    Value::Object(merged)
}

/// The priority of a configuration scope.
pub fn get_scope_priority(scope: ConfigScope) -> i64 {
    scope.priority()
}

/// A patch with its scope and that scope's priority.
pub fn create_prioritized_config(config: Value, scope: ConfigScope) -> PrioritizedConfig {
    PrioritizedConfig {
        config,
        scope,
        priority: get_scope_priority(scope),
    }
}
