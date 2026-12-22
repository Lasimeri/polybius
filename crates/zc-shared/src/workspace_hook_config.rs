//! Port of `packages/shared/src/workspace-hook-config.ts`: the schemas of workspace hook
//! configuration, the runtime root, and the discovery and reading of project hook sources.
//!
//! Differences from the TypeScript:
//! - The sync and async discovery are one blocking function (`discoverWorkspaceHookConfigPaths`
//!   and its private async twin did the same walk, the async one with `fs/promises`).
//! - `node:path` `resolve`, `join`, `dirname` and `basename` are the private POSIX helpers at the
//!   end of the file (`resolve` reads the process working directory, as Node does).
//! - The union `WorkspaceHookDefinition` is a tagged enum on `type`; the two config structs carry
//!   no `type` field (the enum writes it) and keep unknown keys (`.passthrough()`) in `extra`.
//! - `resolveWorkspaceHookTimeoutMs` takes a definition (the TypeScript `Pick` of its `type`,
//!   `timeoutMs` and `timeout`), and `resolveWorkspaceHookRuntimeRoot` takes
//!   [`WorkspaceHookRootSettings`] (the `Partial<Pick<...>>` of a hooks root).
//! - A read error is a [`SharedError`]: I/O errors and JSON syntax errors as named errors with the
//!   Rust message text, schema errors as `SharedError::Schema`.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{
    Schema, array, boolean, discriminated_union, literal, number, object, string, union,
};

use super::errors::SharedError;

/// The schema version of the workspace hook digest.
pub const WORKSPACE_HOOK_DIGEST_SCHEMA_VERSION: i64 = 1;
/// The default timeout of a hook.
pub const DEFAULT_WORKSPACE_HOOK_TIMEOUT_MS: f64 = 60_000.0;
/// The default output limit of a hook.
pub const DEFAULT_WORKSPACE_HOOK_MAX_OUTPUT_BYTES: f64 = 32_768.0;
/// Every hook event, in declaration order.
pub const WORKSPACE_HOOK_EVENT_NAMES: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
];

/// One of [`WORKSPACE_HOOK_EVENT_NAMES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookEventName {
    /// `"SessionStart"`
    SessionStart,
    /// `"UserPromptSubmit"`
    UserPromptSubmit,
    /// `"PreToolUse"`
    PreToolUse,
    /// `"PermissionRequest"`
    PermissionRequest,
    /// `"PostToolUse"`
    PostToolUse,
    /// `"PostToolUseFailure"`
    PostToolUseFailure,
    /// `"Stop"`
    Stop,
}

/// Which file a hook source comes from. The serialized values are the file's name relative to
/// its directory: the original's two (`"zcode.json"`, `".zcode/config.json"`) keep their values,
/// and this program's names (ruling R-ROOT-1, `zc_shared::project_names`) add
/// `"polybius.json"` and `".polybius/config.json"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceHookConfigFileKind {
    /// `"zcode.json"`
    ZcodeJson,
    /// `".zcode/config.json"`
    ZcodeConfigJson,
    /// `"polybius.json"`
    PolybiusJson,
    /// `".polybius/config.json"`
    PolybiusConfigJson,
    /// `"explicit"`
    Explicit,
}

/// The serialized value of `.zcode/config.json`.
const ZCODE_CONFIG_JSON_KIND: &str = concat!(crate::original_project_dir_name!(), "/config.json");
/// The serialized value of `.polybius/config.json`.
const POLYBIUS_CONFIG_JSON_KIND: &str = concat!(crate::project_dir_name!(), "/config.json");

impl WorkspaceHookConfigFileKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 5] = [
        Self::ZcodeJson,
        Self::ZcodeConfigJson,
        Self::PolybiusJson,
        Self::PolybiusConfigJson,
        Self::Explicit,
    ];

    /// The serialized value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZcodeJson => crate::project_names::ORIGINAL_PROJECT_CONFIG_FILE_NAME,
            Self::ZcodeConfigJson => ZCODE_CONFIG_JSON_KIND,
            Self::PolybiusJson => crate::project_names::PROJECT_CONFIG_FILE_NAME,
            Self::PolybiusConfigJson => POLYBIUS_CONFIG_JSON_KIND,
            Self::Explicit => "explicit",
        }
    }

    /// Whether the kind is a configuration file inside a project directory (`.polybius/` or
    /// `.zcode/`), the kind whose hooks can be toggled from the review.
    pub fn is_project_dir_config(self) -> bool {
        matches!(self, Self::ZcodeConfigJson | Self::PolybiusConfigJson)
    }
}

impl Serialize for WorkspaceHookConfigFileKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WorkspaceHookConfigFileKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or_else(|| {
                let names: Vec<&str> = Self::ALL.iter().map(|kind| kind.as_str()).collect();
                serde::de::Error::custom(format!(
                    "unknown variant `{text}`, expected one of {}",
                    names.join(", ")
                ))
            })
    }
}

fn positive_number_schema() -> Schema {
    number().finite().positive()
}

/// A hook that runs a process directly.
pub fn workspace_hook_process_config_schema() -> Schema {
    object([
        ("type", literal("process")),
        ("command", string().min(1)),
        ("enabled", boolean().optional()),
        ("args", array(string()).optional()),
        ("timeoutMs", positive_number_schema().optional()),
        ("statusMessage", string().min(1).optional()),
    ])
    .passthrough()
}

/// A hook that runs a shell command.
pub fn workspace_hook_command_config_schema() -> Schema {
    object([
        ("type", literal("command")),
        ("command", string().min(1)),
        ("enabled", boolean().optional()),
        ("async", boolean().optional()),
        (
            "shell",
            union(vec![literal(true), string().min(1)]).optional(),
        ),
        ("timeout", positive_number_schema().optional()),
        ("timeoutMs", positive_number_schema().optional()),
        ("statusMessage", string().min(1).optional()),
    ])
    .passthrough()
}

/// The hooks of one matcher.
pub fn workspace_hook_matcher_config_schema() -> Schema {
    object([
        ("matcher", string().min(1).optional()),
        (
            "hooks",
            array(discriminated_union(
                "type",
                vec![
                    workspace_hook_process_config_schema(),
                    workspace_hook_command_config_schema(),
                ],
            ))
            .min(1),
        ),
    ])
    .strict()
}

/// The `hooks` root of a configuration file.
pub fn workspace_hooks_config_schema() -> Schema {
    let event = || array(workspace_hook_matcher_config_schema()).optional();
    object([
        ("enabled", boolean().optional()),
        ("timeoutMs", positive_number_schema().optional()),
        ("maxOutputBytes", positive_number_schema().optional()),
        (
            "events",
            object([
                ("SessionStart", event()),
                ("UserPromptSubmit", event()),
                ("PreToolUse", event()),
                ("PermissionRequest", event()),
                ("PostToolUse", event()),
                ("PostToolUseFailure", event()),
                ("Stop", event()),
            ])
            .strict()
            .optional(),
        ),
    ])
    .strict()
}

/// The type of [`workspace_hook_process_config_schema`] without its `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookProcessConfig {
    /// The program.
    pub command: String,
    /// Whether the hook is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The program arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// The timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<f64>,
    /// The status message shown while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// Unknown keys, kept.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `shell` of a command hook: `true` (the default shell) or a shell path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspaceHookCommandShell {
    /// `true`
    Default(bool),
    /// A shell path.
    Path(String),
}

/// The type of [`workspace_hook_command_config_schema`] without its `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookCommandConfig {
    /// The command line.
    pub command: String,
    /// Whether the hook is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Whether the hook runs asynchronously.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<WorkspaceHookCommandShell>,
    /// The timeout in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    /// The timeout in milliseconds (wins over `timeout`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<f64>,
    /// The status message shown while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// Unknown keys, kept.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One hook definition: a command or a process hook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum WorkspaceHookDefinition {
    /// `type: "command"`
    #[serde(rename = "command")]
    Command(WorkspaceHookCommandConfig),
    /// `type: "process"`
    #[serde(rename = "process")]
    Process(WorkspaceHookProcessConfig),
}

/// The type of [`workspace_hook_matcher_config_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceHookMatcherConfig {
    /// The tool matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// The hooks (at least one).
    pub hooks: Vec<WorkspaceHookDefinition>,
}

/// The `events` of a hooks root.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct WorkspaceHookEvents {
    /// `SessionStart`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_start: Option<Vec<WorkspaceHookMatcherConfig>>,
    /// `UserPromptSubmit`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_prompt_submit: Option<Vec<WorkspaceHookMatcherConfig>>,
    /// `PreToolUse`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_tool_use: Option<Vec<WorkspaceHookMatcherConfig>>,
    /// `PermissionRequest`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_request: Option<Vec<WorkspaceHookMatcherConfig>>,
    /// `PostToolUse`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_tool_use: Option<Vec<WorkspaceHookMatcherConfig>>,
    /// `PostToolUseFailure`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_tool_use_failure: Option<Vec<WorkspaceHookMatcherConfig>>,
    /// `Stop`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<Vec<WorkspaceHookMatcherConfig>>,
}

/// The type of [`workspace_hooks_config_schema`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHooksConfig {
    /// Whether hooks are enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The default timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<f64>,
    /// The output limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_bytes: Option<f64>,
    /// The hooks per event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<WorkspaceHookEvents>,
}

/// One discovered hook source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookSourceInput {
    /// The resolved path of the configuration file.
    pub canonical_path: String,
    /// The directory the hooks run relative to.
    pub base_dir: String,
    /// The position in discovery order.
    pub discovery_order: u64,
    /// Which file kind it is.
    pub config_file_kind: WorkspaceHookConfigFileKind,
    /// Whether it is the explicit project configuration.
    pub explicit_project_config: bool,
    /// Whether the UI may edit it.
    pub editable: bool,
    /// The hooks root.
    pub hooks: WorkspaceHooksConfig,
}

/// The merged hooks root at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookRuntimeRoot {
    /// Whether any root enabled hooks.
    pub enabled: bool,
    /// The default timeout, at least 1 ms.
    pub timeout_ms: i64,
    /// The output limit, at least 1 byte.
    pub max_output_bytes: i64,
}

/// A discovered configuration path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookConfigPathRef {
    /// The path.
    pub path: String,
    /// Whether it is the explicit project configuration.
    pub explicit_project_config: bool,
}

/// A configuration file that could not be read.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceHookSourceReadError {
    /// The path.
    pub path: String,
    /// What went wrong.
    pub error: SharedError,
}

/// JavaScript `Math.round` for the finite values used here.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// The timeout of a hook: `timeoutMs`, else the `timeout` seconds of a command hook, else the
/// default; rounded, at least 1 ms.
pub fn resolve_workspace_hook_timeout_ms(
    hook: &WorkspaceHookDefinition,
    default_timeout_ms: f64,
) -> i64 {
    let timeout_ms = match hook {
        WorkspaceHookDefinition::Command(command) => command
            .timeout_ms
            .or(command.timeout.map(|seconds| seconds * 1000.0))
            .unwrap_or(default_timeout_ms),
        WorkspaceHookDefinition::Process(process) => {
            process.timeout_ms.unwrap_or(default_timeout_ms)
        }
    };
    js_round(timeout_ms).max(1.0) as i64
}

/// The output limit, rounded, at least 1 byte.
pub fn resolve_workspace_hook_max_output_bytes(max_output_bytes: f64) -> i64 {
    js_round(max_output_bytes).max(1.0) as i64
}

/// The root settings of one hooks configuration (`enabled`, `timeoutMs`, `maxOutputBytes`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WorkspaceHookRootSettings {
    /// Whether hooks are enabled.
    pub enabled: Option<bool>,
    /// The default timeout.
    pub timeout_ms: Option<f64>,
    /// The output limit.
    pub max_output_bytes: Option<f64>,
}

impl From<&WorkspaceHooksConfig> for WorkspaceHookRootSettings {
    fn from(config: &WorkspaceHooksConfig) -> Self {
        WorkspaceHookRootSettings {
            enabled: config.enabled,
            timeout_ms: config.timeout_ms,
            max_output_bytes: config.max_output_bytes,
        }
    }
}

/// Mirrors config-merger's hooks root semantics without materializing any callback.
pub fn resolve_workspace_hook_runtime_root(
    roots: &[Option<WorkspaceHookRootSettings>],
) -> WorkspaceHookRuntimeRoot {
    let mut enabled = false;
    let mut timeout_ms = DEFAULT_WORKSPACE_HOOK_TIMEOUT_MS;
    let mut max_output_bytes = DEFAULT_WORKSPACE_HOOK_MAX_OUTPUT_BYTES;

    for root in roots.iter().flatten() {
        if root.enabled == Some(true) {
            enabled = true;
        }
        if let Some(value) = root.timeout_ms {
            timeout_ms = value;
        }
        if let Some(value) = root.max_output_bytes {
            max_output_bytes = value;
        }
    }

    WorkspaceHookRuntimeRoot {
        enabled,
        timeout_ms: js_round(timeout_ms).max(1.0) as i64,
        max_output_bytes: resolve_workspace_hook_max_output_bytes(max_output_bytes),
    }
}

/// The input of [`resolve_workspace_hook_configured_gates`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResolveWorkspaceHookConfiguredGatesOptions {
    /// The `enabled` of the source root.
    pub source_enabled: Option<bool>,
    /// The `enabled` of the declaration.
    pub declaration_enabled: Option<bool>,
    /// Whether the runtime has hooks enabled.
    pub runtime_hooks_enabled: bool,
}

/// The gates of one configured hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookConfiguredGates {
    /// The source root is not disabled.
    pub source_root_enabled: bool,
    /// The declaration is not disabled.
    pub declaration_enabled: bool,
    /// The runtime has hooks enabled.
    pub runtime_hooks_enabled: bool,
    /// All three.
    pub configured_enabled: bool,
}

/// An absent `enabled` counts as on for the source root and the declaration.
pub fn resolve_workspace_hook_configured_gates(
    input: ResolveWorkspaceHookConfiguredGatesOptions,
) -> WorkspaceHookConfiguredGates {
    let source_root_enabled = input.source_enabled != Some(false);
    let declaration_enabled = input.declaration_enabled != Some(false);
    WorkspaceHookConfiguredGates {
        source_root_enabled,
        declaration_enabled,
        runtime_hooks_enabled: input.runtime_hooks_enabled,
        configured_enabled: source_root_enabled
            && declaration_enabled
            && input.runtime_hooks_enabled,
    }
}

/// Builds the candidate files of workspace hooks from the discovered configuration directories.
/// Pure and shared by every discovery path, so the candidate names and their order are kept in
/// this one place.
///
/// Ruling R-ROOT-1 (project level): each of the original's two files per directory is one slot;
/// a slot is filled by this program's name when that file exists, else by the original's
/// (`polybius.json` before `zcode.json`, `.polybius/config.json` before `.zcode/config.json`;
/// not the original's names in the home directory, ruling R-ROOT-2). Only existing files are
/// returned.
fn build_workspace_hook_candidate_paths(directories: &[String]) -> Vec<String> {
    use crate::project_names::{
        PROJECT_DIR_CONFIG_FILE, first_existing, first_existing_config_file,
    };
    directories
        .iter()
        .flat_map(|directory| {
            let project = Path::new(directory);
            [
                first_existing_config_file(project),
                first_existing(project, &[PROJECT_DIR_CONFIG_FILE]),
            ]
        })
        .flatten()
        .map(|path| path.display().to_string())
        .collect()
}

/// Removes repeated config refs by resolved path, keeping the first occurrence.
///
/// When an explicit projectConfigPath points at a file auto-discovery already found, the same
/// file appears twice with different `explicitProjectConfig` flags, which in the snapshot gives
/// a repeated sourceFile and repeated declarations and forks the bundleDigest.
///
/// Strategy: keep the first occurrence (auto-discovered entries come first, the explicit one
/// last) and drop later repeats. The relative order of the remaining entries must not change:
/// discoveryOrder and explicitProjectConfig are digest inputs, and any reordering would
/// invalidate existing trust records (the user would be asked about every hook again). For a
/// workspace without an explicit path, auto-discovery produces no repeats, this function is a
/// no-op and the bundleDigest stays the same.
fn deduplicate_workspace_hook_config_refs(
    refs: Vec<WorkspaceHookConfigPathRef>,
) -> Vec<WorkspaceHookConfigPathRef> {
    let mut seen = std::collections::HashSet::new();
    refs.into_iter()
        .filter(|config_ref| seen.insert(resolve_path(&[&config_ref.path])))
        .collect()
}

/// The input of [`discover_workspace_hook_config_paths`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoverWorkspaceHookConfigPathsOptions {
    /// The working directory.
    pub working_directory: String,
    /// The explicit project configuration file.
    pub explicit_project_config_path: Option<String>,
}

/// The configuration files of hooks for a working directory: `zcode.json` and
/// `.zcode/config.json` of every directory from the worktree root down to the working directory,
/// then the explicit project configuration; without repeats.
pub fn discover_workspace_hook_config_paths(
    input: &DiscoverWorkspaceHookConfigPathsOptions,
) -> Vec<WorkspaceHookConfigPathRef> {
    let start = resolve_path(&[&input.working_directory]);
    let mut refs: Vec<WorkspaceHookConfigPathRef> =
        build_workspace_hook_candidate_paths(&get_project_config_directories(&start))
            .into_iter()
            .filter(|path| Path::new(path).exists())
            .map(|path| WorkspaceHookConfigPathRef {
                path,
                explicit_project_config: false,
            })
            .collect();

    if let Some(explicit) = input
        .explicit_project_config_path
        .as_deref()
        .filter(|path| !path.is_empty())
    {
        let explicit_path = resolve_path(&[explicit]);
        if Path::new(&explicit_path).exists() {
            refs.push(WorkspaceHookConfigPathRef {
                path: explicit_path,
                explicit_project_config: true,
            });
        }
    }
    deduplicate_workspace_hook_config_refs(refs)
}

/// The input of [`create_workspace_hook_source_input`].
#[derive(Debug, Clone, PartialEq)]
pub struct CreateWorkspaceHookSourceInputOptions {
    /// The configuration file.
    pub path: String,
    /// The working directory.
    pub working_directory: String,
    /// The hooks root of the file.
    pub hooks: WorkspaceHooksConfig,
    /// The position in discovery order.
    pub discovery_order: u64,
    /// Whether it is the explicit project configuration.
    pub explicit_project_config: Option<bool>,
}

/// The source input of one configuration file.
pub fn create_workspace_hook_source_input(
    input: CreateWorkspaceHookSourceInputOptions,
) -> WorkspaceHookSourceInput {
    let canonical_path = resolve_path(&[&input.path]);
    let explicit_project_config = input.explicit_project_config == Some(true);
    let config_directory = dirname(&canonical_path);
    use crate::project_names::{
        ORIGINAL_PROJECT_CONFIG_FILE_NAME, ORIGINAL_PROJECT_DIR_NAME, PROJECT_CONFIG_FILE_NAME,
        PROJECT_DIR_CONFIG_FILE, PROJECT_DIR_NAME, is_project_dir_name,
    };
    let config_directory_name = basename(&config_directory);
    let in_project_dir = is_project_dir_name(&config_directory_name);
    let base_dir = if in_project_dir {
        dirname(&config_directory)
    } else {
        config_directory
    };
    let file_name = basename(&canonical_path);
    let config_file_kind = if explicit_project_config {
        WorkspaceHookConfigFileKind::Explicit
    } else if file_name == ORIGINAL_PROJECT_CONFIG_FILE_NAME {
        WorkspaceHookConfigFileKind::ZcodeJson
    } else if file_name == PROJECT_CONFIG_FILE_NAME {
        WorkspaceHookConfigFileKind::PolybiusJson
    } else if config_directory_name == PROJECT_DIR_NAME {
        WorkspaceHookConfigFileKind::PolybiusConfigJson
    } else {
        WorkspaceHookConfigFileKind::ZcodeConfigJson
    };
    // The project directory configuration of the working directory is editable under either
    // name: a toggle of a hook in the original's file writes this program's file (ruling
    // R-ROOT-3, see `workspace_hook_mutation`).
    let editable = !explicit_project_config
        && [PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME]
            .iter()
            .any(|name| {
                canonical_path
                    == resolve_path(&[&input.working_directory, name, PROJECT_DIR_CONFIG_FILE])
            });
    WorkspaceHookSourceInput {
        canonical_path,
        base_dir,
        discovery_order: input.discovery_order,
        config_file_kind,
        explicit_project_config,
        editable,
        hooks: input.hooks,
    }
}

/// The input of [`read_workspace_hook_project_sources`].
pub type ReadWorkspaceHookProjectSourcesOptions = DiscoverWorkspaceHookConfigPathsOptions;

/// The hook sources of a project and the files that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceHookProjectSources {
    /// The sources, in discovery order.
    pub sources: Vec<WorkspaceHookSourceInput>,
    /// The files that could not be read or parsed.
    pub errors: Vec<WorkspaceHookSourceReadError>,
}

fn read_hooks_root(path: &str) -> Result<Option<WorkspaceHooksConfig>, SharedError> {
    let bytes = std::fs::read(path).map_err(|error| SharedError::message(error.to_string()))?;
    let text = String::from_utf8_lossy(&bytes);
    let value: Value = serde_json::from_str(&text).map_err(|error| SharedError::Error {
        name: "SyntaxError".to_owned(),
        message: error.to_string(),
    })?;
    let Some(hooks) = value.as_object().and_then(|record| record.get("hooks")) else {
        return Ok(None);
    };
    let parsed = workspace_hooks_config_schema().parse(hooks)?;
    Ok(Some(zc_schema::typed::from_value(parsed)?))
}

/// Reads the hook sources of the project; a file without `hooks` is skipped, a file that fails
/// is reported in `errors`.
pub fn read_workspace_hook_project_sources(
    input: &ReadWorkspaceHookProjectSourcesOptions,
) -> WorkspaceHookProjectSources {
    let refs = discover_workspace_hook_config_paths(input);
    let mut sources = Vec::new();
    let mut errors = Vec::new();

    for (discovery_order, config_ref) in refs.into_iter().enumerate() {
        match read_hooks_root(&config_ref.path) {
            Ok(None) => {}
            Ok(Some(hooks)) => sources.push(create_workspace_hook_source_input(
                CreateWorkspaceHookSourceInputOptions {
                    path: config_ref.path,
                    working_directory: input.working_directory.clone(),
                    hooks,
                    discovery_order: discovery_order as u64,
                    explicit_project_config: Some(config_ref.explicit_project_config),
                },
            )),
            Err(error) => errors.push(WorkspaceHookSourceReadError {
                path: config_ref.path,
                error,
            }),
        }
    }
    WorkspaceHookProjectSources { sources, errors }
}

fn get_project_config_directories(start: &str) -> Vec<String> {
    let mut directories = Vec::new();
    let mut current = start.to_owned();
    loop {
        directories.push(current.clone());
        if has_worktree_marker(&current) {
            directories.reverse();
            return directories;
        }
        let parent = dirname(&current);
        if parent == current {
            break;
        }
        current = parent;
    }
    vec![start.to_owned()]
}

fn has_worktree_marker(directory: &str) -> bool {
    let marker = join_path(&[directory, ".git"]);
    match std::fs::metadata(marker) {
        Ok(metadata) => metadata.is_dir() || metadata.is_file(),
        Err(_) => false,
    }
}

/// `path.normalize` for POSIX paths, without the trailing slash.
fn normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    match (absolute, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_owned(),
        (false, false) => joined,
    }
}

/// `path.join` for POSIX paths.
fn join_path(segments: &[&str]) -> String {
    let joined = segments
        .iter()
        .filter(|segment| !segment.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("/");
    if joined.is_empty() {
        return ".".to_owned();
    }
    normalize_path(&joined)
}

/// `path.resolve` for POSIX paths: the segments from the last absolute one on, against the
/// process working directory.
pub(crate) fn resolve_path(segments: &[&str]) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for segment in segments.iter().rev().filter(|segment| !segment.is_empty()) {
        parts.push(segment);
        if segment.starts_with('/') {
            break;
        }
    }
    parts.reverse();
    let mut combined = parts.join("/");
    if !combined.starts_with('/') {
        let cwd = std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/".to_owned());
        combined = format!("{cwd}/{combined}");
    }
    normalize_path(&combined)
}

/// `path.dirname` of a normalized POSIX path.
fn dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(index) => trimmed[..index].to_owned(),
        None if path.starts_with('/') => "/".to_owned(),
        None => ".".to_owned(),
    }
}

/// `path.basename` of a POSIX path.
pub(crate) fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(index) => trimmed[index + 1..].to_owned(),
        None => trimmed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let base = std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("the test executable has a directory")
            .join(format!("o1-hooks-{name}-{}", std::process::id()));
        if base.exists() {
            std::fs::remove_dir_all(&base).expect("the old scratch directory is removable");
        }
        std::fs::create_dir_all(&base).expect("the scratch directory is creatable");
        base
    }

    #[test]
    fn hooks_config_round_trips_with_passthrough_keys() {
        let value = json!({
            "enabled": true,
            "timeoutMs": 5000,
            "events": {
                "PreToolUse": [{
                    "matcher": "Bash",
                    "hooks": [
                        {"type": "command", "command": "echo", "shell": true, "timeout": 2,
                         "custom": {"a": 1}},
                        {"type": "process", "command": "/bin/true", "args": ["-x"]}
                    ]
                }]
            }
        });
        let parsed = workspace_hooks_config_schema()
            .parse(&value)
            .expect("valid");
        assert_eq!(parsed, value);
        let typed: WorkspaceHooksConfig =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        let hooks = &typed
            .events
            .expect("events")
            .pre_tool_use
            .expect("pre tool use")[0]
            .hooks;
        assert_eq!(
            resolve_workspace_hook_timeout_ms(&hooks[0], 60_000.0),
            2_000
        );
        assert_eq!(
            resolve_workspace_hook_timeout_ms(&hooks[1], 60_000.0),
            60_000
        );
    }

    #[test]
    fn rejects_invalid_configs() {
        let schema = workspace_hooks_config_schema();
        let rejected = [
            json!({"events": {"Unknown": []}}),
            json!({"events": {"Stop": [{"hooks": []}]}}),
            json!({"events": {"Stop": [{"hooks": [{"type": "command", "command": "x", "shell": false}]}]}}),
            json!({"timeoutMs": 0}),
            json!({"extra": 1}),
        ];
        for value in rejected {
            assert!(!schema.safe_parse(&value).success, "{value}");
        }
    }

    #[test]
    fn runtime_root_and_gates() {
        let root = resolve_workspace_hook_runtime_root(&[
            None,
            Some(WorkspaceHookRootSettings {
                enabled: Some(true),
                timeout_ms: Some(0.2),
                max_output_bytes: None,
            }),
            Some(WorkspaceHookRootSettings {
                enabled: Some(false),
                timeout_ms: None,
                max_output_bytes: Some(1023.5),
            }),
        ]);
        assert_eq!(
            root,
            WorkspaceHookRuntimeRoot {
                enabled: true,
                timeout_ms: 1,
                max_output_bytes: 1024
            }
        );
        let gates =
            resolve_workspace_hook_configured_gates(ResolveWorkspaceHookConfiguredGatesOptions {
                source_enabled: None,
                declaration_enabled: Some(false),
                runtime_hooks_enabled: true,
            });
        assert!(gates.source_root_enabled);
        assert!(!gates.configured_enabled);
    }

    #[test]
    fn posix_path_helpers_match_node() {
        assert_eq!(normalize_path("/a/./b/../c/"), "/a/c");
        assert_eq!(normalize_path("/../a"), "/a");
        assert_eq!(join_path(&["/a", "..", "b"]), "/b");
        assert_eq!(resolve_path(&["/x", "/a/b", "c"]), "/a/b/c");
        assert_eq!(dirname("/a/b"), "/a");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(dirname("/"), "/");
        assert_eq!(basename("/a/.zcode/"), ".zcode");
    }

    #[test]
    fn discovers_reads_and_deduplicates_sources() {
        let root = scratch("discover");
        let root_text = root.to_string_lossy().into_owned();
        let work = root.join("pkg");
        std::fs::create_dir_all(root.join(".git")).expect("git marker");
        std::fs::create_dir_all(work.join(".zcode")).expect("zcode dir");
        std::fs::write(
            root.join("zcode.json"),
            r#"{"hooks":{"enabled":true,"events":{"Stop":[{"hooks":[{"type":"process","command":"x"}]}]}}}"#,
        )
        .expect("root config");
        std::fs::write(work.join(".zcode").join("config.json"), r#"{"other":1}"#)
            .expect("work config");
        std::fs::write(work.join("zcode.json"), "{bad").expect("broken config");
        let explicit = work.join("zcode.json").to_string_lossy().into_owned();
        let options = DiscoverWorkspaceHookConfigPathsOptions {
            working_directory: work.to_string_lossy().into_owned(),
            explicit_project_config_path: Some(explicit),
        };
        let refs = discover_workspace_hook_config_paths(&options);
        let paths: Vec<(String, bool)> = refs
            .iter()
            .map(|config_ref| {
                (
                    config_ref.path[root_text.len()..].to_owned(),
                    config_ref.explicit_project_config,
                )
            })
            .collect();
        assert_eq!(
            paths,
            [
                ("/zcode.json".to_owned(), false),
                ("/pkg/zcode.json".to_owned(), false),
                ("/pkg/.zcode/config.json".to_owned(), false),
            ]
        );
        let read = read_workspace_hook_project_sources(&options);
        assert_eq!(read.sources.len(), 1);
        assert_eq!(read.sources[0].base_dir, root_text);
        assert_eq!(
            read.sources[0].config_file_kind,
            WorkspaceHookConfigFileKind::ZcodeJson
        );
        assert!(!read.sources[0].editable);
        assert_eq!(read.errors.len(), 1);
        assert!(read.errors[0].path.ends_with("/pkg/zcode.json"));
        let editable = create_workspace_hook_source_input(CreateWorkspaceHookSourceInputOptions {
            path: work
                .join(".zcode")
                .join("config.json")
                .to_string_lossy()
                .into_owned(),
            working_directory: work.to_string_lossy().into_owned(),
            hooks: WorkspaceHooksConfig::default(),
            discovery_order: 2,
            explicit_project_config: None,
        });
        assert!(editable.editable);
        assert_eq!(editable.base_dir, work.to_string_lossy());
        std::fs::remove_dir_all(&root).expect("the scratch directory is removable");
    }
}
