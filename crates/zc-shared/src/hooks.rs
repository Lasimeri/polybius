//! Port of `packages/shared/src/hooks.ts`: the hook types shared by the settings model, the
//! services and the UI (events, the configured state of a hook, the workspace discovery state,
//! the stored hook, the config entry and the metadata of a hook tool call).
//!
//! Differences from the TypeScript:
//! - `shell?: true | string` is [`HookShell`], an untagged enum of the literal `true` and a
//!   shell command (the literal is `zcode_protocol::index::True`).
//! - `WorkspaceHookDiscoveryState extends HookConfiguredState` flattens its base: the base keys
//!   come first, as they do in a TypeScript object built from the base.
//! - `ToolCallHookMeta` has an index signature (`[key: string]: unknown`): the keys it does not
//!   name are kept in `extra`, after the named ones.
//! - A number that may be fractional (`timeout`) is an `f64` written the JavaScript way
//!   (`zcode_task_types_core::js_number_opt`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::maybe::Maybe;

use crate::settings_source::SettingsDirectoryLocation;
use crate::zcode_protocol::index::True;
use crate::zcode_protocol_v4::workspace_hook_review::WorkspaceHookReviewTrustState;
use crate::zcode_task_types_core::js_number_opt;

/// The lifecycle points a hook can run at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookEvent {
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

/// How a hook is executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookType {
    /// `"command"`
    Command,
    /// `"process"`
    Process,
}

/// The shell a hook runs in (`shell?: true | string`): `true` is the default shell, a string
/// names one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HookShell {
    /// The literal `true`.
    Default(True),
    /// A shell command.
    Command(String),
}

/// Why a hook is or is not enabled, level by level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookConfiguredState {
    /// Whether the settings source root enables hooks.
    pub source_root_enabled: bool,
    /// Whether the hook declaration itself is enabled.
    pub declaration_enabled: bool,
    /// Whether the runtime enables hooks.
    pub runtime_hooks_enabled: bool,
    /// The combined result.
    pub configured_enabled: bool,
    /// The file the hook was declared in.
    pub source_path: String,
}

/// A hook found in a workspace, with what the review needs to identify it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookDiscoveryState {
    /// The configured state (`extends HookConfiguredState`).
    #[serde(flatten)]
    pub configured: HookConfiguredState,
    /// The review item.
    pub review_item_id: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The digest of the hook bundle.
    pub bundle_digest: String,
    /// The digest of the hook declaration.
    pub hook_declaration_digest: String,
    /// The index of the source file.
    pub source_file_index: u64,
    /// Read-only Settings evaluation; a live Runtime review projection overrides this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_state: Option<WorkspaceHookReviewTrustState>,
}

/// A stored hook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    /// The id.
    pub id: String,
    /// When the hook runs.
    pub event: HookEvent,
    /// The tool matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// How the hook runs.
    #[serde(rename = "type")]
    pub type_: HookType,
    /// The command.
    pub command: String,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Whether the hook runs asynchronously.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<HookShell>,
    /// The status line shown while the hook runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The timeout.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub timeout: Option<f64>,
    /// Whether the hook is enabled.
    pub enabled: bool,
    /// Whether the hook can be edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editable: Option<bool>,
    /// The configured state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_state: Option<HookConfiguredState>,
    /// The workspace discovery state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_hook: Option<WorkspaceHookDiscoveryState>,
    /// Custom data (`Record<string, unknown>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<Map<String, Value>>,
    /// Where the hook was located.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<SettingsDirectoryLocation>,
}

/// The `storageLevel` of a [`HookConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookConfigStorageLevel {
    /// `"user"`
    User,
    /// `"project"`
    Project,
}

/// A hook as written to the configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookConfig {
    /// When the hook runs.
    pub event: HookEvent,
    /// The tool matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// How the hook runs.
    #[serde(rename = "type")]
    pub type_: HookType,
    /// The command.
    pub command: String,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Whether the hook runs asynchronously.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<HookShell>,
    /// The status line shown while the hook runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The timeout.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub timeout: Option<f64>,
    /// Whether the hook is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Custom data (`Record<string, unknown>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<Map<String, Value>>,
    /// Where the hook is stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_level: Option<HookConfigStorageLevel>,
}

/// Metadata for hook identification in tool calls.
/// Used in both chat-panel.types.ts and conversationStore.ts.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallHookMeta {
    /// Whether the tool call is a hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_hook: Option<bool>,
    /// The hook event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_event: Option<String>,
    /// The hook command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_command: Option<String>,
    /// The hook matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_matcher: Option<String>,
    /// The tool the hook ran for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_tool_name: Option<String>,
    /// The exit code (`number | null`).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub hook_exit_code: Maybe<i64>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_error: Option<String>,
    /// The standard output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_stdout: Option<String>,
    /// The hook name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_name: Option<String>,
    /// The feedback text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_feedback: Option<String>,
    /// The standard error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_stderr: Option<String>,
    /// Skill-related metadata: whether the tool call is a skill.
    #[serde(
        rename = "zcode/isSkill",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub zcode_is_skill: Option<bool>,
    /// Skill-related metadata: the skill name.
    #[serde(
        rename = "zcode/skillName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub zcode_skill_name: Option<String>,
    /// Every other key (`[key: string]: unknown`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn round_trip<T: serde::de::DeserializeOwned + Serialize>(sample: Value) -> T {
        let typed: T = serde_json::from_value(sample.clone()).expect("the sample deserializes");
        let back = serde_json::to_value(&typed).expect("the value serializes");
        assert_eq!(
            zc_json::stringify::to_string(&back),
            zc_json::stringify::to_string(&sample)
        );
        typed
    }

    #[test]
    fn a_hook_round_trips_with_the_keys_in_declaration_order() {
        let hook = json!({
            "id": "h1", "event": "PreToolUse", "matcher": "Bash", "type": "command",
            "command": "echo hi", "args": ["a"], "async": true, "shell": true,
            "statusMessage": "running", "timeout": 2.5, "enabled": true, "editable": false,
            "configuredState": {
                "sourceRootEnabled": true, "declarationEnabled": true,
                "runtimeHooksEnabled": false, "configuredEnabled": false, "sourcePath": "/p"
            },
            "workspaceHook": {
                "sourceRootEnabled": true, "declarationEnabled": true,
                "runtimeHooksEnabled": true, "configuredEnabled": true, "sourcePath": "/p",
                "reviewItemId": "r", "workspaceIdentity": "w", "bundleDigest": "b",
                "hookDeclarationDigest": "d", "sourceFileIndex": 3
            },
            "custom": {"z": 1, "a": [1]},
            "location": {"source": "agents", "scope": "user", "directoryPath": "/d"}
        });
        let typed: Hook = round_trip(hook);
        assert_eq!(typed.event, HookEvent::PreToolUse);
        assert_eq!(typed.shell, Some(HookShell::Default(True)));
        assert_eq!(typed.timeout, Some(2.5));
    }

    #[test]
    fn the_shell_is_true_or_a_command_and_nothing_else() {
        let named: Hook = round_trip(json!({
            "id": "h", "event": "Stop", "type": "process", "command": "x",
            "shell": "/bin/zsh", "timeout": 30, "enabled": false
        }));
        assert_eq!(named.shell, Some(HookShell::Command("/bin/zsh".to_owned())));
        assert_eq!(named.timeout, Some(30.0));
        let rejected = json!({
            "id": "h", "event": "Stop", "type": "process", "command": "x",
            "shell": false, "enabled": false
        });
        assert!(serde_json::from_value::<Hook>(rejected).is_err());
    }

    #[test]
    fn an_unknown_event_or_type_is_rejected() {
        let event = json!({"event": "Nope", "type": "command", "command": "x"});
        assert!(serde_json::from_value::<HookConfig>(event).is_err());
        let kind = json!({"event": "Stop", "type": "shell", "command": "x"});
        assert!(serde_json::from_value::<HookConfig>(kind).is_err());
    }

    #[test]
    fn a_hook_config_keeps_its_storage_level() {
        let config: HookConfig = round_trip(json!({
            "event": "SessionStart", "type": "command", "command": "c", "enabled": true,
            "storageLevel": "project"
        }));
        assert_eq!(config.storage_level, Some(HookConfigStorageLevel::Project));
    }

    #[test]
    fn tool_call_hook_meta_keeps_unknown_keys_and_tells_null_from_absent() {
        let meta: ToolCallHookMeta = round_trip(json!({
            "isHook": true, "hookEvent": "PostToolUse", "hookExitCode": null,
            "zcode/isSkill": true, "zcode/skillName": "s", "other": {"k": [1, 2]}
        }));
        assert_eq!(meta.hook_exit_code, Maybe::Null);
        assert_eq!(meta.zcode_skill_name.as_deref(), Some("s"));
        assert_eq!(meta.extra.get("other"), Some(&json!({"k": [1, 2]})));
        let absent: ToolCallHookMeta = round_trip(json!({"hookStderr": "e"}));
        assert_eq!(absent.hook_exit_code, Maybe::Absent);
        let code: ToolCallHookMeta = round_trip(json!({"hookExitCode": 2}));
        assert_eq!(code.hook_exit_code, Maybe::Value(2));
    }
}
