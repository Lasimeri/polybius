//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/errors.ts`: the startup
//! error of the SQLite session store, plus the error enum of the whole storage port.
//!
//! Differences from the TypeScript:
//! - The TypeScript storage code throws three kinds of values: `SqliteSessionMigrationError`
//!   (this file), the errors of `node:sqlite` (`code: "ERR_SQLITE_ERROR"`, `errcode`, `errstr`),
//!   and plain `Error`s with a message. They are the variants of [`StorageError`], the one error
//!   type of the storage modules (docs/PORTING.md section 6). [`SqliteError`] is the
//!   `node:sqlite` error: its message is `sqlite3_errmsg`, `errcode` the extended result code,
//!   `errstr` the text of `sqlite3_errstr`, as `node:sqlite` fills them.
//! - `cause?: unknown` is kept as the JSON form of the causing error (`name`, `message`, `code`,
//!   `errcode`, nested `cause`), the shape `zc_shared::database_startup` classifies.
//! - A failed `JSON.parse` is `StorageError::Error { name: "SyntaxError", .. }` with the serde
//!   message (V8's message text is not reproduced).

use std::fmt;

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_port::PortError;
use zc_dwf::JournalStoreError;
use zc_rt::CancelReason;
use zc_shared::database_startup::DatabaseStartupErrorCode;
use zc_shared::errors::SharedError;

/// `DatabaseStartupErrorCode` under its storage name.
pub type SqliteSessionMigrationErrorKind = DatabaseStartupErrorCode;

/// The options of [`SqliteSessionMigrationError::new`].
#[derive(Debug, Clone, PartialEq)]
pub struct SqliteSessionMigrationErrorOptions {
    /// The causing error in its JSON form (`ErrorOptions.cause`).
    pub cause: Option<Value>,
    pub db_path: String,
    pub kind: SqliteSessionMigrationErrorKind,
    pub migration_id: Option<String>,
}

/// The database could not be opened or migrated.
#[derive(Debug, Clone, PartialEq)]
pub struct SqliteSessionMigrationError {
    pub message: String,
    pub db_path: String,
    pub kind: SqliteSessionMigrationErrorKind,
    pub migration_id: Option<String>,
    /// The causing error in its JSON form.
    pub cause: Option<Value>,
}

impl SqliteSessionMigrationError {
    /// The class name.
    pub const NAME: &'static str = "SqliteSessionMigrationError";

    pub fn new(
        message: impl Into<String>,
        options: SqliteSessionMigrationErrorOptions,
    ) -> SqliteSessionMigrationError {
        SqliteSessionMigrationError {
            message: message.into(),
            db_path: options.db_path,
            kind: options.kind,
            migration_id: options.migration_id,
            cause: options.cause,
        }
    }

    /// The error object as JSON (`name`, `message`, `dbPath`, `kind`, `migrationId`, `cause`),
    /// the input of `classifyDatabaseStartupError` / `databaseStartupErrorDetails`.
    pub fn to_error_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), Value::from(Self::NAME));
        map.insert("message".into(), Value::from(self.message.clone()));
        map.insert("dbPath".into(), Value::from(self.db_path.clone()));
        map.insert("kind".into(), Value::from(self.kind.as_str()));
        if let Some(migration_id) = &self.migration_id {
            map.insert("migrationId".into(), Value::from(migration_id.clone()));
        }
        if let Some(cause) = &self.cause {
            map.insert("cause".into(), cause.clone());
        }
        Value::Object(map)
    }
}

impl fmt::Display for SqliteSessionMigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SqliteSessionMigrationError {}

/// An error raised by SQLite (`node:sqlite`'s `ERR_SQLITE_ERROR`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteError {
    /// `sqlite3_errmsg`.
    pub message: String,
    /// The extended result code (`errcode`).
    pub errcode: i32,
    /// `sqlite3_errstr(errcode)` (`errstr`).
    pub errstr: String,
}

impl SqliteError {
    /// The `node:sqlite` error code of every SQLite failure.
    pub const CODE: &'static str = "ERR_SQLITE_ERROR";

    /// The primary result code (`errcode & 0xff`).
    pub fn primary_code(&self) -> i32 {
        self.errcode & 0xff
    }

    /// The error object as JSON (`name`, `message`, `code`, `errcode`, `errstr`).
    pub fn to_error_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), Value::from("Error"));
        map.insert("message".into(), Value::from(self.message.clone()));
        map.insert("code".into(), Value::from(Self::CODE));
        map.insert("errcode".into(), Value::from(self.errcode));
        map.insert("errstr".into(), Value::from(self.errstr.clone()));
        Value::Object(map)
    }
}

impl fmt::Display for SqliteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SqliteError {}

impl From<rusqlite::Error> for SqliteError {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(failure, message) => {
                let errstr = rusqlite::ffi::code_to_str(failure.extended_code).to_string();
                SqliteError {
                    message: message.unwrap_or_else(|| errstr.clone()),
                    errcode: failure.extended_code,
                    errstr,
                }
            }
            rusqlite::Error::SqlInputError { error, msg, .. } => SqliteError {
                message: msg,
                errcode: error.extended_code,
                errstr: rusqlite::ffi::code_to_str(error.extended_code).to_string(),
            },
            other => {
                // Errors of the binding layer (a bad parameter, invalid UTF-8): SQLITE_MISUSE,
                // the code `node:sqlite` reports for invalid use of the API.
                let errcode = rusqlite::ffi::SQLITE_MISUSE;
                SqliteError {
                    message: other.to_string(),
                    errcode,
                    errstr: rusqlite::ffi::code_to_str(errcode).to_string(),
                }
            }
        }
    }
}

/// Every error the storage modules return.
#[derive(Debug, Clone, PartialEq)]
pub enum StorageError {
    /// The work was cancelled; never logged or shown as a failure.
    Cancelled(CancelReason),
    /// SQLite failed.
    Sqlite(SqliteError),
    /// Opening or migrating the database failed.
    Migration(Box<SqliteSessionMigrationError>),
    /// A thrown JavaScript error (`new Error(message)`, a `SyntaxError` of `JSON.parse`, ...).
    Error {
        /// The class name.
        name: String,
        /// The message text, unchanged.
        message: String,
    },
}

impl StorageError {
    /// `new Error(message)`.
    pub fn error(message: impl Into<String>) -> StorageError {
        StorageError::Error {
            name: "Error".to_string(),
            message: message.into(),
        }
    }

    /// The `SyntaxError` of a failed `JSON.parse`.
    pub fn json(error: &serde_json::Error) -> StorageError {
        StorageError::Error {
            name: "SyntaxError".to_string(),
            message: error.to_string(),
        }
    }

    /// The JavaScript class name of the error.
    pub fn name(&self) -> &str {
        match self {
            StorageError::Cancelled(_) => "AbortError",
            StorageError::Sqlite(_) => "Error",
            StorageError::Migration(_) => SqliteSessionMigrationError::NAME,
            StorageError::Error { name, .. } => name,
        }
    }

    /// The error message.
    pub fn message(&self) -> String {
        match self {
            StorageError::Cancelled(reason) => format!("cancelled: {reason}"),
            StorageError::Sqlite(error) => error.message.clone(),
            StorageError::Migration(error) => error.message.clone(),
            StorageError::Error { message, .. } => message.clone(),
        }
    }

    /// The error as a JSON error object (for the startup classification and causes).
    pub fn to_error_value(&self) -> Value {
        match self {
            StorageError::Sqlite(error) => error.to_error_value(),
            StorageError::Migration(error) => error.to_error_value(),
            other => {
                let mut map = Map::new();
                map.insert("name".into(), Value::from(other.name()));
                map.insert("message".into(), Value::from(other.message()));
                Value::Object(map)
            }
        }
    }

    /// The SQLite error inside, if this is one.
    pub fn as_sqlite(&self) -> Option<&SqliteError> {
        match self {
            StorageError::Sqlite(error) => Some(error),
            _ => None,
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for StorageError {}

impl From<SqliteError> for StorageError {
    fn from(error: SqliteError) -> Self {
        StorageError::Sqlite(error)
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        StorageError::Sqlite(error.into())
    }
}

impl From<SqliteSessionMigrationError> for StorageError {
    fn from(error: SqliteSessionMigrationError) -> Self {
        StorageError::Migration(Box::new(error))
    }
}

impl From<SharedError> for StorageError {
    fn from(error: SharedError) -> Self {
        match error {
            SharedError::Cancelled(reason) => StorageError::Cancelled(reason),
            SharedError::Error { name, message } => StorageError::Error { name, message },
            other => StorageError::error(other.to_string()),
        }
    }
}

impl From<StorageError> for SharedError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Cancelled(reason) => SharedError::Cancelled(reason),
            other => SharedError::Error {
                name: other.name().to_string(),
                message: other.message(),
            },
        }
    }
}

impl From<StorageError> for PortError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Cancelled(reason) => PortError::Cancelled(reason),
            other => PortError::Failed {
                name: other.name().to_string(),
                message: other.message(),
            },
        }
    }
}

impl From<StorageError> for JournalStoreError {
    fn from(error: StorageError) -> Self {
        JournalStoreError {
            name: error.name().to_string(),
            message: error.message(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_error_carries_its_facts() {
        let error = SqliteSessionMigrationError::new(
            "Timed out waiting for SQLite migration lock at /x/db.sqlite",
            SqliteSessionMigrationErrorOptions {
                cause: Some(
                    SqliteError {
                        message: "database is locked".into(),
                        errcode: 5,
                        errstr: "database is locked".into(),
                    }
                    .to_error_value(),
                ),
                db_path: "/x/db.sqlite".into(),
                kind: DatabaseStartupErrorCode::LockTimeout,
                migration_id: Some("0019_dwf_journal".into()),
            },
        );
        let value = error.to_error_value();
        assert_eq!(value["name"], "SqliteSessionMigrationError");
        assert_eq!(value["kind"], "lock_timeout");
        assert_eq!(value["cause"]["errcode"], 5);
        let details = zc_shared::database_startup::database_startup_error_details(&value);
        assert_eq!(details.sqlite_code, Some(5));
        assert_eq!(details.system_code.as_deref(), Some("ERR_SQLITE_ERROR"));
        assert_eq!(details.migration_id.as_deref(), Some("0019_dwf_journal"));
        let port: PortError = StorageError::from(error).into();
        assert!(
            matches!(port, PortError::Failed { name, .. } if name == "SqliteSessionMigrationError")
        );
    }
}
