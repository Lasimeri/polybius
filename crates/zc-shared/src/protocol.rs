//! Port of `packages/shared/src/protocol.ts`: the domain types shared between the app shell,
//! the host and remote servers (files, workspaces / tabs, remote targets, resource usage and
//! the persisted `AppSettings`).
//!
//! Differences from the TypeScript (types only, shaped by the rules of
//! `zcode_task_types_core.rs`):
//! - Literal discriminators are one-variant enums; the unions `RemoteTargetSnapshot` and
//!   `PersistedWorkspaceSessionEntry` dispatch on `kind`; `RemoteWorkspaceSessionEntry` flattens
//!   its `RemoteWorkspaceSessionSnapshot` base.
//! - `Partial<OfficialServiceSwitches>` is [`PartialOfficialServiceSwitches`];
//!   `Partial<Record<Locale, ..>>` is [`ReleaseNotesByLocale`];
//!   `Partial<Record<ElectronReleaseChannel, string>>` is [`SkippedElectronUpdateVersions`];
//!   `Omit<ResourceUsageProcess, "sampled">` is the struct [`HostResourceUsageProcess`]; the
//!   inline object types of `AppSettings` are named structs.
//! - `Record<string, T>` fields are key-order-preserving `serde_json::Map<String, Value>`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::maybe::Maybe;

use crate::app_runtime_preferences::AppToolSearchMode;
use crate::browser_use::command_metadata::EmbeddedBrowserViewportPreference;
use crate::dynamic_workflow_feature::DynamicWorkflowMode;
use crate::model_provider_family::ProviderFamilyDomain;
use crate::provider_family_connection_selection::ProviderFamilyConnectionSelectionSettings;
use crate::remote_asset_install_mode::RemoteAssetInstallMode;
use crate::remote_resource_packages::RemoteResourcePackageSelection;
use crate::source_server::contracts::{
    ConnectionProfile, SourceServerRecord, SourceServerWorkspaceHistoryEntry,
};
use crate::source_server::release::RemoteRuntimeAssetSettings;
use crate::workspace_purpose::WorkspacePurpose;
use crate::zcode_task_types_core::{
    ZCodeProvider, js_number, js_number_opt, literal_tag, tagged_union,
};

// ── Domain types ──

/// Whether a path is a file or a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileEntryType {
    /// A file.
    File,
    /// A directory.
    Directory,
}

/// A directory entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// File or directory.
    #[serde(rename = "type")]
    pub type_: FileEntryType,
    /// Old remote servers may not return it; callers treat absence as false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_symbolic_link: Option<bool>,
}

/// The stat of a path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    /// The path.
    pub path: String,
    /// File or directory.
    #[serde(rename = "type")]
    pub type_: FileEntryType,
    /// The size in bytes; old remote servers may not return it, and callers handle absence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// The last modification time; chunked share reads use it to detect concurrent rewrites
    /// during the read.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub mtime_ms: Option<f64>,
}

/// A file system change event (directory granularity).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileWatchEvent {
    /// The directory that changed.
    pub dir_path: String,
    /// The full changed path when the underlying watcher can confirm it. Omitted by old hosts,
    /// by platforms that return no filename, or when one debounce window holds several paths;
    /// callers then refresh conservatively.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_path: Option<String>,
}

/// A slice of a text file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTextSlice {
    /// The path.
    pub path: String,
    /// The content.
    pub content: String,
    /// The byte offset.
    pub offset: u64,
    /// Bytes read.
    pub bytes_read: u64,
    /// Total bytes.
    pub total_bytes: u64,
    /// Whether the slice stops before the end.
    pub truncated: bool,
    /// Whether the file is binary.
    pub is_binary: bool,
}

/// A media preview of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMediaPreview {
    /// The path.
    pub path: String,
    /// The media type.
    pub media_type: String,
    /// The base64 data.
    pub data_base64: String,
    /// Total bytes.
    pub total_bytes: u64,
}

/// A binary preview of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileBinaryPreview {
    /// The path.
    pub path: String,
    /// The base64 data.
    pub data_base64: String,
    /// Total bytes.
    pub total_bytes: u64,
}

/// A file of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileEntry {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// The path relative to the workspace.
    pub relative_path: String,
    /// File or directory.
    #[serde(rename = "type")]
    pub type_: FileEntryType,
}

/// Facts of the host system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfo {
    /// The home directory.
    pub homedir: String,
    /// The platform.
    pub platform: String,
}

/// The supported languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Locale {
    /// Simplified Chinese.
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// English.
    #[serde(rename = "en-US")]
    EnUs,
    /// Persian.
    #[serde(rename = "fa-IR")]
    FaIr,
}

impl Locale {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            Locale::ZhCn => "zh-CN",
            Locale::EnUs => "en-US",
            Locale::FaIr => "fa-IR",
        }
    }
}

/// The interface language preference; `system` follows the system language of the running
/// side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LocalePreference {
    /// Follow the system.
    #[serde(rename = "system")]
    System,
    /// Simplified Chinese.
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// English.
    #[serde(rename = "en-US")]
    EnUs,
    /// Persian.
    #[serde(rename = "fa-IR")]
    FaIr,
}

/// What continuing to type while ZCode runs does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeInteractionBehavior {
    /// Queue to the next turn.
    Queue,
    /// Guide the run after the next tool call.
    Guide,
}

/// The desktop Electron auto-update release channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ElectronReleaseChannel {
    /// Stable.
    Stable,
    /// Preview.
    Preview,
}

/// The integrated terminal shell dialect the Windows Bash tool may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntegratedTerminalShellDialect {
    /// cmd.exe.
    Cmd,
    /// Git Bash.
    GitBash,
}

/// The user's choice of Windows Bash shell in the settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum IntegratedTerminalShellSelection {
    /// Choose automatically.
    Auto,
    /// A specific shell.
    Shell {
        /// The dialect.
        dialect: IntegratedTerminalShellDialect,
        /// The id.
        id: String,
        /// The label.
        label: String,
        /// The path.
        path: String,
    },
}

/// Where a shell option was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntegratedTerminalShellSource {
    /// A system location.
    System,
    /// `PATH`.
    Path,
}

/// A Windows shell option the current host recognizes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegratedTerminalShellOption {
    /// The dialect.
    pub dialect: IntegratedTerminalShellDialect,
    /// The id.
    pub id: String,
    /// The label.
    pub label: String,
    /// The path.
    pub path: String,
    /// Where it was found.
    pub source: IntegratedTerminalShellSource,
}

/// The default language.
pub const DEFAULT_LOCALE: Locale = Locale::ZhCn;

// ── Workspace / Tab ──

/// The unique id of a tab.
pub type TabId = String;

/// The state of one tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabState {
    /// The id.
    pub id: TabId,
    /// The absolute workspace path.
    pub workspace_path: String,
    /// The display name, usually the last path segment.
    pub label: String,
}

literal_tag!(
    /// `kind: "ssh"`.
    SshRemoteTargetKind => "ssh"
);
literal_tag!(
    /// `kind: "wsl"`.
    WslRemoteTargetKind => "wsl"
);
literal_tag!(
    /// `kind: "docker"`.
    DockerRemoteTargetKind => "docker"
);
literal_tag!(
    /// `kind: "server"`.
    ServerRemoteTargetKind => "server"
);

/// An SSH remote target (`SSHRemoteTargetSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHRemoteTargetSnapshot {
    /// Always `ssh`.
    pub kind: SshRemoteTargetKind,
    /// The host.
    pub host: String,
    /// The port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The user name.
    pub username: String,
    /// The SSH config Host alias the user chose when connecting; only for UI display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_config_alias: Option<String>,
    /// The private key path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_path: Option<String>,
    /// How remote assets are installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_install_mode: Option<RemoteAssetInstallMode>,
    /// The remote resource packages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_packages: Option<RemoteResourcePackageSelection>,
    /// The SSH password is never written to setting.json; only the credentialService key name
    /// is kept, and the real password is read from secure storage on restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_credential_key: Option<String>,
    /// The private key passphrase is never written to setting.json; only the credentialService
    /// key name is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_passphrase_credential_key: Option<String>,
}

/// A WSL remote target (`WSLRemoteTargetSnapshot`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WSLRemoteTargetSnapshot {
    /// Always `wsl`.
    pub kind: WslRemoteTargetKind,
    /// The distribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distro: Option<String>,
    /// The user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

/// A Docker remote target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerRemoteTargetSnapshot {
    /// Always `docker`.
    pub kind: DockerRemoteTargetKind,
    /// The container.
    pub container: String,
}

/// A server remote target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteTargetSnapshot {
    /// Always `server`.
    pub kind: ServerRemoteTargetKind,
    /// The URL.
    pub url: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    /// The server token is never written to setting.json; only the credentialService key name
    /// is kept, and the real token is read on restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_credential_key: Option<String>,
}

tagged_union! {
    /// A restorable remote target.
    pub enum RemoteTargetSnapshot("kind") {
        /// SSH.
        Ssh(Box<SSHRemoteTargetSnapshot>) = "ssh",
        /// WSL.
        Wsl(WSLRemoteTargetSnapshot) = "wsl",
        /// Docker.
        Docker(DockerRemoteTargetSnapshot) = "docker",
        /// A server.
        Server(ServerRemoteTargetSnapshot) = "server",
    }
}

/// The result of the last connection attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteConnectionStatus {
    /// Connected.
    Connected,
    /// Failed.
    Failed,
}

/// The restorable session of a remote workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteWorkspaceSessionSnapshot {
    /// The real absolute path of the remote workspace.
    pub workspace_path: String,
    /// The user-visible workspace category; old remote snapshots without it read as project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
    /// The local workspace path when the remote connection was started; only for MCP
    /// filesystem path rewriting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_workspace_path: Option<String>,
    /// The stable identity key of the remote workspace (authority + canonicalPath).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The restorable snapshot of the remote target.
    pub target: RemoteTargetSnapshot,
    /// When the workspace was last opened successfully.
    pub last_opened_at: i64,
    /// The result of the last restore / reconnect.
    pub last_connection_status: RemoteConnectionStatus,
    /// The last failure reason; cleared on success.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connection_error: Option<String>,
}

literal_tag!(
    /// `kind: "local"`.
    LocalWorkspaceSessionKind => "local"
);
literal_tag!(
    /// `kind: "remote"`.
    RemoteWorkspaceSessionKind => "remote"
);

/// A local workspace session entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWorkspaceSessionEntry {
    /// Always `local`.
    pub kind: LocalWorkspaceSessionKind,
    /// The workspace path.
    pub workspace_path: String,
    /// The project display category; old data defaults to project, and a conversation still
    /// uses the real workspacePath as cwd / key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
}

/// A remote workspace session entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteWorkspaceSessionEntry {
    /// The inherited snapshot fields.
    #[serde(flatten)]
    pub snapshot: RemoteWorkspaceSessionSnapshot,
    /// Always `remote`.
    pub kind: RemoteWorkspaceSessionKind,
}

tagged_union! {
    /// A persisted workspace session entry.
    pub enum PersistedWorkspaceSessionEntry("kind") {
        /// A local workspace.
        Local(LocalWorkspaceSessionEntry) = "local",
        /// A remote workspace.
        Remote(Box<RemoteWorkspaceSessionEntry>) = "remote",
    }
}

// ── Process Monitor ──

/// The category of a resource manager row: base services / built-in plugins / community
/// plugins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceUsageCategory {
    /// Base services.
    Base,
    /// A built-in plugin.
    BuiltinPlugin,
    /// A community plugin.
    CommunityPlugin,
}

/// The group key of base services; plugin group keys are the plugin name or MCP server name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceUsageBaseGroupKey {
    /// The main process.
    Main,
    /// The GPU process.
    Gpu,
    /// A renderer.
    Renderer,
    /// The host.
    Host,
    /// The CLI.
    Cli,
    /// A utility process.
    Utility,
}

/// One process row of the resource manager (CPU as a machine-normalized percentage, memory in
/// bytes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsageProcess {
    /// The process id.
    pub pid: u64,
    /// The display name, such as zcode-main / zcode-agent-zcode-demo / node_repl.
    pub name: String,
    /// The category.
    pub category: ResourceUsageCategory,
    /// The group key.
    pub group_key: String,
    /// The group label.
    pub group_label: String,
    /// The CPU percentage.
    #[serde(with = "js_number")]
    pub cpu_percent: f64,
    /// The memory in bytes.
    pub memory_bytes: u64,
    /// false means only the topology is known and metrics were not sampled yet (shown as a
    /// dash).
    pub sampled: bool,
}

/// An external process row sampled on the host side (agent / MCP / terminal ...), merged into
/// the snapshot by main (`Omit<ResourceUsageProcess, "sampled">`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostResourceUsageProcess {
    /// The process id.
    pub pid: u64,
    /// The display name.
    pub name: String,
    /// The category.
    pub category: ResourceUsageCategory,
    /// The group key.
    pub group_key: String,
    /// The group label.
    pub group_label: String,
    /// The CPU percentage.
    #[serde(with = "js_number")]
    pub cpu_percent: f64,
    /// The memory in bytes.
    pub memory_bytes: u64,
}

/// The machine totals of a resource usage snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsageSystem {
    /// The CPU percentage.
    #[serde(with = "js_number")]
    pub cpu_percent: f64,
    /// Total memory.
    pub memory_total_bytes: u64,
    /// Used memory.
    pub memory_used_bytes: u64,
}

/// The app totals of a resource usage snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsageApp {
    /// The CPU percentage.
    #[serde(with = "js_number")]
    pub cpu_percent: f64,
    /// The memory in bytes.
    pub memory_bytes: u64,
}

/// One complete resource manager snapshot, merged by the main process from Electron metrics,
/// system totals and host samples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceUsageSnapshot {
    /// When it was sampled.
    pub sampled_at: i64,
    /// The logical CPU count.
    pub logical_cpu_count: u64,
    /// The machine totals.
    pub system: ResourceUsageSystem,
    /// The app totals.
    pub app: ResourceUsageApp,
    /// The process rows.
    pub processes: Vec<ResourceUsageProcess>,
}

/// `Partial<OfficialServiceSwitches>`: the official platform service switches, each optional.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialOfficialServiceSwitches {
    /// The marketplace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marketplace: Option<bool>,
    /// The client configuration service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_config: Option<bool>,
}

/// The last non-maximized size of the desktop main window and its maximized state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopWindowSize {
    /// The width.
    pub width: u64,
    /// The height.
    pub height: u64,
    /// Whether the window was maximized.
    pub maximized: bool,
}

/// The user's onboarding occupation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnboardingOccupation {
    /// Office work.
    Office,
    /// Developer.
    Developer,
    /// Independent.
    Independent,
    /// Infrastructure.
    Infrastructure,
    /// Product.
    Product,
    /// Design.
    Design,
    /// Student.
    Student,
    /// Creator.
    Creator,
    /// Operations.
    Operations,
    /// Marketing.
    Marketing,
    /// Finance.
    Finance,
    /// Accounting.
    Accounting,
    /// Legal.
    Legal,
    /// Other.
    Other,
}

/// The title and markdown of release notes in one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedReleaseNotes {
    /// The title.
    pub title: String,
    /// The markdown.
    pub markdown: String,
}

/// `Partial<Record<Locale, { title, markdown }>>`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReleaseNotesByLocale {
    /// Simplified Chinese.
    #[serde(rename = "zh-CN", default, skip_serializing_if = "Option::is_none")]
    pub zh_cn: Option<LocalizedReleaseNotes>,
    /// English.
    #[serde(rename = "en-US", default, skip_serializing_if = "Option::is_none")]
    pub en_us: Option<LocalizedReleaseNotes>,
    /// Persian.
    #[serde(rename = "fa-IR", default, skip_serializing_if = "Option::is_none")]
    pub fa_ir: Option<LocalizedReleaseNotes>,
}

/// The release notes to show on the first start after an automatic update installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPostUpdateReleaseNotes {
    /// The version.
    pub version: String,
    /// The title.
    pub title: String,
    /// The markdown.
    pub markdown: String,
    /// The release date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    /// The notes per language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_notes_by_locale: Option<ReleaseNotesByLocale>,
}

/// `Partial<Record<ElectronReleaseChannel, string>>`: the skipped update version per channel.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkippedElectronUpdateVersions {
    /// The stable channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stable: Option<String>,
    /// The preview channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// The non-secret V2 registration identity of the web remote control relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlRelayV2Device {
    /// The device.
    pub device_sid: String,
    /// The user.
    pub user_id: String,
    /// The endpoint origin.
    pub endpoint_origin: String,
}

/// The non-secret device identity of the external web remote control relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlExternalRelayDevice {
    /// The device.
    pub device_sid: String,
}

/// The target of the last successfully enabled web remote control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlLastEnabledContext {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The initial task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
}

/// The persisted application settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// The official platform service switches; all off by default (no connection to the
    /// official platform). Keys are defined in officialPlatformPolicy.ts; conversation sharing
    /// is permanently offline and not listed. Readers complete absent keys to off with
    /// normalizeOfficialServiceSwitches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_services: Option<PartialOfficialServiceSwitches>,
    /// The app / host no longer shows the pre-submit plan recommendation; changes no model
    /// choice anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_plan_recommendation_dismissed: Option<bool>,
    /// The recent projects, at most 10.
    pub recent_projects: Vec<String>,
    /// The interface language.
    pub locale: Locale,
    /// The shortcut bindings the user overrode (command id -> binding strings, format in
    /// shortcutCommands.ts). Only overrides are stored: commands not overridden are not
    /// persisted and merge with the SHORTCUT_COMMANDS defaults on read; an override replaces the
    /// whole group (`Record<string, string[]>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut_bindings: Option<Map<String, Value>>,
    /// The interface language preference; locale keeps the resolved language for non-browser
    /// contexts such as main / menu / remote control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale_preference: Option<LocalePreference>,
    /// Whether to inherit the system terminal profile, shell environment and fonts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_inherit_system_profile: Option<bool>,
    /// The terminal font the user set explicitly; detected from the system terminal when empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_font_family: Option<String>,
    /// The local shell the Bash tool uses on Windows; chosen automatically when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrated_terminal_shell: Option<IntegratedTerminalShellSelection>,
    /// The HTTP/HTTPS egress proxy, such as http://127.0.0.1:7890; direct when empty. Takes
    /// effect at the next app / agent start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy: Option<String>,
    /// The proxy bypass rules, such as localhost,127.0.0.1,.example.com; only affects the
    /// renderer when httpProxy is set, agents / tools still follow the explicit environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy_no_proxy: Option<String>,
    /// A custom PEM root certificate path; used at the next app / agent start for renderer
    /// verification and the agent's NODE_EXTRA_CA_CERTS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy_ca_cert_path: Option<String>,
    /// The embedded browser ignores HTTPS certificate errors (self-signed, expired, name
    /// mismatch ...), for intranet test sites. Only the embedded browser's egress; off by
    /// default, effective after a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded_browser_allow_insecure_certificates: Option<bool>,
    /// The one-off display preference when a human opens a Browser tab; Agent Browser Use
    /// never reads or writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded_browser_viewport_preference: Option<EmbeddedBrowserViewportPreference>,
    /// The user turned off the composer's "computer use" button in settings (the internal
    /// hidden state). Hidden rather than visible: undefined means shown by default. Once off it
    /// does not heal on restart or update; only the settings page turns it back on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer_use_composer_entry_hidden: Option<bool>,
    /// The master switch of automatic archiving of old sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_auto_archive_enabled: Option<bool>,
    /// The one-off off marker after the automatic archiving fix; only for settings migration
    /// (always 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_auto_archive_reset_version: Option<u64>,
    /// The automatic archiving threshold in days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_auto_archive_older_than_days: Option<u64>,
    /// Hide to the tray when the desktop window closes (Windows / Linux; spec:
    /// docs/desktop/linux-close-to-tray.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_to_tray_on_windows: Option<bool>,
    /// Keep the system from idle sleep while off-peak tasks run (manual switch; cannot stop a
    /// closed lid).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_awake_while_running: Option<bool>,
    /// Whether the one-off migration of the Windows close-to-tray default ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_to_tray_on_windows_migration_initialized: Option<bool>,
    /// Whether the one-off reset of the Linux close-to-tray default (off) ran. The shared
    /// migration had no platform concept and set existing Linux users to true while Linux had
    /// no settings entry; the main process bootstrap uses this marker to reset first-start Linux
    /// users to the default off once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_to_tray_linux_migration_initialized: Option<bool>,
    /// The desktop global zoom level; restores the zoom after a restart, ignored on web /
    /// phone.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub desktop_zoom_level: Option<f64>,
    /// The last non-maximized size of the desktop main window and its maximized state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_window_size: Option<DesktopWindowSize>,
    /// The desktop Chromium hardware acceleration switch; effective early at the next main
    /// start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_chromium_hardware_acceleration_enabled: Option<bool>,
    /// Whether the message stream shows the model's thinking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_stream_show_reasoning: Option<bool>,
    /// Whether the one-off migration of the show-thinking default ran; only for settings
    /// migration. (The TypeScript keeps a TODO to replace this marker with a settings schema
    /// version once every supported upgrade path ran the migration.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_stream_show_reasoning_migration_initialized: Option<bool>,
    /// Whether the message stream renders the todo tool; the summary panel todos are not
    /// affected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_stream_show_todos: Option<bool>,
    /// Whether consecutive read-only tool calls group into Explore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_grouping_explore_enabled: Option<bool>,
    /// Whether consecutive non-read-only shell tool calls group into Terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_grouping_terminal_enabled: Option<bool>,
    /// Whether consecutive Write/Edit/ApplyPatch calls group into Changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_grouping_changes_enabled: Option<bool>,
    /// Whether input while ZCode runs queues to the next turn or guides the run after the next
    /// tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zcode_interaction_behavior: Option<ZCodeInteractionBehavior>,
    /// Whether an agent question unanswered for five minutes may continue automatically;
    /// absent means on (old configurations).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_user_question_auto_resolution_enabled: Option<bool>,
    /// Whether Model I/O is kept in full: no rotation, no quota reset, no compression or
    /// trimming; credentials are still redacted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_io_full_retention_enabled: Option<bool>,
    /// The dynamic workflow mode the user chose (docs/dynamic-workflow/launch.md "The user's
    /// choice"). Absent = follow the mode the server offers; only effective once the feature is
    /// offered. Choosing the offered mode again removes the field, so untouched installs keep
    /// following server flips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_workflow_mode: Option<DynamicWorkflowMode>,
    /// The enabled built-in agent CLIs; the UI still says "Install", the meaning underneath is
    /// enabling a built-in capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_builtin_agent_cli_providers: Option<Vec<ZCodeProvider>>,
    /// The single structured connection choice of each provider family in the settings page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_family_connection_selections: Option<ProviderFamilyConnectionSelectionSettings>,
    /// The ZAI / BigModel provider family domain confirmed after a successful WelcomeScreen
    /// connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_family_domain: Option<ProviderFamilyDomain>,
    /// When providerFamilyDomain was last set or cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_family_domain_updated_at: Option<i64>,
    /// Whether the old oauth / provider state was migrated to providerFamilyDomain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_family_domain_migrated: Option<bool>,
    /// Whether the one-off cleanup of retired provider family settings ran: the stored
    /// providerFamilyDomain and per-family connection choices were cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_provider_family_settings_purged: Option<bool>,
    /// Whether new or cold-restored sessions inject bfs / ugrep enhancements into Bash; on by
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_search_enhancements_enabled: Option<bool>,
    /// Read at new or cold-restored sessions; existing runtimes keep their policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_search_mode: Option<AppToolSearchMode>,
    /// Whether new or cold-restored sessions enable Memory; off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_enabled: Option<bool>,
    /// The onboarding occupation (`null` clears it).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub onboarding_occupation: Maybe<OnboardingOccupation>,
    /// Whether proactive suggestions are on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proactive_suggestions_enabled: Option<bool>,
    /// The new version stores only the active execution directory; it says nothing about
    /// project / connection membership, and null clears it explicitly.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub last_active_workspace: Maybe<PersistedWorkspaceSessionEntry>,
    /// Derived by the host from project / local entries for old versions' degraded reads; the
    /// new version does not treat it as the entry truth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_workspace_session: Option<Vec<PersistedWorkspaceSessionEntry>>,
    /// The resolved canonical conversation backing workspace of each Source Server
    /// (`Record<string, { workspacePath, lastResolvedAt }>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_conversation_workspace_by_source_server_id: Option<Map<String, Value>>,
    /// The Source Servers the R3 controller recognized; the runtime state stays authoritative
    /// on the remote server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_servers: Option<Vec<SourceServerRecord>>,
    /// The R3 routes to Source Servers; only credential keys, never secrets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_profiles: Option<Vec<ConnectionProfile>>,
    /// The R3 workspace open history; routes and workspace entities are separate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_workspace_history: Option<Vec<SourceServerWorkspaceHistoryEntry>>,
    /// Whether the desktop silently reconnects Source Servers at start; absent means true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_startup_auto_reconnect_enabled: Option<bool>,
    /// The controller's remote runtime source; defaults to our own Release, offline forbids any
    /// resource network request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_runtime_assets: Option<RemoteRuntimeAssetSettings>,
    /// The Source Server directory migration version (always 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_directory_migration_version: Option<u64>,
    /// Old clients only accept 2; kept for rollback compatibility, the new introduction does
    /// not use it to decide "read".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_boundary_onboarding_version: Option<u64>,
    /// Only means the user explicitly acknowledged the always-running introduction (always 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_boundary_intro_acknowledged_version: Option<u64>,
    /// The tab index active at the last close.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_tab_index: Option<u64>,
    /// The last active taskId per workspace, restored at the next open
    /// (`Record<string, string>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_task_by_workspace: Option<Map<String, Value>>,
    /// The root of the data directory (replacing homedir), os.homedir() by default; the
    /// .zcode/v2 suffix does not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base_dir: Option<String>,
    /// The release notes waiting for the first start after an automatic update installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_post_update_release_notes: Option<PendingPostUpdateReleaseNotes>,
    /// The settings page preference "receive preview automatic updates".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receive_preview_updates: Option<bool>,
    /// The preference "download and install updates automatically from now on".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_download_and_install_updates: Option<bool>,
    /// The Electron update versions the user skipped, per channel, so stable / preview do not
    /// hide each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_electron_update_versions: Option<SkippedElectronUpdateVersions>,
    /// Whether the first-start settings sync prompt was consumed; only means the dialog will
    /// not show again, not that the import succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_sync_first_run_prompt_handled: Option<bool>,
    /// The non-secret device identity of the external web remote relay (passHash belongs in
    /// credentialService); the V2 non-secret registration identity (JWTs and one-off tokens are
    /// never persisted in AppSettings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_remote_control_relay_v2_device: Option<WebRemoteControlRelayV2Device>,
    /// The external relay device identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_remote_control_external_relay_device: Option<WebRemoteControlExternalRelayDevice>,
    /// The target of the last successfully enabled web remote control; absent means the user
    /// turned it off explicitly, and it is not restored automatically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_remote_control_last_enabled_context: Option<WebRemoteControlLastEnabledContext>,
    /// A temporary endpoint override from the settings page; the production / test default base
    /// URL is managed by the ZCODE_BASE_URL env.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zcode_endpoint_origin: Option<String>,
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
    fn workspace_entries_dispatch_on_kind() {
        let remote = json!({
            "workspacePath": "/srv/w",
            "target": {"kind": "wsl", "distro": "Ubuntu"},
            "lastOpenedAt": 5,
            "lastConnectionStatus": "failed",
            "lastConnectionError": "x",
            "kind": "remote"
        });
        let typed: PersistedWorkspaceSessionEntry = round_trip(remote);
        let PersistedWorkspaceSessionEntry::Remote(entry) = typed else {
            panic!("a remote entry");
        };
        assert!(matches!(
            entry.snapshot.target,
            RemoteTargetSnapshot::Wsl(_)
        ));
        let local =
            json!({"kind": "local", "workspacePath": "/w", "workspacePurpose": "conversation"});
        assert!(matches!(
            round_trip::<PersistedWorkspaceSessionEntry>(local),
            PersistedWorkspaceSessionEntry::Local(_)
        ));
    }

    #[test]
    fn app_settings_round_trip() {
        let settings = json!({
            "officialServices": {"marketplace": true},
            "recentProjects": ["/a"],
            "locale": "en-US",
            "shortcutBindings": {"openCommandCenter": ["Mod+K"]},
            "integratedTerminalShell": {"mode": "shell", "dialect": "git-bash", "id": "g", "label": "Git", "path": "C:/bash.exe"},
            "desktopZoomLevel": 1.5,
            "onboardingOccupation": null,
            "lastActiveWorkspace": {"kind": "local", "workspacePath": "/w"},
            "pendingPostUpdateReleaseNotes": {
                "version": "1", "title": "t", "markdown": "m",
                "releaseNotesByLocale": {"fa-IR": {"title": "t", "markdown": "m"}}
            },
            "skippedElectronUpdateVersions": {"preview": "2.0.0"}
        });
        let typed: AppSettings = round_trip(settings);
        assert_eq!(typed.onboarding_occupation, Maybe::Null);
        assert_eq!(DEFAULT_LOCALE.as_str(), "zh-CN");
        let auto = json!({"recentProjects": [], "locale": "zh-CN", "integratedTerminalShell": {"mode": "auto"}});
        let typed: AppSettings = round_trip(auto);
        assert_eq!(
            typed.integrated_terminal_shell,
            Some(IntegratedTerminalShellSelection::Auto)
        );
    }

    #[test]
    fn resource_usage_prints_numbers_like_javascript() {
        let snapshot = json!({
            "sampledAt": 1, "logicalCpuCount": 8,
            "system": {"cpuPercent": 12, "memoryTotalBytes": 100, "memoryUsedBytes": 50},
            "app": {"cpuPercent": 0.25, "memoryBytes": 10},
            "processes": [{"pid": 1, "name": "zcode-main", "category": "builtin-plugin", "groupKey": "main", "groupLabel": "Main", "cpuPercent": 3, "memoryBytes": 5, "sampled": false}]
        });
        round_trip::<ResourceUsageSnapshot>(snapshot);
    }
}
