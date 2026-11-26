//! Port of `packages/shared/src/workspace-hook-digest.ts`: the canonical hook entries of a
//! workspace and the SHA-256 digests of their declarations and of the whole bundle.
//!
//! Differences from the TypeScript:
//! - The fields of [`CanonicalWorkspaceHookEntryData`] are declared in the order the TypeScript
//!   builds the object (the common part, then `type` and its variant fields), which is the key
//!   order of its JSON.
//! - `deepFreeze` is ownership: the snapshot is returned by value.
//! - The digest payloads are `serde_json::Value` arrays printed by
//!   `zc_json::stringify::to_string` (the output of `JSON.stringify`); numbers that are
//!   JavaScript numbers in the configuration go through `zc_json::number::canonical`.

use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::workspace_hook_config::{
    ResolveWorkspaceHookConfiguredGatesOptions, WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION,
    WorkspaceHookCommandShell, WorkspaceHookConfigFileKind, WorkspaceHookDefinition,
    WorkspaceHookEventName, WorkspaceHookEvents, WorkspaceHookMatcherConfig,
    WorkspaceHookRuntimeRoot, WorkspaceHookSourceInput, basename, resolve_path,
    resolve_workspace_hook_configured_gates, resolve_workspace_hook_timeout_ms,
};
use crate::zcode_task_types_core::{js_number_opt, literal_tag};

literal_tag!(
    /// `"sha256"`.
    WorkspaceHookDigestAlgorithm => "sha256"
);

crate::wire_string_enum! {
    /// The execution type of a canonical hook entry.
    pub enum CanonicalWorkspaceHookType {
        /// `"command"`
        Command = "command",
        /// `"process"`
        Process = "process",
    }
}

/// One canonical hook entry of a workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalWorkspaceHookEntryData {
    /// `workspace-hook-<source>-<event>-<matcher>-<hook>`.
    pub review_item_id: String,
    /// The event.
    pub event: WorkspaceHookEventName,
    /// The index of the matcher under the event.
    pub matcher_index: u64,
    /// The index of the hook under the matcher.
    pub hook_index: u64,
    /// The index of the source file.
    pub source_file_index: u64,
    /// The source path relative to the workspace.
    pub source_relative_path: String,
    /// The matcher.
    pub matcher: Option<String>,
    /// The command.
    pub command: String,
    /// The resolved timeout.
    pub resolved_timeout_ms: i64,
    /// The resolved output limit.
    pub resolved_max_output_bytes: i64,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The source root is not disabled.
    pub source_root_enabled: bool,
    /// The declaration is not disabled.
    pub declaration_enabled: bool,
    /// The runtime has hooks enabled.
    pub runtime_hooks_enabled: bool,
    /// All three gates.
    pub configured_enabled: bool,
    /// Whether the UI may edit the source.
    pub editable: bool,
    /// `"sha256"`.
    pub declaration_digest_algorithm: WorkspaceHookDigestAlgorithm,
    /// The digest of the declaration.
    pub hook_declaration_digest: String,
    /// The execution type.
    #[serde(rename = "type")]
    pub type_: CanonicalWorkspaceHookType,
    /// The arguments of a process hook (only when non-empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// `true` for an asynchronous command hook.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The shell of a command hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<WorkspaceHookCommandShell>,
}

/// The root settings of a source file as they appear in the snapshot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookBundleHooksRoot {
    /// Whether hooks are enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The default timeout.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub timeout_ms: Option<f64>,
    /// The output limit.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub max_output_bytes: Option<f64>,
}

/// A source file of the snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookBundleSourceFile {
    /// The resolved path.
    pub canonical_path: String,
    /// The base directory.
    pub base_dir: String,
    /// The discovery order.
    pub discovery_order: u64,
    /// The file kind.
    pub config_file_kind: WorkspaceHookConfigFileKind,
    /// Whether it is the explicit project configuration.
    pub explicit_project_config: bool,
    /// Whether the UI may edit it.
    pub editable: bool,
    /// The root settings.
    pub hooks_root: WorkspaceHookBundleHooksRoot,
}

/// The snapshot of a workspace hook bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookBundleSnapshotData {
    /// [`WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION`].
    pub schema_version: i64,
    /// The workspace identity.
    pub workspace_identity: String,
    /// When the bundle was discovered (ISO string).
    pub discovered_at: String,
    /// The source files.
    pub source_files: Vec<WorkspaceHookBundleSourceFile>,
    /// The canonical hook entries.
    pub hooks: Vec<CanonicalWorkspaceHookEntryData>,
    /// `"sha256"`.
    pub digest_algorithm: WorkspaceHookDigestAlgorithm,
    /// The digest of the bundle.
    pub bundle_digest: String,
}

/// The input of [`resolve_workspace_hook_entries`].
#[derive(Debug, Clone, Copy)]
pub struct ResolveWorkspaceHookEntriesInput<'a> {
    /// The workspace path.
    pub workspace_path: &'a str,
    /// The sources in discovery order.
    pub sources: &'a [WorkspaceHookSourceInput],
    /// The runtime root.
    pub runtime_root: WorkspaceHookRuntimeRoot,
}

const EVENTS: [(WorkspaceHookEventName, &str); 7] = [
    (WorkspaceHookEventName::SessionStart, "SessionStart"),
    (WorkspaceHookEventName::UserPromptSubmit, "UserPromptSubmit"),
    (WorkspaceHookEventName::PreToolUse, "PreToolUse"),
    (
        WorkspaceHookEventName::PermissionRequest,
        "PermissionRequest",
    ),
    (WorkspaceHookEventName::PostToolUse, "PostToolUse"),
    (
        WorkspaceHookEventName::PostToolUseFailure,
        "PostToolUseFailure",
    ),
    (WorkspaceHookEventName::Stop, "Stop"),
];

pub(crate) fn event_name(event: WorkspaceHookEventName) -> &'static str {
    EVENTS
        .iter()
        .find(|(candidate, _)| *candidate == event)
        .map_or("", |(_, name)| name)
}

pub(crate) fn matchers_for(
    events: Option<&WorkspaceHookEvents>,
    event: WorkspaceHookEventName,
) -> &[WorkspaceHookMatcherConfig] {
    let Some(events) = events else {
        return &[];
    };
    let matchers = match event {
        WorkspaceHookEventName::SessionStart => &events.session_start,
        WorkspaceHookEventName::UserPromptSubmit => &events.user_prompt_submit,
        WorkspaceHookEventName::PreToolUse => &events.pre_tool_use,
        WorkspaceHookEventName::PermissionRequest => &events.permission_request,
        WorkspaceHookEventName::PostToolUse => &events.post_tool_use,
        WorkspaceHookEventName::PostToolUseFailure => &events.post_tool_use_failure,
        WorkspaceHookEventName::Stop => &events.stop,
    };
    matchers.as_deref().unwrap_or(&[])
}

fn hook_enabled(hook: &WorkspaceHookDefinition) -> Option<bool> {
    match hook {
        WorkspaceHookDefinition::Command(command) => command.enabled,
        WorkspaceHookDefinition::Process(process) => process.enabled,
    }
}

fn hook_command(hook: &WorkspaceHookDefinition) -> &str {
    match hook {
        WorkspaceHookDefinition::Command(command) => &command.command,
        WorkspaceHookDefinition::Process(process) => &process.command,
    }
}

fn hook_status_message(hook: &WorkspaceHookDefinition) -> Option<&str> {
    match hook {
        WorkspaceHookDefinition::Command(command) => command.status_message.as_deref(),
        WorkspaceHookDefinition::Process(process) => process.status_message.as_deref(),
    }
}

/// `resolveWorkspaceHookEntries`.
pub fn resolve_workspace_hook_entries(
    input: ResolveWorkspaceHookEntriesInput<'_>,
) -> Vec<CanonicalWorkspaceHookEntryData> {
    let mut entries = Vec::new();

    for (source_file_index, source) in input.sources.iter().enumerate() {
        let source_relative_path =
            normalize_relative_source_path(input.workspace_path, &source.canonical_path);
        for (event, name) in EVENTS {
            let matchers = matchers_for(source.hooks.events.as_ref(), event);
            for (matcher_index, matcher) in matchers.iter().enumerate() {
                for (hook_index, hook) in matcher.hooks.iter().enumerate() {
                    let gates = resolve_workspace_hook_configured_gates(
                        ResolveWorkspaceHookConfiguredGatesOptions {
                            source_enabled: source.hooks.enabled,
                            declaration_enabled: hook_enabled(hook),
                            runtime_hooks_enabled: input.runtime_root.enabled,
                        },
                    );
                    let resolved_timeout_ms = resolve_workspace_hook_timeout_ms(
                        hook,
                        input.runtime_root.timeout_ms as f64,
                    );
                    let hook_declaration_digest = create_workspace_hook_declaration_digest(
                        CreateWorkspaceHookDeclarationDigestInput {
                            source_relative_path: &source_relative_path,
                            source_discovery_order: source.discovery_order,
                            event,
                            matcher: matcher.matcher.as_deref(),
                            matcher_index: matcher_index as u64,
                            hook_index: hook_index as u64,
                            hook,
                            default_timeout_ms: input.runtime_root.timeout_ms as f64,
                            resolved_max_output_bytes: input.runtime_root.max_output_bytes,
                        },
                    );
                    let (type_, args, async_, shell) = match hook {
                        WorkspaceHookDefinition::Process(process) => (
                            CanonicalWorkspaceHookType::Process,
                            process.args.clone().filter(|args| !args.is_empty()),
                            None,
                            None,
                        ),
                        WorkspaceHookDefinition::Command(command) => (
                            CanonicalWorkspaceHookType::Command,
                            None,
                            (command.async_ == Some(true)).then_some(true),
                            command.shell.clone(),
                        ),
                    };
                    entries.push(CanonicalWorkspaceHookEntryData {
                        review_item_id: format!(
                            "workspace-hook-{source_file_index}-{name}-{matcher_index}-{hook_index}"
                        ),
                        event,
                        matcher_index: matcher_index as u64,
                        hook_index: hook_index as u64,
                        source_file_index: source_file_index as u64,
                        source_relative_path: source_relative_path.clone(),
                        matcher: matcher.matcher.clone(),
                        command: hook_command(hook).to_string(),
                        resolved_timeout_ms,
                        resolved_max_output_bytes: input.runtime_root.max_output_bytes,
                        status_message: hook_status_message(hook)
                            .filter(|message| !message.is_empty())
                            .map(str::to_string),
                        source_root_enabled: gates.source_root_enabled,
                        declaration_enabled: gates.declaration_enabled,
                        runtime_hooks_enabled: gates.runtime_hooks_enabled,
                        configured_enabled: gates.configured_enabled,
                        editable: source.editable,
                        declaration_digest_algorithm: WorkspaceHookDigestAlgorithm::Value,
                        hook_declaration_digest,
                        type_,
                        args,
                        async_,
                        shell,
                    });
                }
            }
        }
    }
    entries
}

/// The input of [`build_workspace_hook_bundle_snapshot`].
#[derive(Debug, Clone, Copy)]
pub struct BuildWorkspaceHookBundleSnapshotInput<'a> {
    /// The workspace identity.
    pub workspace_identity: &'a str,
    /// The workspace path.
    pub workspace_path: &'a str,
    /// The sources in discovery order.
    pub sources: &'a [WorkspaceHookSourceInput],
    /// The runtime root.
    pub runtime_root: WorkspaceHookRuntimeRoot,
    /// When the bundle was discovered (default: now).
    pub discovered_at: Option<&'a str>,
}

fn js_number(value: f64) -> Value {
    zc_json::number::canonical(value).map_or(Value::Null, Value::Number)
}

/// `buildWorkspaceHookBundleSnapshot`: `None` when the workspace declares no hooks.
pub fn build_workspace_hook_bundle_snapshot(
    input: BuildWorkspaceHookBundleSnapshotInput<'_>,
) -> Option<WorkspaceHookBundleSnapshotData> {
    let hooks = resolve_workspace_hook_entries(ResolveWorkspaceHookEntriesInput {
        workspace_path: input.workspace_path,
        sources: input.sources,
        runtime_root: input.runtime_root,
    });
    if hooks.is_empty() {
        return None;
    }

    let source_files = input
        .sources
        .iter()
        .map(|source| WorkspaceHookBundleSourceFile {
            canonical_path: source.canonical_path.clone(),
            base_dir: source.base_dir.clone(),
            discovery_order: source.discovery_order,
            config_file_kind: source.config_file_kind,
            explicit_project_config: source.explicit_project_config,
            editable: source.editable,
            hooks_root: WorkspaceHookBundleHooksRoot {
                enabled: source.hooks.enabled,
                timeout_ms: source.hooks.timeout_ms,
                max_output_bytes: source.hooks.max_output_bytes,
            },
        })
        .collect();
    let bundle_payload = json!([
        "workspace-hook-bundle",
        WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION,
        input
            .sources
            .iter()
            .map(|source| {
                json!([
                    normalize_relative_source_path(input.workspace_path, &source.canonical_path),
                    source.discovery_order,
                    source.config_file_kind,
                    source.explicit_project_config,
                    canonical_optional(source.hooks.enabled.map(Value::Bool)),
                    canonical_optional(source.hooks.timeout_ms.map(js_number)),
                    canonical_optional(source.hooks.max_output_bytes.map(js_number)),
                ])
            })
            .collect::<Vec<_>>(),
        hooks
            .iter()
            .map(|hook| {
                json!([
                    hook.hook_declaration_digest,
                    hook.source_root_enabled,
                    hook.declaration_enabled,
                    hook.runtime_hooks_enabled,
                    hook.configured_enabled,
                ])
            })
            .collect::<Vec<_>>(),
    ]);

    Some(WorkspaceHookBundleSnapshotData {
        schema_version: WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION,
        workspace_identity: input.workspace_identity.to_string(),
        discovered_at: input.discovered_at.map_or_else(now_iso, str::to_string),
        source_files,
        hooks,
        digest_algorithm: WorkspaceHookDigestAlgorithm::Value,
        bundle_digest: sha256(&bundle_payload),
    })
}

fn now_iso() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64);
    zc_json::date::to_iso(now)
}

/// The input of [`create_workspace_hook_declaration_digest`].
#[derive(Debug, Clone, Copy)]
pub struct CreateWorkspaceHookDeclarationDigestInput<'a> {
    /// The source path relative to the workspace.
    pub source_relative_path: &'a str,
    /// The discovery order of the source.
    pub source_discovery_order: u64,
    /// The event.
    pub event: WorkspaceHookEventName,
    /// The matcher.
    pub matcher: Option<&'a str>,
    /// The index of the matcher.
    pub matcher_index: u64,
    /// The index of the hook.
    pub hook_index: u64,
    /// The hook declaration.
    pub hook: &'a WorkspaceHookDefinition,
    /// The default timeout of the runtime root.
    pub default_timeout_ms: f64,
    /// The resolved output limit.
    pub resolved_max_output_bytes: i64,
}

/// `createWorkspaceHookDeclarationDigest`.
pub fn create_workspace_hook_declaration_digest(
    input: CreateWorkspaceHookDeclarationDigestInput<'_>,
) -> String {
    let resolved_timeout_ms =
        resolve_workspace_hook_timeout_ms(input.hook, input.default_timeout_ms);
    sha256(&canonical_declaration_payload(&input, resolved_timeout_ms))
}

fn canonical_declaration_payload(
    input: &CreateWorkspaceHookDeclarationDigestInput<'_>,
    resolved_timeout_ms: i64,
) -> Value {
    let execution = match input.hook {
        WorkspaceHookDefinition::Process(process) => json!([
            "process",
            process.command,
            process.args.clone().unwrap_or_default(),
        ]),
        WorkspaceHookDefinition::Command(command) => json!([
            "command",
            command.command,
            command.async_ == Some(true),
            match &command.shell {
                None => json!(["unset"]),
                Some(WorkspaceHookCommandShell::Default(true)) => json!(["true"]),
                Some(WorkspaceHookCommandShell::Default(false)) => json!(["string", false]),
                Some(WorkspaceHookCommandShell::Path(path)) => json!(["string", path]),
            },
        ]),
    };
    json!([
        "workspace-hook-declaration",
        WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION,
        input.source_relative_path,
        input.source_discovery_order,
        event_name(input.event),
        input.matcher,
        input.matcher_index,
        input.hook_index,
        execution,
        resolved_timeout_ms,
        input.resolved_max_output_bytes,
    ])
}

/// `path.relative` of two resolved POSIX paths.
fn relative_path(from: &str, to: &str) -> String {
    if from == to {
        return String::new();
    }
    let from_parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|part| !part.is_empty()).collect();
    let common = from_parts
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<&str> = vec![".."; from_parts.len() - common];
    parts.extend(&to_parts[common..]);
    parts.join("/")
}

fn normalize_relative_source_path(workspace_path: &str, source_path: &str) -> String {
    let value = relative_path(
        &resolve_path(&[workspace_path]),
        &resolve_path(&[source_path]),
    )
    .replace('\\', "/");
    if value.is_empty() {
        basename(source_path)
    } else {
        value
    }
}

fn canonical_optional(value: Option<Value>) -> Value {
    match value {
        None => json!(["unset"]),
        Some(value) => json!(["set", value]),
    }
}

fn sha256(value: &Value) -> String {
    let text = zc_json::stringify::to_string(value);
    digest(&SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::workspace_hook_config::WorkspaceHooksConfig;

    fn source(hooks: Value, enabled: Option<bool>) -> WorkspaceHookSourceInput {
        WorkspaceHookSourceInput {
            canonical_path: "/w/.zcode/config.json".to_string(),
            base_dir: "/w".to_string(),
            discovery_order: 0,
            config_file_kind: WorkspaceHookConfigFileKind::ZcodeConfigJson,
            explicit_project_config: false,
            editable: true,
            hooks: WorkspaceHooksConfig {
                enabled,
                timeout_ms: Some(1500.0),
                max_output_bytes: None,
                events: Some(serde_json::from_value(hooks).expect("events")),
            },
        }
    }

    // Digests printed by the original under `./x js lanes/q2/hook_digest_probe.ts`.
    #[test]
    fn digests_match_the_original() {
        let sources = [source(
            json!({
                "PreToolUse": [{"matcher": "Bash", "hooks": [
                    {"type": "command", "command": "echo hi", "async": true, "shell": true,
                        "statusMessage": "checking"},
                    {"type": "process", "command": "node", "args": ["a.js"], "timeoutMs": 250}
                ]}],
                "Stop": [{"hooks": [{"type": "command", "command": "x", "shell": "/bin/zsh",
                    "timeout": 2.5, "enabled": false}]}]
            }),
            None,
        )];
        let runtime_root = WorkspaceHookRuntimeRoot {
            enabled: true,
            timeout_ms: 60_000,
            max_output_bytes: 32_768,
        };
        let snapshot =
            build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
                workspace_identity: "id",
                workspace_path: "/w",
                sources: &sources,
                runtime_root,
                discovered_at: Some("2026-01-01T00:00:00.000Z"),
            })
            .expect("hooks exist");
        assert_eq!(snapshot.hooks.len(), 3);
        assert_eq!(
            snapshot.hooks[0].review_item_id,
            "workspace-hook-0-PreToolUse-0-0"
        );
        assert_eq!(snapshot.hooks[0].source_relative_path, ".zcode/config.json");
        assert_eq!(snapshot.hooks[2].resolved_timeout_ms, 2500);
        assert!(!snapshot.hooks[2].configured_enabled);
        let digests: Vec<&str> = snapshot
            .hooks
            .iter()
            .map(|hook| hook.hook_declaration_digest.as_str())
            .collect();
        assert_eq!(digests, PINNED_DECLARATION_DIGESTS);
        assert_eq!(snapshot.bundle_digest, PINNED_BUNDLE_DIGEST);
        let entry = serde_json::to_value(&snapshot.hooks[0]).expect("serializes");
        assert_eq!(
            zc_json::stringify::to_string(&entry),
            PINNED_FIRST_ENTRY_JSON
        );
    }

    #[test]
    fn no_hooks_no_snapshot_and_relative_paths() {
        let runtime_root = WorkspaceHookRuntimeRoot {
            enabled: false,
            timeout_ms: 1,
            max_output_bytes: 1,
        };
        let sources = [source(json!({}), Some(false))];
        assert!(
            build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
                workspace_identity: "id",
                workspace_path: "/w",
                sources: &sources,
                runtime_root,
                discovered_at: None,
            })
            .is_none()
        );
        assert_eq!(relative_path("/a/b", "/a/c/d"), "../c/d");
        assert_eq!(
            normalize_relative_source_path("/w/x.json", "/w/x.json"),
            "x.json"
        );
    }

    const PINNED_DECLARATION_DIGESTS: [&str; 3] = [
        "e588877bea4d8b9743ed66dde2ead210b48ca728ae326425b52c8857f0fc3293",
        "3f8095a7a493d0c376e5882d94a383d9ba553de2d28f6bdbc45afae865656d78",
        "3f4925c9301fc1e650f78126457fe3f5fa2f0b3f222cc4fa58c08a9bb29ad7a7",
    ];
    const PINNED_BUNDLE_DIGEST: &str =
        "ab8dcebc07d2b16e7d7186faf9deb2a68c43ef272bbf4fe4f3a7f5eda78b31de";
    const PINNED_FIRST_ENTRY_JSON: &str = concat!(
        r#"{"reviewItemId":"workspace-hook-0-PreToolUse-0-0","event":"PreToolUse","#,
        r#""matcherIndex":0,"hookIndex":0,"sourceFileIndex":0,"#,
        r#""sourceRelativePath":".zcode/config.json","matcher":"Bash","command":"echo hi","#,
        r#""resolvedTimeoutMs":60000,"resolvedMaxOutputBytes":32768,"#,
        r#""statusMessage":"checking","sourceRootEnabled":true,"declarationEnabled":true,"#,
        r#""runtimeHooksEnabled":true,"configuredEnabled":true,"editable":true,"#,
        r#""declarationDigestAlgorithm":"sha256","#,
        r#""hookDeclarationDigest":"e588877bea4d8b9743ed66dde2ead210b48ca728ae326425b52c8857f0fc3293","#,
        r#""type":"command","async":true,"shell":true}"#
    );
}
