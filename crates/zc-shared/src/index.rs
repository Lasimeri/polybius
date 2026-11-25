//! Port of `packages/shared/src/index.ts`: the barrel of `@zcode/shared`. `lib.rs` re-exports
//! this module, so `zc_shared::Foo` resolves the way `import { Foo } from "@zcode/shared"` does.
//!
//! Differences from the TypeScript: `export * from "./x.js"` is `pub use crate::x::*;` and a
//! named re-export is a named `pub use` (module paths in snake case, functions in snake case,
//! types unchanged); `export type` and value re-exports are the same in Rust. The interface
//! `ICredentialStore` is a trait whose `Promise`s are blocking calls. rustfmt orders the `use`
//! items; the order of re-exports has no meaning in Rust.

pub use crate::account_provider_state::*;
pub use crate::api::*;
pub use crate::cloud_content::{CloudContentBundle, CloudContentHeroType, CloudContentPayload};
pub use crate::cloud_content::{cloud_content_payload_schema, content_bundle_schema};
pub use crate::env::{ArmsRumEnv, ZCodeEnv, ZCodeProductFlavor};
pub use crate::env::{
    RUNTIME_ZCODE_DEBUG, ZCODE_APP_VERSION_ENV, ZCODE_ARMS_RUM_ENDPOINT, ZCODE_AUTO_UPDATE_ENABLED,
    ZCODE_BUILD_COMMIT_ID_ENV, ZCODE_ENV, ZCODE_PRODUCT_FLAVOR, ZCODE_TELEMETRY_REPORT_ENDPOINT,
    map_zcode_env_to_arms_rum_env, normalize_zcode_env, normalize_zcode_product_flavor,
};
pub use crate::errors::*;
pub use crate::handshake::{HelloAckMessage, HelloMessage};
pub use crate::network_capture::*;
pub use crate::protocol::DEFAULT_LOCALE;
pub use crate::protocol::{
    AppSettings, ElectronReleaseChannel, FileBinaryPreview, FileEntry, FileMediaPreview, FileStat,
    FileTextSlice, FileWatchEvent, HostResourceUsageProcess, IntegratedTerminalShellDialect,
    IntegratedTerminalShellOption, IntegratedTerminalShellSelection, Locale, LocalePreference,
    PersistedWorkspaceSessionEntry, RemoteTargetSnapshot, RemoteWorkspaceSessionEntry,
    ResourceUsageBaseGroupKey, ResourceUsageCategory, ResourceUsageProcess, ResourceUsageSnapshot,
    SystemInfo, TabId, TabState, WorkspaceFileEntry, ZCodeInteractionBehavior,
};
pub use crate::remote_asset_install_mode::RemoteAssetInstallMode;
pub use crate::remote_environment_key::build_remote_environment_key;
pub use crate::remote_resource_packages::{
    RemoteResourcePackageId, RemoteResourcePackageSelection,
};
pub use crate::remote_ssh_host_key::build_ssh_remote_host_key;
pub use crate::remote_target::strip_remote_target_secrets;
pub use crate::remote_target::{
    DockerConnectOptions, RemoteTarget, SSHConnectOptions, ServerConnectOptions, WSLConnectOptions,
};
pub use crate::shortcut_commands::{
    ParsedShortcutBinding, ShortcutChannel, ShortcutCommandEntry, ShortcutCommandId,
};
pub use crate::shortcut_commands::{
    SHORTCUT_COMMANDS, get_default_shortcut_bindings, is_valid_shortcut_binding,
    normalize_shortcut_key, parse_shortcut_binding, serialize_shortcut_binding,
};
pub use crate::validation::*;
pub use crate::version::{ZCODE_BUILD_TIME, ZCODE_COMMIT, ZCODE_VERSION};
pub use crate::workspace_purpose::WorkspacePurpose;
pub use crate::zcode_protocol::index::*;
// Re-home: the surviving files of the load-bearing surface of the old protocol (consumers keep
// using the barrel and notice nothing).
pub use crate::conversation_message_projection_policy::*;
pub use crate::conversation_preview_artifacts::*;
pub use crate::conversation_share::*;
pub use crate::conversation_share_content::*;
pub use crate::dynamic_workflow_feature::*;
pub use crate::markdown_artifact_images::*;
pub use crate::media_preview::*;
pub use crate::official_mcp_auth::*;
pub use crate::official_mcp_tool_error::*;
pub use crate::plugin_display_name::*;
pub use crate::remote_workspace_identity::*;
pub use crate::runtime_env::*;
pub use crate::server_remote::*;
pub use crate::service_authority::*;
pub use crate::source_server::index::*;
pub use crate::task_realtime_core::*;
pub use crate::zcode_agent_policy::*;
pub use crate::zcode_agent_runtime::*;
pub use crate::zcode_api_retry_status::*;
pub use crate::zcode_endpoint::*;
pub use crate::zcode_media_policy::*;
pub use crate::zcode_network_debug_status::*;
pub use crate::zcode_protocol_legacy_types::*;
pub use crate::zcode_session_content_profile::*;
pub use crate::zcode_session_task_status::*;
pub use crate::zcode_session_visible_content::*;
pub use crate::zcode_slash_command_help::*;
pub use crate::zcode_source_headers::*;
pub use crate::zcode_task_types_core::*;
pub use crate::zcode_tool_projection_memory::*;

/// A store of credentials by key (`ICredentialStore`).
pub trait ICredentialStore: Send + Sync {
    /// The credential under `key`, or `None`.
    fn get(&self, key: &str) -> Result<Option<String>, crate::errors::SharedError>;
    /// Stores `value` under `key`.
    fn set(&self, key: &str, value: &str) -> Result<(), crate::errors::SharedError>;
    /// Deletes the credential under `key`.
    fn delete(&self, key: &str) -> Result<(), crate::errors::SharedError>;
}

pub use crate::app_runtime_preferences::*;
pub use crate::assistant_message_parts::*;
pub use crate::assistant_presentation::*;
pub use crate::automation_types::*;
pub use crate::background_bash_jobs::*;
pub use crate::background_task_control_merge::*;
pub use crate::background_task_controls::*;
pub use crate::background_task_notifications::*;
pub use crate::bots::*;
pub use crate::channels::*;
pub use crate::command_types::*;
pub use crate::cua_accessibility_settings::{
    CuaAccessibilitySettingsResult, CuaPermissionKind, OpenCuaPermissionOnboardingOptions,
    PrepareCuaHelperPermissionDragResult,
};
pub use crate::custom_model_value::*;
pub use crate::desktop_menu::*;
pub use crate::e2e_test_bridge::*;
pub use crate::feedback::*;
pub use crate::git::*;
pub use crate::help_app_config::*;
pub use crate::launch_marks::LaunchMarks;
pub use crate::launch_marks::{LAUNCH_MARKS_QUERY_KEY, parse_launch_marks, serialize_launch_marks};
pub use crate::legacy_model_provider_identity::*;
pub use crate::line_change_stat::*;
pub use crate::log_format::{format_log_prefix, format_timestamp};
pub use crate::mcp::*;
pub use crate::mcp_sync::*;
pub use crate::model_provider_family::*;
pub use crate::model_provider_types::*;
pub use crate::model_selection::*;
pub use crate::model_selection_key::*;
pub use crate::model_selection_types::*;
pub use crate::oauth::*;
pub use crate::off_peak_types::*;
pub use crate::official_glm_model_id::*;
pub use crate::onboarding_record::*;
pub use crate::permission_request_preview::*;
pub use crate::plan_identity::*;
pub use crate::platform::{
    ApplicationIconInfo, ApplicationIconLocator, ApplicationIconRequest,
    BindRemoteWorkspaceSessionContextIpcResult, BindRemoteWorkspaceSessionContextRequest,
    BindRemoteWorkspaceSessionContextResult, BrowserGuestAttachRejectReason,
    BrowserGuestAttachResult, BrowserTabResidencyState, BrowserViewCloseTabNotification,
    BrowserViewCloseTabRequest, BrowserViewOperationPayload, BrowserViewResidencyReportPayload,
    BrowserViewResidencyTransitionPayload, BrowserViewRestoreTabsRequest,
    BrowserViewRestoredTabShell, BrowserViewScreenshotSurfacePreparePayload,
    BrowserViewScreenshotSurfaceReadyPayload, BrowserViewScreenshotSurfaceReleasePayload,
    BrowserViewSurfaceScaleMode, BrowserViewViewportChangedPayload,
    CancelPendingRemoteConnectionRequest, ChromeBrowserDataImportError,
    ChromeBrowserDataImportOptions, ChromeBrowserDataImportResult, ConnectRemoteRequest,
    CreateTempTextAttachmentRequest, CreateTempTextAttachmentResult, CuaOsSupport,
    DesktopCloseToTrayCapability, DesktopCommandId, DesktopTitleBarTheme, DesktopWindowChromeState,
    DockerContainerInfo, EditorInfo, EmbeddedBrowserDataClearResult, EmbeddedBrowserOpenUrlRequest,
    EmbeddedBrowserPermissionDeviceOption, EmbeddedBrowserPermissionPromptEvent,
    EmbeddedBrowserPermissionResolution, EmbeddedBrowserPermissionResolveRequest,
    EmbeddedBrowserPermissionScreenOption, EmbeddedBrowserSitePermissionResetRequest,
    EmbeddedBrowserSitePermissionUpdateRequest, EmbeddedBrowserSitePermissionsSnapshot,
    FileApplicationInfo, FileApplicationTarget, IPlatformService,
    MaterializeWorkflowArtifactFileRequest, MaterializeWorkflowArtifactFileResult,
    OpenInEditorOptions, OpenInEditorRemoteTarget, PostUpdateReleaseNotesPayload,
    PrintPageToPdfResult, RemoteConnectionContext, RemoteConnectionRuntimeLog,
    RemoteServiceSession, RemoteSessionClosedEvent, RemoteSessionReconnectedEvent,
    SSHConfigAliasOption, SaveFileRequest, SaveFileResult, TaskNotificationPayload,
    UpdateCheckResultPayload, UpdateStatePayload, WSLDistro, WindowControlsOverlayReadyPayload,
    ZCodeStdioTapDevState,
};
pub use crate::platform::{
    BROWSER_LOCAL_PREVIEW_SCHEME, BROWSER_SCREENSHOT_SURFACE_PREPARE_TIMEOUT_MS,
    BROWSER_VIEW_RESTORE_BOOTSTRAP_URL, DESKTOP_COMMAND_IDS, DesktopCommandIds,
    LOCAL_MEDIA_PREVIEW_SCHEME, browser_preview_source_url, build_local_media_preview_url,
    create_open_in_editor_remote_target,
};
pub use crate::plugin_marketplaces::*;
pub use crate::plugin_sync::*;
pub use crate::plugin_types::*;
pub use crate::process_names::*;
pub use crate::provider_family_connection_selection::*;
pub use crate::provider_provisioning::*;
pub use crate::remote_app_config::*;
pub use crate::remote_asset_install_mode::*;
pub use crate::remote_resource_packages::*;
pub use crate::remote_sync::*;
pub use crate::runtime_tool_runtime::*;
pub use crate::settings_errors::*;
pub use crate::settings_source::*;
pub use crate::skill_sync::*;
pub use crate::skills_types::*;
pub use crate::storage::*;
pub use crate::streaming_tool_input_preview::*;
pub use crate::subagents_types::*;
pub use crate::task_realtime::*;
pub use crate::test_ids_workflow::*;
pub use crate::tool_call_summary::*;
pub use crate::tool_identity::*;
pub use crate::tool_plan_adapter::*;
pub use crate::web_remote_control::*;
pub use crate::web_remote_control_heartbeat::{
    WEB_REMOTE_CONTROL_HEARTBEAT_ACK_TIMEOUT_MS, WEB_REMOTE_CONTROL_HEARTBEAT_INTERVAL_MS,
};
pub use crate::web_remote_relay::index::*;
pub use crate::zcode_agent_model_state::*;
pub use crate::zcode_persisted_message_merge::*;
pub use crate::zcode_task_types::ZCodeTaskCreateResult;
pub use crate::zcode_task_types::*;

pub use crate::browser_use::index::*;
pub use crate::coding_plan_subscription::*;
pub use crate::force_update::*;
pub use crate::hooks::*;
pub use crate::intranet_defaults::*;
pub use crate::intranet_probe::*;
pub use crate::memory::*;
pub use crate::openrouter_attribution::*;
pub use crate::output_style::*;
pub use crate::settings_sync::*;
pub use crate::skill_scan_policy::*;
pub use crate::usage_stats::*;
pub use crate::uuid::*;
pub use crate::web_remote_control_rpc_transport::*;
pub use crate::workspace_session_restore::*;

pub use crate::coding_plan_reset::*;
pub use crate::database_startup::*;
pub use crate::execution_state::*;
pub use crate::highspeed::*;
pub use crate::memory_diagnostics::*;
pub use crate::subagent_markdown_selection::{
    format_subagent_markdown_model, parse_subagent_markdown_selection,
};

pub use crate::bash_output_display::bash_output_display_schema;

pub use crate::subagent_runtime_config::*;

pub use crate::subagent_profile::*;
pub use crate::subagent_profile_parser::parse_agent_profile_from_markdown;

pub use crate::api_key_usage_scene::{API_KEY_USAGE_SCENE, ApiKeyCreationUsageScene};
pub use crate::client_config::*;
pub use crate::feedback_privacy::redact_feedback_text;
pub use crate::local_ttft::*;
pub use crate::marketing_touch::*;
pub use crate::plugin_store_order::*;
pub use crate::plugin_store_ordering::*;
pub use crate::project_access_token::{
    ProjectAccessTokenTransientError, project_access_token_fingerprint,
};
pub use crate::project_access_token_client::{
    ProjectAccessTokenClient, ProjectAccessTokenInput, ProjectAccessTokenMaterial,
};
pub use crate::rewards_bridge::*;
pub use crate::rewards_embedded::*;
pub use crate::session_debug::*;

pub use crate::attachment_source::*;
pub use crate::conversation_selection::*;

pub use crate::channel_mention::*;

pub use crate::request_security_edition::policy::{
    is_request_security_failure, request_security_sensitive_headers,
};
pub use crate::request_security_edition::verification_policy::*;

pub use crate::conversation_share_tool_presentation::*;

// Exports of this repository kept by the ZCodium audit build (fork-only exports).
pub use crate::bots::bridge::*;
pub use crate::data_root::*;
pub use crate::data_root_decision::*;
pub use crate::endpoint_hostname::resolve_safe_endpoint_hostname;
pub use crate::env_names::*;
pub use crate::official_platform_policy::*;
pub use crate::orcarouter::*;
pub use crate::process_resource_sample::*;
pub use crate::remote_workspace_connection::*;
pub use crate::session_create_source::SessionCreateSource;
pub use crate::test_ids::*;

// Rust-only names of inferred TypeScript types that two glob-exported modules both define: the
// explicit re-export picks one, as `export { X } from` resolves an `export *` clash in
// TypeScript. `ProcessResourceCliLane` is the type `processResourceSample.ts` exports.
pub use crate::process_resource_sample::ProcessResourceCliLane;
pub use crate::zcode_protocol_legacy_types::{
    ZCodeGoalVerificationTimelineType, ZCodeSeparatorDisplay,
};

pub use crate::platform::BotRemoteWorkspaceReconnectedEvent;
pub use crate::web_remote_control::WebRemoteControlAuthStateChange;
