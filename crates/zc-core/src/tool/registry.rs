//! Port of `apps/zcode-cli/packages/core/src/tool/registry.ts`: the tool registry (registration
//! with compatibility aliases, lookup, metadata, the provider contracts of the visible tools)
//! and the provider description of a tool ([`tool_description_for_provider`]: the description,
//! then its model instructions as a `Usage:` list).
//!
//! Differences from the original:
//! - `ToolRegistry` is a trait with `&self` methods and [`create_tool_registry`] returns it as an
//!   `Arc`: the runtime and the executor's parallel calls share one registry. `ToolRegistryImpl`
//!   keeps its two maps behind one mutex that is held only for a lookup or a change, never while
//!   warning.
//! - An entry is stored and handed out as `Arc<ToolEntry>`: the original hands out the
//!   registered object itself (`toBe` in its tests).
//! - `console.warn` is a line on stderr, written after the lock is released.
//! - The original's private `toolDescriptionForProvider` is public: the chat screen builds its
//!   provider definitions with it.
//!
//! Every expected value in the tests is pinned by the original's
//! `tests/tool-registry-alias.test.ts` and by `lanes/t8/step2_probe.ts`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use zc_contracts::model::index::ModelToolContract;

use crate::tool::types::{ToolEntry, ToolMetadata};

// -----------------------------------------------
// Tool Registry Interface
// -----------------------------------------------

/// `ToolRegistry`.
pub trait ToolRegistry: Send + Sync {
    /// `register(entry, options?)`.
    fn register(&self, entry: ToolEntry, options: ToolRegistryRegisterOptions);
    /// `unregister(name)`: an alias, or a tool with every alias that targets it.
    fn unregister(&self, name: &str);
    /// `get(name)`: by name or alias.
    fn get(&self, name: &str) -> Option<Arc<ToolEntry>>;
    /// `has(name)`.
    fn has(&self, name: &str) -> bool;
    /// `list()`: the registered names, in registration order.
    fn list(&self) -> Vec<String>;
    /// `getMetadata(name)`.
    fn get_metadata(&self, name: &str) -> Option<ToolMetadata>;
    /// `toContracts()`: the contracts of the provider-visible tools, in registration order.
    fn to_contracts(&self) -> Vec<ModelToolContract>;
}

/// `ToolRegistryRegisterOptions`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolRegistryRegisterOptions {
    /// `silentDuplicateWarning`: no warning for a replaced tool or a refused alias.
    pub silent_duplicate_warning: Option<bool>,
}

// -----------------------------------------------
// Tool Registry Implementation
// -----------------------------------------------

/// `ToolRegistryImpl`.
#[derive(Default)]
pub struct ToolRegistryImpl {
    state: Mutex<ToolRegistryState>,
}

/// The two maps of `ToolRegistryImpl`.
#[derive(Default)]
struct ToolRegistryState {
    /// `aliases`: alias to canonical name (its order is never observed).
    aliases: HashMap<String, String>,
    /// `tools`.
    tools: ToolMap,
}

/// `Map<string, ToolEntry>` with JavaScript's order: insertion ordered, a key that is set again
/// keeps its place, a deleted key leaves the order.
#[derive(Default)]
struct ToolMap {
    order: Vec<String>,
    entries: HashMap<String, Arc<ToolEntry>>,
}

impl ToolMap {
    fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    fn get(&self, name: &str) -> Option<&Arc<ToolEntry>> {
        self.entries.get(name)
    }

    fn set(&mut self, name: String, entry: Arc<ToolEntry>) {
        if self.entries.insert(name.clone(), entry).is_none() {
            self.order.push(name);
        }
    }

    fn delete(&mut self, name: &str) {
        if self.entries.remove(name).is_some() {
            self.order.retain(|key| key != name);
        }
    }

    fn values(&self) -> impl Iterator<Item = &Arc<ToolEntry>> {
        self.order.iter().filter_map(|name| self.entries.get(name))
    }
}

impl ToolRegistryImpl {
    fn state(&self) -> MutexGuard<'_, ToolRegistryState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl ToolRegistry for ToolRegistryImpl {
    fn register(&self, entry: ToolEntry, options: ToolRegistryRegisterOptions) {
        let silent = options.silent_duplicate_warning == Some(true);
        let name = entry.metadata.name.clone();
        let mut warnings = Vec::new();
        {
            let mut state = self.state();
            let displaced_alias_target = state
                .aliases
                .get(&name)
                .filter(|target| !target.is_empty())
                .cloned();
            if let Some(displaced_alias_target) = displaced_alias_target {
                // If an alias won over a canonical name at lookup, a real tool of the same name
                // registered later would stay hidden behind the old alias. The canonical name
                // always wins, with a warning, so that a compatibility alias never changes a
                // tool's identity.
                state.aliases.remove(&name);
                if !silent {
                    warnings.push(format!(
                        "Tool {name} replaces alias previously targeting {displaced_alias_target}"
                    ));
                }
            }
            if state.tools.has(&name) && !silent {
                warnings.push(format!("Tool {name} already registered, overwriting"));
            }
            state.aliases.retain(|_, target| *target != name);
            let aliases = entry.aliases.clone();
            state.tools.set(name.clone(), Arc::new(entry));
            for alias in aliases {
                let existing_alias_target = state.aliases.get(&alias);
                if alias == name
                    || state.tools.has(&alias)
                    || existing_alias_target.is_some_and(|target| *target != name)
                {
                    // A compatibility alias that silently replaced a canonical name or another
                    // alias would route a call to the wrong permissions and handler. On a
                    // conflict the alias is refused and the registered identity kept.
                    if !silent {
                        warnings.push(format!(
                            "Tool alias {alias} conflicts with an existing tool or alias; skipping"
                        ));
                    }
                    continue;
                }
                state.aliases.insert(alias, name.clone());
            }
        }
        for warning in warnings {
            eprintln!("{warning}");
        }
    }

    fn unregister(&self, name: &str) {
        let mut state = self.state();
        let is_alias = state
            .aliases
            .get(name)
            .is_some_and(|target| !target.is_empty());
        if is_alias {
            state.aliases.remove(name);
            return;
        }

        state.tools.delete(name);
        state.aliases.retain(|_, target| target != name);
    }

    fn get(&self, name: &str) -> Option<Arc<ToolEntry>> {
        let state = self.state();
        let key = state.aliases.get(name).map_or(name, String::as_str);
        state.tools.get(key).cloned()
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    fn list(&self) -> Vec<String> {
        self.state().tools.order.clone()
    }

    fn get_metadata(&self, name: &str) -> Option<ToolMetadata> {
        self.get(name).map(|entry| entry.metadata.clone())
    }

    fn to_contracts(&self) -> Vec<ModelToolContract> {
        let entries: Vec<Arc<ToolEntry>> = self.state().tools.values().cloned().collect();
        entries
            .iter()
            .filter(|entry| entry.metadata.provider_visible != Some(false))
            .map(|entry| ModelToolContract {
                defer_loading: None,
                name: entry.metadata.name.clone(),
                description: tool_description_for_provider(&entry.metadata),
                capability: Some(entry.declaration.capability.clone()),
                execution_mode: entry.declaration.execution_mode,
                provider_native: entry.declaration.provider_native.clone(),
                input_schema: entry.declaration.input_schema.clone(),
                output_schema: Some(entry.declaration.output_schema.clone()),
                strict: entry.declaration.strict,
                read_only: Some(entry.metadata.read_only),
                destructive: Some(entry.metadata.destructive),
                concurrent_safe: Some(entry.metadata.concurrent_safe),
                requires_user_interaction: entry
                    .declaration
                    .requires_user_interaction
                    .or(entry.metadata.requires_user_interaction),
                max_output_bytes: entry.metadata.max_output_bytes,
                timeout_ms: entry.metadata.timeout_ms,
                needs_approval: Some(entry.metadata.needs_approval),
                side_effect_scope: Some(entry.metadata.side_effect_scope),
                permission: Some(entry.declaration.permission.clone()),
                result_budget: Some(entry.declaration.result_budget),
                execute: None,
            })
            .collect()
    }
}

/// The description the provider gets: `description`, then a blank line and `Usage:` with one
/// `- ` line per non-empty trimmed model instruction; only the usage when the description is
/// empty; the description alone without instructions.
pub fn tool_description_for_provider(metadata: &ToolMetadata) -> Option<String> {
    let instructions: Vec<&str> = metadata
        .model_instructions
        .iter()
        .flatten()
        .map(|line| line.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|line| !line.is_empty())
        .collect();
    if instructions.is_empty() {
        return metadata.description.clone();
    }
    let usage = std::iter::once("Usage:".to_string())
        .chain(
            instructions
                .iter()
                .map(|instruction| format!("- {instruction}")),
        )
        .collect::<Vec<_>>()
        .join("\n");
    Some(match metadata.description.as_deref() {
        Some(description) if !description.is_empty() => format!("{description}\n\n{usage}"),
        _ => usage,
    })
}

// -----------------------------------------------
// Factory
// -----------------------------------------------

/// `createToolRegistry()`.
pub fn create_tool_registry() -> Arc<dyn ToolRegistry> {
    Arc::new(ToolRegistryImpl::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::glob::glob_tool_entry;
    use crate::tool::handlers::plan_mode::enter_plan_mode_tool_entry;

    fn named(mut entry: ToolEntry, name: &str, aliases: &[&str]) -> ToolEntry {
        entry.metadata.name = name.to_string();
        entry.aliases = aliases.iter().map(|alias| alias.to_string()).collect();
        entry
    }

    fn name_of(registry: &dyn ToolRegistry, name: &str) -> Option<String> {
        registry.get(name).map(|entry| entry.metadata.name.clone())
    }

    fn silent() -> ToolRegistryRegisterOptions {
        ToolRegistryRegisterOptions {
            silent_duplicate_warning: Some(true),
        }
    }

    /// tests/tool-registry-alias.test.ts, first case (the names tell the two entries apart).
    #[test]
    fn a_new_alias_does_not_shadow_an_existing_canonical_tool() {
        let registry = create_tool_registry();
        let canonical = "mcp__computer_use__open_application";
        let official = "mcp__computer-use__open_application";
        registry.register(named(glob_tool_entry(), canonical, &[]), silent());
        registry.register(named(glob_tool_entry(), official, &[canonical]), silent());
        assert_eq!(name_of(&*registry, canonical).as_deref(), Some(canonical));
        assert_eq!(name_of(&*registry, official).as_deref(), Some(official));
    }

    /// tests/tool-registry-alias.test.ts, second case.
    #[test]
    fn a_later_canonical_registration_displaces_an_older_alias() {
        let registry = create_tool_registry();
        let canonical = "mcp__computer_use__open_application";
        let official = "mcp__computer-use__open_application";
        registry.register(named(glob_tool_entry(), official, &[canonical]), silent());
        registry.register(named(glob_tool_entry(), canonical, &[]), silent());
        assert_eq!(name_of(&*registry, canonical).as_deref(), Some(canonical));
        assert_eq!(name_of(&*registry, official).as_deref(), Some(official));
    }

    /// lanes/t8/step2_probe.ts `names` to `unregister_target` (the warnings it records are not
    /// observed here: they go to stderr).
    #[test]
    fn registration_aliases_and_unregistration_are_the_originals() {
        let registry = create_tool_registry();
        let glob = glob_tool_entry();
        let plan = enter_plan_mode_tool_entry();
        assert_eq!(
            [glob.metadata.name.as_str(), plan.metadata.name.as_str()],
            ["Glob", "EnterPlanMode"]
        );
        let list = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };

        registry.register(glob.clone(), silent());
        registry.register(plan.clone(), silent());
        registry.register(
            named(glob.clone(), "Glob", &["g1", "EnterPlanMode", "Glob"]),
            silent(),
        );
        assert_eq!(registry.list(), list(&["Glob", "EnterPlanMode"]));
        assert!(registry.has("g1"));

        registry.register(named(plan.clone(), "X", &["g1", "x1"]), silent());
        assert_eq!(registry.list(), list(&["Glob", "EnterPlanMode", "X"]));
        assert_eq!(name_of(&*registry, "g1").as_deref(), Some("Glob"));
        assert_eq!(name_of(&*registry, "x1").as_deref(), Some("X"));

        registry.register(named(glob.clone(), "x1", &[]), silent());
        assert_eq!(registry.list(), list(&["Glob", "EnterPlanMode", "X", "x1"]));
        assert_eq!(name_of(&*registry, "x1").as_deref(), Some("x1"));

        registry.register(glob.clone(), silent());
        assert_eq!(registry.list(), list(&["Glob", "EnterPlanMode", "X", "x1"]));
        assert!(!registry.has("g1"));

        registry.unregister("x1");
        assert_eq!(registry.list(), list(&["Glob", "EnterPlanMode", "X"]));
        assert!(!registry.has("x1"));

        registry.register(named(glob.clone(), "Glob", &["g2"]), silent());
        registry.unregister("g2");
        assert_eq!(registry.list(), list(&["Glob", "EnterPlanMode", "X"]));
        assert!(!registry.has("g2"));
        assert!(registry.has("Glob"));

        registry.unregister("Glob");
        assert_eq!(registry.list(), list(&["EnterPlanMode", "X"]));
        assert!(!registry.has("g1"));
        assert_eq!(
            registry
                .get_metadata("EnterPlanMode")
                .map(|metadata| metadata.name),
            Some("EnterPlanMode".to_string())
        );
        assert_eq!(registry.get_metadata("nope"), None);
    }

    /// lanes/t8/step2_probe.ts `contracts`: hidden tools are left out, the provider description
    /// carries the usage list, the entry's `requiresUserInteraction` wins over the metadata's.
    #[test]
    fn the_provider_contracts_are_the_originals() {
        let registry = create_tool_registry();
        let mut glob = glob_tool_entry();
        glob.metadata.description = Some("Find files.".to_string());
        glob.metadata.model_instructions = Some(
            ["  first  ", "", " ", "second"]
                .iter()
                .map(|line| line.to_string())
                .collect(),
        );
        glob.metadata.requires_user_interaction = Some(true);
        glob.metadata.max_output_bytes = Some(123);
        glob.metadata.timeout_ms = Some(456);
        glob.declaration.strict = Some(true);
        registry.register(glob, silent());
        let mut hidden = enter_plan_mode_tool_entry();
        hidden.metadata.provider_visible = Some(false);
        registry.register(hidden, silent());
        let mut p2 = named(enter_plan_mode_tool_entry(), "P2", &[]);
        p2.metadata.description = Some(String::new());
        p2.metadata.model_instructions = Some(vec!["only".to_string()]);
        p2.declaration.requires_user_interaction = Some(false);
        registry.register(p2, silent());

        let expected = r#"[{"name":"Glob","description":"Find files.\n\nUsage:\n- first\n- second","capability":"Find files by glob pattern through the file-system adapter without reading file contents","inputSchema":{"type":"object","properties":{"pattern":{"type":"string","description":"The glob pattern to match files against"},"path":{"type":"string","description":"The directory to search in. If not specified, the current working directory will be used. IMPORTANT: Omit this field to use the default directory. DO NOT enter \"undefined\" or \"null\" - simply omit it for the default behavior. Must be a valid directory path if provided."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"},"outputSchema":{"type":"object","properties":{"durationMs":{"type":"integer","minimum":0},"numFiles":{"type":"integer","minimum":0},"filenames":{"type":"array","items":{"type":"string"}},"truncated":{"type":"boolean"}},"required":["durationMs","numFiles","filenames","truncated"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"},"strict":true,"readOnly":true,"destructive":false,"concurrentSafe":true,"requiresUserInteraction":true,"maxOutputBytes":123,"timeoutMs":456,"needsApproval":false,"sideEffectScope":"none","permission":{"permission":"read","reason":"Glob only lists file paths and has no external side effects","riskLevel":"low","sideEffectScope":"none","needsApproval":false,"patternSources":["path","input"],"alwaysAllowPatternSources":["path","input"],"denyPriority":"beforeAsk"},"resultBudget":{"maxInlineBytes":100000,"maxModelBytes":100000,"strategy":"artifact","preview":{"maxBytes":100000,"direction":"head"},"artifact":{"enabled":true,"retention":"session"}}},{"name":"P2","description":"Usage:\n- only","capability":"Enter read-only planning mode before implementation","inputSchema":{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"},"outputSchema":{"type":"object","properties":{"message":{"type":"string","minLength":1,"description":"Confirmation that plan mode was entered."},"previousMode":{"type":"string","enum":["plan","build","edit","yolo","guarded","auto"],"description":"Session mode before EnterPlanMode ran."},"mode":{"type":"string","enum":["plan","build","edit","yolo","guarded","auto"],"description":"Current permission mode."},"planEnabled":{"type":"boolean"},"previousPlanEnabled":{"type":"boolean"}},"required":["message","previousMode","mode"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"},"readOnly":false,"destructive":false,"concurrentSafe":false,"requiresUserInteraction":false,"maxOutputBytes":100000,"timeoutMs":30000,"needsApproval":false,"sideEffectScope":"session","permission":{"permission":"plan.enter","reason":"EnterPlanMode changes session mode to plan","riskLevel":"low","sideEffectScope":"session","needsApproval":false,"patternSources":["toolName","input"],"alwaysAllowPatternSources":["toolName"],"denyPriority":"beforeAsk"},"resultBudget":{"maxInlineBytes":100000,"maxModelBytes":100000,"strategy":"truncate","preview":{"maxBytes":100000,"direction":"head"}}}]"#;
        assert_eq!(
            serde_json::to_string(&registry.to_contracts()).expect("contracts serialize"),
            expected
        );
    }
}
