//! Port of `packages/shared/src/validationAppSettings.ts`: the AppSettings schema with its
//! historical migrations and defaults, and the patch schema.
//!
//! The AppSettings schema gathers the historical migrations, the defaults and the patch
//! validation; splitting it would weaken the single entry of settings migration.
//!
//! Differences from the TypeScript:
//! - The migrations work on `serde_json::Value`; `{ ...raw, key }` keeps an existing key in
//!   place and appends a new one (JavaScript key order), and a removed key is
//!   `shift_remove`d.
//! - `z.preprocess` whose function returns `undefined` (the endpoint origin) is
//!   `unknown().transform_with(..).pipe(..)`, because a `zc_schema` preprocess function cannot
//!   return `undefined`.
//! - `.catch(undefined)` is `.catch_(null)`.
//! - The `AppSettings` type is in protocol.rs; this file defines only the type of
//!   [`integrated_terminal_shell_selection_schema`], which the legacy protocol uses.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_schema::schema::url;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, partial_record,
    preprocess, record, string, union, unknown,
};

use crate::app_runtime_preferences::app_tool_search_mode_schema;
use crate::browser_use::command_metadata::{
    DEFAULT_EMBEDDED_BROWSER_VIEWPORT_PREFERENCE, embedded_browser_viewport_preference_schema,
};
use crate::dynamic_workflow_feature::DYNAMIC_WORKFLOW_MODES;
use crate::provider_family_connection_selection::provider_family_connection_selection_settings_schema;
use crate::remote_asset_install_mode::REMOTE_ASSET_INSTALL_MODES;
use crate::remote_resource_packages::is_known_remote_resource_package_id;
use crate::source_server::contracts::{
    connection_profile_schema, source_server_record_schema,
    source_server_workspace_history_entry_schema,
};
use crate::source_server::release::remote_runtime_asset_settings_schema;
use crate::wsl_user_validation::wsl_user_schema;
use crate::zcode_agent_policy::ZCODE_ENABLED_AGENT_PROVIDERS;
use crate::zcode_endpoint::normalize_zcode_endpoint_origin;

const OCCUPATIONS: [&str; 14] = [
    "office",
    "developer",
    "independent",
    "infrastructure",
    "product",
    "design",
    "student",
    "creator",
    "operations",
    "marketing",
    "finance",
    "accounting",
    "legal",
    "other",
];

/// The onboarding occupation enum; exported on its own so the onboarding record can validate
/// narrowly when it fills settings back.
fn app_settings_occupation_schema() -> Schema {
    enum_(&OCCUPATIONS)
}

/// `appSettingsOccupationEnum`.
pub fn app_settings_occupation_enum() -> Schema {
    app_settings_occupation_schema()
}

fn non_empty_string_schema() -> Schema {
    string().trim().min(1)
}

/// `localeSchema`.
pub fn locale_schema() -> Schema {
    enum_(&["zh-CN", "en-US", "fa-IR"])
}

/// `localePreferenceSchema`.
pub fn locale_preference_schema() -> Schema {
    enum_(&["system", "zh-CN", "en-US", "fa-IR"])
}

fn zcode_interaction_behavior_schema() -> Schema {
    enum_(&["queue", "guide"])
}

fn dynamic_workflow_mode_values() -> Vec<&'static str> {
    DYNAMIC_WORKFLOW_MODES
        .iter()
        .map(|mode| mode.as_str())
        .collect()
}

// launch.md "The user's choice": an unknown value read from the file (a value written by a newer
// version, read after a downgrade) is treated as "follow"; one preference field must not break
// the whole settings read.
fn dynamic_workflow_mode_setting_schema() -> Schema {
    enum_(&dynamic_workflow_mode_values())
        .optional()
        .catch_(Value::Null)
}

fn electron_release_channel_schema() -> Schema {
    enum_(&["stable", "preview"])
}

fn desktop_zoom_level_schema() -> Schema {
    number().int().min(-3).max(5)
}

fn desktop_window_size_schema() -> Schema {
    object([
        ("width", number().int().min(480)),
        ("height", number().int().min(640)),
        ("maximized", boolean()),
    ])
}

/// `integratedTerminalShellSelectionSchema`.
pub fn integrated_terminal_shell_selection_schema() -> Schema {
    discriminated_union(
        "mode",
        vec![
            object([("mode", literal("auto"))]),
            object([
                ("mode", literal("shell")),
                ("dialect", enum_(&["cmd", "git-bash"])),
                ("id", non_empty_string_schema()),
                ("label", non_empty_string_schema()),
                ("path", non_empty_string_schema()),
            ]),
        ],
    )
}

crate::wire_string_enum! {
    /// The dialect of a selected integrated terminal shell.
    pub enum IntegratedTerminalShellDialect {
        /// `"cmd"`
        Cmd = "cmd",
        /// `"git-bash"`
        GitBash = "git-bash",
    }
}

/// The type inferred from [`integrated_terminal_shell_selection_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode")]
pub enum IntegratedTerminalShellSelection {
    /// `mode: "auto"`.
    #[serde(rename = "auto")]
    Auto,
    /// `mode: "shell"`.
    #[serde(rename = "shell")]
    Shell {
        /// The shell dialect.
        dialect: IntegratedTerminalShellDialect,
        /// The shell id.
        id: String,
        /// The shell label.
        label: String,
        /// The shell path.
        path: String,
    },
}

fn enabled_agent_providers() -> Value {
    serde_json::to_value(ZCODE_ENABLED_AGENT_PROVIDERS).unwrap_or_else(|_| json!(["glm"]))
}

fn enabled_builtin_agent_cli_providers_schema() -> Schema {
    // Compatible with old settings: a historical list may still hold third-party CLI providers;
    // after parsing it is normalized to the ZCode Agent.
    array(enum_(&["claude", "opencode", "gemini", "codex", "glm"]))
        .transform(|_| enabled_agent_providers())
}

fn provider_family_domain_schema() -> Schema {
    enum_(&["zai", "bigmodel"])
}

/// `postUpdateReleaseNotesPayloadSchema`.
pub fn post_update_release_notes_payload_schema() -> Schema {
    object([
        ("version", non_empty_string_schema()),
        ("title", non_empty_string_schema()),
        ("markdown", non_empty_string_schema()),
        ("releaseDate", non_empty_string_schema().optional()),
        (
            "releaseNotesByLocale",
            partial_record(
                locale_schema(),
                object([
                    ("title", non_empty_string_schema()),
                    ("markdown", non_empty_string_schema()),
                ]),
            )
            .optional(),
        ),
    ])
}

fn skipped_electron_update_versions_schema() -> Schema {
    partial_record(electron_release_channel_schema(), non_empty_string_schema()).default_(json!({}))
}

fn remote_asset_install_mode_values() -> Vec<&'static str> {
    REMOTE_ASSET_INSTALL_MODES
        .iter()
        .map(|mode| mode.as_str())
        .collect()
}

fn remote_workspace_target_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("ssh")),
                ("host", non_empty_string_schema()),
                ("port", number().int().positive().max(65535).optional()),
                ("username", non_empty_string_schema()),
                ("sshConfigAlias", non_empty_string_schema().optional()),
                ("privateKeyPath", string().optional()),
                (
                    "assetInstallMode",
                    enum_(&remote_asset_install_mode_values()).optional(),
                ),
                (
                    "resourcePackages",
                    object([(
                        "selectedPackageIds",
                        array(string().refine(
                            |value| {
                                value
                                    .as_str()
                                    .is_some_and(is_known_remote_resource_package_id)
                            },
                            None,
                        ))
                        .optional(),
                    )])
                    .optional(),
                ),
                (
                    "passwordCredentialKey",
                    non_empty_string_schema().optional(),
                ),
                (
                    "privateKeyPassphraseCredentialKey",
                    non_empty_string_schema().optional(),
                ),
            ]),
            object([
                ("kind", literal("wsl")),
                ("distro", string().optional()),
                // Remote history reconnects use the WSL user of the settings directly, so it must
                // share the validation of the connection entry, or bypassing the UI would pollute
                // the identity / logs.
                ("user", wsl_user_schema().optional()),
            ]),
            object([
                ("kind", literal("docker")),
                ("container", non_empty_string_schema()),
            ]),
            object([
                ("kind", literal("server")),
                ("url", string().url()),
                ("name", non_empty_string_schema().optional()),
                ("workspacePath", string().optional()),
                ("serverId", non_empty_string_schema().optional()),
                ("tokenCredentialKey", non_empty_string_schema().optional()),
            ]),
        ],
    )
}

fn workspace_purpose_with_default() -> Schema {
    enum_(&["project", "conversation"]).default_("project")
}

fn app_workspace_session_entry_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("local")),
                ("workspacePath", non_empty_string_schema()),
                ("workspacePurpose", workspace_purpose_with_default()),
            ]),
            object([
                ("kind", literal("remote")),
                ("workspacePath", non_empty_string_schema()),
                ("workspacePurpose", workspace_purpose_with_default()),
                ("localWorkspacePath", non_empty_string_schema().optional()),
                ("workspaceIdentity", non_empty_string_schema().optional()),
                ("target", remote_workspace_target_schema()),
                ("lastOpenedAt", number().int().nonnegative()),
                ("lastConnectionStatus", enum_(&["connected", "failed"])),
                ("lastConnectionError", string().optional()),
            ]),
        ],
    )
}

fn web_remote_control_relay_v2_device_schema() -> Schema {
    object([
        ("deviceSid", string().min(1)),
        ("userId", string().min(1)),
        ("endpointOrigin", url()),
    ])
}

fn remote_conversation_workspace_record_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string_schema()),
        ("lastResolvedAt", number().int().nonnegative()),
    ])
    .strict()
}

fn web_remote_control_external_relay_device_schema() -> Schema {
    object([("deviceSid", non_empty_string_schema())])
}

fn web_remote_control_last_enabled_context_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        ("initialTaskId", non_empty_string_schema().optional()),
    ])
}

/// The preprocess function of the endpoint origin: `undefined` (`None`) unless the value is a
/// string holding a valid http(s) origin.
fn preprocess_zcode_endpoint_origin(value: &Value) -> Option<Value> {
    let Value::String(text) = value else {
        return None;
    };
    let trimmed = text.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() {
        return None;
    }
    normalize_zcode_endpoint_origin(trimmed)
        .ok()
        .map(Value::String)
}

fn zcode_endpoint_origin_schema() -> Schema {
    unknown()
        .transform_with(|value, _context| preprocess_zcode_endpoint_origin(value))
        .pipe(string().optional())
}

/// JavaScript truthiness of a JSON value.
fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn sanitize_zcode_endpoint_origin(value: Value) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    let Some(origin) = raw.get("zcodeEndpointOrigin") else {
        return Value::Object(raw);
    };
    match preprocess_zcode_endpoint_origin(origin) {
        Some(parsed) => {
            raw.insert("zcodeEndpointOrigin".to_string(), parsed);
        }
        None => {
            // The non-production endpoint override is a development aid; a bad value only drops
            // this field and must not take the whole settings read down.
            raw.shift_remove("zcodeEndpointOrigin");
        }
    }
    Value::Object(raw)
}

/// Drops `key` when present and rejected by `schema`.
fn drop_invalid_field(value: Value, key: &str, schema: &Schema) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    let Some(field) = raw.get(key) else {
        return Value::Object(raw);
    };
    if !schema.safe_parse(field).success {
        raw.shift_remove(key);
    }
    Value::Object(raw)
}

fn sanitize_desktop_window_size(value: Value) -> Value {
    // The window size is a non-critical preference; a bad value taking part in the whole schema
    // validation would reset every other valid setting to its default. Reading historical
    // settings only drops the damaged field; writing a patch stays strict so no more bad data
    // is produced.
    drop_invalid_field(value, "desktopWindowSize", &desktop_window_size_schema())
}

fn sanitize_embedded_browser_viewport_preference(value: Value) -> Value {
    // The display preference is not critical start-up state, and one damaged field should not
    // quarantine the whole setting.json. Reading only drops the bad preference and goes back to
    // the default; writing a patch still rejects invalid sizes and zooms strictly.
    drop_invalid_field(
        value,
        "embeddedBrowserViewportPreference",
        &embedded_browser_viewport_preference_schema(),
    )
}

fn migrate_remote_boundary_intro_acknowledgement(value: Value) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    let is_three = raw
        .get("remoteBoundaryOnboardingVersion")
        .and_then(Value::as_f64)
        == Some(3.0);
    if !is_three {
        return Value::Object(raw);
    }
    // Reason: old clients only accept 2, and writing 3 resets the whole settings to defaults.
    // An acknowledged 3 migrates to the new field while the old field's contract is restored;
    // only narrowing the schema would make the fixed version lose the settings of a stored 3.
    raw.insert("remoteBoundaryOnboardingVersion".to_string(), json!(2));
    raw.insert(
        "remoteBoundaryIntroAcknowledgedVersion".to_string(),
        json!(1),
    );
    Value::Object(raw)
}

fn migrate_task_auto_archive_reset(value: Value) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    if raw
        .get("taskAutoArchiveResetVersion")
        .and_then(Value::as_f64)
        == Some(1.0)
    {
        return Value::Object(raw);
    }
    // With the old version the switch could be on without ever having run; carrying it over
    // after the fix would suddenly archive historical sessions at start-up. The first read
    // turns it off and persists the marker; once the user turns it on again it is not reset.
    raw.insert("taskAutoArchiveEnabled".to_string(), json!(false));
    raw.insert("taskAutoArchiveResetVersion".to_string(), json!(1));
    Value::Object(raw)
}

fn migrate_one_time_default(value: Value, marker: &str, key: &str) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    if raw.get(marker) == Some(&Value::Bool(true)) {
        return Value::Object(raw);
    }
    // Initialization reason: the old version saved the default false and a manual "off" as the
    // same value, so the two cannot be told apart reliably. This version turns it on once;
    // after the migration marker is written, the user's explicit true / false is kept.
    raw.insert(key.to_string(), json!(true));
    raw.insert(marker.to_string(), json!(true));
    Value::Object(raw)
}

fn migrate_close_to_tray_on_windows_default(value: Value) -> Value {
    migrate_one_time_default(
        value,
        "closeToTrayOnWindowsMigrationInitialized",
        "closeToTrayOnWindows",
    )
}

fn migrate_message_stream_show_reasoning_default(value: Value) -> Value {
    migrate_one_time_default(
        value,
        "messageStreamShowReasoningMigrationInitialized",
        "messageStreamShowReasoning",
    )
}

fn migrate_legacy_locale_preference(value: Value) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    if raw.contains_key("localePreference") || !raw.contains_key("locale") {
        return Value::Object(raw);
    }
    let parsed_locale = locale_schema().safe_parse(raw.get("locale").unwrap_or(&Value::Null));
    let Some(locale) = parsed_locale.data.filter(|_| parsed_locale.success) else {
        return Value::Object(raw);
    };
    // The old setting.json only has locale and cannot tell "the user explicitly chose zh-CN"
    // from "the default zh-CN". A stored old configuration keeps its locale as the explicit
    // preference, so an upgrade does not switch it to system by mistake.
    raw.insert("localePreference".to_string(), locale);
    Value::Object(raw)
}

fn legacy_remote_workspace_history_entry_schema() -> Schema {
    object([
        ("id", non_empty_string_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("localWorkspacePath", non_empty_string_schema().optional()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        ("target", remote_workspace_target_schema()),
        ("lastOpenedAt", number().int().nonnegative()),
        ("lastConnectionStatus", enum_(&["connected", "failed"])),
        ("lastConnectionError", string().optional()),
    ])
}

fn migrate_legacy_builtin_agent_cli_providers(value: Value) -> Value {
    let Value::Object(mut raw) = value else {
        return value;
    };
    // Bugfix: after the migration to the single ZCode Agent, an old setting.json may still hold
    // the enabled state of removed third-party CLI providers. If those values kept flowing into
    // the UI / bot provider options they would fight the server side's single glm state. The
    // schema entry normalizes them to the ZCode Agent so the core provider state has one source
    // of truth.
    raw.insert(
        "enabledBuiltinAgentCliProviders".to_string(),
        enabled_agent_providers(),
    );
    Value::Object(raw)
}

fn strip_historical_remote_resource_packages(target: Option<&Value>) -> Value {
    let Some(target) = target else {
        return Value::Null;
    };
    let Value::Object(raw_target) = target else {
        return target.clone();
    };
    if raw_target.get("kind").and_then(Value::as_str) != Some("ssh")
        || !raw_target.contains_key("resourcePackages")
    {
        return target.clone();
    }
    let mut next_target = raw_target.clone();
    // SSH deployment always uses the full active resource set; resourcePackages in an old
    // setting.json is a historical trim, cleared at the configuration entry so later reconnects
    // or tab restores do not read it again.
    next_target.shift_remove("resourcePackages");
    Value::Object(next_target)
}

fn with_target(entry: &Map<String, Value>) -> Map<String, Value> {
    let mut next = entry.clone();
    let target = strip_historical_remote_resource_packages(entry.get("target"));
    next.insert("target".to_string(), target);
    next
}

fn legacy_remote_entry(parsed: &Map<String, Value>) -> Map<String, Value> {
    let mut entry = Map::new();
    entry.insert("kind".to_string(), json!("remote"));
    entry.insert(
        "workspacePath".to_string(),
        parsed.get("workspacePath").cloned().unwrap_or(Value::Null),
    );
    for key in ["localWorkspacePath", "workspaceIdentity"] {
        if is_truthy(parsed.get(key)) {
            entry.insert(key.to_string(), parsed[key].clone());
        }
    }
    entry.insert(
        "target".to_string(),
        strip_historical_remote_resource_packages(parsed.get("target")),
    );
    for key in ["lastOpenedAt", "lastConnectionStatus"] {
        entry.insert(
            key.to_string(),
            parsed.get(key).cloned().unwrap_or(Value::Null),
        );
    }
    if is_truthy(parsed.get("lastConnectionError")) {
        entry.insert(
            "lastConnectionError".to_string(),
            parsed["lastConnectionError"].clone(),
        );
    }
    entry
}

fn migrate_legacy_workspace_session(value: Value) -> Value {
    let Value::Object(raw) = value else {
        return value;
    };
    let mut migrated = raw.clone();
    let last_workspace_session: Vec<Value> = match raw.get("lastWorkspaceSession") {
        Some(Value::Array(entries)) => entries.clone(),
        _ => Vec::new(),
    };

    let has_legacy_remote_entries = last_workspace_session.iter().any(|entry| match entry {
        Value::Object(entry) => entry.contains_key("historyId"),
        _ => false,
    });

    let legacy_remote_history: Vec<Value> = match raw.get("remoteWorkspaceHistory") {
        Some(Value::Array(entries)) => entries.clone(),
        _ => Vec::new(),
    };
    let history_schema = legacy_remote_workspace_history_entry_schema();
    let mut legacy_remote_history_by_id: HashMap<String, Map<String, Value>> = HashMap::new();
    for entry in &legacy_remote_history {
        let sanitized_entry = match entry {
            // The older remoteWorkspaceHistory may hold retired resource package ids. The
            // historical selection is stripped before the schema runs, so the migration does not
            // drop whole remote history entries by mistake.
            Value::Object(entry) => Value::Object(with_target(entry)),
            other => other.clone(),
        };
        let parsed = history_schema.safe_parse(&sanitized_entry);
        if let Some(Value::Object(data)) = parsed.data.filter(|_| parsed.success)
            && let Some(id) = data.get("id").and_then(Value::as_str)
        {
            legacy_remote_history_by_id.insert(id.to_string(), data.clone());
        }
    }

    let mut migrated_workspace_session_entries: Vec<Map<String, Value>> = Vec::new();
    for entry in &last_workspace_session {
        let Value::Object(raw_entry) = entry else {
            continue;
        };
        let kind = raw_entry.get("kind").and_then(Value::as_str);
        if kind == Some("local")
            && let Some(Value::String(workspace_path)) = raw_entry.get("workspacePath")
        {
            let purpose = if raw_entry.get("workspacePurpose").and_then(Value::as_str)
                == Some("conversation")
            {
                "conversation"
            } else {
                "project"
            };
            let mut local = Map::new();
            local.insert("kind".to_string(), json!("local"));
            local.insert("workspacePath".to_string(), json!(workspace_path));
            local.insert("workspacePurpose".to_string(), json!(purpose));
            migrated_workspace_session_entries.push(local);
            continue;
        }
        if kind == Some("remote") {
            if raw_entry.get("workspacePath").is_some_and(Value::is_string)
                && is_truthy(raw_entry.get("target"))
            {
                migrated_workspace_session_entries.push(with_target(raw_entry));
                continue;
            }
            if let Some(Value::String(history_id)) = raw_entry.get("historyId") {
                if let Some(legacy) = legacy_remote_history_by_id.get(history_id) {
                    migrated_workspace_session_entries.push(legacy_remote_entry(legacy));
                }
                continue;
            }
        }
    }

    let migrated_legacy_local_entries: Vec<Map<String, Value>> = match raw.get("lastOpenTabs") {
        Some(Value::Array(tabs)) => tabs
            .iter()
            .filter_map(Value::as_str)
            .map(|workspace_path| {
                let mut local = Map::new();
                local.insert("kind".to_string(), json!("local"));
                local.insert("workspacePath".to_string(), json!(workspace_path));
                local.insert("workspacePurpose".to_string(), json!("project"));
                local
            })
            .collect(),
        _ => Vec::new(),
    };
    let existing_local_workspace_paths: HashSet<String> = migrated_workspace_session_entries
        .iter()
        .filter(|entry| entry.get("kind").and_then(Value::as_str) == Some("local"))
        .filter_map(|entry| entry.get("workspacePath").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    let mut next_workspace_session: Vec<Value> = migrated_workspace_session_entries
        .into_iter()
        .map(Value::Object)
        .collect();
    next_workspace_session.extend(
        migrated_legacy_local_entries
            .into_iter()
            .filter(|entry| {
                entry
                    .get("workspacePath")
                    .and_then(Value::as_str)
                    .is_none_or(|path| !existing_local_workspace_paths.contains(path))
            })
            .map(Value::Object),
    );

    // The old setting.json kept local sessions, remote history and combined sessions in three
    // places; once only one of them was deleted, start-up restore forked into "the list is still
    // there but cannot be restored" or "remote data lingers". The schema parsing stage merges them
    // into lastWorkspaceSession and removes the old fields, so every later read and write revolves
    // around a single source of truth.
    if !next_workspace_session.is_empty()
        || has_legacy_remote_entries
        || raw.get("lastOpenTabs").is_some_and(Value::is_array)
    {
        migrated.insert(
            "lastWorkspaceSession".to_string(),
            Value::Array(next_workspace_session),
        );
    }
    migrated.shift_remove("lastOpenTabs");
    migrated.shift_remove("remoteWorkspaceHistory");
    Value::Object(migrated)
}

/// The switches of the official platform services; all off by default.
/// Conversation sharing is permanently offline; account / feedback / codingPlan / officialMcp /
/// offPeak were removed with the de-Zhipu work and are no longer registered: those keys stored by
/// existing users are stripped by zod when written, an expected BREAKING behaviour.
pub fn official_service_switches_schema() -> Schema {
    object([
        ("marketplace", boolean().optional()),
        ("clientConfig", boolean().optional()),
    ])
}

fn app_settings_object_schema() -> Schema {
    object([
        ("recentProjects", array(string()).default_(json!([]))),
        ("locale", locale_schema().default_("zh-CN")),
        // User overrides of shortcuts (semantic validation is lenient in the effective table
        // stage of ui/src/shortcuts; the schema only owns the shape).
        (
            "shortcutBindings",
            record(string(), array(string())).optional(),
        ),
        (
            "localePreference",
            locale_preference_schema().default_("system"),
        ),
        ("terminalInheritSystemProfile", boolean().default_(true)),
        ("terminalFontFamily", non_empty_string_schema().optional()),
        (
            "integratedTerminalShell",
            integrated_terminal_shell_selection_schema().optional(),
        ),
        ("httpProxy", non_empty_string_schema().optional()),
        ("httpProxyNoProxy", non_empty_string_schema().optional()),
        ("httpProxyCaCertPath", non_empty_string_schema().optional()),
        (
            "embeddedBrowserAllowInsecureCertificates",
            boolean().default_(false),
        ),
        (
            "embeddedBrowserViewportPreference",
            embedded_browser_viewport_preference_schema().default_(
                serde_json::to_value(DEFAULT_EMBEDDED_BROWSER_VIEWPORT_PREFERENCE)
                    .unwrap_or(Value::Null),
            ),
        ),
        // The computer-use entry of the composer is hidden by default; the setting stays, off by
        // default. The default only applies to a missing field; users who stored false explicitly
        // keep it shown.
        ("computerUseComposerEntryHidden", boolean().default_(true)),
        ("taskAutoArchiveEnabled", boolean().default_(false)),
        ("taskAutoArchiveResetVersion", literal(1).default_(1)),
        (
            "taskAutoArchiveOlderThanDays",
            number().int().positive().max(365).default_(30),
        ),
        ("closeToTrayOnWindows", boolean().default_(true)),
        (
            "closeToTrayOnWindowsMigrationInitialized",
            boolean().default_(true),
        ),
        // default(false): new installs and existing users count as not yet placed on first start;
        // the main process decides by platform whether to migrate.
        (
            "closeToTrayLinuxMigrationInitialized",
            boolean().default_(false),
        ),
        ("keepAwakeWhileRunning", boolean().default_(false)),
        ("desktopZoomLevel", desktop_zoom_level_schema().optional()),
        ("desktopWindowSize", desktop_window_size_schema().optional()),
        (
            "desktopChromiumHardwareAccelerationEnabled",
            boolean().default_(true),
        ),
        ("messageStreamShowReasoning", boolean().default_(true)),
        (
            "messageStreamShowReasoningMigrationInitialized",
            boolean().default_(true),
        ),
        ("messageStreamShowTodos", boolean().default_(false)),
        ("toolGroupingExploreEnabled", boolean().default_(true)),
        ("toolGroupingTerminalEnabled", boolean().default_(true)),
        ("toolGroupingChangesEnabled", boolean().default_(false)),
        (
            "zcodeInteractionBehavior",
            zcode_interaction_behavior_schema().default_("queue"),
        ),
        (
            "askUserQuestionAutoResolutionEnabled",
            boolean().default_(true),
        ),
        ("modelIoFullRetentionEnabled", boolean().default_(false)),
        (
            "dynamicWorkflowMode",
            dynamic_workflow_mode_setting_schema(),
        ),
        (
            "enabledBuiltinAgentCliProviders",
            enabled_builtin_agent_cli_providers_schema().default_(enabled_agent_providers()),
        ),
        (
            "startPlanRecommendationDismissed",
            boolean().default_(false),
        ),
        (
            "providerFamilyConnectionSelections",
            provider_family_connection_selection_settings_schema().default_(json!({})),
        ),
        (
            "providerFamilyDomain",
            provider_family_domain_schema().optional(),
        ),
        (
            "providerFamilyDomainUpdatedAt",
            number().int().nonnegative().optional(),
        ),
        ("providerFamilyDomainMigrated", boolean().default_(false)),
        // After the de-Zhipu work providerFamilyDomain only has the two retired values zai /
        // bigmodel, and stored values have no valid meaning. Independent of
        // providerFamilyDomainMigrated: old users have exactly migrated already, and relying on
        // that guard would skip the cleanup.
        (
            "retiredProviderFamilySettingsPurged",
            boolean().default_(false),
        ),
        ("nativeSearchEnhancementsEnabled", boolean().default_(true)),
        (
            "toolSearchMode",
            app_tool_search_mode_schema().default_("off"),
        ),
        (
            "onboardingOccupation",
            app_settings_occupation_schema().nullish(),
        ),
        ("proactiveSuggestionsEnabled", boolean().optional()),
        ("memoryEnabled", boolean().default_(false)),
        (
            "lastWorkspaceSession",
            array(app_workspace_session_entry_schema()).default_(json!([])),
        ),
        (
            "lastActiveWorkspace",
            app_workspace_session_entry_schema().nullable().optional(),
        ),
        (
            "remoteConversationWorkspaceBySourceServerId",
            record(
                non_empty_string_schema(),
                remote_conversation_workspace_record_schema(),
            )
            .optional(),
        ),
        (
            "sourceServers",
            array(source_server_record_schema()).default_(json!([])),
        ),
        (
            "connectionProfiles",
            array(connection_profile_schema()).default_(json!([])),
        ),
        (
            "sourceServerWorkspaceHistory",
            array(source_server_workspace_history_entry_schema()).default_(json!([])),
        ),
        // Bug cause: this switch used to be declared only in the patch schema, so when
        // SettingService merged and ran the full schema again an explicit false was stripped,
        // and after a restart it was back to the default on. The full schema must own this
        // persisted fact.
        ("remoteStartupAutoReconnectEnabled", boolean().optional()),
        (
            "remoteRuntimeAssets",
            remote_runtime_asset_settings_schema().optional(),
        ),
        (
            "sourceServerDirectoryMigrationVersion",
            literal(1).optional(),
        ),
        ("remoteBoundaryOnboardingVersion", literal(2).optional()),
        (
            "remoteBoundaryIntroAcknowledgedVersion",
            literal(1).optional(),
        ),
        (
            "lastActiveTabIndex",
            number().int().nonnegative().default_(0),
        ),
        (
            "lastActiveTaskByWorkspace",
            record(string(), string()).optional(),
        ),
        ("dataBaseDir", string().trim().min(1).optional()),
        (
            "pendingPostUpdateReleaseNotes",
            post_update_release_notes_payload_schema().optional(),
        ),
        ("receivePreviewUpdates", boolean().default_(false)),
        ("autoDownloadAndInstallUpdates", boolean().default_(false)),
        (
            "skippedElectronUpdateVersions",
            skipped_electron_update_versions_schema(),
        ),
        ("settingsSyncFirstRunPromptHandled", boolean().optional()),
        (
            "webRemoteControlRelayV2Device",
            web_remote_control_relay_v2_device_schema().optional(),
        ),
        (
            "webRemoteControlExternalRelayDevice",
            web_remote_control_external_relay_device_schema().optional(),
        ),
        (
            "webRemoteControlLastEnabledContext",
            web_remote_control_last_enabled_context_schema().optional(),
        ),
        (
            "zcodeEndpointOrigin",
            zcode_endpoint_origin_schema().optional(),
        ),
        // The official service switches must be registered in the storage schema: only in the
        // patch schema they would be stripped by zod when written; the switch would seem to
        // toggle but never read back, and the UI snaps back right after a click.
        (
            "officialServices",
            official_service_switches_schema().optional(),
        ),
    ])
}

/// `appSettingsSchema`: the migrations and sanitizers, then the object schema.
pub fn app_settings_schema() -> Schema {
    preprocess(
        |value| {
            let value = migrate_task_auto_archive_reset(value.clone());
            let value = migrate_remote_boundary_intro_acknowledgement(value);
            let value = migrate_legacy_builtin_agent_cli_providers(value);
            let value = migrate_legacy_workspace_session(value);
            let value = sanitize_zcode_endpoint_origin(value);
            let value = migrate_legacy_locale_preference(value);
            let value = migrate_close_to_tray_on_windows_default(value);
            let value = migrate_message_stream_show_reasoning_default(value);
            let value = sanitize_desktop_window_size(value);
            sanitize_embedded_browser_viewport_preference(value)
        },
        app_settings_object_schema(),
    )
}

/// `appSettingsPatchSchema`.
pub fn app_settings_patch_schema() -> Schema {
    object([
        (
            "officialServices",
            official_service_switches_schema().optional(),
        ),
        ("recentProjects", array(string()).optional()),
        ("locale", locale_schema().optional()),
        (
            "shortcutBindings",
            record(string(), array(string())).optional(),
        ),
        ("localePreference", locale_preference_schema().optional()),
        ("terminalInheritSystemProfile", boolean().optional()),
        ("terminalFontFamily", non_empty_string_schema().optional()),
        (
            "integratedTerminalShell",
            integrated_terminal_shell_selection_schema().optional(),
        ),
        ("httpProxy", non_empty_string_schema().optional()),
        ("httpProxyNoProxy", non_empty_string_schema().optional()),
        ("httpProxyCaCertPath", non_empty_string_schema().optional()),
        (
            "embeddedBrowserAllowInsecureCertificates",
            boolean().optional(),
        ),
        (
            "embeddedBrowserViewportPreference",
            embedded_browser_viewport_preference_schema().optional(),
        ),
        ("computerUseComposerEntryHidden", boolean().optional()),
        ("taskAutoArchiveEnabled", boolean().optional()),
        (
            "taskAutoArchiveOlderThanDays",
            number().int().positive().max(365).optional(),
        ),
        ("closeToTrayOnWindows", boolean().optional()),
        ("keepAwakeWhileRunning", boolean().optional()),
        (
            "closeToTrayOnWindowsMigrationInitialized",
            boolean().optional(),
        ),
        ("closeToTrayLinuxMigrationInitialized", boolean().optional()),
        ("desktopZoomLevel", desktop_zoom_level_schema().optional()),
        ("desktopWindowSize", desktop_window_size_schema().optional()),
        (
            "desktopChromiumHardwareAccelerationEnabled",
            boolean().optional(),
        ),
        ("messageStreamShowReasoning", boolean().optional()),
        (
            "messageStreamShowReasoningMigrationInitialized",
            boolean().optional(),
        ),
        ("messageStreamShowTodos", boolean().optional()),
        ("toolGroupingExploreEnabled", boolean().optional()),
        ("toolGroupingTerminalEnabled", boolean().optional()),
        ("toolGroupingChangesEnabled", boolean().optional()),
        (
            "zcodeInteractionBehavior",
            zcode_interaction_behavior_schema().optional(),
        ),
        ("askUserQuestionAutoResolutionEnabled", boolean().optional()),
        ("modelIoFullRetentionEnabled", boolean().optional()),
        // The empty string is the sentinel of "delete the choice, back to follow": RPC swallows
        // undefined, and normalizeSettingsPatch normalizes it into a deletion.
        (
            "dynamicWorkflowMode",
            union(vec![enum_(&dynamic_workflow_mode_values()), literal("")]).optional(),
        ),
        (
            "enabledBuiltinAgentCliProviders",
            enabled_builtin_agent_cli_providers_schema().optional(),
        ),
        ("startPlanRecommendationDismissed", boolean().optional()),
        (
            "providerFamilyConnectionSelections",
            provider_family_connection_selection_settings_schema().optional(),
        ),
        (
            "providerFamilyDomain",
            union(vec![provider_family_domain_schema(), literal("")]).optional(),
        ),
        (
            "providerFamilyDomainUpdatedAt",
            number().int().nonnegative().optional(),
        ),
        ("providerFamilyDomainMigrated", boolean().optional()),
        ("retiredProviderFamilySettingsPurged", boolean().optional()),
        ("nativeSearchEnhancementsEnabled", boolean().optional()),
        ("toolSearchMode", app_tool_search_mode_schema().optional()),
        ("onboardingOccupation", enum_(&OCCUPATIONS).nullish()),
        ("proactiveSuggestionsEnabled", boolean().optional()),
        ("memoryEnabled", boolean().optional()),
        (
            "lastWorkspaceSession",
            array(app_workspace_session_entry_schema()).optional(),
        ),
        (
            "lastActiveWorkspace",
            app_workspace_session_entry_schema().nullable().optional(),
        ),
        (
            "remoteConversationWorkspaceBySourceServerId",
            record(
                non_empty_string_schema(),
                remote_conversation_workspace_record_schema(),
            )
            .optional(),
        ),
        (
            "sourceServers",
            array(source_server_record_schema()).optional(),
        ),
        (
            "connectionProfiles",
            array(connection_profile_schema()).optional(),
        ),
        (
            "sourceServerWorkspaceHistory",
            array(source_server_workspace_history_entry_schema()).optional(),
        ),
        ("remoteStartupAutoReconnectEnabled", boolean().optional()),
        (
            "remoteRuntimeAssets",
            remote_runtime_asset_settings_schema().optional(),
        ),
        (
            "sourceServerDirectoryMigrationVersion",
            literal(1).optional(),
        ),
        ("remoteBoundaryOnboardingVersion", literal(2).optional()),
        (
            "remoteBoundaryIntroAcknowledgedVersion",
            literal(1).optional(),
        ),
        (
            "lastActiveTabIndex",
            number().int().nonnegative().optional(),
        ),
        (
            "lastActiveTaskByWorkspace",
            record(string(), string()).optional(),
        ),
        ("dataBaseDir", string().trim().min(1).optional()),
        (
            "pendingPostUpdateReleaseNotes",
            post_update_release_notes_payload_schema().optional(),
        ),
        ("receivePreviewUpdates", boolean().optional()),
        ("autoDownloadAndInstallUpdates", boolean().optional()),
        (
            "skippedElectronUpdateVersions",
            partial_record(electron_release_channel_schema(), non_empty_string_schema()).optional(),
        ),
        ("settingsSyncFirstRunPromptHandled", boolean().optional()),
        (
            "webRemoteControlRelayV2Device",
            web_remote_control_relay_v2_device_schema().optional(),
        ),
        (
            "webRemoteControlExternalRelayDevice",
            web_remote_control_external_relay_device_schema().optional(),
        ),
        (
            "webRemoteControlLastEnabledContext",
            web_remote_control_last_enabled_context_schema().optional(),
        ),
        (
            "zcodeEndpointOrigin",
            zcode_endpoint_origin_schema().optional(),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    // From test/zcodeEndpoint.test.ts: "persists optional endpoint override in app settings".
    #[test]
    fn endpoint_override_is_normalized() {
        let parsed = app_settings_schema()
            .parse(&json!({"zcodeEndpointOrigin": "https://zcode.z.ai/path"}))
            .expect("valid settings");
        assert_eq!(parsed["zcodeEndpointOrigin"], json!("https://zcode.z.ai"));
        let patch = app_settings_patch_schema()
            .parse(&json!({"zcodeEndpointOrigin": "http://localhost:3030/foo"}))
            .expect("valid patch");
        assert_eq!(patch["zcodeEndpointOrigin"], json!("http://localhost:3030"));
        let bad = app_settings_schema()
            .parse(&json!({"zcodeEndpointOrigin": "file:///x"}))
            .expect("a bad override is dropped");
        assert!(bad.get("zcodeEndpointOrigin").is_none());
    }

    #[test]
    fn migrations_and_defaults() {
        let parsed = app_settings_schema()
            .parse(&json!({
                "locale": "en-US",
                "remoteBoundaryOnboardingVersion": 3,
                "taskAutoArchiveEnabled": true,
                "desktopWindowSize": {"width": 1},
                "dynamicWorkflowMode": "future",
                "enabledBuiltinAgentCliProviders": ["claude"],
                "lastOpenTabs": ["/a", "/b"],
                "lastWorkspaceSession": [{"kind": "local", "workspacePath": "/a"}]
            }))
            .expect("valid settings");
        assert_eq!(parsed["localePreference"], json!("en-US"));
        assert_eq!(parsed["remoteBoundaryOnboardingVersion"], json!(2));
        assert_eq!(parsed["remoteBoundaryIntroAcknowledgedVersion"], json!(1));
        assert_eq!(parsed["taskAutoArchiveEnabled"], json!(false));
        assert!(parsed.get("desktopWindowSize").is_none());
        assert!(parsed.get("dynamicWorkflowMode").is_none_or(Value::is_null));
        assert_eq!(parsed["enabledBuiltinAgentCliProviders"], json!(["glm"]));
        assert_eq!(
            parsed["lastWorkspaceSession"],
            json!([
                {"kind": "local", "workspacePath": "/a", "workspacePurpose": "project"},
                {"kind": "local", "workspacePath": "/b", "workspacePurpose": "project"}
            ])
        );
        assert!(parsed.get("lastOpenTabs").is_none());
        assert_eq!(parsed["closeToTrayOnWindows"], json!(true));
        assert_eq!(parsed["recentProjects"], json!([]));
        let selection: IntegratedTerminalShellSelection = serde_json::from_value(json!({
            "mode": "shell", "dialect": "git-bash", "id": "i", "label": "l", "path": "p"
        }))
        .expect("selection");
        assert!(matches!(
            selection,
            IntegratedTerminalShellSelection::Shell { .. }
        ));
    }
}
