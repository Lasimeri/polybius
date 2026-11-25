//! Port of `packages/shared/src/source-server/errorCodes.ts`: the public error codes of remote
//! connections and the source server.
//!
//! The code constants stay `&str` (other files compare and send them as text); the union of
//! [`PUBLIC_ZCODE_ERROR_CODES`] is the enum [`PublicZCodeErrorCode`].

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, enum_};

/// The remote host needs the source server installed.
pub const SOURCE_SERVER_INSTALL_REQUIRED_ERROR_CODE: &str = "source-server-install-required";
/// The remote source server must be upgraded.
pub const SOURCE_SERVER_UPGRADE_REQUIRED_ERROR_CODE: &str = "source-server-upgrade-required";
/// An update would interrupt running tasks.
pub const SOURCE_SERVER_UPDATE_RUNNING_TASKS_ERROR_CODE: &str =
    "source-server-update-running-tasks";
/// A downgrade was not confirmed.
pub const SOURCE_SERVER_DOWNGRADE_UNCONFIRMED_ERROR_CODE: &str =
    "source-server-downgrade-unconfirmed";
/// The task identity of the workspace conflicts.
pub const WORKSPACE_TASK_IDENTITY_CONFLICT_ERROR_CODE: &str = "workspace-task-identity-conflict";
/// A workspace configuration file conflicts.
pub const WORKSPACE_CONFIG_FILE_CONFLICT_ERROR_CODE: &str = "workspace-config-file-conflict";
/// The workspace migration plan diverged.
pub const WORKSPACE_MIGRATION_PLAN_DIVERGED_ERROR_CODE: &str = "workspace-migration-plan-diverged";
/// The session generation of the workspace changed.
pub const WORKSPACE_SESSION_GENERATION_CHANGED_ERROR_CODE: &str =
    "workspace-session-generation-changed";
/// The remote bind was canceled.
pub const REMOTE_BIND_CANCELED_ERROR_CODE: &str = "remote-bind-canceled";
/// The bind session of the remote workspace is missing.
pub const REMOTE_WORKSPACE_BIND_SESSION_MISSING_ERROR_CODE: &str =
    "remote-workspace-bind-session-missing";
/// The remote workspace directory is unavailable.
pub const REMOTE_WORKSPACE_DIRECTORY_UNAVAILABLE_ERROR_CODE: &str =
    "remote-workspace-directory-unavailable";
/// Reading the project directory on the remote did not return before the deadline; the
/// directory is not necessarily unavailable, and a retry may work.
pub const REMOTE_WORKSPACE_DIRECTORY_UNRESPONSIVE_ERROR_CODE: &str =
    "remote-workspace-directory-unresponsive";
/// The deadline of opening a remote project directory (reading the directory and registering
/// its identity); on timeout the error is
/// [`REMOTE_WORKSPACE_DIRECTORY_UNRESPONSIVE_ERROR_CODE`]. The bind fallback of main must fire
/// later than this.
pub const REMOTE_WORKSPACE_PREPARATION_TIMEOUT_MS: i64 = 30_000;
/// The recovery budget of the remote connection is used up.
pub const REMOTE_RECOVERY_BUDGET_EXHAUSTED_ERROR_CODE: &str = "remote-recovery-budget-exhausted";
/// A change of the source server identity is pending.
pub const SOURCE_SERVER_IDENTITY_CHANGE_PENDING_ERROR_CODE: &str =
    "source-server-identity-change-pending";
/// The remove callback of the source server is missing.
pub const SOURCE_SERVER_REMOVE_CALLBACK_MISSING_ERROR_CODE: &str =
    "source-server-remove-callback-missing";
/// The remove callback of the source server failed.
pub const SOURCE_SERVER_REMOVE_CALLBACK_FAILED_ERROR_CODE: &str =
    "source-server-remove-callback-failed";
/// Persisting the removal of the source server failed.
pub const SOURCE_SERVER_REMOVE_PERSIST_FAILED_ERROR_CODE: &str =
    "source-server-remove-persist-failed";
/// The remote supervisor failed to stop the core and entered stop-failed; it still holds the
/// data-root lock (R2 section 8.1).
pub const SOURCE_SERVER_STOP_FAILED_ERROR_CODE: &str = "source-server-stop-failed";
/// The remote supervisor did not answer within the control timeout; the CLI does not kill it
/// (R2 section 8.1).
pub const SOURCE_SERVER_CONTROL_UNRESPONSIVE_ERROR_CODE: &str =
    "source-server-control-unresponsive";

/// Every public error code, in declaration order.
pub const PUBLIC_ZCODE_ERROR_CODES: [&str; 34] = [
    "remote-authentication-failed",
    // The server asks for interactive verification after the password (such as a one-time
    // code); only password, private key and SSH agent are supported today.
    "remote-authentication-unsupported",
    "remote-host-unreachable",
    "remote-connection-timeout",
    "remote-host-not-found",
    "remote-host-key-changed",
    "remote-download-failed",
    "remote-upload-failed",
    "remote-preflight-failed",
    "remote-install-failed",
    "remote-space-insufficient",
    "remote-permission-denied",
    // The remote system or architecture is unsupported (native Windows hosts, neither x64 nor
    // arm64); neither a retry nor switching to a direct download helps.
    "remote-platform-unsupported",
    "remote-connection-canceled",
    "remote-connection-unknown",
    SOURCE_SERVER_INSTALL_REQUIRED_ERROR_CODE,
    SOURCE_SERVER_UPGRADE_REQUIRED_ERROR_CODE,
    SOURCE_SERVER_UPDATE_RUNNING_TASKS_ERROR_CODE,
    SOURCE_SERVER_DOWNGRADE_UNCONFIRMED_ERROR_CODE,
    WORKSPACE_TASK_IDENTITY_CONFLICT_ERROR_CODE,
    WORKSPACE_CONFIG_FILE_CONFLICT_ERROR_CODE,
    WORKSPACE_MIGRATION_PLAN_DIVERGED_ERROR_CODE,
    WORKSPACE_SESSION_GENERATION_CHANGED_ERROR_CODE,
    REMOTE_BIND_CANCELED_ERROR_CODE,
    REMOTE_WORKSPACE_BIND_SESSION_MISSING_ERROR_CODE,
    REMOTE_WORKSPACE_DIRECTORY_UNAVAILABLE_ERROR_CODE,
    REMOTE_WORKSPACE_DIRECTORY_UNRESPONSIVE_ERROR_CODE,
    REMOTE_RECOVERY_BUDGET_EXHAUSTED_ERROR_CODE,
    SOURCE_SERVER_IDENTITY_CHANGE_PENDING_ERROR_CODE,
    SOURCE_SERVER_REMOVE_CALLBACK_MISSING_ERROR_CODE,
    SOURCE_SERVER_REMOVE_CALLBACK_FAILED_ERROR_CODE,
    SOURCE_SERVER_REMOVE_PERSIST_FAILED_ERROR_CODE,
    SOURCE_SERVER_STOP_FAILED_ERROR_CODE,
    SOURCE_SERVER_CONTROL_UNRESPONSIVE_ERROR_CODE,
];

/// One of [`PUBLIC_ZCODE_ERROR_CODES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PublicZCodeErrorCode {
    /// `"remote-authentication-failed"`
    RemoteAuthenticationFailed,
    /// `"remote-authentication-unsupported"`
    RemoteAuthenticationUnsupported,
    /// `"remote-host-unreachable"`
    RemoteHostUnreachable,
    /// `"remote-connection-timeout"`
    RemoteConnectionTimeout,
    /// `"remote-host-not-found"`
    RemoteHostNotFound,
    /// `"remote-host-key-changed"`
    RemoteHostKeyChanged,
    /// `"remote-download-failed"`
    RemoteDownloadFailed,
    /// `"remote-upload-failed"`
    RemoteUploadFailed,
    /// `"remote-preflight-failed"`
    RemotePreflightFailed,
    /// `"remote-install-failed"`
    RemoteInstallFailed,
    /// `"remote-space-insufficient"`
    RemoteSpaceInsufficient,
    /// `"remote-permission-denied"`
    RemotePermissionDenied,
    /// `"remote-platform-unsupported"`
    RemotePlatformUnsupported,
    /// `"remote-connection-canceled"`
    RemoteConnectionCanceled,
    /// `"remote-connection-unknown"`
    RemoteConnectionUnknown,
    /// `"source-server-install-required"`
    SourceServerInstallRequired,
    /// `"source-server-upgrade-required"`
    SourceServerUpgradeRequired,
    /// `"source-server-update-running-tasks"`
    SourceServerUpdateRunningTasks,
    /// `"source-server-downgrade-unconfirmed"`
    SourceServerDowngradeUnconfirmed,
    /// `"workspace-task-identity-conflict"`
    WorkspaceTaskIdentityConflict,
    /// `"workspace-config-file-conflict"`
    WorkspaceConfigFileConflict,
    /// `"workspace-migration-plan-diverged"`
    WorkspaceMigrationPlanDiverged,
    /// `"workspace-session-generation-changed"`
    WorkspaceSessionGenerationChanged,
    /// `"remote-bind-canceled"`
    RemoteBindCanceled,
    /// `"remote-workspace-bind-session-missing"`
    RemoteWorkspaceBindSessionMissing,
    /// `"remote-workspace-directory-unavailable"`
    RemoteWorkspaceDirectoryUnavailable,
    /// `"remote-workspace-directory-unresponsive"`
    RemoteWorkspaceDirectoryUnresponsive,
    /// `"remote-recovery-budget-exhausted"`
    RemoteRecoveryBudgetExhausted,
    /// `"source-server-identity-change-pending"`
    SourceServerIdentityChangePending,
    /// `"source-server-remove-callback-missing"`
    SourceServerRemoveCallbackMissing,
    /// `"source-server-remove-callback-failed"`
    SourceServerRemoveCallbackFailed,
    /// `"source-server-remove-persist-failed"`
    SourceServerRemovePersistFailed,
    /// `"source-server-stop-failed"`
    SourceServerStopFailed,
    /// `"source-server-control-unresponsive"`
    SourceServerControlUnresponsive,
}

/// The schema of a public error code.
pub fn public_zcode_error_code_schema() -> Schema {
    enum_(&PUBLIC_ZCODE_ERROR_CODES)
}

/// Whether `value` is a string naming a public error code.
pub fn is_public_zcode_error_code(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|code| PUBLIC_ZCODE_ERROR_CODES.contains(&code))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_code_parses_and_deserializes() {
        for code in PUBLIC_ZCODE_ERROR_CODES {
            let parsed = public_zcode_error_code_schema()
                .parse(&json!(code))
                .expect("listed code");
            let typed: PublicZCodeErrorCode =
                zc_schema::typed::from_value(parsed.clone()).expect("enum covers the code");
            assert_eq!(serde_json::to_value(typed).expect("serializes"), parsed);
            assert!(is_public_zcode_error_code(&parsed));
        }
        assert!(!is_public_zcode_error_code(&json!("internal-error")));
        assert!(!is_public_zcode_error_code(&json!(1)));
        assert!(
            !public_zcode_error_code_schema()
                .safe_parse(&json!("nope"))
                .success
        );
    }
}
