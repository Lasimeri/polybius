//! Port of `apps/zcode-cli/packages/adapters/src/config/index.ts`: the configuration port
//! (scoped values with change notification) and the module's exports.
//!
//! Differences from the TypeScript:
//! - The store keeps each key's value as the JavaScript value (`serde_json::Value`). Besides the
//!   contract's typed [`ConfigPort::get_all`], [`ConfigPortImpl::get_all_json`] returns the
//!   effective configuration as the JavaScript object `getAll()` builds, in its key order (keys
//!   whose value is `undefined` are left out, as `JSON.stringify` leaves them out).
//! - The typed `RuntimeConfig` of `zc-contracts` holds integers where JavaScript holds numbers:
//!   a fractional value the schema accepts (`network.timeout: 1.5`) is truncated toward zero in
//!   the typed view (the largest double saturates). [`ConfigPortImpl::get_all_checked`] reports
//!   a value the contract types cannot hold; `get_all` then answers the defaults.
//! - `get` of a key that has neither a value nor a default throws `Config key not found: <key>`
//!   in the original; the contract's `get` cannot fail, so it answers `null`
//!   ([`ConfigPortImpl::try_get`] keeps the error).
//! - Handlers are called after the store's lock is released (PORTING 5); `prev` is `null` where
//!   the original passes `undefined`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use zc_contracts::config::index::{
    ConfigAnyChangeHandler, ConfigChangeHandler, ConfigKey, ConfigObserver, ConfigPort,
    ConfigScope, ConfigSource, ConfigValue, RuntimeConfig, RuntimeConfigPatch, Unsubscribe,
    default_runtime_config,
};

use super::config_merger::spread;
use super::schema::is_truthy;

pub use super::config_factory::{
    ConfigFactoryOptions, ConfigResult, create_config, resolve_workspace_storage_dir,
};
pub use super::config_merger::{create_prioritized_config, get_scope_priority, merge_configs};
pub use super::env_config_adapter::{get_tool_concurrency_config, parse_env_config};
pub use super::file_config_adapter::{
    PluginEnabledPatchResult, PluginOptionsPatchResult, PluginRemovePatchResult,
    SuppressedBuiltinPatchResult, UiLocalePatchResult, add_suppressed_builtin_in_file_config,
    enable_plugins_by_default_in_file_config, get_default_config_path, has_default_config_file,
    load_file_config, remove_plugin_enabled_from_file_config, remove_plugin_from_file_config,
    remove_suppressed_builtin_in_file_config, resolve_path, update_plugin_enabled_in_file_config,
    update_plugin_options_in_file_config, update_ui_locale_in_file_config,
};
pub use super::schema::{ZCodeConfigFile, zcode_config_file_schema};

/// `DefaultRuntimeConfig` as the JavaScript object, in the key order of the original's literal
/// (contracts `config/index.ts`); equal to `zc_contracts`' [`default_runtime_config`].
pub fn default_runtime_config_json() -> Value {
    json!({
        "modelStream": { "idleTimeoutMs": 600000 },
        "permission": {
            "mode": "build",
            "allowedTools": [],
            "disallowedTools": [],
            "autoApproveHighRisk": false,
            "allowMediumRiskInAuto": false
        },
        "storage": { "dir": concat!("~/", zc_shared::data_root_dir_name!()), "sessionDbPath": concat!("~/", zc_shared::data_root_dir_name!(), "/cli/db/db.sqlite") },
        "network": { "timeout": 180000 },
        "features": {
            "compact": true,
            "rewind": true,
            "subagent": true,
            "memory": true,
            "skill": true,
            "mcp": true
        },
        "memory": { "use": true },
        "mcp": { "servers": {} },
        "plugins": {
            "dirs": [],
            "enabled": true,
            "enabledPlugins": {},
            "extraKnownMarketplaces": {},
            "options": {},
            "suppressedBuiltins": []
        },
        "skills": {
            "enabled": true,
            "includeInstructions": true,
            "metadataBudget": 20000,
            "roots": []
        },
        "skillOverrides": {},
        "commandOverrides": {},
        "logging": { "level": "info", "format": "text" },
        "toolConcurrency": { "maxConcurrency": 10 },
        "modelAnomalyGuard": { "maxBudgetWarningsPerTurn": 3, "repeatedToolCallWarningThreshold": 3 },
        "hooks": { "enabled": false, "events": {}, "maxOutputBytes": 32768, "timeoutMs": 60000 },
        "ui": { "locale": "en-US", "theme": "auto" }
    })
}

/// A failed `get` (the original's thrown error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigKeyNotFound {
    pub key: ConfigKey,
}

impl std::fmt::Display for ConfigKeyNotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Config key not found: {}", self.key.as_str())
    }
}

impl std::error::Error for ConfigKeyNotFound {}

// ============================================================
// Config Store - Internal state
// ============================================================

type Handler = Arc<dyn Fn(&ConfigValue, &ConfigValue) + Send + Sync>;
type AllHandler = Arc<dyn Fn(ConfigKey, &Value, &Value) + Send + Sync>;

struct ConfigEntry {
    value: Value,
    sources: Vec<ConfigSource>,
}

#[derive(Default)]
struct StoreState {
    store: HashMap<ConfigKey, ConfigEntry>,
    observers: HashMap<ConfigKey, Vec<(u64, Handler)>>,
    all_handlers: Vec<(u64, AllHandler)>,
    next_id: u64,
}

#[derive(Default)]
struct ConfigStore {
    state: Mutex<StoreState>,
}

impl ConfigStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, StoreState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn get(&self, key: ConfigKey) -> Option<Value> {
        self.lock().store.get(&key).map(|entry| entry.value.clone())
    }

    fn has(&self, key: ConfigKey) -> bool {
        self.lock().store.contains_key(&key)
    }

    fn set(&self, key: ConfigKey, value: Value, scope: ConfigScope, source: Option<String>) {
        let (prev, handlers, all_handlers) = {
            let mut state = self.lock();
            let prev = state
                .store
                .get(&key)
                .map_or(Value::Null, |entry| entry.value.clone());
            state.store.insert(
                key,
                ConfigEntry {
                    value: value.clone(),
                    sources: vec![ConfigSource {
                        scope,
                        key,
                        value: value.clone(),
                        path: source,
                    }],
                },
            );
            let handlers: Vec<Handler> = state
                .observers
                .get(&key)
                .map(|list| list.iter().map(|(_, handler)| handler.clone()).collect())
                .unwrap_or_default();
            let all_handlers: Vec<AllHandler> = state
                .all_handlers
                .iter()
                .map(|(_, handler)| handler.clone())
                .collect();
            (prev, handlers, all_handlers)
        };
        // Notify observers, then the all-handlers.
        for handler in handlers {
            handler(&value, &prev);
        }
        for handler in all_handlers {
            handler(key, &value, &prev);
        }
    }

    fn get_sources(&self, key: ConfigKey) -> Vec<ConfigSource> {
        self.lock()
            .store
            .get(&key)
            .map(|entry| entry.sources.clone())
            .unwrap_or_default()
    }

    fn merge(&self, config: &Value, scope: ConfigScope) {
        let section = |name: &str| config.get(name);
        let field = |name: &str, key: &str| section(name).and_then(|value| value.get(key));
        let set = |key: ConfigKey, value: &Value| self.set(key, value.clone(), scope, None);

        if let Some(value) = field("modelStream", "idleTimeoutMs") {
            set(ConfigKey::ModelStreamIdleTimeout, value);
        }
        if is_truthy(section("permission")) {
            if let Some(value) = field("permission", "mode").filter(|v| is_truthy(Some(v))) {
                set(ConfigKey::PermissionMode, value);
            }
            if let Some(value) = field("permission", "allowedTools").filter(|v| is_truthy(Some(v)))
            {
                set(ConfigKey::PermissionAllowedTools, value);
            }
            if let Some(value) =
                field("permission", "disallowedTools").filter(|v| is_truthy(Some(v)))
            {
                set(ConfigKey::PermissionDisallowedTools, value);
            }
            if let Some(value) = field("permission", "autoApproveHighRisk") {
                set(ConfigKey::PermissionAutoApproveHighRisk, value);
            }
            if let Some(value) = field("permission", "allowMediumRiskInAuto") {
                set(ConfigKey::PermissionAllowMediumRiskInAuto, value);
            }
        }
        if is_truthy(section("storage")) {
            if let Some(value) = field("storage", "dir").filter(|v| is_truthy(Some(v))) {
                set(ConfigKey::StorageDir, value);
            }
            if let Some(value) = field("storage", "sessionDbPath").filter(|v| is_truthy(Some(v))) {
                set(ConfigKey::StorageSessionDbPath, value);
            }
        }
        if is_truthy(section("network")) {
            for (name, key) in [
                ("httpProxy", ConfigKey::HttpProxy),
                ("noProxy", ConfigKey::NoProxy),
                ("caCertFile", ConfigKey::CaCertFile),
                ("timeout", ConfigKey::HttpTimeout),
            ] {
                if let Some(value) = field("network", name) {
                    set(key, value);
                }
            }
        }
        if is_truthy(section("features")) {
            for (name, key) in [
                ("compact", ConfigKey::FeatureCompact),
                ("rewind", ConfigKey::FeatureRewind),
                ("subagent", ConfigKey::FeatureSubagent),
                ("memory", ConfigKey::FeatureMemory),
                ("skill", ConfigKey::FeatureSkill),
                ("mcp", ConfigKey::FeatureMcp),
            ] {
                if let Some(value) = field("features", name) {
                    set(key, value);
                }
            }
        }
        if is_truthy(section("memory"))
            && let Some(value) = field("memory", "use")
        {
            set(ConfigKey::MemoryUse, value);
        }
        if is_truthy(section("mcp"))
            && let Some(value) = field("mcp", "servers")
        {
            set(ConfigKey::McpServers, value);
        }
        if is_truthy(section("plugins")) {
            for (name, key) in [
                ("enabled", ConfigKey::PluginsEnabled),
                ("dirs", ConfigKey::PluginsDirs),
                ("enabledPlugins", ConfigKey::PluginsEnabledPlugins),
                (
                    "extraKnownMarketplaces",
                    ConfigKey::PluginsExtraKnownMarketplaces,
                ),
                ("options", ConfigKey::PluginsOptions),
                ("suppressedBuiltins", ConfigKey::PluginsSuppressedBuiltins),
            ] {
                if let Some(value) = field("plugins", name) {
                    set(key, value);
                }
            }
        }
        if is_truthy(section("skills")) {
            for (name, key) in [
                ("enabled", ConfigKey::SkillsEnabled),
                ("includeInstructions", ConfigKey::SkillsIncludeInstructions),
                ("metadataBudget", ConfigKey::SkillsMetadataBudget),
                ("roots", ConfigKey::SkillsRoots),
            ] {
                if let Some(value) = field("skills", name) {
                    set(key, value);
                }
            }
        }
        if let Some(value) = section("skillOverrides") {
            set(ConfigKey::SkillOverrides, value);
        }
        if let Some(value) = section("commandOverrides") {
            set(ConfigKey::CommandOverrides, value);
        }
        if is_truthy(section("logging")) {
            if let Some(value) = field("logging", "level").filter(|v| is_truthy(Some(v))) {
                set(ConfigKey::LogLevel, value);
            }
            if let Some(value) = field("logging", "format") {
                set(ConfigKey::LogFormat, value);
            }
        }
        if is_truthy(section("toolConcurrency"))
            && let Some(value) = field("toolConcurrency", "maxConcurrency")
        {
            set(ConfigKey::ToolConcurrencyMax, value);
        }
        if is_truthy(section("modelAnomalyGuard")) {
            let previous = self
                .get(ConfigKey::ModelAnomalyGuard)
                .unwrap_or_else(|| default_runtime_config_json()["modelAnomalyGuard"].clone());
            let merged = spread(&[Some(&previous), section("modelAnomalyGuard")]);
            set(ConfigKey::ModelAnomalyGuard, &Value::Object(merged));
        }
        if let Some(hooks) = section("hooks").filter(|hooks| is_truthy(Some(hooks))) {
            let previous = self
                .get(ConfigKey::Hooks)
                .unwrap_or_else(|| default_runtime_config_json()["hooks"].clone());
            let mut merged = spread(&[Some(&previous), Some(hooks)]);
            let events = match hooks.get("events") {
                None | Some(Value::Null) => previous.get("events").cloned().unwrap_or(Value::Null),
                Some(events) => events.clone(),
            };
            merged.insert("events".to_owned(), events);
            set(ConfigKey::Hooks, &Value::Object(merged));
        }
        if let Some(value) = field("ui", "locale") {
            set(ConfigKey::UiLocale, value);
        }
        if let Some(value) = field("ui", "theme") {
            set(ConfigKey::UiTheme, value);
        }
    }

    fn subscribe(&self, key: ConfigKey, handler: Handler) -> u64 {
        let mut state = self.lock();
        state.next_id += 1;
        let id = state.next_id;
        state.observers.entry(key).or_default().push((id, handler));
        id
    }

    fn unsubscribe(&self, key: ConfigKey, id: u64) {
        if let Some(list) = self.lock().observers.get_mut(&key) {
            list.retain(|(entry, _)| *entry != id);
        }
    }

    fn subscribe_all(&self, handler: AllHandler) -> u64 {
        let mut state = self.lock();
        state.next_id += 1;
        let id = state.next_id;
        state.all_handlers.push((id, handler));
        id
    }

    fn unsubscribe_all(&self, id: u64) {
        self.lock().all_handlers.retain(|(entry, _)| *entry != id);
    }
}

// ============================================================
// Config Port Implementation
// ============================================================

/// The configuration port over one store.
pub struct ConfigPortImpl {
    store: Arc<ConfigStore>,
}

struct StoreObserver {
    store: Arc<ConfigStore>,
}

impl ConfigObserver for StoreObserver {
    fn subscribe(&self, key: ConfigKey, handler: ConfigChangeHandler) -> Unsubscribe {
        let id = self.store.subscribe(key, Arc::from(handler));
        let store = self.store.clone();
        Box::new(move || store.unsubscribe(key, id))
    }

    fn subscribe_all(&self, handler: ConfigAnyChangeHandler) -> Unsubscribe {
        let id = self.store.subscribe_all(Arc::from(handler));
        let store = self.store.clone();
        Box::new(move || store.unsubscribe_all(id))
    }
}

impl ConfigPortImpl {
    /// A port whose store starts from `initial` (default: `DefaultRuntimeConfig`), merged at the
    /// system scope.
    pub fn new(initial: Option<&Value>) -> ConfigPortImpl {
        let store = Arc::new(ConfigStore::default());
        match initial {
            Some(initial) => store.merge(initial, ConfigScope::System),
            None => store.merge(&default_runtime_config_json(), ConfigScope::System),
        }
        ConfigPortImpl { store }
    }

    /// The value of a key: the stored value, else its default, else the original's error.
    pub fn try_get(&self, key: ConfigKey) -> Result<Value, ConfigKeyNotFound> {
        self.store
            .get(key)
            .or_else(|| get_default_value(key))
            .ok_or(ConfigKeyNotFound { key })
    }

    fn stored_or(&self, key: ConfigKey, default: &Value) -> Value {
        self.store.get(key).unwrap_or_else(|| default.clone())
    }

    /// `getAll()` as the JavaScript object, in its key order.
    pub fn get_all_json(&self) -> Value {
        let defaults = default_runtime_config_json();
        let d = |section: &str, key: &str| defaults[section][key].clone();
        let get = |key: ConfigKey| self.try_get(key).unwrap_or(Value::Null);
        let mut network = Map::new();
        for (name, key) in [
            ("httpProxy", ConfigKey::HttpProxy),
            ("noProxy", ConfigKey::NoProxy),
            ("caCertFile", ConfigKey::CaCertFile),
        ] {
            if let Some(value) = self.store.get(key) {
                network.insert(name.to_owned(), value);
            }
        }
        network.insert(
            "timeout".to_owned(),
            self.stored_or(ConfigKey::HttpTimeout, &d("network", "timeout")),
        );
        json!({
            "modelStream": {
                "idleTimeoutMs": self.stored_or(ConfigKey::ModelStreamIdleTimeout, &d("modelStream", "idleTimeoutMs")),
            },
            "permission": {
                "mode": get(ConfigKey::PermissionMode),
                "allowedTools": get(ConfigKey::PermissionAllowedTools),
                "disallowedTools": get(ConfigKey::PermissionDisallowedTools),
                "autoApproveHighRisk": get(ConfigKey::PermissionAutoApproveHighRisk),
                "allowMediumRiskInAuto": get(ConfigKey::PermissionAllowMediumRiskInAuto),
            },
            "storage": {
                "dir": self.stored_or(ConfigKey::StorageDir, &d("storage", "dir")),
                "sessionDbPath": self.stored_or(ConfigKey::StorageSessionDbPath, &d("storage", "sessionDbPath")),
            },
            "network": network,
            "features": {
                "compact": self.stored_or(ConfigKey::FeatureCompact, &Value::Bool(true)),
                "rewind": self.stored_or(ConfigKey::FeatureRewind, &Value::Bool(true)),
                "subagent": self.stored_or(ConfigKey::FeatureSubagent, &Value::Bool(true)),
                "memory": self.stored_or(ConfigKey::FeatureMemory, &Value::Bool(true)),
                "skill": self.stored_or(ConfigKey::FeatureSkill, &Value::Bool(true)),
                "mcp": self.stored_or(ConfigKey::FeatureMcp, &Value::Bool(true)),
            },
            "memory": { "use": self.stored_or(ConfigKey::MemoryUse, &d("memory", "use")) },
            "mcp": { "servers": self.stored_or(ConfigKey::McpServers, &d("mcp", "servers")) },
            "plugins": {
                "dirs": self.stored_or(ConfigKey::PluginsDirs, &d("plugins", "dirs")),
                "enabled": self.stored_or(ConfigKey::PluginsEnabled, &d("plugins", "enabled")),
                "enabledPlugins": self.stored_or(ConfigKey::PluginsEnabledPlugins, &d("plugins", "enabledPlugins")),
                "extraKnownMarketplaces": self.stored_or(ConfigKey::PluginsExtraKnownMarketplaces, &d("plugins", "extraKnownMarketplaces")),
                "options": self.stored_or(ConfigKey::PluginsOptions, &d("plugins", "options")),
                "suppressedBuiltins": self.stored_or(ConfigKey::PluginsSuppressedBuiltins, &d("plugins", "suppressedBuiltins")),
            },
            "skills": {
                "enabled": self.stored_or(ConfigKey::SkillsEnabled, &Value::Bool(true)),
                "includeInstructions": self.stored_or(ConfigKey::SkillsIncludeInstructions, &Value::Bool(true)),
                "metadataBudget": self.stored_or(ConfigKey::SkillsMetadataBudget, &d("skills", "metadataBudget")),
                "roots": self.stored_or(ConfigKey::SkillsRoots, &d("skills", "roots")),
            },
            "skillOverrides": self.stored_or(ConfigKey::SkillOverrides, &defaults["skillOverrides"]),
            "commandOverrides": self.stored_or(ConfigKey::CommandOverrides, &defaults["commandOverrides"]),
            "logging": {
                "level": self.stored_or(ConfigKey::LogLevel, &Value::from("info")),
                "format": self.stored_or(ConfigKey::LogFormat, &d("logging", "format")),
            },
            "toolConcurrency": {
                "maxConcurrency": self.stored_or(ConfigKey::ToolConcurrencyMax, &d("toolConcurrency", "maxConcurrency")),
            },
            "modelAnomalyGuard": self.stored_or(ConfigKey::ModelAnomalyGuard, &defaults["modelAnomalyGuard"]),
            "hooks": self.stored_or(ConfigKey::Hooks, &defaults["hooks"]),
            "ui": {
                "locale": self.stored_or(ConfigKey::UiLocale, &d("ui", "locale")),
                "theme": self.stored_or(ConfigKey::UiTheme, &d("ui", "theme")),
            },
        })
    }

    /// `getAll()` in the contract's types, or the error of a value they cannot hold.
    pub fn get_all_checked(&self) -> Result<RuntimeConfig, serde_json::Error> {
        let mut value = self.get_all_json();
        integralize_runtime_numbers(&mut value);
        serde_json::from_value(value)
    }

    /// Merges a patch given as the JavaScript object.
    pub fn merge_json(&self, config: &Value, scope: ConfigScope) {
        self.store.merge(config, scope);
    }
}

impl ConfigPort for ConfigPortImpl {
    fn get(&self, key: ConfigKey) -> ConfigValue {
        self.try_get(key).unwrap_or(Value::Null)
    }

    fn get_all(&self) -> RuntimeConfig {
        self.get_all_checked()
            .unwrap_or_else(|_| default_runtime_config())
    }

    fn has(&self, key: ConfigKey) -> bool {
        self.store.has(key) || get_default_value(key).is_some()
    }

    fn set(&self, key: ConfigKey, value: ConfigValue) {
        // Runtime changes are always session scope.
        self.store.set(key, value, ConfigScope::Session, None);
    }

    fn observe(&self) -> Arc<dyn ConfigObserver> {
        Arc::new(StoreObserver {
            store: self.store.clone(),
        })
    }

    fn get_sources(&self, key: ConfigKey) -> Vec<ConfigSource> {
        self.store.get_sources(key)
    }

    fn merge(&self, config: &RuntimeConfigPatch, scope: ConfigScope) {
        let value = serde_json::to_value(config).unwrap_or_else(|_| Value::Object(Map::new()));
        self.store.merge(&value, scope);
    }
}

// ============================================================
// Helpers
// ============================================================

/// The default of a key (none for `skill` and `command`, as in the original's switch).
fn get_default_value(key: ConfigKey) -> Option<Value> {
    if matches!(key, ConfigKey::SkillOverrides | ConfigKey::CommandOverrides) {
        return None;
    }
    let defaults = default_runtime_config_json();
    let mut value = &defaults;
    for segment in key.as_str().split('.') {
        value = value.get(segment)?;
    }
    Some(value.clone())
}

/// Truncates the fractional numbers of the fields the contract types hold as integers.
fn integralize_runtime_numbers(config: &mut Value) {
    fn integral(value: &mut Value) {
        if let Value::Number(number) = value
            && number.is_f64()
        {
            let n = number.as_f64().unwrap_or(0.0);
            // `as` truncates toward zero and saturates at the i64 range.
            *value = Value::from(n.trunc() as i64);
        }
    }
    fn at(config: &mut Value, path: &[&str]) {
        let mut value = config;
        for segment in path {
            match value.get_mut(*segment) {
                Some(next) => value = next,
                None => return,
            }
        }
        integral(value);
    }
    for path in [
        &["modelStream", "idleTimeoutMs"][..],
        &["network", "timeout"],
        &["skills", "metadataBudget"],
        &["toolConcurrency", "maxConcurrency"],
        &["modelAnomalyGuard", "toolCallWarningThreshold"],
        &["modelAnomalyGuard", "repeatedToolCallWarningThreshold"],
        &["modelAnomalyGuard", "maxBudgetWarningsPerTurn"],
        &["hooks", "timeoutMs"],
        &["hooks", "maxOutputBytes"],
    ] {
        at(config, path);
    }
    if let Some(Value::Object(servers)) = config.pointer_mut("/mcp/servers") {
        for server in servers.values_mut() {
            if let Some(timeout) = server.get_mut("timeoutMs") {
                integral(timeout);
            }
        }
    }
    if let Some(Value::Object(events)) = config.pointer_mut("/hooks/events") {
        for matchers in events.values_mut() {
            for matcher in matchers.as_array_mut().into_iter().flatten() {
                let hooks = matcher.get_mut("hooks").and_then(Value::as_array_mut);
                for hook in hooks.into_iter().flatten() {
                    for key in ["timeoutMs", "timeout"] {
                        if let Some(value) = hook.get_mut(key) {
                            integral(value);
                        }
                    }
                }
            }
        }
    }
}

// ============================================================
// Factory
// ============================================================

/// `createConfigPort(initial)`.
pub fn create_config_port(initial: Option<&Value>) -> ConfigPortImpl {
    ConfigPortImpl::new(initial)
}

#[cfg(test)]
mod tests {
    //! Pinned by `lanes/t4/port_probe.ts` section P (printout
    //! `scratch/port-out/1796185012887.txt`).

    use std::sync::Mutex;

    use zc_json::stringify::to_string;

    use super::*;

    #[test]
    fn the_default_json_equals_the_contract_default() {
        let typed = serde_json::to_value(default_runtime_config()).expect("serializes");
        assert_eq!(default_runtime_config_json(), typed);
    }

    #[test]
    fn get_has_set_subscriptions_and_sources_behave_as_the_original() {
        let port = create_config_port(None);
        let missing = port.try_get(ConfigKey::HttpProxy).expect_err("no default");
        assert_eq!(
            missing.to_string(),
            "Config key not found: network.httpProxy"
        );
        assert_eq!(port.get(ConfigKey::HttpProxy), Value::Null);
        assert_eq!(port.get(ConfigKey::SkillOverrides), json!({}));
        assert_eq!(port.get(ConfigKey::PermissionMode), json!("build"));
        let has: Vec<bool> = [
            ConfigKey::HttpProxy,
            ConfigKey::SkillOverrides,
            ConfigKey::CommandOverrides,
            ConfigKey::PermissionMode,
            ConfigKey::Hooks,
        ]
        .map(|key| port.has(key))
        .to_vec();
        assert_eq!(has, vec![false, true, true, true, true]);

        let calls: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = calls.clone();
        let off = port.observe().subscribe(
            ConfigKey::PermissionMode,
            Box::new(move |value, prev| {
                sink.lock().expect("lock").push(json!(["key", value, prev]));
            }),
        );
        let sink = calls.clone();
        let off_all = port
            .observe()
            .subscribe_all(Box::new(move |key, value, prev| {
                let prev = if prev.is_null() {
                    json!("UNDEF")
                } else {
                    prev.clone()
                };
                sink.lock()
                    .expect("lock")
                    .push(json!(["all", key.as_str(), value, prev]));
            }));
        port.set(ConfigKey::PermissionMode, json!("plan"));
        port.set(ConfigKey::HttpProxy, json!("http://127.0.0.1:1"));
        off();
        port.set(ConfigKey::PermissionMode, json!("edit"));
        off_all();
        port.set(ConfigKey::PermissionMode, json!("yolo"));
        assert_eq!(
            to_string(&Value::Array(calls.lock().expect("lock").clone())),
            r#"[["key","plan","build"],["all","permission.mode","plan","build"],["all","network.httpProxy","http://127.0.0.1:1","UNDEF"],["all","permission.mode","edit","plan"]]"#
        );
        assert_eq!(
            serde_json::to_string(&port.get_sources(ConfigKey::PermissionMode)).expect("json"),
            r#"[{"scope":"session","key":"permission.mode","value":"yolo"}]"#
        );
        assert!(port.get_sources(ConfigKey::NoProxy).is_empty());

        port.merge_json(
            &json!({ "modelAnomalyGuard": { "toolCallWarningThreshold": 5 } }),
            ConfigScope::User,
        );
        port.merge_json(&json!({ "hooks": { "enabled": true } }), ConfigScope::User);
        port.merge_json(
            &json!({ "storage": { "dir": "", "sessionDbPath": "/x/db" }, "permission": { "mode": "" }, "logging": { "level": "" } }),
            ConfigScope::User,
        );
        let all = port.get_all_json();
        assert_eq!(all["permission"]["mode"], json!("yolo"));
        assert_eq!(
            to_string(&all["storage"]),
            r#"{"dir":"~/.polybius","sessionDbPath":"/x/db"}"#
        );
        assert_eq!(
            to_string(&all["network"]),
            r#"{"httpProxy":"http://127.0.0.1:1","timeout":180000}"#
        );
        assert_eq!(
            serde_json::to_string(&port.get_sources(ConfigKey::ModelAnomalyGuard)).expect("json"),
            r#"[{"scope":"user","key":"modelAnomalyGuard","value":{"maxBudgetWarningsPerTurn":3,"repeatedToolCallWarningThreshold":3,"toolCallWarningThreshold":5}}]"#
        );
        assert_eq!(
            to_string(&all["hooks"]),
            r#"{"enabled":true,"events":{},"maxOutputBytes":32768,"timeoutMs":60000}"#
        );
    }

    #[test]
    fn an_empty_initial_patch_has_no_skill_overrides_but_the_default_view() {
        let empty = create_config_port(Some(&json!({})));
        let missing = empty
            .try_get(ConfigKey::SkillOverrides)
            .expect_err("no value");
        assert_eq!(missing.to_string(), "Config key not found: skill");
        let all = empty.get_all_json();
        assert_eq!(all, default_runtime_config_json());
    }

    #[test]
    fn the_typed_view_truncates_fractions_where_the_contract_holds_integers() {
        let port = create_config_port(None);
        port.merge_json(
            &json!({ "network": { "timeout": 1.5 }, "toolConcurrency": { "maxConcurrency": 0.5 } }),
            ConfigScope::User,
        );
        let typed = port
            .get_all_checked()
            .expect("the contract types hold the values");
        assert_eq!(typed.network.timeout, 1);
        assert_eq!(typed.tool_concurrency.max_concurrency, 0);
        assert_eq!(port.get_all_json()["network"]["timeout"], json!(1.5));
    }
}
