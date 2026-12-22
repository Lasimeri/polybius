//! Port of `apps/zcode-cli/packages/core/src/subagent/persistent-memory.ts` (110 lines): the
//! persistent memory of a custom agent (its root per scope, the Write and Edit tools a memory
//! agent needs, and the memory prompt of a child launch).
//!
//! Differences from the original:
//! - The anonymous input objects are [`ResolvePersistentAgentMemoryRootInput`] and
//!   `LoadPersistentAgentMemoryInput`; `join` and `resolve` of `node:path` are the POSIX ones of
//!   `runtime::deps`.
//! - `withPersistentAgentMemoryTools` answers `Cow::Borrowed` where the original returns the
//!   same object, so the projection keeps the snapshot itself when no profile changed (the
//!   original's identity check).
//! - `loadPersistentAgentMemory` calls `ensureMemoryDirectoryExists` (`memory/directory.rs`)
//!   and `buildPersistentAgentMemoryPrompt` (`subagent/persistent_memory_prompt.rs`).
//!
//! The tests are the original's `tests/persistent-agent-memory.test.ts` cases that need no
//! prompt or file system.

use std::borrow::Cow;

use std::sync::Arc;

use zc_contracts::interfaces::file_system_port::{
    FileSystemOperationOptions, FileSystemPort, FileSystemReadTextRequest,
};
use zc_contracts::logging::logger::Logger;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::memory::directory::ensure_memory_directory_exists;
use crate::runtime::deps::{join, resolve_path};
use crate::runtime::types::MemoryRuntimeConfig;
use crate::subagent::definitions::AgentDefinitionsSnapshot;
use crate::subagent::persistent_memory_prompt::{
    BuildPersistentAgentMemoryPromptInput, build_persistent_agent_memory_prompt,
};
use crate::subagent::profile::{AgentMemoryScope, AgentProfile};

const PERSISTENT_MEMORY_TOOLS: [&str; 2] = ["Write", "Edit"];

/// `sanitizePersistentAgentMemoryKey`: every UTF-16 unit outside `[a-zA-Z0-9_-]` becomes `-`.
pub fn sanitize_persistent_agent_memory_key(agent_name: &str) -> String {
    let mut key = String::with_capacity(agent_name.len());
    for character in agent_name.chars() {
        if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
            key.push(character);
        } else {
            // The pattern has no `u` flag: a character outside the BMP is two units, two dashes.
            for _ in 0..character.len_utf16() {
                key.push('-');
            }
        }
    }
    if key.is_empty() {
        "unknown".to_string()
    } else {
        key
    }
}

/// The input of [`resolve_persistent_agent_memory_root`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvePersistentAgentMemoryRootInput<'a> {
    /// `agentName`
    pub agent_name: &'a str,
    /// `scope`
    pub scope: AgentMemoryScope,
    /// `storageRoot`
    pub storage_root: &'a str,
    /// `workspaceRoot`
    pub workspace_root: &'a str,
}

/// `resolvePersistentAgentMemoryRoot`.
pub fn resolve_persistent_agent_memory_root(
    input: ResolvePersistentAgentMemoryRootInput<'_>,
) -> String {
    let agent_key = sanitize_persistent_agent_memory_key(input.agent_name);
    if input.scope == AgentMemoryScope::User {
        return join(&[input.storage_root, "agent-memory", &agent_key]);
    }
    let workspace = resolve_path(&[input.workspace_root]);
    // Ruling R-ROOT-1: the memory is kept under `.polybius/` (the original's is `.zcode/`; see
    // [`original_persistent_agent_memory_root`]).
    join(&[
        &workspace,
        zc_shared::project_names::PROJECT_DIR_NAME,
        project_memory_dir(input.scope),
        &agent_key,
    ])
}

fn project_memory_dir(scope: AgentMemoryScope) -> &'static str {
    if scope == AgentMemoryScope::Project {
        "agent-memory"
    } else {
        "agent-memory-local"
    }
}

/// The original's memory root of a project or local scope (`.zcode/agent-memory...`), `None`
/// for the user scope and when the workspace is the home directory (ruling R-ROOT-2).
pub fn original_persistent_agent_memory_root(
    input: ResolvePersistentAgentMemoryRootInput<'_>,
) -> Option<String> {
    if input.scope == AgentMemoryScope::User {
        return None;
    }
    let workspace = resolve_path(&[input.workspace_root]);
    if zc_shared::project_names::read_dir_names(std::path::Path::new(&workspace)).len() < 2 {
        return None;
    }
    Some(join(&[
        &workspace,
        zc_shared::project_names::ORIGINAL_PROJECT_DIR_NAME,
        project_memory_dir(input.scope),
        &sanitize_persistent_agent_memory_key(input.agent_name),
    ]))
}

fn is_persistent_agent_memory_enabled(memory: Option<&MemoryRuntimeConfig>) -> bool {
    memory.is_some_and(|memory| {
        memory.enabled == Some(true)
            && memory.use_ != Some(false)
            && memory
                .storage_root
                .as_deref()
                .is_some_and(|storage_root| !storage_root.is_empty())
    })
}

fn with_persistent_agent_memory_tools(profile: &AgentProfile) -> Cow<'_, AgentProfile> {
    let Some(profile_tools) = profile.tools.as_ref().filter(|_| profile.memory.is_some()) else {
        return Cow::Borrowed(profile);
    };

    let mut tools = profile_tools.clone();
    for tool in PERSISTENT_MEMORY_TOOLS {
        if !tools.iter().any(|existing| existing == tool) {
            tools.push(tool.to_string());
        }
    }
    if tools.len() == profile_tools.len() {
        Cow::Borrowed(profile)
    } else {
        Cow::Owned(AgentProfile {
            tools: Some(tools),
            ..profile.clone()
        })
    }
}

/// `projectPersistentAgentMemoryTools`: every memory agent with an explicit tool list also
/// gets Write and Edit; the snapshot itself comes back when nothing changed.
pub fn project_persistent_agent_memory_tools(
    definitions: AgentDefinitionsSnapshot,
    memory: Option<&MemoryRuntimeConfig>,
) -> AgentDefinitionsSnapshot {
    if !is_persistent_agent_memory_enabled(memory) {
        return definitions;
    }
    let profiles = &definitions.active_agents;

    let projected: Vec<Cow<'_, AgentProfile>> = profiles
        .iter()
        .map(with_persistent_agent_memory_tools)
        .collect();
    if projected
        .iter()
        .all(|profile| matches!(profile, Cow::Borrowed(_)))
    {
        return definitions;
    }
    // `{ ...definitions, activeAgents: projected }`: the snapshot has no other field.
    AgentDefinitionsSnapshot {
        active_agents: projected.into_iter().map(Cow::into_owned).collect(),
    }
}

/// `PersistentAgentMemory`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistentAgentMemory {
    /// `rootDir`
    pub root_dir: String,
    /// `prompt`
    pub prompt: String,
}

/// The input of `load_persistent_agent_memory`.
pub struct LoadPersistentAgentMemoryInput<'a> {
    /// `fileSystemPort`
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// `memory`
    pub memory: Option<&'a MemoryRuntimeConfig>,
    /// `logger?`
    pub logger: Option<&'a dyn Logger>,
    /// `profile`
    pub profile: &'a AgentProfile,
    /// `traceContext?`
    pub trace_context: Option<&'a TraceContext>,
    /// `workspaceRoot`
    pub workspace_root: &'a str,
    /// Stops the file reads.
    pub cancel: &'a CancelToken,
}

/// `loadPersistentAgentMemory`: the memory root and prompt of a memory agent's child launch.
pub fn load_persistent_agent_memory(
    input: LoadPersistentAgentMemoryInput<'_>,
) -> Option<PersistentAgentMemory> {
    let scope = input.profile.memory?;
    let file_system_port = input.file_system_port.as_ref()?;
    if !is_persistent_agent_memory_enabled(input.memory) {
        return None;
    }
    let storage_root = input.memory?.storage_root.as_deref()?;

    let root_input = ResolvePersistentAgentMemoryRootInput {
        agent_name: &input.profile.name,
        scope,
        storage_root,
        workspace_root: input.workspace_root,
    };
    let root_dir = resolve_persistent_agent_memory_root(root_input);
    // Ruling R-ROOT-3: a memory that exists only under the original's `.zcode/` is copied to
    // this program's root before the root is created, so the agent keeps it and every write
    // lands under `.polybius/`; the original's files are only read.
    if let Some(original) = original_persistent_agent_memory_root(root_input) {
        let _ = zc_shared::project_names::seed_dir_from_original(
            std::path::Path::new(&root_dir),
            std::path::Path::new(&original),
        );
    }
    ensure_memory_directory_exists(
        file_system_port.as_ref(),
        &root_dir,
        input.trace_context,
        input.logger,
    );

    // A missing or unreadable MEMORY.md uses the baseline's empty index text.
    let index_content = file_system_port
        .read_text_file(
            &FileSystemReadTextRequest {
                path: join(&[&root_dir, "MEMORY.md"]),
                encoding: None,
                max_bytes: None,
                trace: None,
            },
            &FileSystemOperationOptions::default(),
            input.cancel,
        )
        .map(|result| result.content)
        .unwrap_or_default();

    Some(PersistentAgentMemory {
        prompt: build_persistent_agent_memory_prompt(BuildPersistentAgentMemoryPromptInput {
            index_content: &index_content,
            root_dir: &root_dir,
            scope,
        }),
        root_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subagent::profile::format_agent_profiles_for_prompt;

    fn root(scope: AgentMemoryScope) -> String {
        resolve_persistent_agent_memory_root(ResolvePersistentAgentMemoryRootInput {
            agent_name: "reviewer/a b",
            scope,
            storage_root: "/storage",
            workspace_root: "/workspace/app",
        })
    }

    fn custom_profile(memory: Option<AgentMemoryScope>, tools: Option<&[&str]>) -> AgentProfile {
        let mut profile: AgentProfile = serde_json::from_value(serde_json::json!({
            "description": "Review changes.",
            "name": "reviewer/a b",
            "source": "project",
            "systemPrompt": "Review carefully.",
        }))
        .expect("the test profile parses");
        profile.memory = memory;
        profile.tools = tools.map(|tools| tools.iter().map(|tool| tool.to_string()).collect());
        profile
    }

    // tests/persistent-agent-memory.test.ts
    #[test]
    fn uses_the_exact_agent_key_replacement_and_three_zcode_scope_roots() {
        assert_eq!(
            sanitize_persistent_agent_memory_key("reviewer/a b"),
            "reviewer-a-b"
        );
        assert_eq!(
            sanitize_persistent_agent_memory_key("review\u{1F600}agent"),
            "review--agent"
        );
        assert_eq!(sanitize_persistent_agent_memory_key("!!!"), "---");
        assert_eq!(sanitize_persistent_agent_memory_key(""), "unknown");

        assert_eq!(
            root(AgentMemoryScope::User),
            "/storage/agent-memory/reviewer-a-b"
        );
        // The original's rows, with the project directory mapped to this program's (R-ROOT-1).
        let ported = |row: &str| {
            zc_shared::project_names::port_path(std::path::Path::new(row))
                .display()
                .to_string()
        };
        assert_eq!(
            root(AgentMemoryScope::Project),
            ported("/workspace/app/.zcode/agent-memory/reviewer-a-b")
        );
        assert_eq!(
            root(AgentMemoryScope::Local),
            ported("/workspace/app/.zcode/agent-memory-local/reviewer-a-b")
        );
    }

    #[test]
    fn adds_only_write_and_edit_for_explicit_tools_then_keeps_existing_filtering() {
        let mut profile = custom_profile(Some(AgentMemoryScope::Project), Some(&["Grep"]));
        profile.disallowed_tools = Some(vec!["Edit".to_string()]);
        let definitions = AgentDefinitionsSnapshot {
            active_agents: vec![profile.clone()],
        };
        let memory = MemoryRuntimeConfig {
            enabled: Some(true),
            storage_root: Some("/storage".to_string()),
            use_: Some(true),
            ..MemoryRuntimeConfig::default()
        };
        let projected = project_persistent_agent_memory_tools(definitions.clone(), Some(&memory))
            .active_agents[0]
            .clone();

        assert_eq!(
            projected.tools.as_deref(),
            Some(["Grep".to_string(), "Write".to_string(), "Edit".to_string()].as_slice())
        );
        assert!(
            format_agent_profiles_for_prompt(std::slice::from_ref(&projected), None)
                .unwrap_or_default()
                .contains("- reviewer/a b: Review changes. (Tools: Grep, Write)")
        );
        let disabled = MemoryRuntimeConfig {
            enabled: Some(false),
            ..memory.clone()
        };
        assert_eq!(
            project_persistent_agent_memory_tools(definitions.clone(), Some(&disabled)),
            definitions
        );
        assert_eq!(
            project_persistent_agent_memory_tools(definitions.clone(), None),
            definitions
        );
        let no_storage = MemoryRuntimeConfig {
            storage_root: Some(String::new()),
            ..memory.clone()
        };
        assert_eq!(
            project_persistent_agent_memory_tools(definitions.clone(), Some(&no_storage)),
            definitions
        );
        let without_tools = AgentDefinitionsSnapshot {
            active_agents: vec![custom_profile(Some(AgentMemoryScope::Project), None)],
        };
        assert_eq!(
            project_persistent_agent_memory_tools(without_tools, Some(&memory)).active_agents[0]
                .tools,
            None
        );
        let empty_tools = AgentDefinitionsSnapshot {
            active_agents: vec![custom_profile(Some(AgentMemoryScope::Project), Some(&[]))],
        };
        assert_eq!(
            project_persistent_agent_memory_tools(empty_tools, Some(&memory)).active_agents[0]
                .tools
                .as_deref(),
            Some(["Write".to_string(), "Edit".to_string()].as_slice())
        );
        let again = AgentDefinitionsSnapshot {
            active_agents: vec![projected.clone()],
        };
        assert_eq!(
            project_persistent_agent_memory_tools(again, Some(&memory)).active_agents[0],
            projected
        );
        assert_eq!(
            profile.tools.as_deref(),
            Some(["Grep".to_string()].as_slice())
        );
    }
}
