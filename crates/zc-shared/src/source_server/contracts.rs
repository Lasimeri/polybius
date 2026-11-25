//! Port of `packages/shared/src/source-server/contracts.ts`: the contracts of remote source
//! servers: connection profiles and their targets, update targets, server records, migration
//! reports, connection states and the management snapshot.
//!
//! Differences from the TypeScript:
//! - Unions whose members carry a literal `kind` field are `#[serde(untagged)]` enums of the
//!   member structs (the literal fields tell them apart). [`ConnectionProfile`] is tagged on
//!   `transport` with the generic [`ConnectionProfileFields`] as its variants; serde writes the
//!   tag first, the parsed object lists it after the base fields (same keys and values).
//! - [`get_source_server_update_target`] takes any [`RemoteTarget`] (the TypeScript excludes the
//!   `server` kind by type) and returns `Err` for a server target; both functions return the
//!   schema error the TypeScript throws as `Err`.
//! - `available` of the running tasks result is a boolean discriminator, so
//!   [`SourceServerRunningTasksResult`] converts through a small wire struct.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, string,
};

use super::super::errors::SharedError;
use super::super::remote_asset_install_mode::{REMOTE_ASSET_INSTALL_MODES, RemoteAssetInstallMode};
use super::super::remote_resource_packages::is_known_remote_resource_package_id;
use super::super::remote_target::RemoteTarget;
use super::super::server_remote::ServerRemoteWorkspaceInfo;
use super::super::wsl_user_validation::wsl_user_schema;
use super::compatibility::SourceServerUpgradeTarget;
use super::error_codes::{PublicZCodeErrorCode, public_zcode_error_code_schema};

fn non_empty_string_schema() -> Schema {
    string().trim().min(1)
}

fn credential_key_schema() -> Schema {
    non_empty_string_schema()
}

fn timestamp_schema() -> Schema {
    number().int().nonnegative()
}

macro_rules! literal_enum {
    ($name:ident, $variant:ident, $value:literal) => {
        #[doc = concat!("The literal `\"", $value, "\"`.")]
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            #[doc = concat!("`\"", $value, "\"`")]
            #[default]
            #[serde(rename = $value)]
            $variant,
        }
    };
}

literal_enum!(SshKind, Ssh, "ssh");
literal_enum!(WslKind, Wsl, "wsl");
literal_enum!(DockerKind, Docker, "docker");
literal_enum!(
    SourceReinstalledReason,
    SourceReinstalled,
    "source-reinstalled"
);
literal_enum!(
    SourceServerInstallProgressType,
    SourceServerInstallProgress,
    "source-server-install-progress"
);

/// The transports of a source server.
pub fn source_server_transport_kind_schema() -> Schema {
    enum_(&["ssh", "wsl", "docker"])
}

/// The type inferred from [`source_server_transport_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerTransportKind {
    /// `"ssh"`
    Ssh,
    /// `"wsl"`
    Wsl,
    /// `"docker"`
    Docker,
}

/// The SSH target of a connection profile.
pub fn ssh_profile_target_schema() -> Schema {
    let modes: Vec<&str> = REMOTE_ASSET_INSTALL_MODES
        .iter()
        .map(|mode| mode.as_str())
        .collect();
    object([
        ("kind", literal("ssh")),
        ("host", non_empty_string_schema()),
        ("port", number().int().positive().max(65_535).optional()),
        ("username", non_empty_string_schema()),
        ("sshConfigAlias", non_empty_string_schema().optional()),
        ("privateKeyPath", string().optional()),
        ("assetInstallMode", enum_(&modes).optional()),
        (
            "resourcePackages",
            object([(
                "selectedPackageIds",
                array(string().refine(
                    |value| is_known_remote_resource_package_id(value.as_str().unwrap_or_default()),
                    None,
                ))
                .optional(),
            )])
            .strict()
            .optional(),
        ),
        ("passwordCredentialKey", credential_key_schema().optional()),
        (
            "privateKeyPassphraseCredentialKey",
            credential_key_schema().optional(),
        ),
    ])
    .strict()
}

/// The WSL target of a connection profile.
pub fn wsl_profile_target_schema() -> Schema {
    object([
        ("kind", literal("wsl")),
        ("distro", string().optional()),
        ("user", wsl_user_schema().optional()),
    ])
    .strict()
}

/// The Docker target of a connection profile.
pub fn docker_profile_target_schema() -> Schema {
    object([
        ("kind", literal("docker")),
        ("container", non_empty_string_schema()),
    ])
    .strict()
}

/// The target of a connection profile, by `kind`.
pub fn source_server_profile_target_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            ssh_profile_target_schema(),
            wsl_profile_target_schema(),
            docker_profile_target_schema(),
        ],
    )
}

/// The stored resource package selection of an SSH target.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHProfileResourcePackages {
    /// The selected package ids (known ids only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_package_ids: Option<Vec<String>>,
}

/// The type inferred from [`ssh_profile_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHProfileTarget {
    /// Always `"ssh"`.
    pub kind: SshKind,
    /// The host.
    pub host: String,
    /// The port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The user name.
    pub username: String,
    /// The alias in the SSH config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_config_alias: Option<String>,
    /// The private key file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_path: Option<String>,
    /// How assets reach the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_install_mode: Option<RemoteAssetInstallMode>,
    /// The legacy resource package selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_packages: Option<SSHProfileResourcePackages>,
    /// The credential key of the password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_credential_key: Option<String>,
    /// The credential key of the private key passphrase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_passphrase_credential_key: Option<String>,
}

/// The type inferred from [`wsl_profile_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WSLProfileTarget {
    /// Always `"wsl"`.
    pub kind: WslKind,
    /// The distribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distro: Option<String>,
    /// The user (trimmed; empty means none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

/// The type inferred from [`docker_profile_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerProfileTarget {
    /// Always `"docker"`.
    pub kind: DockerKind,
    /// The container.
    pub container: String,
}

/// The type inferred from [`source_server_profile_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourceServerProfileTarget {
    /// `kind: "ssh"`
    Ssh(SSHProfileTarget),
    /// `kind: "wsl"`
    Wsl(WSLProfileTarget),
    /// `kind: "docker"`
    Docker(DockerProfileTarget),
}

/// An update authorisation binds only the execution identity; it carries no credentials and no
/// mutable profile content.
pub fn source_server_update_target_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("ssh")),
                ("host", non_empty_string_schema().to_lower_case()),
                ("port", number().int().positive().max(65_535).default_(22)),
                ("username", non_empty_string_schema()),
                ("sshConfigAlias", non_empty_string_schema().optional()),
            ])
            .strict(),
            object([
                ("kind", literal("wsl")),
                ("distro", non_empty_string_schema()),
                (
                    "user",
                    wsl_user_schema()
                        .refine(|value| !value.as_str().unwrap_or_default().is_empty(), None),
                ),
            ])
            .strict(),
            docker_profile_target_schema(),
        ],
    )
}

/// The SSH update target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHUpdateTarget {
    /// Always `"ssh"`.
    pub kind: SshKind,
    /// The host, lower-cased.
    pub host: String,
    /// The port (22 by default).
    pub port: u16,
    /// The user name.
    pub username: String,
    /// The alias in the SSH config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_config_alias: Option<String>,
}

/// The WSL update target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WSLUpdateTarget {
    /// Always `"wsl"`.
    pub kind: WslKind,
    /// The distribution.
    pub distro: String,
    /// The user (non-empty).
    pub user: String,
}

/// The type inferred from [`source_server_update_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourceServerUpdateTarget {
    /// `kind: "ssh"`
    Ssh(SSHUpdateTarget),
    /// `kind: "wsl"`
    Wsl(WSLUpdateTarget),
    /// `kind: "docker"`
    Docker(DockerProfileTarget),
}

/// The update target of a remote target (not a server target).
pub fn get_source_server_update_target(
    target: &RemoteTarget,
) -> Result<SourceServerUpdateTarget, SharedError> {
    let mut input = Map::new();
    match target {
        RemoteTarget::Ssh(options) => {
            input.insert("kind".to_owned(), Value::from("ssh"));
            input.insert("host".to_owned(), Value::from(options.host.clone()));
            input.insert("port".to_owned(), Value::from(options.port.unwrap_or(22)));
            input.insert("username".to_owned(), Value::from(options.username.clone()));
            if let Some(alias) = options
                .ssh_config_alias
                .as_deref()
                .map(|alias| alias.trim_matches(zc_json::number::is_js_whitespace))
                .filter(|alias| !alias.is_empty())
            {
                input.insert("sshConfigAlias".to_owned(), Value::from(alias));
            }
        }
        RemoteTarget::Wsl(options) => {
            input.insert("kind".to_owned(), Value::from("wsl"));
            if let Some(distro) = &options.distro {
                input.insert("distro".to_owned(), Value::from(distro.clone()));
            }
            if let Some(user) = &options.user {
                input.insert("user".to_owned(), Value::from(user.clone()));
            }
        }
        RemoteTarget::Docker(options) => {
            input.insert("kind".to_owned(), Value::from("docker"));
            input.insert(
                "container".to_owned(),
                Value::from(options.container.clone()),
            );
        }
        RemoteTarget::Server(_) => {
            return Err(SharedError::message(
                "a server target has no source server update target",
            ));
        }
    }
    let parsed = source_server_update_target_schema().parse(&Value::Object(input))?;
    Ok(zc_schema::typed::from_value(parsed)?)
}

/// Whether two remote targets have the same update target; a WSL target without distro or user
/// never matches.
pub fn is_same_source_server_update_target(
    left: &RemoteTarget,
    right: &RemoteTarget,
) -> Result<bool, SharedError> {
    let incomplete_wsl = |target: &RemoteTarget| match target {
        RemoteTarget::Wsl(options) => [&options.distro, &options.user].iter().any(|value| {
            value
                .as_deref()
                .map(|value| value.trim_matches(zc_json::number::is_js_whitespace))
                .unwrap_or_default()
                .is_empty()
        }),
        _ => false,
    };
    if incomplete_wsl(left) || incomplete_wsl(right) {
        return Ok(false);
    }
    let serialize = |target: &SourceServerUpdateTarget| {
        zc_json::stringify::stringify(target)
            .map_err(|error| SharedError::message(error.to_string()))
    };
    Ok(serialize(&get_source_server_update_target(left)?)?
        == serialize(&get_source_server_update_target(right)?)?)
}

/// A request to update a source server.
pub fn source_server_update_request_schema() -> Schema {
    object([
        ("profileId", non_empty_string_schema()),
        ("force", boolean().optional()),
        ("allowDowngrade", boolean().optional()),
        (
            "expectedTarget",
            source_server_update_target_schema().optional(),
        ),
    ])
    .strict()
}

/// The input type of [`source_server_update_request_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerUpdateRequest {
    /// The profile.
    pub profile_id: String,
    /// Whether to force the update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
    /// The user confirmed switching a newer remote to this desktop's version; the remote CLI
    /// decides the direction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_downgrade: Option<bool>,
    /// The target the update must apply to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_target: Option<SourceServerUpdateTarget>,
}

/// Device-level lifecycle operations (stopping or restarting the remote service, RDLC-01) take
/// only the device identity; the host routes the connection, and the renderer passes no
/// profileId.
pub fn source_server_lifecycle_source_id_schema() -> Schema {
    string().uuid()
}

fn connection_profile_base_shape() -> Vec<(&'static str, Schema)> {
    vec![
        ("profileId", string().uuid()),
        ("sourceServerId", string().uuid().optional()),
        ("displayName", non_empty_string_schema().optional()),
        ("lastConnectedAt", timestamp_schema().optional()),
        ("lastConnectError", string().optional()),
        ("createdAt", timestamp_schema()),
        (
            "lifecycleState",
            enum_(&["active", "retired"]).default_("active"),
        ),
        ("retiredReason", literal("source-reinstalled").optional()),
        ("retiredAt", timestamp_schema().optional()),
    ]
}

fn connection_profile_member(transport: &str, target: Schema) -> Schema {
    let mut fields = connection_profile_base_shape();
    fields.push(("transport", literal(transport)));
    fields.push(("target", target));
    object(fields).strict()
}

/// A connection profile, by `transport`.
pub fn connection_profile_schema() -> Schema {
    discriminated_union(
        "transport",
        vec![
            connection_profile_member("ssh", ssh_profile_target_schema()),
            connection_profile_member("wsl", wsl_profile_target_schema()),
            connection_profile_member("docker", docker_profile_target_schema()),
        ],
    )
}

/// The lifecycle of a connection profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionProfileLifecycleState {
    /// `"active"` (the default)
    #[default]
    Active,
    /// `"retired"`
    Retired,
}

/// The fields of a connection profile with its target type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProfileFields<T> {
    /// The profile.
    pub profile_id: String,
    /// The source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// When it last connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<u64>,
    /// The last connection error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connect_error: Option<String>,
    /// When it was created.
    pub created_at: u64,
    /// The lifecycle (active by default).
    #[serde(default)]
    pub lifecycle_state: ConnectionProfileLifecycleState,
    /// Why it was retired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_reason: Option<SourceReinstalledReason>,
    /// When it was retired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_at: Option<u64>,
    /// The target.
    pub target: T,
}

/// The type inferred from [`connection_profile_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport")]
pub enum ConnectionProfile {
    /// `transport: "ssh"`
    #[serde(rename = "ssh")]
    Ssh(ConnectionProfileFields<SSHProfileTarget>),
    /// `transport: "wsl"`
    #[serde(rename = "wsl")]
    Wsl(ConnectionProfileFields<WSLProfileTarget>),
    /// `transport: "docker"`
    #[serde(rename = "docker")]
    Docker(ConnectionProfileFields<DockerProfileTarget>),
}

/// The record of a source server.
pub fn source_server_record_schema() -> Schema {
    object([
        ("sourceServerId", string().uuid()),
        ("displayName", non_empty_string_schema()),
        ("osUser", non_empty_string_schema().optional()),
        ("hostname", non_empty_string_schema().optional()),
        ("lastSeenVersion", non_empty_string_schema().optional()),
        ("lastOnlineAt", timestamp_schema().optional()),
        ("preferredProfileId", string().uuid().optional()),
        (
            "installState",
            enum_(&["installed", "uninstalled"]).default_("installed"),
        ),
        (
            "declaredWorkspaces",
            array(
                object([
                    ("workspacePath", non_empty_string_schema()),
                    ("workspaceIdentity", non_empty_string_schema()),
                    ("label", non_empty_string_schema().optional()),
                ])
                .strict(),
            )
            .default_(Value::Array(Vec::new())),
        ),
    ])
    .strict()
}

/// Whether the source server is installed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerInstallState {
    /// `"installed"` (the default)
    #[default]
    Installed,
    /// `"uninstalled"`
    Uninstalled,
}

/// A workspace a source server declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerDeclaredWorkspace {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The type inferred from [`source_server_record_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerRecord {
    /// The source server.
    pub source_server_id: String,
    /// The display name.
    pub display_name: String,
    /// The OS user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_user: Option<String>,
    /// The host name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    /// The last version seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_version: Option<String>,
    /// When it was last online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_online_at: Option<u64>,
    /// The preferred profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_profile_id: Option<String>,
    /// Whether it is installed (installed by default).
    #[serde(default)]
    pub install_state: SourceServerInstallState,
    /// The declared workspaces (empty by default).
    #[serde(default)]
    pub declared_workspaces: Vec<SourceServerDeclaredWorkspace>,
}

/// One entry of the workspace history.
pub fn source_server_workspace_history_entry_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
        (
            "legacyWorkspaceIdentity",
            non_empty_string_schema().optional(),
        ),
        ("profileId", string().uuid()),
        ("sourceServerId", string().uuid().optional()),
        ("lastOpenedAt", timestamp_schema()),
    ])
    .strict()
}

/// The type inferred from [`source_server_workspace_history_entry_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerWorkspaceHistoryEntry {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The legacy workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_workspace_identity: Option<String>,
    /// The profile.
    pub profile_id: String,
    /// The source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// When it was last opened.
    pub last_opened_at: u64,
}

/// A conflict of a workspace migration.
pub fn source_server_migration_conflict_schema() -> Schema {
    object([
        ("kind", enum_(&["task-identity", "config-file"])),
        ("key", non_empty_string_schema()),
        ("taskId", non_empty_string_schema().optional()),
        ("relativePath", non_empty_string_schema().optional()),
        ("sourceKey", non_empty_string_schema()),
        ("canonicalKey", non_empty_string_schema()),
        ("reason", non_empty_string_schema()),
    ])
    .strict()
}

/// The kind of a migration conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceServerMigrationConflictKind {
    /// `"task-identity"`
    TaskIdentity,
    /// `"config-file"`
    ConfigFile,
}

/// The type inferred from [`source_server_migration_conflict_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerMigrationConflict {
    /// The kind.
    pub kind: SourceServerMigrationConflictKind,
    /// The key.
    pub key: String,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// The relative path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    /// The source key.
    pub source_key: String,
    /// The canonical key.
    pub canonical_key: String,
    /// Why.
    pub reason: String,
}

/// One row of a migration report.
pub fn source_server_migration_report_row_schema() -> Schema {
    object([
        ("migrationId", non_empty_string_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("canonicalKey", non_empty_string_schema()),
        ("variantKeys", array(non_empty_string_schema())),
        (
            "status",
            enum_(&[
                "running",
                "completed",
                "failed",
                "abandoned",
                "abandoned-diverged",
            ]),
        ),
        ("phase", non_empty_string_schema().optional()),
        ("errorCode", non_empty_string_schema().optional()),
        ("taskBackupPath", non_empty_string_schema().optional()),
        ("sessionBackupPath", non_empty_string_schema().optional()),
        ("updatedAt", timestamp_schema()),
        ("abandonedAt", timestamp_schema().optional()),
        ("abandonedTrigger", non_empty_string_schema().optional()),
        (
            "conflicts",
            array(source_server_migration_conflict_schema()),
        ),
    ])
    .strict()
}

/// The status of a migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceServerMigrationStatus {
    /// `"running"`
    Running,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"abandoned"`
    Abandoned,
    /// `"abandoned-diverged"`
    AbandonedDiverged,
}

/// The type inferred from [`source_server_migration_report_row_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerMigrationReportRow {
    /// The migration.
    pub migration_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The canonical key.
    pub canonical_key: String,
    /// The variant keys.
    pub variant_keys: Vec<String>,
    /// The status.
    pub status: SourceServerMigrationStatus,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// The task backup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_backup_path: Option<String>,
    /// The session backup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_backup_path: Option<String>,
    /// When it was updated.
    pub updated_at: u64,
    /// When it was abandoned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abandoned_at: Option<u64>,
    /// What abandoned it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abandoned_trigger: Option<String>,
    /// The conflicts.
    pub conflicts: Vec<SourceServerMigrationConflict>,
}

/// A migration report.
pub fn source_server_migration_report_schema() -> Schema {
    object([("rows", array(source_server_migration_report_row_schema()))]).strict()
}

/// The type inferred from [`source_server_migration_report_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceServerMigrationReport {
    /// The rows.
    pub rows: Vec<SourceServerMigrationReportRow>,
}

/// An action on one migration path.
pub fn source_server_migration_path_action_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string_schema()),
        ("migrationId", non_empty_string_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`source_server_migration_path_action_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerMigrationPathAction {
    /// The workspace path.
    pub workspace_path: String,
    /// The migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_id: Option<String>,
}

/// A request to resolve a workspace.
pub fn source_server_resolve_workspace_request_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string_schema()),
        ("legacyRouteHint", non_empty_string_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`source_server_resolve_workspace_request_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerResolveWorkspaceRequest {
    /// The workspace path.
    pub workspace_path: String,
    /// The legacy route hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_route_hint: Option<String>,
}

/// The result of resolving a workspace.
pub fn source_server_resolve_workspace_result_schema() -> Schema {
    object([
        ("canonicalWorkspaceKey", non_empty_string_schema()),
        ("mergedKeys", array(non_empty_string_schema())),
        ("migrationId", non_empty_string_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`source_server_resolve_workspace_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerResolveWorkspaceResult {
    /// The canonical workspace key.
    pub canonical_workspace_key: String,
    /// The keys merged into it.
    pub merged_keys: Vec<String>,
    /// The migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_id: Option<String>,
}

/// The connection states of a source server.
pub fn source_server_connection_state_schema() -> Schema {
    enum_(&[
        "absent",
        "bootstrapping",
        "needs-install",
        "needs-upgrade",
        "updating",
        "online",
        "retrying",
        "offline",
        "identity-change-pending",
        "failed",
    ])
}

/// The type inferred from [`source_server_connection_state_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceServerConnectionState {
    /// `"absent"`
    Absent,
    /// `"bootstrapping"`
    Bootstrapping,
    /// `"needs-install"`
    NeedsInstall,
    /// `"needs-upgrade"`
    NeedsUpgrade,
    /// `"updating"`
    Updating,
    /// `"online"`
    Online,
    /// `"retrying"`
    Retrying,
    /// `"offline"`
    Offline,
    /// `"identity-change-pending"`
    IdentityChangePending,
    /// `"failed"`
    Failed,
}

/// The activity projection of a remote task owner; the identity isolates, the real path is only
/// for display.
pub fn source_server_running_task_schema() -> Schema {
    object([
        ("sessionId", non_empty_string_schema()),
        ("workspacePath", non_empty_string_schema()),
        ("workspaceIdentity", non_empty_string_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`source_server_running_task_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerRunningTask {
    /// The session.
    pub session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// The running tasks of a source server.
pub fn source_server_running_tasks_schema() -> Schema {
    array(source_server_running_task_schema())
}

/// The running tasks read per device before confirming a stop or restart of the remote service
/// (RDLC-01). `available: false` means the device provided no trustworthy list (the remote
/// printed null, the command failed or the output did not match the schema) and must not be read
/// as "no tasks"; only an empty array means no tasks.
pub fn source_server_running_tasks_result_schema() -> Schema {
    discriminated_union(
        "available",
        vec![
            object([
                ("available", literal(true)),
                ("tasks", source_server_running_tasks_schema()),
            ])
            .strict(),
            object([("available", literal(false))]).strict(),
        ],
    )
}

/// The type inferred from [`source_server_running_tasks_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "SourceServerRunningTasksResultWire",
    into = "SourceServerRunningTasksResultWire"
)]
pub enum SourceServerRunningTasksResult {
    /// `{ available: true, tasks }`
    Available {
        /// The running tasks.
        tasks: Vec<SourceServerRunningTask>,
    },
    /// `{ available: false }`
    Unavailable,
}

#[derive(Serialize, Deserialize)]
struct SourceServerRunningTasksResultWire {
    available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tasks: Option<Vec<SourceServerRunningTask>>,
}

impl TryFrom<SourceServerRunningTasksResultWire> for SourceServerRunningTasksResult {
    type Error = String;

    fn try_from(wire: SourceServerRunningTasksResultWire) -> Result<Self, Self::Error> {
        match (wire.available, wire.tasks) {
            (true, Some(tasks)) => Ok(SourceServerRunningTasksResult::Available { tasks }),
            (true, None) => Err("an available running task list needs tasks".to_owned()),
            (false, _) => Ok(SourceServerRunningTasksResult::Unavailable),
        }
    }
}

impl From<SourceServerRunningTasksResult> for SourceServerRunningTasksResultWire {
    fn from(result: SourceServerRunningTasksResult) -> Self {
        match result {
            SourceServerRunningTasksResult::Available { tasks } => {
                SourceServerRunningTasksResultWire {
                    available: true,
                    tasks: Some(tasks),
                }
            }
            SourceServerRunningTasksResult::Unavailable => SourceServerRunningTasksResultWire {
                available: false,
                tasks: None,
            },
        }
    }
}

/// A read-only install preview; sizeBytes is the real size of the package, not the disk use
/// after extraction.
pub fn source_server_install_preview_schema() -> Schema {
    object([
        ("version", non_empty_string_schema()),
        ("installPath", non_empty_string_schema().optional()),
        ("sizeBytes", number().int().positive()),
    ])
    .strict()
}

/// The type inferred from [`source_server_install_preview_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerInstallPreview {
    /// The version.
    pub version: String,
    /// The install path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    /// The package size.
    pub size_bytes: u64,
}

/// The connection state of one profile.
pub fn source_server_connection_state_snapshot_schema() -> Schema {
    object([
        ("profileId", string().uuid()),
        ("sourceServerId", string().uuid().optional()),
        ("state", source_server_connection_state_schema()),
        ("error", string().optional()),
        (
            "updateAvailability",
            enum_(&["none", "available", "required"]).optional(),
        ),
        ("currentVersion", non_empty_string_schema().optional()),
        ("availableVersion", non_empty_string_schema().optional()),
        ("minimumVersion", non_empty_string_schema().optional()),
        ("upgradeTarget", enum_(&["controller", "server"]).optional()),
        // When the remote's current release was installed by an explicit downgrade, the version
        // it replaced; the wizard does not upgrade automatically because of it.
        ("downgradedFrom", non_empty_string_schema().optional()),
        ("errorCode", public_zcode_error_code_schema().optional()),
        ("retryable", boolean().optional()),
        (
            "installPreview",
            source_server_install_preview_schema().optional(),
        ),
        (
            "runningTasks",
            source_server_running_tasks_schema().optional(),
        ),
        ("pendingSourceServerId", string().uuid().optional()),
        ("recoveryAttempt", number().int().positive().optional()),
        ("recoveryLimit", number().int().positive().optional()),
        ("recoveryBudgetExhausted", boolean().optional()),
        ("updatedAt", timestamp_schema()),
    ])
    .strict()
}

/// Whether an update is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerUpdateAvailability {
    /// `"none"`
    None,
    /// `"available"`
    Available,
    /// `"required"`
    Required,
}

/// The type inferred from [`source_server_connection_state_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerConnectionStateSnapshot {
    /// The profile.
    pub profile_id: String,
    /// The source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The state.
    pub state: SourceServerConnectionState,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Whether an update is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_availability: Option<SourceServerUpdateAvailability>,
    /// The current version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    /// The available version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_version: Option<String>,
    /// The minimum version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_version: Option<String>,
    /// What must be upgraded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_target: Option<SourceServerUpgradeTarget>,
    /// The version an explicit downgrade replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downgraded_from: Option<String>,
    /// The public error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<PublicZCodeErrorCode>,
    /// Whether a retry may help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// The install preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_preview: Option<SourceServerInstallPreview>,
    /// The running tasks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_tasks: Option<Vec<SourceServerRunningTask>>,
    /// The source server of a pending identity change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_source_server_id: Option<String>,
    /// The recovery attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_attempt: Option<u64>,
    /// The recovery limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_limit: Option<u64>,
    /// Whether the recovery budget is used up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_budget_exhausted: Option<bool>,
    /// When it was updated.
    pub updated_at: u64,
}

/// A request for the management snapshot.
pub fn source_server_management_snapshot_request_schema() -> Schema {
    object([("refreshMigrationCounts", boolean().optional())]).strict()
}

/// The type inferred from [`source_server_management_snapshot_request_schema`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerManagementSnapshotRequest {
    /// Whether to refresh the migration counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_migration_counts: Option<bool>,
}

/// The management snapshot of all source servers.
pub fn source_server_management_snapshot_schema() -> Schema {
    let count = || number().int().nonnegative();
    object([
        ("generation", count()),
        ("profiles", array(connection_profile_schema())),
        ("servers", array(source_server_record_schema())),
        (
            "workspaceHistory",
            array(source_server_workspace_history_entry_schema()),
        ),
        (
            "states",
            array(source_server_connection_state_snapshot_schema()),
        ),
        ("failedPathCount", count()),
        ("abandonedPathCount", count()),
        (
            "migrationCounts",
            array(discriminated_union(
                "status",
                vec![
                    object([
                        ("sourceServerId", non_empty_string_schema()),
                        ("status", literal("available")),
                        ("failedPathCount", count()),
                        ("abandonedPathCount", count()),
                    ])
                    .strict(),
                    object([
                        ("sourceServerId", non_empty_string_schema()),
                        ("status", literal("requires-connection")),
                    ])
                    .strict(),
                    object([
                        ("sourceServerId", non_empty_string_schema()),
                        ("status", literal("loading")),
                    ])
                    .strict(),
                    object([
                        ("sourceServerId", non_empty_string_schema()),
                        ("status", literal("unavailable")),
                    ])
                    .strict(),
                ],
            )),
        ),
    ])
    .strict()
}

/// The migration counts of one source server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all_fields = "camelCase")]
pub enum SourceServerMigrationCounts {
    /// `status: "available"`
    #[serde(rename = "available")]
    Available {
        /// The source server.
        source_server_id: String,
        /// Failed paths.
        failed_path_count: u64,
        /// Abandoned paths.
        abandoned_path_count: u64,
    },
    /// `status: "requires-connection"`
    #[serde(rename = "requires-connection")]
    RequiresConnection {
        /// The source server.
        source_server_id: String,
    },
    /// `status: "loading"`
    #[serde(rename = "loading")]
    Loading {
        /// The source server.
        source_server_id: String,
    },
    /// `status: "unavailable"`
    #[serde(rename = "unavailable")]
    Unavailable {
        /// The source server.
        source_server_id: String,
    },
}

/// The type inferred from [`source_server_management_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerManagementSnapshot {
    /// The snapshot generation.
    pub generation: u64,
    /// The connection profiles.
    pub profiles: Vec<ConnectionProfile>,
    /// The server records.
    pub servers: Vec<SourceServerRecord>,
    /// The workspace history.
    pub workspace_history: Vec<SourceServerWorkspaceHistoryEntry>,
    /// The connection states.
    pub states: Vec<SourceServerConnectionStateSnapshot>,
    /// Failed migration paths.
    pub failed_path_count: u64,
    /// Abandoned migration paths.
    pub abandoned_path_count: u64,
    /// The migration counts per server.
    pub migration_counts: Vec<SourceServerMigrationCounts>,
}

/// A state change of the management snapshot.
pub fn source_server_management_state_delta_schema() -> Schema {
    object([
        ("generation", number().int().positive()),
        ("state", source_server_connection_state_snapshot_schema()),
    ])
    .strict()
}

/// The type inferred from [`source_server_management_state_delta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceServerManagementStateDelta {
    /// The new generation.
    pub generation: u64,
    /// The changed state.
    pub state: SourceServerConnectionStateSnapshot,
}

/// A directory change of the management snapshot.
pub fn source_server_management_directory_delta_schema() -> Schema {
    object([("generation", number().int().positive())]).strict()
}

/// The type inferred from [`source_server_management_directory_delta_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceServerManagementDirectoryDelta {
    /// The new generation.
    pub generation: u64,
}

/// The optional per-line progress of the server CLI; the final state is still decided by the
/// exit code and the last result line.
pub fn source_server_install_progress_schema() -> Schema {
    object([
        ("type", literal("source-server-install-progress")),
        (
            "phase",
            enum_(&["verify-archive", "extract", "verify", "restart"]),
        ),
    ])
    .strict()
}

/// The phase of an install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceServerInstallPhase {
    /// `"verify-archive"`
    VerifyArchive,
    /// `"extract"`
    Extract,
    /// `"verify"`
    Verify,
    /// `"restart"`
    Restart,
}

/// The type inferred from [`source_server_install_progress_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceServerInstallProgress {
    /// Always `"source-server-install-progress"`.
    #[serde(rename = "type")]
    pub type_: SourceServerInstallProgressType,
    /// The phase.
    pub phase: SourceServerInstallPhase,
}

/// The log of a source server operation.
pub fn source_server_operation_log_schema() -> Schema {
    object([
        ("profileId", string().uuid()),
        (
            "operation",
            enum_(&["connect", "update", "stop", "restart"]),
        ),
        ("phase", non_empty_string_schema()),
        ("level", enum_(&["info", "warn", "error"])),
        ("message", string()),
        ("progress", number().min(0).max(1).optional()),
        ("timestamp", timestamp_schema()),
    ])
    .strict()
}

/// A source server operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerOperation {
    /// `"connect"`
    Connect,
    /// `"update"`
    Update,
    /// `"stop"`
    Stop,
    /// `"restart"`
    Restart,
}

/// A log level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerLogLevel {
    /// `"info"`
    Info,
    /// `"warn"`
    Warn,
    /// `"error"`
    Error,
}

/// The type inferred from [`source_server_operation_log_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceServerOperationLog {
    /// The profile.
    #[serde(rename = "profileId")]
    pub profile_id: String,
    /// The operation.
    pub operation: SourceServerOperation,
    /// The phase.
    pub phase: String,
    /// The level.
    pub level: SourceServerLogLevel,
    /// The message.
    pub message: String,
    /// The progress in [0, 1].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    /// When it happened.
    pub timestamp: u64,
}

/// The declared workspace of a server on the wire (`z.infer<typeof
/// serverRemoteWorkspaceInfoSchema>`).
pub type SourceServerDeclaredWorkspaceWire = ServerRemoteWorkspaceInfo;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::super::remote_target::{
        DockerConnectOptions, SSHConnectOptions, WSLConnectOptions,
    };
    use super::*;

    const PROFILE: &str = "e0b15fc2-3a50-4d73-854d-61fa148cbfd0";

    #[test]
    fn update_targets_normalise_and_compare() {
        let ssh = RemoteTarget::Ssh(SSHConnectOptions {
            host: "Example.COM".to_owned(),
            username: "root".to_owned(),
            ssh_config_alias: Some("  ".to_owned()),
            password: Some("secret".to_owned()),
            ..SSHConnectOptions::default()
        });
        let target = get_source_server_update_target(&ssh).expect("valid target");
        assert_eq!(
            zc_json::stringify::stringify(&target).expect("serializes"),
            r#"{"kind":"ssh","host":"example.com","port":22,"username":"root"}"#
        );
        let same = RemoteTarget::Ssh(SSHConnectOptions {
            host: "example.com".to_owned(),
            port: Some(22),
            username: "root".to_owned(),
            ..SSHConnectOptions::default()
        });
        assert!(is_same_source_server_update_target(&ssh, &same).expect("comparable"));
        let wsl = RemoteTarget::Wsl(WSLConnectOptions {
            distro: Some("Ubuntu".to_owned()),
            user: None,
        });
        assert!(!is_same_source_server_update_target(&wsl, &wsl).expect("comparable"));
        let docker = RemoteTarget::Docker(DockerConnectOptions {
            container: "c".to_owned(),
        });
        assert!(!is_same_source_server_update_target(&docker, &ssh).expect("comparable"));
        assert!(get_source_server_update_target(&wsl).is_err());
    }

    #[test]
    fn profiles_and_snapshots_round_trip() {
        let value = json!({
            "generation": 1,
            "profiles": [{
                "profileId": PROFILE, "createdAt": 1, "transport": "wsl",
                "target": {"kind": "wsl", "distro": "Ubuntu", "user": " dev "}
            }],
            "servers": [{"sourceServerId": PROFILE, "displayName": "S"}],
            "workspaceHistory": [],
            "states": [{"profileId": PROFILE, "state": "needs-upgrade",
                        "errorCode": "remote-host-key-changed", "updatedAt": 3}],
            "failedPathCount": 0,
            "abandonedPathCount": 0,
            "migrationCounts": [
                {"sourceServerId": "s", "status": "available", "failedPathCount": 1,
                 "abandonedPathCount": 0},
                {"sourceServerId": "s", "status": "loading"}
            ]
        });
        let parsed = source_server_management_snapshot_schema()
            .parse(&value)
            .expect("valid snapshot");
        assert_eq!(parsed["profiles"][0]["lifecycleState"], json!("active"));
        assert_eq!(parsed["profiles"][0]["target"]["user"], json!("dev"));
        assert_eq!(parsed["servers"][0]["declaredWorkspaces"], json!([]));
        let typed: SourceServerManagementSnapshot =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let mut bad = value;
        bad["profiles"][0]["target"]["kind"] = json!("ssh");
        assert!(
            !source_server_management_snapshot_schema()
                .safe_parse(&bad)
                .success
        );
    }

    #[test]
    fn running_tasks_result_and_ssh_targets() {
        for value in [
            json!({"available": true, "tasks": [{"sessionId": "s", "workspacePath": "/w"}]}),
            json!({"available": false}),
        ] {
            let parsed = source_server_running_tasks_result_schema()
                .parse(&value)
                .expect("valid");
            let typed: SourceServerRunningTasksResult =
                zc_schema::typed::from_value(parsed.clone()).expect("typed");
            assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        }
        let ssh = json!({"kind": "ssh", "host": "h", "username": "u", "port": 2222,
                         "assetInstallMode": "remote-download",
                         "resourcePackages": {"selectedPackageIds": ["glm"]}});
        let parsed = source_server_profile_target_schema()
            .parse(&ssh)
            .expect("valid");
        let typed: SourceServerProfileTarget =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert!(matches!(typed, SourceServerProfileTarget::Ssh(_)));
        let mut unknown_package = ssh;
        unknown_package["resourcePackages"]["selectedPackageIds"] = json!(["python"]);
        assert!(
            !source_server_profile_target_schema()
                .safe_parse(&unknown_package)
                .success
        );
    }
}
