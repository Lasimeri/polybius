//! Port of `packages/shared/src/validation.ts`: the run-time schemas of the shared package
//! entry: remote control app payloads (the external relay), remote targets, the host process
//! message protocol (incoming and response messages of the window host), and the persisted task
//! and session file formats.
//!
//! Differences from the TypeScript:
//! - Every schema is `fn ..._schema() -> Schema`, built once and cached. Only the types the
//!   TypeScript exports (`export type X = z.infer<...>`) have Rust types; the other schemas
//!   validate into JSON whose Rust shape lives with its consumer (for example the remote
//!   control payloads of `web_remote_control.rs`).
//! - `formatZodError` takes the [`SchemaError`] of `zc_schema`.

use std::sync::OnceLock;

use serde_json::Value;
use zc_schema::{
    PathSegment, Schema, SchemaError, array, boolean, discriminated_union, enum_, literal, number,
    object, record, string, union, unknown,
};

use crate::browser_use::commands::browser_command_schema;
use crate::browser_use::result::browser_command_result_schema;
use crate::database_startup::{database_startup_control_schema, database_startup_state_schema};
use crate::mcp_apps::instance::mcp_app_instance_schema;
use crate::model_selection::model_selection_schema;
use crate::network_capture::network_capture_batch_schema;
use crate::network_capture::network_capture_control_schema;
use crate::process_diagnostic::{ZCodeProcessDiagnostic, zcode_process_diagnostic_schema};
use crate::provider_provisioning::provider_provisioning_error_code_schema;
use crate::provider_provisioning::provider_provisioning_trigger_schema;
use crate::remote_asset_install_mode::{REMOTE_ASSET_INSTALL_MODES, RemoteAssetInstallMode};
use crate::remote_resource_packages::is_known_remote_resource_package_id;
use crate::remote_target::RemoteTarget;
use crate::source_server::release::{
    remote_runtime_asset_settings_schema, source_server_artifact_policy_schema,
};
use crate::task_realtime_core::{
    task_owner_command_delivery_schema, task_owner_command_request_schema,
    task_owner_command_result_schema, task_realtime_delivered_event_schema,
    task_realtime_event_schema, task_realtime_host_delivery_kind_schema,
    task_run_lease_acquire_request_schema, task_run_lease_result_schema,
    task_run_lease_target_schema, task_stream_mirror_publish_op_schema,
    task_stream_mirror_target_schema,
};
use crate::web_remote_control::WebRemoteControlAppPayload;
use crate::web_remote_control_rpc_transport::{
    web_remote_control_rpc_transport_ack_schema, web_remote_control_rpc_transport_frame_schema,
};
use crate::workspace_purpose::WorkspacePurpose;
use crate::zcode_agent_policy::legacy_zcode_provider_schema;
use crate::zcode_protocol::index::{
    ZCodeMcpResourceSample, ZCodeProcessResourceSample, ZCodeToolExecResource,
    zcode_mcp_resource_samples_schema, zcode_process_resource_sample_schema,
    zcode_tool_exec_resource_schema,
};
use crate::zcode_protocol_v4::core::PROTOCOL_V4_LIMITS;
use crate::zcode_protocol_v4::snapshot::error_attribution_schema;
use crate::zcode_task_types_core::ZCodeProvider;

pub use crate::validation_app_settings::{
    app_settings_occupation_enum, app_settings_patch_schema, app_settings_schema, locale_schema,
    post_update_release_notes_payload_schema,
};
pub use crate::wsl_user_validation::{WSL_USER_MAX_LENGTH, is_valid_wsl_user, wsl_user_schema};
pub use crate::zcode_task_mode_schema::zcode_task_mode_schema;

/// Builds a schema once per process and hands out clones.
macro_rules! cached {
    ($build:expr) => {{
        static CELL: OnceLock<Schema> = OnceLock::new();
        CELL.get_or_init(|| $build).clone()
    }};
}

fn js_regex(source: &str, flags: &str) -> zc_regex::JsRegex {
    zc_regex::JsRegex::new(source, flags)
        .expect("the regular expressions of the validation schemas are valid JavaScript patterns")
}

/// A JavaScript truthiness check of an optional field.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// The issues of a schema error as one line: `path: message` joined by `; ` (`<root>` for an
/// empty path).
pub fn format_zod_error(error: &SchemaError) -> String {
    error
        .issues
        .iter()
        .map(|issue| {
            let path = if issue.path.is_empty() {
                "<root>".to_string()
            } else {
                issue
                    .path
                    .iter()
                    .map(|segment| match segment {
                        PathSegment::Key(key) => key.clone(),
                        PathSegment::Index(index) => index.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(".")
            };
            format!("{path}: {}", issue.message)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// `z.string().trim().min(1)`.
pub fn non_empty_string_schema() -> Schema {
    cached!(string().trim().min(1))
}

/// `z.array(z.string())`.
pub fn string_array_schema() -> Schema {
    cached!(array(string()))
}

// Task04B: the topic physical-frame meter computes the mobile relay shell from the protocol
// maximum length of bridge/recovery ids; without a mechanical bound at the untrusted payload
// entry the 1MiB limit would only be an estimate.
fn web_remote_control_transport_id_schema() -> Schema {
    cached!(
        non_empty_string_schema()
            .max(PROTOCOL_V4_LIMITS.transport_envelope_id_max_chars)
            .regex(js_regex("^[A-Za-z0-9._~-]+$", "u"))
    )
}

/// The schema of a workspace a phone can open.
pub fn web_remote_control_workspace_target_schema() -> Schema {
    cached!(object([
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        ("remoteSessionId", non_empty_string_schema().optional()),
        ("label", non_empty_string_schema()),
        (
            "workspacePurpose",
            enum_(&["project", "conversation"]).optional(),
        ),
        ("kind", enum_(&["local", "remote"])),
        (
            "connectionState",
            enum_(&["connected", "disconnected", "reconnecting"]).optional(),
        ),
        ("lastConnectionError", string().optional()),
    ]))
}

/// The schema of the workspaces a phone can open.
pub fn web_remote_control_workspace_targets_schema() -> Schema {
    cached!(array(web_remote_control_workspace_target_schema()))
}

/// The schema of a workspace reconnect request.
pub fn web_remote_control_reconnect_workspace_request_schema() -> Schema {
    cached!(object([
        ("requestId", non_empty_string_schema()),
        ("workspaceKey", non_empty_string_schema()),
    ]))
}

/// The schema of the result of a workspace reconnect.
pub fn web_remote_control_reconnect_workspace_result_schema() -> Schema {
    cached!(union(vec![
        object([
            ("requestId", non_empty_string_schema()),
            ("workspaceKey", non_empty_string_schema()),
            ("success", literal(true)),
        ]),
        object([
            ("requestId", non_empty_string_schema()),
            ("workspaceKey", non_empty_string_schema()),
            ("success", literal(false)),
            ("error", string()),
        ]),
    ]))
}

/// The schema of the failure reason of web remote control.
pub fn web_remote_control_failure_reason_schema() -> Schema {
    cached!(enum_(&[
        "auth-required",
        "session-not-found",
        "session-expired",
        "session-conflict",
        "workspace-closed",
        "desktop-disconnected",
        "invalid-mobile-connection",
        "desktop-bootstrap-timeout",
        "connection-recovery-timeout",
        "relay-unavailable",
        "unsupported-action",
        "unexpected-error",
    ]))
}

/// The schema of a workspace bridge of the external relay.
pub fn web_remote_control_external_workspace_bridge_schema() -> Schema {
    let id = web_remote_control_transport_id_schema;
    let generation = || number().int().nonnegative().optional();
    cached!(discriminated_union(
        "kind",
        vec![
            object([
                ("bridgeSessionId", id()),
                ("bridgeGeneration", generation()),
                ("recoveryId", id().optional()),
                ("kind", literal("local")),
                ("workspaceKey", non_empty_string_schema()),
                ("workspacePath", non_empty_string_schema()),
                ("initialTaskId", non_empty_string_schema().optional()),
            ]),
            object([
                ("bridgeSessionId", id()),
                ("bridgeGeneration", generation()),
                ("recoveryId", id().optional()),
                ("kind", literal("remote")),
                ("workspaceKey", non_empty_string_schema()),
                ("workspacePath", non_empty_string_schema()),
                ("workspaceIdentity", non_empty_string_schema()),
                (
                    "workspacePurpose",
                    enum_(&["project", "conversation"]).optional(),
                ),
                ("remoteSessionId", non_empty_string_schema()),
                ("initialTaskId", non_empty_string_schema().optional()),
                (
                    "capabilities",
                    object([("windowProjectDirectory", literal(true).optional())]).optional(),
                ),
            ]),
        ],
    ))
}

/// The schema of the view state of a phone.
pub fn web_remote_control_mobile_view_state_schema() -> Schema {
    cached!(object([
        ("activeWorkspaceKey", non_empty_string_schema().optional()),
        ("activeTaskId", non_empty_string_schema().optional()),
        ("updatedAt", number().finite()),
    ]))
}

/// The schema of the task a phone looks at.
pub fn web_remote_control_mobile_task_view_schema() -> Schema {
    cached!(
        object([
            ("workspacePath", non_empty_string_schema()),
            ("workspaceIdentity", non_empty_string_schema().optional()),
            ("taskId", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// The schema of the device information of a phone.
pub fn web_remote_control_mobile_device_info_schema() -> Schema {
    cached!(object([
        ("platform", non_empty_string_schema()),
        ("version", non_empty_string_schema()),
        ("name", non_empty_string_schema()),
        ("userAgent", string().optional()),
        ("language", string().optional()),
        ("languages", array(string()).optional()),
        ("browserPlatform", string().optional()),
        (
            "viewport",
            object([
                ("width", number().finite()),
                ("height", number().finite()),
                ("devicePixelRatio", number().finite()),
            ])
            .optional(),
        ),
        (
            "screen",
            object([("width", number().finite()), ("height", number().finite())]).optional(),
        ),
        ("timezone", string().optional()),
        ("online", boolean().optional()),
        ("updatedAt", number().finite()),
    ]))
}

/// The schema of the bootstrap of a window control session.
pub fn web_remote_control_window_bootstrap_result_schema() -> Schema {
    cached!(object([
        ("windowControlSessionId", non_empty_string_schema()),
        ("desktopAppVersion", non_empty_string_schema().optional()),
        ("workspaces", web_remote_control_workspace_targets_schema()),
        (
            "initialViewState",
            web_remote_control_mobile_view_state_schema().optional(),
        ),
        (
            "mobileViewState",
            web_remote_control_mobile_view_state_schema().optional(),
        ),
        (
            "mobileTaskViewEpoch",
            web_remote_control_transport_id_schema().optional(),
        ),
    ]))
}

/// The schema of the workspace list of a phone.
pub fn web_remote_control_workspace_list_result_schema() -> Schema {
    cached!(object([
        ("workspaces", web_remote_control_workspace_targets_schema()),
        ("activeWorkspaceKey", non_empty_string_schema().optional()),
        ("activeTaskId", non_empty_string_schema().optional()),
    ]))
}

/// The schema of a platform method callable through the relay (only the methods the relay
/// forwards).
pub fn web_remote_control_platform_method_schema() -> Schema {
    cached!(enum_(&[
        "isDockerAvailable",
        "listWSLDistros",
        "listDockerContainers",
        "listSSHConfigAliases",
        "loadMcpFromUserDirectory",
        "saveMcpToUserDirectory",
        "migrateLegacyCommonMcp",
    ]))
}

fn workspace_bridge_open_payload_schema() -> Schema {
    let project = object([
        ("projectId", non_empty_string_schema().nullable()),
        ("hostId", non_empty_string_schema().optional()),
        ("draftId", string().uuid().optional()),
        ("reuseDraft", boolean().optional()),
    ])
    .strict()
    .refine(
        |intent| {
            (!truthy(intent.get("draftId")) || intent.get("projectId") == Some(&Value::Null))
                && (!truthy(intent.get("reuseDraft")) || truthy(intent.get("draftId")))
        },
        "Only an unclassified draft can reuse its directory",
    );
    object([
        ("zcode_type", literal("workspace-bridge-open")),
        ("requestId", non_empty_string_schema()),
        ("bridgeSessionId", web_remote_control_transport_id_schema()),
        ("bridgeGeneration", number().int().nonnegative().optional()),
        (
            "recoveryId",
            web_remote_control_transport_id_schema().optional(),
        ),
        ("workspaceKey", non_empty_string_schema()),
        ("taskId", non_empty_string_schema().optional()),
        ("taskHostId", non_empty_string_schema().optional()),
        ("fileTreeTaskId", non_empty_string_schema().optional()),
        ("project", project.optional()),
    ])
    .refine(
        |request| {
            let has = |name: &str| truthy(request.get(name));
            (!has("project") || (!has("taskId") && !has("fileTreeTaskId")))
                && !(has("taskId") && has("fileTreeTaskId"))
                && (!has("fileTreeTaskId") || has("taskHostId"))
                && (!has("taskHostId") || has("taskId") || has("fileTreeTaskId"))
        },
        "Project draft cannot target an existing task",
    )
}

fn web_remote_control_app_payload_schemas() -> Vec<Schema> {
    let id = web_remote_control_transport_id_schema;
    let generation = || number().int().nonnegative().optional();
    let request_id = non_empty_string_schema;
    vec![
        object([
            ("zcode_type", literal("bootstrap-request")),
            ("requestId", request_id()),
        ]),
        object([
            ("zcode_type", literal("bootstrap-response")),
            ("requestId", request_id()),
            ("success", literal(true)),
            (
                "result",
                web_remote_control_window_bootstrap_result_schema(),
            ),
        ]),
        object([
            ("zcode_type", literal("workspace-list-request")),
            ("requestId", request_id()),
        ]),
        object([
            ("zcode_type", literal("workspace-list-response")),
            ("requestId", request_id()),
            ("success", literal(true)),
            ("result", web_remote_control_workspace_list_result_schema()),
        ]),
        object([
            ("zcode_type", literal("workspace-list-updated")),
            ("result", web_remote_control_workspace_list_result_schema()),
        ]),
        workspace_bridge_open_payload_schema(),
        object([
            ("zcode_type", literal("workspace-bridge-ready")),
            ("requestId", request_id()),
            ("bridgeSessionId", id()),
            ("bridgeGeneration", generation()),
            ("recoveryId", id().optional()),
            (
                "bridge",
                web_remote_control_external_workspace_bridge_schema(),
            ),
        ]),
        object([
            ("zcode_type", literal("workspace-bridge-error")),
            ("requestId", request_id()),
            ("bridgeSessionId", id().optional()),
            ("bridgeGeneration", generation()),
            ("recoveryId", id().optional()),
            ("reason", web_remote_control_failure_reason_schema()),
            ("error", string()),
        ]),
        object([
            ("zcode_type", literal("workspace-reconnect-request")),
            ("requestId", request_id()),
            ("workspaceKey", request_id()),
        ]),
        object([
            ("zcode_type", literal("workspace-reconnect-response")),
            ("requestId", request_id()),
            ("workspaceKey", request_id()),
            ("success", literal(true)),
        ]),
        object([
            ("zcode_type", literal("workspace-reconnect-response")),
            ("requestId", request_id()),
            ("workspaceKey", request_id()),
            ("success", literal(false)),
            ("error", string()),
        ]),
        object([
            ("zcode_type", literal("mobile-view-state-update")),
            ("viewState", web_remote_control_mobile_view_state_schema()),
            (
                "deviceInfo",
                web_remote_control_mobile_device_info_schema().optional(),
            ),
        ]),
        object([
            ("zcode_type", literal("mobile-task-view-update")),
            ("epoch", id()),
            (
                "seq",
                number()
                    .int()
                    .nonnegative()
                    .max(zc_json::number::MAX_SAFE_INTEGER),
            ),
            ("bridgeSessionId", id()),
            ("bridgeGeneration", generation()),
            (
                "view",
                web_remote_control_mobile_task_view_schema().nullable(),
            ),
        ])
        .strict(),
        object([
            ("zcode_type", literal("mobile-task-view-request")),
            ("epoch", id()),
        ])
        .strict(),
        object([
            ("zcode_type", literal("platform-request")),
            ("requestId", request_id()),
            ("method", web_remote_control_platform_method_schema()),
            ("args", unknown().optional()),
        ]),
        object([
            ("zcode_type", literal("platform-response")),
            ("requestId", request_id()),
            ("method", web_remote_control_platform_method_schema()),
            ("success", literal(true)),
            ("result", unknown()),
        ]),
        object([
            ("zcode_type", literal("platform-response")),
            ("requestId", request_id()),
            ("method", web_remote_control_platform_method_schema()),
            ("success", literal(false)),
            ("error", string()),
        ]),
        // Bug fix: 04D-3 must switch fragments/ACKs and the acknowledged adapter atomically.
        // Still accepting the legacy single frame would let raw bytes bypass the ACK/replay
        // owner and the 1MiB shell hard bound.
        web_remote_control_rpc_transport_frame_schema(),
        web_remote_control_rpc_transport_ack_schema(),
        object([
            ("zcode_type", literal("bridge-degraded")),
            ("bridgeSessionId", id()),
            ("bridgeGeneration", generation()),
            ("recoveryId", id().optional()),
            (
                "reason",
                enum_(&[
                    "rpc-transport-fault",
                    "rpc-frame-gap",
                    "buffer-overflow",
                    "buffer-timeout",
                    "source-session-replaced",
                ]),
            ),
            ("seq", number().int().nonnegative().optional()),
            ("expectedSeq", number().int().nonnegative().optional()),
            ("droppedCount", number().int().nonnegative().optional()),
        ]),
        object([
            ("zcode_type", literal("app-error")),
            ("requestId", request_id().optional()),
            ("bridgeSessionId", id().optional()),
            ("reason", web_remote_control_failure_reason_schema()),
            ("error", string()),
        ]),
        object([
            ("zcode_type", literal("mobile-diagnostic")),
            (
                "event",
                enum_(&[
                    "state-transition",
                    "socket-close",
                    "socket-error",
                    "recover-start",
                    "recover-scheduled",
                    "pair-status",
                    "failure",
                ]),
            ),
            ("timestamp", number().int().nonnegative()),
            ("state", string().optional()),
            ("previousState", string().optional()),
            ("pairStatus", enum_(&["waiting", "matched"]).optional()),
            ("closeCode", number().int().optional()),
            ("closeReason", string().optional()),
            ("wasClean", boolean().optional()),
            ("wasPaired", boolean().optional()),
            (
                "failureReason",
                web_remote_control_failure_reason_schema().optional(),
            ),
            ("failureMessage", string().optional()),
            ("visibilityState", string().optional()),
            ("online", boolean().optional()),
            ("hiddenDurationMs", number().int().nonnegative().optional()),
        ]),
    ]
}

// Bug fix: several messages of the app payload share a zcode_type (platform-response, for
// example), so z.discriminatedUnion("zcode_type") cannot be used: schema initialisation would
// fail on the duplicate values. The same run-time constraints are kept with a plain union, so
// untrusted payloads of the external relay are still checked mechanically before they enter
// desktop/web routing.
/// The schema of a payload of the remote control application protocol.
pub fn web_remote_control_app_payload_schema() -> Schema {
    cached!(union(web_remote_control_app_payload_schemas()))
}

/// Parses an untrusted remote control payload; `None` when it is not valid.
pub fn parse_web_remote_control_app_payload(payload: &Value) -> Option<WebRemoteControlAppPayload> {
    let parsed = web_remote_control_app_payload_schema()
        .parse(payload)
        .ok()?;
    serde_json::from_value(parsed).ok()
}

/// The schema of a credential record (string keys and values).
pub fn credential_record_schema() -> Schema {
    cached!(record(string(), string()))
}

/// The schema of a credential key.
pub fn credential_key_schema() -> Schema {
    non_empty_string_schema()
}

/// The schema of a credential value.
pub fn credential_value_schema() -> Schema {
    cached!(string())
}

/// The schema of the SSH connection options.
pub fn ssh_connect_options_schema() -> Schema {
    cached!(object([
        ("kind", literal("ssh")),
        ("host", non_empty_string_schema()),
        ("port", number().int().positive().max(65535).optional()),
        ("username", non_empty_string_schema()),
        ("sshConfigAlias", non_empty_string_schema().optional()),
        ("password", string().optional()),
        ("privateKeyPath", string().optional()),
        ("privateKeyPassphrase", string().optional()),
        (
            "assetInstallMode",
            enum_(&REMOTE_ASSET_INSTALL_MODES.map(RemoteAssetInstallMode::as_str)).optional(),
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
    ]))
}

/// The schema of the WSL connection options.
pub fn wsl_connect_options_schema() -> Schema {
    cached!(object([
        ("kind", literal("wsl")),
        ("distro", string().optional()),
        ("user", wsl_user_schema().optional()),
    ]))
}

/// The schema of the Docker connection options.
pub fn docker_connect_options_schema() -> Schema {
    cached!(object([
        ("kind", literal("docker")),
        ("container", non_empty_string_schema()),
    ]))
}

/// The schema of the server connection options.
pub fn server_connect_options_schema() -> Schema {
    cached!(object([
        ("kind", literal("server")),
        ("url", string().url()),
        ("name", non_empty_string_schema().optional()),
        ("token", string().optional()),
        ("workspacePath", string().optional()),
        ("serverId", non_empty_string_schema().optional()),
    ]))
}

/// The schema of a remote target.
pub fn remote_target_schema() -> Schema {
    cached!(discriminated_union(
        "kind",
        vec![
            ssh_connect_options_schema(),
            wsl_connect_options_schema(),
            docker_connect_options_schema(),
            server_connect_options_schema(),
        ],
    ))
}

/// The schema of the hello message of a host process.
pub fn hello_message_schema() -> Schema {
    cached!(object([
        ("type", literal("zcode-hello")),
        ("version", string()),
        ("platform", string()),
        ("arch", string()),
        ("pid", number().int()),
    ]))
}

/// The schema of the acknowledgement of a hello message.
pub fn hello_ack_message_schema() -> Schema {
    cached!(object([
        ("type", literal("zcode-hello-ack")),
        ("version", string()),
        ("clientId", non_empty_string_schema()),
    ]))
}

/// The schema of a renderer log entry.
pub fn renderer_log_payload_schema() -> Schema {
    cached!(object([
        ("level", enum_(&["info", "warn", "error"])),
        ("args", array(unknown())),
    ]))
}

/// The schema of a task notification.
pub fn task_notification_payload_schema() -> Schema {
    cached!(object([
        ("taskId", non_empty_string_schema()),
        (
            "status",
            enum_(&[
                "completed",
                "failed",
                "permission_request",
                "elicitation_request",
                "feedback_update",
            ]),
        ),
        ("requestId", non_empty_string_schema().optional()),
        ("title", string()),
        ("body", string()),
    ]))
}

/// The schema of a broadcast message between windows.
pub fn broadcast_message_schema() -> Schema {
    cached!(object([
        ("channel", non_empty_string_schema()),
        ("payload", unknown()),
        ("sourceWindowId", number().int().optional()),
    ]))
}

/// The schema of the remote asset directories.
pub fn remote_asset_dirs_schema() -> Schema {
    cached!(object([
        ("mockCdnDir", string().optional()),
        ("remoteCdnBaseUrl", string().optional()),
        ("remoteCdnBaseUrls", array(string()).optional()),
        ("remoteCacheDir", string().optional()),
        (
            "sourceServerArtifactPolicy",
            source_server_artifact_policy_schema().optional(),
        ),
        (
            "runtimeAssetSettings",
            remote_runtime_asset_settings_schema().optional(),
        ),
    ]))
}

fn host_agent_warmup_target_schema() -> Schema {
    cached!(object([
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
    ]))
}

/// The schema of the `init-local` message of a host process.
pub fn host_init_local_message_schema() -> Schema {
    cached!(object([
        ("type", literal("init-local")),
        ("databaseStartupId", string().min(1).max(128).optional()),
        ("hostId", non_empty_string_schema().optional()),
        (
            "deliveryKind",
            task_realtime_host_delivery_kind_schema().optional(),
        ),
        ("deviceMid", string().optional()),
        ("feedbackApiBase", string().url().optional()),
        ("workspacePath", non_empty_string_schema().optional()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        // Startup only warms up the active workspace (desktop STARTUP_AGENT_WARMUP_LIMIT = 1);
        // the protocol tightens the bound in step.
        (
            "agentWarmupTargets",
            array(host_agent_warmup_target_schema()).max(1).optional(),
        ),
        (
            "agentSpawnFallbackCwd",
            non_empty_string_schema().optional()
        ),
        ("remoteAssets", remote_asset_dirs_schema().optional()),
        // The real-time UI language of Main when spawning; later changes are pushed by
        // application-locale-changed.
        ("locale", locale_schema().optional()),
        (
            "zcodeBuiltinProviderConfigFilePath",
            non_empty_string_schema()
        ),
        (
            "runtimeProcessEnvPatch",
            record(
                string().regex(js_regex("^[A-Za-z_][A-Za-z0-9_]*$", "")),
                string(),
            )
            .optional(),
        ),
    ]))
}

/// The schema of the descriptor of a remote workspace of a window host.
pub fn window_host_remote_workspace_descriptor_schema() -> Schema {
    cached!(
        object([
            // The online connection reused directly by this request; only a redacted target,
            // not persisted session state.
            ("reusedConnectionTarget", remote_target_schema().optional()),
            ("sourceServerId", non_empty_string_schema().optional()),
            ("remoteSessionId", non_empty_string_schema()),
            ("target", remote_target_schema()),
            ("workspacePath", non_empty_string_schema().optional()),
            ("workspaceIdentity", non_empty_string_schema().optional()),
            (
                "workspacePurpose",
                enum_(&["project", "conversation"]).optional(),
            ),
            ("generation", number().int().positive()),
        ])
        .strict()
    )
}

/// The type inferred from [`window_host_remote_workspace_descriptor_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowHostRemoteWorkspaceDescriptor {
    /// The online connection reused by this request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reused_connection_target: Option<RemoteTarget>,
    /// The Source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The remote session.
    pub remote_session_id: String,
    /// The target.
    pub target: RemoteTarget,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
    /// The generation.
    pub generation: u64,
}

/// The metadata contract of the remote workspace MessagePort from Desktop Main through Preload
/// to the Renderer.
pub fn scoped_service_port_payload_schema() -> Schema {
    cached!(
        window_host_remote_workspace_descriptor_schema()
            .pick(&["sourceServerId", "target", "workspacePurpose"])
            .extend([
                ("attachmentId", non_empty_string_schema()),
                ("sessionId", non_empty_string_schema()),
                ("workspacePath", non_empty_string_schema()),
                ("workspaceIdentity", non_empty_string_schema()),
            ])
            .strict()
    )
}

/// The type inferred from [`scoped_service_port_payload_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopedServicePortPayload {
    /// The Source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The target.
    pub target: RemoteTarget,
    /// The purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
    /// The attachment.
    pub attachment_id: String,
    /// The session.
    pub session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
}

/// The schema of the scope of a window host attachment.
pub fn window_host_attachment_scope_schema() -> Schema {
    cached!(discriminated_union(
        "kind",
        vec![
            object([("kind", literal("local"))]).strict(),
            object([
                ("kind", literal("source-settings")),
                ("sourceServerId", non_empty_string_schema()),
            ])
            .strict(),
            object([
                ("kind", literal("remote")),
                ("sourceServerId", non_empty_string_schema().optional()),
                ("remoteSessionId", non_empty_string_schema()),
                ("workspacePath", non_empty_string_schema()),
                ("workspaceIdentity", non_empty_string_schema()),
            ])
            .strict(),
        ],
    ))
}

/// The type inferred from [`window_host_attachment_scope_schema`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum WindowHostAttachmentScope {
    /// The local workspace.
    #[serde(rename = "local")]
    Local,
    /// The settings of a Source server.
    #[serde(rename = "source-settings")]
    SourceSettings {
        /// The Source server.
        source_server_id: String,
    },
    /// A remote workspace.
    #[serde(rename = "remote")]
    Remote {
        /// The Source server.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_server_id: Option<String>,
        /// The remote session.
        remote_session_id: String,
        /// The workspace path.
        workspace_path: String,
        /// The workspace identity.
        workspace_identity: String,
    },
}

/// The schema of the `connect-remote-workspace` message.
pub fn host_connect_remote_workspace_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("connect-remote-workspace")),
            ("requestId", non_empty_string_schema()),
            ("target", remote_target_schema()),
            ("remoteAssets", remote_asset_dirs_schema()),
            ("workspacePath", non_empty_string_schema().optional()),
            ("workspaceIdentity", non_empty_string_schema().optional()),
            ("confirmSourceServerInstall", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the `cancel-remote-workspace-connect` message.
pub fn host_cancel_remote_workspace_connect_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("cancel-remote-workspace-connect")),
            ("requestId", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// The schema of the `bind-remote-workspace-context` message.
pub fn host_bind_remote_workspace_context_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("bind-remote-workspace-context")),
            ("requestId", non_empty_string_schema()),
            ("remoteSessionId", non_empty_string_schema()),
            ("workspacePath", non_empty_string_schema()),
            ("workspaceIdentity", non_empty_string_schema()),
            (
                "workspacePurpose",
                enum_(&["project", "conversation"]).optional(),
            ),
            ("legacyRouteHint", non_empty_string_schema().optional()),
        ])
        .strict()
    )
}

/// The schema of the `cancel-remote-workspace-bind` message.
pub fn host_cancel_remote_workspace_bind_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("cancel-remote-workspace-bind")),
            ("requestId", non_empty_string_schema()),
            ("remoteSessionId", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// The schema of the `dispose-remote-workspace-session` message.
pub fn host_dispose_remote_workspace_session_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("dispose-remote-workspace-session")),
            ("requestId", non_empty_string_schema()),
            ("remoteSessionId", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// The schema of the `attach-service-port` message.
pub fn host_attach_service_port_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("attach-service-port")),
            // main may only declare the source of the attachment; connectionId is still
            // assigned by the host process. desktop reload/remote reattach must be continuous
            // explicitly, and the phone shared-host must be replayable.
            ("requestId", non_empty_string_schema()),
            ("attachmentId", non_empty_string_schema()),
            (
                "clientMode",
                enum_(&["desktop-continuous", "web-remote-replayable"]),
            ),
            ("scope", window_host_attachment_scope_schema()),
        ])
        .strict()
    )
}

/// The schema of the `detach-service-port` message.
pub fn host_detach_service_port_message_schema() -> Schema {
    cached!(object([
        ("type", literal("detach-service-port")),
        ("attachmentId", non_empty_string_schema()),
    ]))
}

/// The schema of the `dispose` message.
pub fn host_dispose_message_schema() -> Schema {
    cached!(object([("type", literal("dispose"))]))
}

/// The schema of the `broadcast` envelope.
pub fn host_broadcast_envelope_schema() -> Schema {
    cached!(object([
        ("type", literal("broadcast")),
        ("message", broadcast_message_schema()),
    ]))
}

/// The schema of the `broadcast-claim-result` message.
pub fn host_broadcast_claim_result_message_schema() -> Schema {
    cached!(discriminated_union(
        "status",
        vec![
            object([
                ("type", literal("broadcast-claim-result")),
                ("requestId", non_empty_string_schema()),
                ("status", literal("acquired")),
                ("claimToken", non_empty_string_schema()),
            ]),
            object([
                ("type", literal("broadcast-claim-result")),
                ("requestId", non_empty_string_schema()),
                ("status", literal("busy")),
                ("retryAfterMs", number().int().nonnegative()),
            ]),
            object([
                ("type", literal("broadcast-claim-result")),
                ("requestId", non_empty_string_schema()),
                ("status", literal("committed")),
            ]),
        ],
    ))
}

/// The schema of the `task-realtime-deliver` message.
pub fn host_task_realtime_deliver_message_schema() -> Schema {
    cached!(object([
        ("type", literal("task-realtime-deliver")),
        ("event", task_realtime_delivered_event_schema()),
    ]))
}

/// The schema of the `task-run-lease-result` message.
pub fn host_task_run_lease_result_message_schema() -> Schema {
    cached!(object([
        ("type", literal("task-run-lease-result")),
        ("result", task_run_lease_result_schema()),
    ]))
}

/// The schema of the `task-owner-command-deliver` message.
pub fn host_task_owner_command_deliver_message_schema() -> Schema {
    cached!(object([
        ("type", literal("task-owner-command-deliver")),
        ("command", task_owner_command_delivery_schema()),
    ]))
}

/// The schema of the `task-owner-command-result` message.
pub fn host_task_owner_command_result_message_schema() -> Schema {
    cached!(object([
        ("type", literal("task-owner-command-result")),
        ("result", task_owner_command_result_schema()),
    ]))
}

/// The schema of a message between sessions.
pub fn session_message_request_schema() -> Schema {
    cached!(object([
        ("content", non_empty_string_schema()),
        ("createdAt", non_empty_string_schema()),
        ("fromSessionId", non_empty_string_schema()),
        ("messageId", non_empty_string_schema()),
        ("requestId", non_empty_string_schema()),
        ("toSessionId", non_empty_string_schema()),
    ]))
}

/// The schema of the delivery result of a message between sessions.
pub fn session_message_delivery_result_schema() -> Schema {
    cached!(object([
        ("error", string().optional()),
        ("messageId", non_empty_string_schema()),
        ("requestId", non_empty_string_schema()),
        ("sessionId", non_empty_string_schema()),
        ("status", enum_(&["success", "failed"])),
    ]))
}

/// The schema of a session route.
pub fn session_route_schema() -> Schema {
    cached!(object([("sessionId", non_empty_string_schema())]))
}

/// The schema of the `session-message-deliver` message.
pub fn host_session_message_deliver_message_schema() -> Schema {
    cached!(object([
        ("type", literal("session-message-deliver")),
        ("request", session_message_request_schema()),
    ]))
}

/// The schema of the `session-message-delivery-result` message.
pub fn host_session_message_delivery_result_message_schema() -> Schema {
    cached!(object([
        ("type", literal("session-message-delivery-result")),
        ("result", session_message_delivery_result_schema()),
    ]))
}

/// The schema of the `feedback-log-archive-result` message.
pub fn host_feedback_log_archive_result_message_schema() -> Schema {
    cached!(object([
        ("type", literal("feedback-log-archive-result")),
        ("requestId", non_empty_string_schema()),
        ("ok", boolean()),
        ("path", string().optional()),
        ("size", number().int().nonnegative().optional()),
        ("error", string().optional()),
    ]))
}

// main -> host: a scheduled task is due. A cron within a session with targetTaskId sends the
// prompt straight to the current session; only historic unbound tasks fall back to createTask +
// sendPrompt to make a session.
/// The schema of the `cron-run` message.
pub fn host_cron_run_message_schema() -> Schema {
    cached!(object([
        ("type", literal("cron-run")),
        ("automationId", non_empty_string_schema()),
        ("runId", non_empty_string_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", string().optional()),
        ("projectId", non_empty_string_schema().nullable().optional()),
        ("hostId", non_empty_string_schema().optional()),
        (
            "additionalDirectories",
            array(non_empty_string_schema()).max(256).optional(),
        ),
        ("prompt", non_empty_string_schema()),
        ("targetTaskId", non_empty_string_schema().optional()),
        ("modelSelection", model_selection_schema().optional()),
        ("mode", string().optional()),
    ]))
}

// main -> host: an idle-time task is dispatched (modelled on cron-run, with its own fields). The
// first run carries no conversationId/sessionId and the host makes a new session with
// createTask; the 3h continuation / interruption recovery carries both and resumes the same
// session. serverTicketId lets the idle plan adapter inject the X-Off-Peak-Ticket-ID request
// header (run scope).
/// The schema of the `off-peak-run` message.
pub fn host_off_peak_run_message_schema() -> Schema {
    cached!(object([
        ("type", literal("off-peak-run")),
        ("offPeakTaskId", non_empty_string_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", string().optional()),
        ("projectId", non_empty_string_schema().nullable().optional()),
        ("hostId", non_empty_string_schema().optional()),
        (
            "additionalDirectories",
            array(non_empty_string_schema()).max(256).optional(),
        ),
        ("prompt", non_empty_string_schema()),
        // The four permission levels map onto the existing ZCodeTaskMode; transported as a loose
        // string like the mode of cron-run.
        ("permissionMode", non_empty_string_schema()),
        ("modelSelection", model_selection_schema()),
        ("conversationId", string().optional()),
        ("sessionId", string().optional()),
        ("serverTicketId", string().optional()),
    ]))
}

// main -> host: the result of a browser-use command (joined to the pending entry of the host by
// requestId).
/// The schema of the `browser-execute-result` message.
pub fn host_browser_execute_result_message_schema() -> Schema {
    cached!(object([
        ("type", literal("browser-execute-result")),
        ("requestId", non_empty_string_schema()),
        ("result", browser_command_result_schema()),
    ]))
}

/// The schema of the `local-media-preview-path-authorize-result` message.
pub fn host_local_media_preview_path_authorize_result_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("local-media-preview-path-authorize-result")),
            ("requestId", non_empty_string_schema()),
            ("ok", boolean()),
            ("path", non_empty_string_schema().optional()),
            ("error", string().optional()),
        ])
        .strict()
    )
}

/// main -> host: the registration result of a plugin UI sandbox
/// (PluginSandboxRegisterResultPayload).
pub fn host_plugin_sandbox_register_result_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("plugin-sandbox-register-result")),
            ("requestId", non_empty_string_schema()),
            ("ok", boolean()),
            ("instance", mcp_app_instance_schema().optional()),
            ("sandboxId", non_empty_string_schema().optional()),
            ("initId", number().int().nonnegative().optional()),
            ("shellUrl", non_empty_string_schema().optional()),
            ("partition", non_empty_string_schema().optional()),
            // The presentation fields in force at registration (after the resource-level-first
            // merge), returned to the renderer for the initial height / border. Bug fix: this
            // schema is strict; one undeclared field in the handle makes the host reject the
            // whole reply, the bridge never gets its handle and the card stays in preparing
            // (reproduced by the 2026-09-12 inline e2e). A change of PluginSandboxHandle must be
            // mirrored here.
            (
                "resourceMeta",
                object([
                    ("prefersBorder", boolean().optional()),
                    ("heightHint", number().int().positive().optional()),
                    ("minFrameHeight", number().int().positive().optional()),
                    ("showInline", boolean().optional()),
                    // The browser permissions the resource declares travel back to the renderer
                    // with the handle (into hostContext.permissions); the same enum as the
                    // permissions of the registration request.
                    (
                        "permissions",
                        array(enum_(&[
                            "camera",
                            "microphone",
                            "geolocation",
                            "clipboardWrite",
                        ]))
                        .optional(),
                    ),
                ])
                .strict()
                .optional(),
            ),
            ("error", string().optional()),
        ])
        .strict()
    )
}

/// The schema of the `cua-pip-focus-changed` message.
pub fn host_cua_pip_focus_changed_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("cua-pip-focus-changed")),
            (
                "event",
                object([
                    ("kind", literal("focus-changed")),
                    ("revision", number().int().nonnegative().safe()),
                    ("sourceWindowId", non_empty_string_schema().max(255)),
                    ("sessionId", non_empty_string_schema().max(255).nullable()),
                ])
                .strict(),
            ),
        ])
        .strict()
    )
}

/// The schema of the `application-locale-changed` message.
pub fn host_application_locale_changed_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("application-locale-changed")),
            ("locale", locale_schema()),
        ])
        .strict()
    )
}

/// The schema of the `provider-provisioning-execute` message.
pub fn host_provider_provisioning_execute_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("provider-provisioning-execute")),
            ("requestId", non_empty_string_schema()),
            ("environmentKey", non_empty_string_schema()),
            ("remoteSessionId", non_empty_string_schema()),
            ("trigger", provider_provisioning_trigger_schema()),
        ])
        .strict()
    )
}

/// The phone submits only the project intent; the actual directory and remote scope must be
/// prepared by the window Host.
pub fn host_prepare_project_workspace_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("prepare-project-workspace")),
            ("requestId", non_empty_string_schema()),
            ("clientMode", literal("web-remote-replayable")),
            ("projectId", non_empty_string_schema().nullable().optional()),
            ("hostId", non_empty_string_schema().optional()),
            ("draftId", string().uuid().optional()),
            ("reuseDraft", boolean().optional()),
            (
                "task",
                object([
                    ("taskId", non_empty_string_schema()),
                    ("workspaceKey", non_empty_string_schema()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
        .refine(
            |request| {
                if truthy(request.get("task")) {
                    request.get("projectId").is_none()
                } else {
                    request.get("projectId").is_some()
                }
            },
            "Exactly one task or draft intent is required",
        )
        .refine(
            |request| {
                (!truthy(request.get("draftId")) || request.get("projectId") == Some(&Value::Null))
                    && (!truthy(request.get("reuseDraft")) || truthy(request.get("draftId")))
            },
            "Only an unclassified draft can reuse its directory",
        )
    )
}

/// The task a phone navigates to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostProjectWorkspaceTaskIntent {
    /// The task.
    pub task_id: String,
    /// The workspace key.
    pub workspace_key: String,
}

/// The navigation intent of a project workspace preparation
/// (`HostProjectWorkspaceNavigationInput`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostProjectWorkspaceNavigationInput {
    /// The project; `null` for an unclassified draft.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub project_id: zc_json::Maybe<String>,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<HostProjectWorkspaceTaskIntent>,
    /// The draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_id: Option<String>,
    /// Whether the draft directory is reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse_draft: Option<bool>,
}

/// The schema of a prepared project workspace.
pub fn host_project_workspace_prepared_value_schema() -> Schema {
    cached!(
        object([
            ("hostId", non_empty_string_schema()),
            ("projectId", non_empty_string_schema().nullable()),
            ("workspacePath", non_empty_string_schema()),
            ("workspaceIdentity", non_empty_string_schema().optional()),
            ("additionalDirectories", array(non_empty_string_schema())),
            (
                "remote",
                window_host_remote_workspace_descriptor_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`host_project_workspace_prepared_value_schema`]
/// (`HostPreparedProjectWorkspace`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostPreparedProjectWorkspace {
    /// The host.
    pub host_id: String,
    /// The project; `null` for an unclassified draft.
    pub project_id: Option<String>,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// Extra directories.
    pub additional_directories: Vec<String>,
    /// The remote workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<WindowHostRemoteWorkspaceDescriptor>,
}

/// The schema of the `project-workspace-prepared` response.
pub fn host_project_workspace_prepared_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("project-workspace-prepared")),
            ("requestId", non_empty_string_schema()),
            (
                "result",
                discriminated_union(
                    "ok",
                    vec![
                        object([
                            ("ok", literal(true)),
                            ("value", host_project_workspace_prepared_value_schema()),
                        ])
                        .strict(),
                        object([("ok", literal(false)), ("error", non_empty_string_schema())])
                            .strict(),
                    ],
                ),
            ),
        ])
        .strict()
    )
}

/// The schema of the `resource-usage-snapshot-request` message.
pub fn host_resource_usage_snapshot_request_message_schema() -> Schema {
    cached!(
        object([
            ("type", literal("resource-usage-snapshot-request")),
            ("requestId", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_resource_usage_snapshot_request_message_schema`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "resource-usage-snapshot-request",
    rename_all = "camelCase"
)]
pub struct HostResourceUsageSnapshotRequestMessage {
    /// The request.
    pub request_id: String,
}

/// The schema of a message the host process receives.
pub fn host_incoming_message_schema() -> Schema {
    cached!(discriminated_union(
        "type",
        vec![
            host_prepare_project_workspace_message_schema(),
            object([
                ("type", literal("network-capture")),
                ("control", network_capture_control_schema()),
            ])
            .strict(),
            object([
                ("type", literal("database-startup-control")),
                ("control", database_startup_control_schema()),
            ])
            .strict(),
            host_resource_usage_snapshot_request_message_schema(),
            object([
                ("type", literal("resource-usage-snapshot-cancel")),
                ("requestId", non_empty_string_schema()),
            ])
            .strict(),
            host_init_local_message_schema(),
            host_connect_remote_workspace_message_schema(),
            host_cancel_remote_workspace_connect_message_schema(),
            host_bind_remote_workspace_context_message_schema(),
            host_cancel_remote_workspace_bind_message_schema(),
            host_dispose_remote_workspace_session_message_schema(),
            host_attach_service_port_message_schema(),
            host_detach_service_port_message_schema(),
            host_dispose_message_schema(),
            host_broadcast_envelope_schema(),
            host_broadcast_claim_result_message_schema(),
            host_task_realtime_deliver_message_schema(),
            host_task_run_lease_result_message_schema(),
            host_task_owner_command_deliver_message_schema(),
            host_task_owner_command_result_message_schema(),
            host_session_message_deliver_message_schema(),
            host_session_message_delivery_result_message_schema(),
            host_feedback_log_archive_result_message_schema(),
            host_cron_run_message_schema(),
            host_off_peak_run_message_schema(),
            host_browser_execute_result_message_schema(),
            host_local_media_preview_path_authorize_result_message_schema(),
            host_plugin_sandbox_register_result_message_schema(),
            host_cua_pip_focus_changed_message_schema(),
            host_application_locale_changed_message_schema(),
            host_provider_provisioning_execute_message_schema(),
        ],
    ))
}

/// The schema of the `remote-workspace-connected` response.
pub fn host_remote_workspace_connected_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-connected")),
            ("requestId", non_empty_string_schema()),
            (
                "descriptor",
                window_host_remote_workspace_descriptor_schema()
            ),
        ])
        .strict()
    )
}

/// The schema of the `remote-workspace-context-bound` response.
pub fn host_remote_workspace_context_bound_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-context-bound")),
            ("requestId", non_empty_string_schema()),
            (
                "descriptor",
                window_host_remote_workspace_descriptor_schema().optional(),
            ),
            // Desktop tab rekey only; the replayable phone attachment does not consume the hint.
            (
                "previousWorkspaceIdentity",
                non_empty_string_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The schema of the `remote-workspace-context-bind-failed` response.
pub fn host_remote_workspace_context_bind_failed_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-context-bind-failed")),
            ("requestId", non_empty_string_schema()),
            ("error", non_empty_string_schema()),
            ("reasonCode", non_empty_string_schema().optional()),
            ("retryable", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the `remote-workspace-reconnected` response.
pub fn host_remote_workspace_reconnected_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-reconnected")),
            ("previousRemoteSessionId", non_empty_string_schema()),
            (
                "descriptor",
                window_host_remote_workspace_descriptor_schema()
            ),
        ])
        .strict()
    )
}

/// The schema of the `remote-workspace-connection-log` response.
pub fn host_remote_workspace_connection_log_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-connection-log")),
            ("requestId", non_empty_string_schema()),
            ("level", enum_(&["info", "warn", "error"])),
            ("message", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// The schema of the `remote-workspace-connect-failed` response.
pub fn host_remote_workspace_connect_failed_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-connect-failed")),
            ("requestId", non_empty_string_schema()),
            ("error", non_empty_string_schema()),
            ("reasonCode", non_empty_string_schema().optional()),
            ("retryable", boolean().optional()),
            ("profileId", string().uuid().optional()),
            (
                "resolvedWslTarget",
                object([
                    ("kind", literal("wsl")),
                    ("distro", non_empty_string_schema()),
                    (
                        "user",
                        wsl_user_schema().refine(
                            |value| value.as_str().is_some_and(|text| !text.is_empty()),
                            None,
                        ),
                    ),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The schema of the `remote-workspace-closed` response.
pub fn host_remote_workspace_closed_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("remote-workspace-closed")),
            ("remoteSessionId", non_empty_string_schema()),
            (
                "reason",
                enum_(&["connection-closed", "disposed", "connect-cancelled"]),
            ),
            ("exitCode", number().int().nullable().optional()),
            ("signal", string().nullable().optional()),
            ("error", string().optional()),
            ("recoverable", boolean().optional()),
            ("recoveryAttempt", number().int().positive().optional()),
            ("recoveryLimit", number().int().positive().optional()),
            ("recoveryBudgetExhausted", boolean().optional()),
            ("reasonCode", non_empty_string_schema().optional()),
            ("retryable", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the `log` response.
pub fn host_log_response_schema() -> Schema {
    cached!(object([
        ("type", literal("log")),
        ("level", enum_(&["info", "warn", "error"])),
        ("source", string()),
        ("message", string()),
    ]))
}

pub use crate::providers::zcode_provider_schema;

/// The schema of the source of a task migration.
pub fn zcode_task_migration_source_schema() -> Schema {
    cached!(enum_(&["claudeCode"]))
}

/// The schema of the `agent-process-spawned` response.
pub fn host_agent_process_spawned_response_schema() -> Schema {
    cached!(object([
        ("type", literal("agent-process-spawned")),
        // The process lane (mcp-status and so on); older Hosts leave it out.
        ("lane", non_empty_string_schema().optional()),
        ("pid", number().int().positive()),
        ("provider", zcode_provider_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("command", string()),
        ("args", array(string())),
        ("startedAt", number().int().nonnegative()),
        ("runtimeGeneration", number().int().positive().optional()),
        ("runtimeInstanceId", non_empty_string_schema().optional()),
    ]))
}

/// The type inferred from [`host_agent_process_spawned_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "agent-process-spawned",
    rename_all = "camelCase"
)]
pub struct HostAgentProcessSpawnedResponse {
    /// The process lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    /// The process id.
    pub pid: u64,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The workspace path.
    pub workspace_path: String,
    /// The command.
    pub command: String,
    /// The arguments.
    pub args: Vec<String>,
    /// When it started (milliseconds).
    pub started_at: u64,
    /// The runtime generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_generation: Option<u64>,
    /// The runtime instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_instance_id: Option<String>,
}

/// The schema of the `agent-process-ready` response.
pub fn host_agent_process_ready_response_schema() -> Schema {
    cached!(object([
        ("type", literal("agent-process-ready")),
        // The process lane (mcp-status and so on); older Hosts leave it out.
        ("lane", non_empty_string_schema().optional()),
        ("pid", number().int().positive()),
        ("provider", zcode_provider_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("readyAt", number().int().nonnegative()),
        ("startupDurationMs", number().int().nonnegative()),
        ("runtimeGeneration", number().int().positive()),
        ("runtimeInstanceId", non_empty_string_schema()),
    ]))
}

/// The type inferred from [`host_agent_process_ready_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename = "agent-process-ready", rename_all = "camelCase")]
pub struct HostAgentProcessReadyResponse {
    /// The process lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    /// The process id.
    pub pid: u64,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The workspace path.
    pub workspace_path: String,
    /// When it became ready (milliseconds).
    pub ready_at: u64,
    /// How long startup took.
    pub startup_duration_ms: u64,
    /// The runtime generation.
    pub runtime_generation: u64,
    /// The runtime instance.
    pub runtime_instance_id: String,
}

/// The schema of the `agent-process-exited` response.
pub fn host_agent_process_exited_response_schema() -> Schema {
    cached!(object([
        ("type", literal("agent-process-exited")),
        // The process lane (mcp-status and so on); older Hosts leave it out.
        ("lane", non_empty_string_schema().optional()),
        ("pid", number().int().positive()),
        ("provider", zcode_provider_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("exitCode", number().int().nullable()),
        ("signal", string().nullable()),
        ("endedAt", number().int().nonnegative()),
        ("terminationKind", enum_(HostAgentTerminationKind::VALUES),),
        ("terminationReason", string().optional()),
        // Rolling-upgrade compatibility: when an older Host lacks the field the desktop maps
        // crash_phase=unknown.
        ("runtimeReady", boolean().optional()),
        ("runtimeGeneration", number().int().positive()),
        ("runtimeInstanceId", non_empty_string_schema().optional()),
        ("uptimeMs", number().int().nonnegative()),
        ("stderrLineCount", number().int().nonnegative()),
        ("stderrTail", array(string().max(1_100)).max(20).optional()),
    ]))
}

crate::wire_string_enum! {
    /// How an agent process ended.
    pub enum HostAgentTerminationKind {
        /// Expected.
        Expected = "expected",
        /// Unexpected.
        Unexpected = "unexpected",
        /// Recycled by the watchdog.
        WatchdogRecycle = "watchdog_recycle",
    }
}

/// The type inferred from [`host_agent_process_exited_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "agent-process-exited",
    rename_all = "camelCase"
)]
pub struct HostAgentProcessExitedResponse {
    /// The process lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    /// The process id.
    pub pid: u64,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The workspace path.
    pub workspace_path: String,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The signal.
    pub signal: Option<String>,
    /// When it ended (milliseconds).
    pub ended_at: u64,
    /// How it ended.
    pub termination_kind: HostAgentTerminationKind,
    /// Why it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub termination_reason: Option<String>,
    /// Whether the runtime was ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_ready: Option<bool>,
    /// The runtime generation.
    pub runtime_generation: u64,
    /// The runtime instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_instance_id: Option<String>,
    /// The uptime.
    pub uptime_ms: u64,
    /// Lines written to stderr.
    pub stderr_line_count: u64,
    /// The end of stderr.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<Vec<String>>,
}

/// The schema of the `agent-process-error` response.
pub fn host_agent_process_error_response_schema() -> Schema {
    cached!(object([
        ("type", literal("agent-process-error")),
        // The process lane (mcp-status and so on); older Hosts leave it out.
        ("lane", non_empty_string_schema().optional()),
        ("pid", number().int().positive().nullable()),
        ("provider", zcode_provider_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("command", string()),
        ("args", array(string())),
        ("errorName", non_empty_string_schema()),
        ("errorCode", string().optional()),
        ("errorMessage", string()),
        ("errorStack", string().optional()),
        ("runtimeGeneration", number().int().positive()),
        ("runtimeInstanceId", non_empty_string_schema().optional()),
        ("occurredAt", number().int().nonnegative()),
    ]))
}

/// The type inferred from [`host_agent_process_error_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename = "agent-process-error", rename_all = "camelCase")]
pub struct HostAgentProcessErrorResponse {
    /// The process lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    /// The process id.
    pub pid: Option<u64>,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The workspace path.
    pub workspace_path: String,
    /// The command.
    pub command: String,
    /// The arguments.
    pub args: Vec<String>,
    /// The error class.
    pub error_name: String,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// The message.
    pub error_message: String,
    /// The stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_stack: Option<String>,
    /// The runtime generation.
    pub runtime_generation: u64,
    /// The runtime instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_instance_id: Option<String>,
    /// When it happened (milliseconds).
    pub occurred_at: u64,
}

/// The schema of the `agent-process-exception` response.
pub fn host_agent_process_exception_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("agent-process-exception")),
            ("lane", non_empty_string_schema().optional()),
            ("pid", number().int().positive()),
            ("provider", zcode_provider_schema()),
            ("workspacePath", non_empty_string_schema()),
            ("runtimeGeneration", number().int().positive()),
            ("runtimeInstanceId", non_empty_string_schema()),
            ("diagnostic", zcode_process_diagnostic_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_agent_process_exception_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "agent-process-exception",
    rename_all = "camelCase"
)]
pub struct HostAgentProcessExceptionResponse {
    /// The process lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    /// The process id.
    pub pid: u64,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The workspace path.
    pub workspace_path: String,
    /// The runtime generation.
    pub runtime_generation: u64,
    /// The runtime instance.
    pub runtime_instance_id: String,
    /// The diagnostic.
    pub diagnostic: ZCodeProcessDiagnostic,
}

/// The CLI resource sample tagged by services.
///
/// `lane` is not a CLI protocol field: the CLI process does not know which process manager
/// started it, so the services layer adds it when parsing the protocol sample. The sample is
/// still checked strictly by the CLI protocol schema, so a lane reported by the CLI itself is
/// rejected by the protocol layer. `lane` is optional for remote servers too old to tag.
pub fn process_resource_cli_lane_schema() -> Schema {
    cached!(enum_(ProcessResourceCliLane::VALUES))
}

crate::wire_string_enum! {
    /// The process manager lane of a CLI.
    pub enum ProcessResourceCliLane {
        /// The chat runtime.
        Chat = "chat",
        /// The plugin runtime.
        Plugin = "plugin",
        /// The MCP status runtime.
        McpStatus = "mcp-status",
    }
}

/// The schema of a CLI resource sample with its lane.
pub fn agent_lane_resource_sample_schema() -> Schema {
    cached!(
        zcode_process_resource_sample_schema()
            .extend([("lane", process_resource_cli_lane_schema().optional())])
            .strict()
    )
}

/// The type inferred from [`agent_lane_resource_sample_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AgentLaneResourceSample {
    /// The sample.
    #[serde(flatten)]
    pub sample: ZCodeProcessResourceSample,
    /// The lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<ProcessResourceCliLane>,
}

/// The Host only passes the SHA-256 hash of the run environment, so raw hosts, users or URLs
/// never enter messages and logs.
fn resource_telemetry_environment_key_schema() -> Schema {
    cached!(string().regex(js_regex("^[a-f0-9]{64}$", "")))
}

crate::wire_string_enum! {
    /// Where a runtime runs.
    pub enum RuntimeSurface {
        /// On this machine.
        Local = "local",
        /// On a remote machine.
        Remote = "remote",
    }
}

/// The schema of the `agent-resource-sample` response.
pub fn host_agent_resource_sample_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("agent-resource-sample")),
            ("runtimeSurface", enum_(RuntimeSurface::VALUES)),
            (
                "environmentKey",
                resource_telemetry_environment_key_schema().optional(),
            ),
            ("sample", agent_lane_resource_sample_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_agent_resource_sample_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "agent-resource-sample",
    rename_all = "camelCase"
)]
pub struct HostAgentResourceSampleResponse {
    /// Where the runtime runs.
    pub runtime_surface: RuntimeSurface,
    /// The hashed environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_key: Option<String>,
    /// The sample.
    pub sample: AgentLaneResourceSample,
}

/// The momentary facts a Node process (host / scheduler) samples itself every 60 seconds.
///
/// Only these three: CPU and RSS come from `getAppMetrics()` of main, and only the process
/// itself can read its heap.
pub fn node_self_resource_sample_schema() -> Schema {
    let safe = zc_json::number::MAX_SAFE_INTEGER;
    cached!(
        object([
            // The CPU percentage normalised to the whole machine, 100 meaning every logical
            // core is busy. The bound is deliberately loose (the same scale as the
            // `zcodeProcessResourceSampleSchema` of the CLI): on a bad reading the sample goes up
            // with the absurd value and the numeric anomaly rules of the platform expose it,
            // instead of the client silently dropping it.
            ("cpuPercent", number().finite().nonnegative().max(100_000)),
            ("rssKb", number().finite().nonnegative().max(safe)),
            ("heapUsedKb", number().finite().nonnegative().max(safe)),
        ])
        .strict()
    )
}

/// The type inferred from [`node_self_resource_sample_schema`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeSelfResourceSample {
    /// The CPU percentage of the whole machine.
    pub cpu_percent: f64,
    /// The RSS in KiB.
    pub rss_kb: f64,
    /// The used heap in KiB.
    pub heap_used_kb: f64,
}

/// The heap reading the main window renderer sends to main through the preload bridge every 60
/// seconds.
///
/// Heap only: the CPU and RSS of the renderer come from `getAppMetrics()` of main, and the
/// renderer cannot read them itself. `strict` ensures the UI side never slips private fields such
/// as paths or sessions in.
pub fn renderer_heap_sample_schema() -> Schema {
    cached!(
        object([(
            "heapUsedKb",
            number()
                .finite()
                .nonnegative()
                .max(zc_json::number::MAX_SAFE_INTEGER),
        )])
        .strict()
    )
}

/// The type inferred from [`renderer_heap_sample_schema`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RendererHeapSample {
    /// The used heap in KiB.
    pub heap_used_kb: f64,
}

/// The schema of the `host-resource-sample` response.
pub fn host_resource_sample_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("host-resource-sample")),
            ("sample", node_self_resource_sample_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_resource_sample_response_schema`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename = "host-resource-sample")]
pub struct HostResourceSampleResponse {
    /// The sample.
    pub sample: NodeSelfResourceSample,
}

/// The schema of the `mcp-resource-samples` response.
pub fn host_mcp_resource_samples_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("mcp-resource-samples")),
            ("runtimeSurface", enum_(RuntimeSurface::VALUES)),
            (
                "environmentKey",
                resource_telemetry_environment_key_schema().optional(),
            ),
            ("samples", zcode_mcp_resource_samples_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_mcp_resource_samples_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "mcp-resource-samples",
    rename_all = "camelCase"
)]
pub struct HostMcpResourceSamplesResponse {
    /// Where the runtime runs.
    pub runtime_surface: RuntimeSurface,
    /// The hashed environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_key: Option<String>,
    /// The samples.
    pub samples: Vec<ZCodeMcpResourceSample>,
}

/// The schema of the `tool-exec-resource` response.
pub fn host_tool_exec_resource_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("tool-exec-resource")),
            ("runtimeSurface", enum_(RuntimeSurface::VALUES)),
            ("sample", zcode_tool_exec_resource_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_tool_exec_resource_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename = "tool-exec-resource", rename_all = "camelCase")]
pub struct HostToolExecResourceResponse {
    /// Where the runtime runs.
    pub runtime_surface: RuntimeSurface,
    /// The sample.
    pub sample: ZCodeToolExecResource,
}

/// The schema of the `agent-running-task-count-changed` response.
pub fn host_agent_running_task_count_changed_response_schema() -> Schema {
    cached!(object([
        ("type", literal("agent-running-task-count-changed")),
        ("runningTaskCount", number().int().nonnegative()),
    ]))
}

/// The schema of the `workspace-running-task-count-changed` response.
pub fn host_workspace_running_task_count_changed_response_schema() -> Schema {
    cached!(object([
        ("type", literal("workspace-running-task-count-changed")),
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        ("runningTaskCount", number().int().nonnegative()),
    ]))
}

/// The schema of the `cua-operation-state` response.
pub fn host_cua_operation_state_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("cua-operation-state")),
            ("active", boolean()),
            ("sessionId", non_empty_string_schema()),
            ("turnId", non_empty_string_schema()),
            ("workspacePath", non_empty_string_schema()),
            ("workspaceIdentity", non_empty_string_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`host_cua_operation_state_response_schema`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename = "cua-operation-state", rename_all = "camelCase")]
pub struct HostCuaOperationStateResponse {
    /// Whether a Computer Use operation is running.
    pub active: bool,
    /// The session.
    pub session_id: String,
    /// The turn.
    pub turn_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

fn claim_key_schema() -> Schema {
    non_empty_string_schema().max(1_024)
}

/// The schema of the `broadcast-claim-request` response.
pub fn host_broadcast_claim_request_response_schema() -> Schema {
    cached!(object([
        ("type", literal("broadcast-claim-request")),
        ("requestId", non_empty_string_schema()),
        ("key", claim_key_schema()),
    ]))
}

/// The schema of the `broadcast-claim-commit` response.
pub fn host_broadcast_claim_commit_response_schema() -> Schema {
    cached!(object([
        ("type", literal("broadcast-claim-commit")),
        ("key", claim_key_schema()),
        ("claimToken", non_empty_string_schema()),
    ]))
}

/// The schema of the `broadcast-claim-release` response.
pub fn host_broadcast_claim_release_response_schema() -> Schema {
    cached!(object([
        ("type", literal("broadcast-claim-release")),
        ("key", claim_key_schema()),
        ("claimToken", non_empty_string_schema()),
    ]))
}

/// The schema of the `task-realtime-publish` response.
pub fn host_task_realtime_publish_response_schema() -> Schema {
    cached!(object([
        ("type", literal("task-realtime-publish")),
        ("event", task_realtime_event_schema()),
    ]))
}

/// The schema of the `task-stream-op-publish` response.
pub fn host_task_stream_op_publish_response_schema() -> Schema {
    cached!(object([
        ("type", literal("task-stream-op-publish")),
        ("target", task_stream_mirror_target_schema()),
        ("op", task_stream_mirror_publish_op_schema()),
    ]))
}

/// The schema of the `task-run-lease-acquire` response.
pub fn host_task_run_lease_acquire_response_schema() -> Schema {
    cached!(object([
        ("type", literal("task-run-lease-acquire")),
        ("request", task_run_lease_acquire_request_schema()),
    ]))
}

/// The schema of the `task-run-lease-release` response.
pub fn host_task_run_lease_release_response_schema() -> Schema {
    cached!(object([
        ("type", literal("task-run-lease-release")),
        ("target", task_run_lease_target_schema()),
    ]))
}

/// The schema of the `task-owner-command-request` response.
pub fn host_task_owner_command_request_response_schema() -> Schema {
    cached!(object([
        ("type", literal("task-owner-command-request")),
        ("command", task_owner_command_request_schema()),
    ]))
}

/// The schema of the `task-owner-command-result` response.
pub fn host_task_owner_command_result_response_schema() -> Schema {
    cached!(object([
        ("type", literal("task-owner-command-result")),
        ("result", task_owner_command_result_schema()),
    ]))
}

/// The schema of the `session-message-send-requested` response.
pub fn host_session_message_send_requested_response_schema() -> Schema {
    cached!(object([
        ("type", literal("session-message-send-requested")),
        ("request", session_message_request_schema()),
    ]))
}

/// The schema of the `session-route-announce` response.
pub fn host_session_route_announce_response_schema() -> Schema {
    cached!(object([
        ("type", literal("session-route-announce")),
        ("route", session_route_schema()),
    ]))
}

/// The schema of the `session-message-deliver-result` response.
pub fn host_session_message_deliver_result_response_schema() -> Schema {
    cached!(object([
        ("type", literal("session-message-deliver-result")),
        ("result", session_message_delivery_result_schema()),
    ]))
}

/// The schema of the `feedback-log-archive-request` response.
pub fn host_feedback_log_archive_request_response_schema() -> Schema {
    cached!(object([
        ("type", literal("feedback-log-archive-request")),
        ("requestId", non_empty_string_schema()),
        ("sourceDir", non_empty_string_schema()),
    ]))
}

// host -> main: the result of a scheduled task dispatch. ok = the session was created and the
// prompt sent.
/// The schema of the `cron-run-result` response.
pub fn host_cron_run_result_response_schema() -> Schema {
    cached!(object([
        ("type", literal("cron-run-result")),
        ("runId", non_empty_string_schema()),
        ("ok", boolean()),
        ("taskId", string().optional()),
        ("sessionId", string().optional()),
        ("error", string().optional()),
        ("failureKind", enum_(&["transient", "permanent"]).optional()),
    ]))
}

// host -> main: the result of an idle-time task dispatch. ok = the session exists and the prompt
// was sent; late results are settled by offPeakTaskId as a fallback.
/// The schema of the `off-peak-run-result` response.
pub fn host_off_peak_run_result_response_schema() -> Schema {
    cached!(object([
        ("type", literal("off-peak-run-result")),
        ("offPeakTaskId", non_empty_string_schema()),
        ("ok", boolean()),
        // The Host persisted the admission before opening the CLI life cycle events; the
        // scheduler only clears its backoff.
        ("lifecycleManaged", literal(true).optional()),
        ("conversationId", string().optional()),
        ("sessionId", string().optional()),
        ("error", string().optional()),
        ("failureKind", enum_(&["transient", "permanent"]).optional()),
    ]))
}

// host -> main: the scheduler wake-up after a manual run was persisted; the business data is
// still read by the scheduler from sqlite.
/// The schema of the `cron-scheduler-wake-request` response.
pub fn host_cron_scheduler_wake_request_response_schema() -> Schema {
    cached!(object([
        ("type", literal("cron-scheduler-wake-request")),
        ("automationId", non_empty_string_schema()),
    ]))
}

// host -> main: the scheduler wake-up after an idle-time task became schedulable; the business
// data is still read by the scheduler from sqlite.
/// The schema of the `off-peak-scheduler-wake-request` response.
pub fn host_off_peak_scheduler_wake_request_response_schema() -> Schema {
    cached!(object([
        ("type", literal("off-peak-scheduler-wake-request")),
        ("offPeakTaskId", string().optional()),
    ]))
}

// host -> main: run one browser-use command (main runs it with WebContentsView + CDP).
/// The schema of the `browser-execute-request` response.
pub fn host_browser_execute_request_response_schema() -> Schema {
    cached!(object([
        ("type", literal("browser-execute-request")),
        ("requestId", non_empty_string_schema()),
        // Migration compatibility: older host bundles lack browserId/context; the new
        // browser-client path always carries them.
        ("browserId", non_empty_string_schema().optional()),
        ("browserGeneration", number().int().nonnegative().optional()),
        ("sessionId", non_empty_string_schema()),
        ("turnId", non_empty_string_schema().optional()),
        ("workspaceKey", non_empty_string_schema().optional()),
        ("workspacePath", non_empty_string_schema().optional()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        ("remoteSessionId", non_empty_string_schema().optional()),
        (
            "clientMode",
            enum_(&["desktop-continuous", "web-remote-replayable"]).optional(),
        ),
        ("sessionContext", enum_(&["live", "cached"]).optional()),
        ("command", browser_command_schema()),
    ]))
}

/// The schema of the `local-media-preview-path-authorize-request` response.
pub fn host_local_media_preview_path_authorize_request_response_schema() -> Schema {
    cached!(
        object([
            (
                "type",
                literal("local-media-preview-path-authorize-request")
            ),
            ("requestId", non_empty_string_schema()),
            ("path", non_empty_string_schema()),
        ])
        .strict()
    )
}

/// host -> main: registers checked plugin UI HTML.
pub fn host_plugin_sandbox_register_request_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("plugin-sandbox-register-request")),
            ("instance", mcp_app_instance_schema()),
            ("requestId", non_empty_string_schema()),
            ("workspacePath", string().optional()),
            ("workspaceIdentity", string().optional()),
            ("ownerWebContentsId", number().int().nonnegative()),
            ("sessionId", non_empty_string_schema()),
            ("contentKind", literal("gen-ui").optional()),
            ("pluginId", non_empty_string_schema().optional()),
            // The runtime name of the MCP server the resource belongs to: the sandbox
            // partition is derived from it.
            ("serverName", non_empty_string_schema().optional()),
            // The sandbox scope id (`tool:<toolCallId>` / `surface:<surfaceId>`), an opaque
            // string for main.
            ("scopeId", non_empty_string_schema()),
            ("html", string()),
            // The four domain classes of the resource-level CSP of MCP Apps; in sync with
            // mcpToolUiCspSchema of mcp-apps.
            (
                "csp",
                object([
                    ("connectDomains", array(string()).optional()),
                    ("resourceDomains", array(string()).optional()),
                    ("frameDomains", array(string()).optional()),
                    ("baseUriDomains", array(string()).optional()),
                ])
                .strict()
                .optional(),
            ),
            // The relaxations of the resource-level `_meta["zcode/csp"]`; in sync with
            // mcpAppCspRelaxationsSchema of mcp-apps.
            (
                "cspRelaxations",
                object([
                    ("unsafeEval", boolean().optional()),
                    ("wasmUnsafeEval", boolean().optional()),
                ])
                .strict()
                .optional(),
            ),
            // The resource-level `_meta.ui.permissions` (the four keys of the specification); in
            // sync with MCP_APPS_RESOURCE_PERMISSIONS of mcp-apps.
            (
                "permissions",
                array(enum_(&[
                    "camera",
                    "microphone",
                    "geolocation",
                    "clipboardWrite"
                ]))
                .optional(),
            ),
            ("prefersBorder", boolean().optional()),
            // Resource-level size hints, put into the resourceMeta of the handle by main
            // unchanged. Strict schema: a change of PluginSandboxRegisterRequestPayload must be
            // mirrored here.
            ("heightHint", number().int().positive().optional()),
            ("minFrameHeight", number().int().positive().optional()),
            ("showInline", boolean().optional()),
        ])
        .strict()
        .refine(
            |value| {
                if value.get("contentKind").and_then(Value::as_str) == Some("gen-ui") {
                    !truthy(value.get("pluginId"))
                        && !truthy(value.get("serverName"))
                        && !value
                            .get("permissions")
                            .and_then(Value::as_array)
                            .is_some_and(|permissions| !permissions.is_empty())
                } else {
                    truthy(value.get("pluginId")) && truthy(value.get("serverName"))
                }
            },
            "Invalid sandbox provenance",
        )
    )
}

/// The schema of one network observation.
pub fn network_observation_schema() -> Schema {
    cached!(object([
        ("transport", enum_(&["http", "websocket", "rpc"])),
        ("interface", string()),
        ("durationMs", number()),
        ("ok", boolean()),
        ("statusCode", number().optional()),
        ("errorKind", string().optional()),
        ("attempt", number().int().positive().optional()),
        ("dnsMs", number().optional()),
        ("tcpMs", number().optional()),
        ("tlsMs", number().optional()),
        ("ttfbMs", number().optional()),
        ("downloadMs", number().optional()),
    ]))
}

/// The schema of the `provider-provisioning-source-changed` response (every trigger but
/// `environment-online`).
pub fn host_provider_provisioning_source_changed_response_schema() -> Schema {
    let triggers = provider_provisioning_trigger_schema();
    let kept: Vec<&str> = triggers
        .enum_values()
        .unwrap_or(&[])
        .iter()
        .map(String::as_str)
        .filter(|value| *value != "environment-online")
        .collect();
    cached!(
        object([
            ("type", literal("provider-provisioning-source-changed")),
            ("trigger", enum_(&kept)),
        ])
        .strict()
    )
}

/// The schema of the `provider-provisioning-execution-result` response.
pub fn host_provider_provisioning_execution_result_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("provider-provisioning-execution-result")),
            ("requestId", non_empty_string_schema()),
            ("environmentKey", non_empty_string_schema()),
            (
                "status",
                enum_(&[
                    "applied",
                    "already-applied",
                    "unsupported",
                    "failed",
                    "rollback_failed",
                ]),
            ),
            ("error", string().optional()),
            (
                "errorCode",
                provider_provisioning_error_code_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The schema of one process of a resource usage snapshot.
pub fn host_resource_usage_process_schema() -> Schema {
    cached!(
        object([
            ("pid", number().int().positive()),
            ("name", non_empty_string_schema()),
            (
                "category",
                enum_(&["base", "builtin-plugin", "community-plugin"]),
            ),
            ("groupKey", non_empty_string_schema()),
            ("groupLabel", non_empty_string_schema()),
            ("cpuPercent", number().finite().nonnegative()),
            ("memoryBytes", number().finite().nonnegative()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The category of a process in a resource usage snapshot.
    pub enum HostResourceUsageProcessCategory {
        /// The base processes.
        Base = "base",
        /// A built-in plugin.
        BuiltinPlugin = "builtin-plugin",
        /// A community plugin.
        CommunityPlugin = "community-plugin",
    }
}

/// One process of a resource usage snapshot.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostResourceUsageSnapshotProcess {
    /// The process id.
    pub pid: u64,
    /// The name.
    pub name: String,
    /// The category.
    pub category: HostResourceUsageProcessCategory,
    /// The group key.
    pub group_key: String,
    /// The group label.
    pub group_label: String,
    /// The CPU percentage.
    pub cpu_percent: f64,
    /// The memory in bytes.
    pub memory_bytes: f64,
}

/// The schema of the `resource-usage-snapshot-result` response.
pub fn host_resource_usage_snapshot_result_response_schema() -> Schema {
    cached!(
        object([
            ("type", literal("resource-usage-snapshot-result")),
            ("requestId", non_empty_string_schema()),
            ("sampledAt", number().int().nonnegative()),
            (
                "processes",
                array(host_resource_usage_process_schema()).max(10_000),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`host_resource_usage_snapshot_result_response_schema`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename = "resource-usage-snapshot-result",
    rename_all = "camelCase"
)]
pub struct HostResourceUsageSnapshotResultResponse {
    /// The request.
    pub request_id: String,
    /// When it was sampled (milliseconds).
    pub sampled_at: u64,
    /// The processes.
    pub processes: Vec<HostResourceUsageSnapshotProcess>,
}

/// The schema of a message the host process sends.
pub fn host_response_message_schema() -> Schema {
    cached!(discriminated_union(
        "type",
        vec![
            host_project_workspace_prepared_response_schema(),
            object([
                ("type", literal("network-capture-batch")),
                ("batch", network_capture_batch_schema()),
            ])
            .strict(),
            object([
                ("type", literal("database-startup-state")),
                ("state", database_startup_state_schema()),
            ])
            .strict(),
            host_resource_usage_snapshot_result_response_schema(),
            host_remote_workspace_connection_log_response_schema(),
            host_remote_workspace_connected_response_schema(),
            host_remote_workspace_context_bound_response_schema(),
            host_remote_workspace_context_bind_failed_response_schema(),
            host_remote_workspace_reconnected_response_schema(),
            host_remote_workspace_connect_failed_response_schema(),
            host_remote_workspace_closed_response_schema(),
            host_log_response_schema(),
            host_agent_process_spawned_response_schema(),
            host_agent_process_ready_response_schema(),
            host_agent_process_exited_response_schema(),
            host_agent_process_error_response_schema(),
            host_agent_process_exception_response_schema(),
            host_agent_resource_sample_response_schema(),
            host_resource_sample_response_schema(),
            host_mcp_resource_samples_response_schema(),
            host_tool_exec_resource_response_schema(),
            host_agent_running_task_count_changed_response_schema(),
            host_workspace_running_task_count_changed_response_schema(),
            host_cua_operation_state_response_schema(),
            host_broadcast_envelope_schema(),
            host_broadcast_claim_request_response_schema(),
            host_broadcast_claim_commit_response_schema(),
            host_broadcast_claim_release_response_schema(),
            host_task_realtime_publish_response_schema(),
            host_task_stream_op_publish_response_schema(),
            host_task_run_lease_acquire_response_schema(),
            host_task_run_lease_release_response_schema(),
            host_task_owner_command_request_response_schema(),
            host_task_owner_command_result_response_schema(),
            host_session_message_send_requested_response_schema(),
            host_session_route_announce_response_schema(),
            host_session_message_deliver_result_response_schema(),
            host_feedback_log_archive_request_response_schema(),
            host_browser_execute_request_response_schema(),
            host_local_media_preview_path_authorize_request_response_schema(),
            host_plugin_sandbox_register_request_response_schema(),
            host_provider_provisioning_source_changed_response_schema(),
            host_provider_provisioning_execution_result_response_schema(),
            host_cron_run_result_response_schema(),
            host_off_peak_run_result_response_schema(),
            host_cron_scheduler_wake_request_response_schema(),
            host_off_peak_scheduler_wake_request_response_schema(),
        ],
    ))
}

/// The schema of the persisted state of a task.
pub fn zcode_task_persist_status_schema() -> Schema {
    cached!(enum_(&["running", "completed", "error"]))
}

/// A prompt attachment schema of `kind` whose size is optional (image, video, pdf).
fn media_prompt_attachment_schema(kind: &str) -> Schema {
    object([
        ("kind", literal(kind)),
        ("filename", string()),
        ("mimeType", string()),
        ("sizeBytes", number().int().nonnegative().optional()),
        ("dataBase64", string().optional()),
        ("localPath", string().optional()),
    ])
}

/// The schema of an image prompt attachment.
pub fn zcode_prompt_image_attachment_schema() -> Schema {
    cached!(media_prompt_attachment_schema("image"))
}

// The TypeScript attachment union gained video, but the hand-written persisted run-time schema
// was not updated, and session restore rejected user messages with videos. The fields keep the
// inline/local reference semantics of image.
/// The schema of a video prompt attachment.
pub fn zcode_prompt_video_attachment_schema() -> Schema {
    cached!(media_prompt_attachment_schema("video"))
}

/// The schema of a PDF prompt attachment.
pub fn zcode_prompt_pdf_attachment_schema() -> Schema {
    cached!(media_prompt_attachment_schema("pdf"))
}

/// The schema of a file prompt attachment.
pub fn zcode_prompt_file_attachment_schema() -> Schema {
    cached!(object([
        ("kind", literal("file")),
        ("filename", string()),
        ("mimeType", string()),
        ("sizeBytes", number().int().nonnegative()),
        ("dataBase64", string().optional()),
        ("textContent", string().optional()),
        ("localPath", string().optional()),
    ]))
}

/// The schema of a prompt attachment.
pub fn zcode_prompt_attachment_schema() -> Schema {
    cached!(discriminated_union(
        "kind",
        vec![
            zcode_prompt_image_attachment_schema(),
            zcode_prompt_video_attachment_schema(),
            zcode_prompt_pdf_attachment_schema(),
            zcode_prompt_file_attachment_schema(),
        ],
    ))
}

/// A body reference schema with the given field names.
fn body_ref_schema(fields: &[&str]) -> Schema {
    object([
        ("field", enum_(fields)),
        ("refId", string()),
        ("hash", string()),
        ("fullBytes", number().int().nonnegative()),
        ("previewBytes", number().int().nonnegative()),
    ])
}

/// The schema of a persisted tool call.
pub fn zcode_persisted_tool_call_schema() -> Schema {
    cached!(object([
        ("toolName", string().optional()),
        ("title", string().optional()),
        ("kind", string().optional()),
        (
            "status",
            enum_(&["completed", "failed", "denied", "stopped"]).optional(),
        ),
        ("input", unknown()),
        ("output", unknown().optional()),
        ("error", string().optional()),
        ("raw", unknown().optional()),
        (
            "snapshotRefs",
            array(body_ref_schema(&["input", "output", "raw"])).optional(),
        ),
    ]))
}

fn zcode_persisted_message_part_schema() -> Schema {
    cached!(discriminated_union(
        "type",
        vec![
            object([("type", literal("content")), ("content", string())]),
            object([("type", literal("thought")), ("content", string())]),
            object([
                ("type", literal("tool-call")),
                ("toolIndex", number().int().nonnegative()),
            ]),
        ],
    ))
}

/// The schema of a persisted message.
pub fn zcode_persisted_message_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(object([
        ("id", string().optional()),
        ("role", enum_(&["user", "assistant"])),
        ("content", string()),
        ("timestamp", count()),
        ("model", string().optional()),
        ("characterCount", count().optional()),
        // The services layer already persists the assistant duration as durationMs, but the
        // schema was not updated, so parsing in saveTask/getTaskSnapshot silently stripped it
        // and the UI only showed "Worked" after a new message ended. The field keeps the
        // persisted value.
        ("durationMs", count().optional()),
        ("interrupted", boolean().optional()),
        ("feedback", enum_(&["like", "dislike"]).optional()),
        (
            "attachments",
            array(zcode_prompt_attachment_schema()).optional()
        ),
        (
            "tools",
            array(zcode_persisted_tool_call_schema()).optional()
        ),
        ("thought", string().optional()),
        (
            "parts",
            array(zcode_persisted_message_part_schema()).optional()
        ),
        ("checkpointState", enum_(&["partial"]).optional()),
        (
            "checkpointReason",
            enum_(&["tool_completed", "part_boundary", "periodic"]).optional(),
        ),
        ("checkpointUpdatedAt", count().optional()),
        ("turnIndex", count().optional()),
        // On-demand snapshot loading locates the full content through bodyRefs
        // (content/thought -> refId); a field missing from the schema is silently stripped by
        // zod when parsing the session file, and "load full content" stops working.
        (
            "bodyRefs",
            array(body_ref_schema(&["content", "thought"])).optional(),
        ),
        (
            "toolSlice",
            object([
                ("persistedMessageIndex", count()),
                ("totalTools", count()),
                ("startToolIndex", count()),
                ("endToolIndexExclusive", count()),
            ])
            .optional(),
        ),
    ]))
}

/// The schema of the state of a task goal.
pub fn zcode_task_goal_status_schema() -> Schema {
    cached!(enum_(&["active", "paused", "budget_limited", "complete"]))
}

/// The schema of the action of a task target change.
pub fn zcode_task_target_changed_action_schema() -> Schema {
    cached!(enum_(&[
        "set",
        "status_updated",
        "cleared",
        "usage_accounted",
        "run_started",
        "run_finished",
        "summary_updated",
    ]))
}

/// The schema of the source of a task target change.
pub fn zcode_task_target_changed_source_schema() -> Schema {
    cached!(enum_(&["command", "tool", "runtime"]))
}

/// The schema of a task goal.
pub fn zcode_task_goal_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(object([
        ("sessionID", non_empty_string_schema()),
        ("targetID", non_empty_string_schema()),
        ("objective", non_empty_string_schema()),
        // /goal history tasks before 2.15.0 have no summaryTitle. Old task index data must read
        // as null, otherwise the run-time schema rejects the whole task list.
        (
            "summaryTitle",
            string().min(1).nullable().default_(Value::Null),
        ),
        ("status", zcode_task_goal_status_schema()),
        ("tokenBudget", number().int().positive().nullable()),
        ("tokensUsed", count()),
        ("timeUsedSeconds", count()),
        (
            "activeInputId",
            non_empty_string_schema().nullable().optional()
        ),
        ("activeRunStartedAtMs", count().nullable().optional()),
        ("activeRunLastSeenAtMs", count().nullable().optional()),
        ("time", object([("created", count()), ("updated", count())])),
    ]))
}

/// The schema of the patch of a task goal change.
pub fn zcode_task_goal_changed_patch_schema() -> Schema {
    cached!(object([
        ("action", zcode_task_target_changed_action_schema()),
        ("source", zcode_task_target_changed_source_schema()),
        ("target", zcode_task_goal_schema().nullable()),
        (
            "previousTarget",
            zcode_task_goal_schema().nullable().optional()
        ),
    ]))
}

/// The schema of the state of a task target (the goal state).
pub fn zcode_task_target_status_schema() -> Schema {
    zcode_task_goal_status_schema()
}

/// The schema of a task target (the goal).
pub fn zcode_task_target_schema() -> Schema {
    zcode_task_goal_schema()
}

/// The schema of the patch of a task target change (the goal change).
pub fn zcode_task_target_changed_patch_schema() -> Schema {
    zcode_task_goal_changed_patch_schema()
}

/// The schema of the metadata of a task.
pub fn zcode_task_meta_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(object([
        ("taskId", non_empty_string_schema()),
        ("traceId", non_empty_string_schema()),
        ("title", string()),
        ("titleOverridden", boolean().optional()),
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        (
            "workspacePurpose",
            enum_(&["project", "conversation"]).optional(),
        ),
        ("createdAt", count()),
        ("updatedAt", count()),
        ("mode", zcode_task_mode_schema()),
        ("model", string().optional()),
        ("thoughtLevel", non_empty_string_schema().optional()),
        ("runtimeEpoch", count().optional()),
        // meta is parsed directly from tasks-index / old session files; historic provider values
        // are normalised to glm here.
        ("provider", legacy_zcode_provider_schema().optional()),
        (
            "migrationSource",
            zcode_task_migration_source_schema().optional(),
        ),
        ("forkedFromTaskId", non_empty_string_schema().optional()),
        // The cron automation identity: persisted with meta_json (the single source) and
        // projected on write into the cron_automation_id index column of the tasks table, to
        // look sessions up by automation. runId belongs to automation_runs / delivery metadata,
        // not to the task table.
        ("cronAutomationId", non_empty_string_schema().optional()),
        // The off-peak identity: the same persistence strategy as cron, meta_json as the single
        // source + the off_peak_task_id index projection column of the tasks table (fallback /
        // lookup).
        ("offPeakTaskId", non_empty_string_schema().optional()),
        ("unreadAt", count().optional()),
        ("status", zcode_task_persist_status_schema().optional()),
        (
            "lastError",
            object([
                ("code", string().optional()),
                ("detail", string().optional()),
                ("message", string().min(1)),
                ("traceId", non_empty_string_schema().optional()),
                ("taskId", non_empty_string_schema().optional()),
                ("attribution", error_attribution_schema().optional()),
            ])
            .optional(),
        ),
        (
            "repairState",
            object([
                (
                    "claudeNativeSnapshotAssistantContentVersion",
                    count().optional(),
                ),
                (
                    "codexNativeSnapshotSubagentToolsVersion",
                    count().optional()
                ),
            ])
            .optional(),
        ),
        (
            "changeSummary",
            object([
                ("fileCount", count()),
                ("added", count()),
                ("removed", count()),
                (
                    "files",
                    array(object([
                        ("path", string()),
                        ("added", count()),
                        ("removed", count()),
                        ("writeCount", number().int().positive()),
                        ("lastTurnIndex", count()),
                    ])),
                ),
            ])
            .optional(),
        ),
        ("target", zcode_task_goal_schema().nullable().optional()),
    ]))
}

/// The schema of the state of a task session binding.
pub fn zcode_task_session_binding_state_schema() -> Schema {
    cached!(enum_(&["idle", "syncing", "ready", "stale", "failed"]))
}

/// The schema of a task session binding.
pub fn zcode_task_session_binding_schema() -> Schema {
    cached!(object([
        // The binding state is projected by services from persisted data; historic provider
        // values left in old bindings are normalised to glm here.
        ("provider", legacy_zcode_provider_schema()),
        ("sessionId", non_empty_string_schema()),
        // The binding anchor must allow -1 for an empty task, so it cannot be nonnegative.
        ("lastSyncedTurnIndex", number().int()),
        ("state", zcode_task_session_binding_state_schema()),
    ]))
}

/// The schema of a task index entry.
pub fn zcode_task_index_entry_schema() -> Schema {
    cached!(object([
        ("workspaceHash", non_empty_string_schema()),
        ("taskId", non_empty_string_schema()),
    ]))
}

/// The schema of the pinned tasks file.
pub fn zcode_pinned_tasks_file_schema() -> Schema {
    cached!(object([
        ("version", literal("1")),
        ("tasks", array(zcode_task_index_entry_schema())),
    ]))
}

fn zcode_persisted_file_snapshot_schema() -> Schema {
    cached!(object([
        ("path", string()),
        ("beforeContent", string().nullable()),
        ("afterContent", string()),
        ("writeCount", number().int().positive()),
        (
            "contentRefs",
            array(body_ref_schema(&["beforeContent", "afterContent"])).optional(),
        ),
    ]))
}

fn zcode_persisted_file_change_schema() -> Schema {
    cached!(object([
        ("turnIndex", number().int().nonnegative()),
        ("snapshots", array(zcode_persisted_file_snapshot_schema())),
        ("fileState", enum_(&["applied", "reverted"]).optional()),
    ]))
}

fn zcode_persisted_turn_checkpoint_schema() -> Schema {
    cached!(object([
        ("turnIndex", number().int().nonnegative()),
        ("baseFileCheckpointId", non_empty_string_schema()),
        (
            "resultFileCheckpointId",
            non_empty_string_schema().optional()
        ),
    ]))
}

/// The schema of a session file.
pub fn zcode_session_file_schema() -> Schema {
    cached!(object([
        ("meta", zcode_task_meta_schema()),
        ("messages", array(zcode_persisted_message_schema())),
        (
            "fileChanges",
            array(zcode_persisted_file_change_schema()).optional(),
        ),
        (
            "turnCheckpoints",
            array(zcode_persisted_turn_checkpoint_schema()).optional(),
        ),
    ]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn format_zod_error_joins_paths_and_messages() {
        let error = object([("a", object([("b", string())]))])
            .parse(&json!({"a": {"b": 1}}))
            .expect_err("wrong type");
        assert_eq!(
            format_zod_error(&error),
            "a.b: Invalid input: expected string, received number"
        );
        let error = string().parse(&json!(1)).expect_err("wrong type");
        assert_eq!(
            format_zod_error(&error),
            "<root>: Invalid input: expected string, received number"
        );
    }

    #[test]
    fn app_payloads_follow_the_reference() {
        let response = json!({
            "zcode_type": "bootstrap-response", "requestId": "bootstrap-1", "success": true,
            "result": {"windowControlSessionId": "sid-1", "workspaces": []}
        });
        assert!(
            web_remote_control_app_payload_schema()
                .safe_parse(&response)
                .success
        );
        let mut with_version = response.clone();
        with_version["result"]["desktopAppVersion"] = json!("3.12.2");
        assert!(
            web_remote_control_app_payload_schema()
                .safe_parse(&with_version)
                .success
        );
        for bad in [json!(""), json!("   "), json!(123)] {
            let mut payload = response.clone();
            payload["result"]["desktopAppVersion"] = bad;
            assert!(
                !web_remote_control_app_payload_schema()
                    .safe_parse(&payload)
                    .success
            );
        }
        let legacy = json!({
            "zcode_type": "rpc-frame", "bridgeSessionId": "b", "seq": 0, "dataBase64": "QQ=="
        });
        assert!(
            !web_remote_control_app_payload_schema()
                .safe_parse(&legacy)
                .success
        );
    }

    #[test]
    fn bridge_open_rejects_mixed_intents() {
        let request = json!({
            "zcode_type": "workspace-bridge-open", "requestId": "r", "bridgeSessionId": "b",
            "workspaceKey": "k", "project": {"projectId": null}
        });
        assert!(
            web_remote_control_app_payload_schema()
                .safe_parse(&request)
                .success
        );
        let mut mixed = request.clone();
        mixed["taskId"] = json!("task");
        assert!(
            !web_remote_control_app_payload_schema()
                .safe_parse(&mixed)
                .success
        );
        let mut injected = request;
        injected["project"]["directory"] = json!("/etc");
        assert!(
            !web_remote_control_app_payload_schema()
                .safe_parse(&injected)
                .success
        );
    }

    #[test]
    fn task_goals_default_the_summary_title() {
        let goal = json!({
            "sessionID": "s", "targetID": "t", "objective": "o", "status": "active",
            "tokenBudget": null, "tokensUsed": 0, "timeUsedSeconds": 0,
            "time": {"created": 1, "updated": 2}
        });
        let parsed = zcode_task_goal_schema().parse(&goal).expect("an old goal");
        assert_eq!(parsed["summaryTitle"], Value::Null);
    }
}
