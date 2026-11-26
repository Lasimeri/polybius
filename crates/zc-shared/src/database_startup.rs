//! Port of `packages/shared/src/database-startup.ts`: the database startup protocol (error
//! codes, migration facts, the startup state snapshot and its control messages).
//!
//! Differences from the TypeScript:
//! - An `unknown` error is a JSON value (the error object with `code`, `errcode`, `kind`,
//!   `migrationId` and a nested `cause`); JSON cannot be cyclic, the walk keeps the 12-step bound.
//! - `Pick<DatabaseStartupState, "phase" | "failedPhase" | "errorCode">` is
//!   [`DatabaseStartupRetryInput`].

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_regex::JsRegex;
use zc_schema::schema::{
    array, boolean, discriminated_union, enum_, literal, number, object, string,
};
use zc_schema::{IssueSpec, Schema};

use crate::zcode_task_types_core::{js_number, js_number_opt};

const DATABASE_STARTUP_ERROR_CODES: [&str; 12] = [
    "storage_full",
    "permission_denied",
    "io_error",
    "out_of_memory",
    "corrupt",
    "open_failed",
    "lock_timeout",
    "checksum_mismatch",
    "sql_failed",
    "startup_status_timeout",
    "transport_closed",
    "unsupported_runtime",
];

/// The schema of [`DatabaseStartupErrorCode`].
pub fn database_startup_error_code_schema() -> Schema {
    enum_(&DATABASE_STARTUP_ERROR_CODES)
}

/// Why the database startup failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseStartupErrorCode {
    /// `"storage_full"`
    StorageFull,
    /// `"permission_denied"`
    PermissionDenied,
    /// `"io_error"`
    IoError,
    /// `"out_of_memory"`
    OutOfMemory,
    /// `"corrupt"`
    Corrupt,
    /// `"open_failed"`
    OpenFailed,
    /// `"lock_timeout"`
    LockTimeout,
    /// `"checksum_mismatch"`
    ChecksumMismatch,
    /// `"sql_failed"`
    SqlFailed,
    /// `"startup_status_timeout"`
    StartupStatusTimeout,
    /// `"transport_closed"`
    TransportClosed,
    /// `"unsupported_runtime"`
    UnsupportedRuntime,
}

impl DatabaseStartupErrorCode {
    /// The code as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            DatabaseStartupErrorCode::StorageFull => "storage_full",
            DatabaseStartupErrorCode::PermissionDenied => "permission_denied",
            DatabaseStartupErrorCode::IoError => "io_error",
            DatabaseStartupErrorCode::OutOfMemory => "out_of_memory",
            DatabaseStartupErrorCode::Corrupt => "corrupt",
            DatabaseStartupErrorCode::OpenFailed => "open_failed",
            DatabaseStartupErrorCode::LockTimeout => "lock_timeout",
            DatabaseStartupErrorCode::ChecksumMismatch => "checksum_mismatch",
            DatabaseStartupErrorCode::SqlFailed => "sql_failed",
            DatabaseStartupErrorCode::StartupStatusTimeout => "startup_status_timeout",
            DatabaseStartupErrorCode::TransportClosed => "transport_closed",
            DatabaseStartupErrorCode::UnsupportedRuntime => "unsupported_runtime",
        }
    }

    /// The code named `text`, if it is one.
    pub fn parse(text: &str) -> Option<DatabaseStartupErrorCode> {
        serde_json::from_value(Value::String(text.to_owned())).ok()
    }
}

/// `value & 0xff` with JavaScript `ToInt32` of a number.
fn js_low_byte(value: f64) -> Option<i64> {
    if !value.is_finite() {
        return Some(0);
    }
    let truncated = value.trunc().rem_euclid(4_294_967_296.0);
    // In 0..2^32 after rem_euclid: exact in i64.
    Some((truncated as i64) & 0xff)
}

/// The original structured cause is more accurate than the generic outer wrapper; disk-full or
/// OOM are never inferred from message text.
pub fn classify_database_startup_error(error: &Value) -> DatabaseStartupErrorCode {
    let mut fallback = DatabaseStartupErrorCode::SqlFailed;
    let mut current = error;
    let mut steps = 0;
    while let Some(value) = current.as_object() {
        if steps >= 12 {
            break;
        }
        steps += 1;
        let code = value.get("code").and_then(Value::as_str);
        let primary = value
            .get("errcode")
            .and_then(Value::as_f64)
            .and_then(js_low_byte);
        if primary == Some(13) || code == Some("ENOSPC") || code == Some("EDQUOT") {
            return DatabaseStartupErrorCode::StorageFull;
        }
        if matches!(primary, Some(3 | 8)) || code == Some("EACCES") || code == Some("EPERM") {
            return DatabaseStartupErrorCode::PermissionDenied;
        }
        if primary == Some(10) || code == Some("EIO") {
            return DatabaseStartupErrorCode::IoError;
        }
        if primary == Some(7) || code == Some("ENOMEM") || code == Some("ERR_WORKER_OUT_OF_MEMORY")
        {
            return DatabaseStartupErrorCode::OutOfMemory;
        }
        if matches!(primary, Some(11 | 26)) {
            return DatabaseStartupErrorCode::Corrupt;
        }
        if primary == Some(14) {
            fallback = DatabaseStartupErrorCode::OpenFailed;
        }
        if primary == Some(5) {
            fallback = DatabaseStartupErrorCode::LockTimeout;
        }
        if let Some(kind) = value
            .get("kind")
            .and_then(Value::as_str)
            .and_then(DatabaseStartupErrorCode::parse)
            && kind != DatabaseStartupErrorCode::SqlFailed
        {
            fallback = kind;
        }
        match value.get("cause") {
            Some(cause) => current = cause,
            None => break,
        }
    }
    fallback
}

/// The error details that may cross processes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseStartupErrorDetails {
    /// The SQLite extended error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite_code: Option<i64>,
    /// The system error code (`ENOSPC`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_code: Option<String>,
    /// The frozen migration id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_id: Option<String>,
}

static SYSTEM_CODE_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[A-Z_0-9]{1,64}$", "").expect("the system code pattern is valid")
});
static MIGRATION_ID_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[a-zA-Z_0-9-]{1,128}$", "").expect("the migration id pattern is valid")
});

/// Only error codes and frozen migration ids cross processes; never SQL, file contents or
/// credentials.
pub fn database_startup_error_details(error: &Value) -> DatabaseStartupErrorDetails {
    let mut result = DatabaseStartupErrorDetails::default();
    let mut current = error;
    let mut steps = 0;
    while let Some(value) = current.as_object() {
        if steps >= 12 {
            break;
        }
        steps += 1;
        if let Some(errcode) = value.get("errcode").and_then(Value::as_f64)
            && zc_json::number::is_safe_integer(errcode)
        {
            // A safe integer: exact in i64.
            result.sqlite_code = Some(errcode as i64);
        }
        if let Some(code) = value.get("code").and_then(Value::as_str)
            && SYSTEM_CODE_PATTERN.is_match(code)
        {
            result.system_code = Some(code.to_owned());
        }
        if let Some(migration_id) = value.get("migrationId").and_then(Value::as_str)
            && MIGRATION_ID_PATTERN.is_match(migration_id)
        {
            result.migration_id = Some(migration_id.to_owned());
        }
        match value.get("cause") {
            Some(cause) => current = cause,
            None => break,
        }
    }
    result
}

/// The schema of [`DatabaseStartupErrorDetails`].
pub fn database_startup_error_details_schema() -> Schema {
    object([
        ("sqliteCode", number().int().optional()),
        ("systemCode", string().max(64).optional()),
        ("migrationId", string().max(128).optional()),
    ])
}

/// The disk observation of one storage scope during startup.
pub fn startup_disk_summary_schema() -> Schema {
    object([
        ("scopeId", string().max(128)),
        (
            "observedAvailableDropPeakBytes",
            number().finite().nonnegative().nullable(),
        ),
        (
            "minAvailableBytes",
            number().finite().nonnegative().nullable(),
        ),
        ("quality", enum_(&["complete", "partial", "unknown"])),
        ("sampledAt", number().finite().nonnegative().nullable()),
    ])
    .strict()
}

/// How complete a disk observation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupDiskSummaryQuality {
    /// `"complete"`
    Complete,
    /// `"partial"`
    Partial,
    /// `"unknown"`
    Unknown,
}

/// The type of [`startup_disk_summary_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartupDiskSummary {
    /// The storage scope.
    pub scope_id: String,
    /// The largest observed drop of available bytes.
    #[serde(with = "js_number_opt")]
    pub observed_available_drop_peak_bytes: Option<f64>,
    /// The lowest available bytes.
    #[serde(with = "js_number_opt")]
    pub min_available_bytes: Option<f64>,
    /// How complete the observation is.
    pub quality: StartupDiskSummaryQuality,
    /// When it was sampled.
    #[serde(with = "js_number_opt")]
    pub sampled_at: Option<f64>,
}

/// The startup phases.
pub fn database_startup_phase_schema() -> Schema {
    enum_(&[
        "starting",
        "preparing_host_storage",
        "preparing_session_storage",
        "starting_services",
        "ready",
        "failed",
    ])
}

/// A startup phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseStartupPhase {
    /// `"starting"`
    Starting,
    /// `"preparing_host_storage"`
    PreparingHostStorage,
    /// `"preparing_session_storage"`
    PreparingSessionStorage,
    /// `"starting_services"`
    StartingServices,
    /// `"ready"`
    Ready,
    /// `"failed"`
    Failed,
}

/// A migration id.
pub fn database_migration_id_schema() -> Schema {
    string().regex(MIGRATION_ID_PATTERN.clone())
}

/// The kind of need is kept apart from what really ran and committed; a pre-check finding a
/// need does not mean this executor ran SQL.
pub fn database_migration_facts_schema() -> Schema {
    object([
        ("kind", enum_(&["none", "initialize", "upgrade"])),
        ("executedCount", number().int().nonnegative()),
        ("committedCount", number().int().nonnegative()),
        // null means the journal inside the lock is empty; absent means no trusted starting
        // point yet.
        (
            "lastAppliedMigrationId",
            database_migration_id_schema().nullable().optional(),
        ),
    ])
    .strict()
    .super_refine(|facts, context| {
        let executed = facts
            .get("executedCount")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let committed = facts
            .get("committedCount")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let none = facts.get("kind").and_then(Value::as_str) == Some("none");
        if committed > executed || (none && executed != 0.0) {
            context.add_issue(IssueSpec::custom("Invalid migration execution facts"));
        }
    })
}

/// What a migration step needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseMigrationKind {
    /// `"none"`
    None,
    /// `"initialize"`
    Initialize,
    /// `"upgrade"`
    Upgrade,
}

/// The type of [`database_migration_facts_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DatabaseMigrationFacts {
    /// What was needed.
    pub kind: DatabaseMigrationKind,
    /// How many migrations ran.
    pub executed_count: u64,
    /// How many were committed.
    pub committed_count: u64,
    /// The last applied migration: `null` for an empty journal, absent before a trusted start.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub last_applied_migration_id: Maybe<String>,
}

/// The phase of the database work inside a startup phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseStartupDatabasePhase {
    /// `"checking"`
    Checking,
    /// `"waiting_for_lock"`
    WaitingForLock,
    /// `"migrating"`
    Migrating,
    /// `"committing"`
    Committing,
    /// `"maintaining"`
    Maintaining,
    /// `"ready"`
    Ready,
}

/// The kind of a database with a migration baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DatabaseKind {
    /// `"tasks-index"`
    TasksIndex,
    /// `"session"`
    Session,
}

/// The migration baseline of one database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DatabaseMigrationBaseline {
    /// The database.
    pub database_id: String,
    /// Its kind.
    pub database_kind: DatabaseKind,
    /// Its last applied migration.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub last_applied_migration_id: Maybe<String>,
}

/// The schema of [`DatabaseStartupState`].
pub fn database_startup_state_schema() -> Schema {
    let details = database_startup_error_details_schema();
    let mut fields: Vec<(String, Schema)> = vec![
        ("schemaVersion".to_owned(), literal(1)),
        ("startupId".to_owned(), string().min(1).max(128)),
        ("attemptId".to_owned(), string().min(1).max(128)),
        ("sequence".to_owned(), number().int().nonnegative()),
        ("startedAt".to_owned(), number().finite().nonnegative()),
        ("updatedAt".to_owned(), number().finite().nonnegative()),
        ("phase".to_owned(), database_startup_phase_schema()),
        (
            "databasePhase".to_owned(),
            enum_(&[
                "checking",
                "waiting_for_lock",
                "migrating",
                "committing",
                "maintaining",
                "ready",
            ])
            .optional(),
        ),
        (
            "migration".to_owned(),
            database_migration_facts_schema().optional(),
        ),
        (
            "currentMigration".to_owned(),
            database_migration_facts_schema().optional(),
        ),
        (
            "migrationBaselines".to_owned(),
            array(
                object([
                    ("databaseId", string().min(1).max(128)),
                    ("databaseKind", enum_(&["tasks-index", "session"])),
                    (
                        "lastAppliedMigrationId",
                        database_migration_id_schema().nullable().optional(),
                    ),
                ])
                .strict(),
            )
            .optional(),
        ),
        ("finalDatabase".to_owned(), boolean().optional()),
        (
            "failedPhase".to_owned(),
            database_startup_phase_schema().optional(),
        ),
        (
            "errorCode".to_owned(),
            database_startup_error_code_schema().optional(),
        ),
    ];
    fields.extend(details.shape().unwrap_or(&[]).iter().cloned());
    fields.push((
        "disk".to_owned(),
        array(startup_disk_summary_schema()).max(8),
    ));
    object(fields).strict()
}

/// The database startup snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DatabaseStartupState {
    /// Always `1`.
    pub schema_version: u64,
    /// The startup id.
    pub startup_id: String,
    /// The attempt id.
    pub attempt_id: String,
    /// The snapshot sequence.
    pub sequence: u64,
    /// When the startup began.
    #[serde(with = "js_number")]
    pub started_at: f64,
    /// When the snapshot was updated.
    #[serde(with = "js_number")]
    pub updated_at: f64,
    /// The phase.
    pub phase: DatabaseStartupPhase,
    /// The database phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_phase: Option<DatabaseStartupDatabasePhase>,
    /// The migration facts of the startup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<DatabaseMigrationFacts>,
    /// The migration facts of the current database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_migration: Option<DatabaseMigrationFacts>,
    /// The migration baselines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_baselines: Option<Vec<DatabaseMigrationBaseline>>,
    /// Whether this is the final database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_database: Option<bool>,
    /// The phase that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_phase: Option<DatabaseStartupPhase>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<DatabaseStartupErrorCode>,
    /// The SQLite error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite_code: Option<i64>,
    /// The system error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_code: Option<String>,
    /// The migration id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_id: Option<String>,
    /// The disk observations.
    pub disk: Vec<StartupDiskSummary>,
}

/// The local port and the startup snapshot must come from the same host; this id carries no
/// workspace or task identity.
pub fn database_startup_port_payload_schema() -> Schema {
    object([("databaseStartupId", string().min(1).max(128))]).strict()
}

/// The control messages of the startup window.
pub fn database_startup_control_schema() -> Schema {
    discriminated_union(
        "action",
        vec![
            object([("action", literal("snapshot"))]).strict(),
            object([("action", literal("exit"))]).strict(),
            object([
                ("action", literal("retry")),
                ("attemptId", string().min(1).max(128)),
            ])
            .strict(),
        ],
    )
}

/// The type of [`database_startup_control_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum DatabaseStartupControl {
    /// `{ action: "snapshot" }`
    Snapshot,
    /// `{ action: "exit" }`
    Exit,
    /// `{ action: "retry", attemptId }`
    Retry {
        /// The attempt to retry.
        #[serde(rename = "attemptId")]
        attempt_id: String,
    },
}

/// The fields [`can_retry_database_startup`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabaseStartupRetryInput {
    /// The phase.
    pub phase: DatabaseStartupPhase,
    /// The phase that failed.
    pub failed_phase: Option<DatabaseStartupPhase>,
    /// The error code.
    pub error_code: Option<DatabaseStartupErrorCode>,
}

impl From<&DatabaseStartupState> for DatabaseStartupRetryInput {
    fn from(state: &DatabaseStartupState) -> Self {
        DatabaseStartupRetryInput {
            phase: state.phase,
            failed_phase: state.failed_phase,
            error_code: state.error_code,
        }
    }
}

/// A migration can be retried by hand; once services are partly assembled, or after
/// corruption / a lost connection, exiting and reopening recovers, avoiding repeated startup
/// side effects.
pub fn can_retry_database_startup(state: DatabaseStartupRetryInput) -> bool {
    state.phase == DatabaseStartupPhase::Failed
        && state.failed_phase != Some(DatabaseStartupPhase::StartingServices)
        && !matches!(
            state
                .error_code
                .unwrap_or(DatabaseStartupErrorCode::SqlFailed),
            DatabaseStartupErrorCode::Corrupt
                | DatabaseStartupErrorCode::ChecksumMismatch
                | DatabaseStartupErrorCode::TransportClosed
                | DatabaseStartupErrorCode::StartupStatusTimeout
                | DatabaseStartupErrorCode::UnsupportedRuntime
        )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn classifies_structured_causes() {
        let cases = [
            (
                json!({"errcode": 13}),
                DatabaseStartupErrorCode::StorageFull,
            ),
            (json!({"errcode": 3338}), DatabaseStartupErrorCode::IoError),
            (
                json!({"code": "EPERM"}),
                DatabaseStartupErrorCode::PermissionDenied,
            ),
            (json!({"errcode": 266}), DatabaseStartupErrorCode::IoError),
            (json!({"errcode": 11}), DatabaseStartupErrorCode::Corrupt),
            (json!({"errcode": 5}), DatabaseStartupErrorCode::LockTimeout),
            (
                json!({"message": "wrap", "cause": {"errcode": 14, "cause": {"code": "ENOMEM"}}}),
                DatabaseStartupErrorCode::OutOfMemory,
            ),
            (
                json!({"kind": "checksum_mismatch"}),
                DatabaseStartupErrorCode::ChecksumMismatch,
            ),
            (
                json!({"kind": "sql_failed", "errcode": 14}),
                DatabaseStartupErrorCode::OpenFailed,
            ),
            (json!("disk full"), DatabaseStartupErrorCode::SqlFailed),
        ];
        for (error, expected) in cases {
            assert_eq!(classify_database_startup_error(&error), expected, "{error}");
        }
    }

    #[test]
    fn details_keep_only_safe_values() {
        let error = json!({"errcode": 2067, "code": "SQLITE_CONSTRAINT", "cause": {
            "migrationId": "0024_session", "code": "bad code with spaces"}});
        assert_eq!(
            database_startup_error_details(&error),
            DatabaseStartupErrorDetails {
                sqlite_code: Some(2067),
                system_code: Some("SQLITE_CONSTRAINT".to_owned()),
                migration_id: Some("0024_session".to_owned()),
            }
        );
    }

    #[test]
    fn migration_facts_are_consistent() {
        let schema = database_migration_facts_schema();
        assert!(
            schema
                .safe_parse(
                    &json!({"kind": "upgrade", "executedCount": 2, "committedCount": 2,
                "lastAppliedMigrationId": null})
                )
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"kind": "upgrade", "executedCount": 1, "committedCount": 2}))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"kind": "none", "executedCount": 1, "committedCount": 0}))
                .success
        );
    }

    #[test]
    fn state_round_trips_and_retry_rules() {
        let value = json!({
            "schemaVersion": 1, "startupId": "s", "attemptId": "a", "sequence": 3,
            "startedAt": 1.5, "updatedAt": 2, "phase": "failed",
            "failedPhase": "preparing_session_storage", "errorCode": "lock_timeout",
            "sqliteCode": 5, "disk": [{"scopeId": "home", "observedAvailableDropPeakBytes": null,
                "minAvailableBytes": 1024, "quality": "partial", "sampledAt": null}]
        });
        let parsed = database_startup_state_schema()
            .parse(&value)
            .expect("accepted");
        let typed: DatabaseStartupState = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
        assert!(can_retry_database_startup((&typed).into()));
        let mut corrupt = DatabaseStartupRetryInput::from(&typed);
        corrupt.error_code = Some(DatabaseStartupErrorCode::Corrupt);
        assert!(!can_retry_database_startup(corrupt));
        let control: DatabaseStartupControl =
            serde_json::from_value(json!({"action": "retry", "attemptId": "a2"})).expect("typed");
        assert_eq!(
            control,
            DatabaseStartupControl::Retry {
                attempt_id: "a2".to_owned()
            }
        );
        assert!(
            database_startup_control_schema()
                .safe_parse(&json!({"action": "exit"}))
                .success
        );
    }
}
