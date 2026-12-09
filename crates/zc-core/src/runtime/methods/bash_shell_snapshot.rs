//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/bash-shell-snapshot.ts` (213 lines):
//! the session entry that keeps the Bash tool's shell selection of a session, reading it back,
//! and deciding at resume whether the persisted shell is still usable.
//!
//! Mapping: the option objects are structs of borrowed values (`logger?`, `sessionStore?` are
//! `Option`s); an optional store method (`saveSessionEntry?`, `sessionEntries?`) runs only when
//! the store implements it. `BashShellSnapshotRestore` is a `status`-tagged enum;
//! `BashShellSnapshotRestore["status"]` is [`BashShellSnapshotRestoreStatus`]. A selection is
//! parsed from the entry's JSON value with the original's checks. `accessSync(path, X_OK)` is
//! "the path exists and some execute bit is set" (the permission bits of `std::fs::metadata`;
//! access(2) would also weigh the effective user, which needs libc and `unsafe`, not allowed in
//! zc-core). `Date.now()` is the system clock's wall time.

use serde::Serialize;
use zc_contracts::interfaces::execution_port::{
    ExecutionShellDisplay, ExecutionShellSelection, ExecutionShellSelectionDialect,
    ExecutionShellSource,
};
use zc_contracts::interfaces::session_store_port::{
    EntryTime, SESSION_ENTRY_BASH_SHELL_SELECTION, SessionEntryInfo, SessionStoreOptionalMethod,
    SessionStorePort,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::logging::logger::Logger;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::{Value, json};
use zc_rt::{Clock, SystemClock};

use crate::runtime::deps::trace_log_context;
use crate::runtime::types::RuntimeError;

/// `BASH_SHELL_SELECTION_ENTRY_ID_SUFFIX`.
const BASH_SHELL_SELECTION_ENTRY_ID_SUFFIX: &str = "runtime:bash_shell_selection";

/// The `reason` of a fallback restore (`"stale_snapshot"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BashShellSnapshotFallbackReason {
    /// `"stale_snapshot"`
    #[serde(rename = "stale_snapshot")]
    StaleSnapshot,
}

/// `BashShellSnapshotRestore`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status")]
pub enum BashShellSnapshotRestore {
    /// The persisted selection, usable.
    #[serde(rename = "restored")]
    Restored {
        /// The selection.
        selection: ExecutionShellSelection,
    },
    /// The persisted selection is stale; the current one is used.
    #[serde(rename = "fallback", rename_all = "camelCase")]
    Fallback {
        /// Always `stale_snapshot`.
        reason: BashShellSnapshotFallbackReason,
        /// The current selection.
        selection: ExecutionShellSelection,
        /// The persisted, unusable selection.
        stale_selection: ExecutionShellSelection,
    },
    /// The persisted selection is stale and there is no current one.
    #[serde(rename = "stale", rename_all = "camelCase")]
    Stale {
        /// The persisted, unusable selection.
        stale_selection: ExecutionShellSelection,
    },
    /// No entry.
    #[serde(rename = "missing")]
    Missing,
    /// The entry is not a selection.
    #[serde(rename = "invalid")]
    Invalid,
    /// The entries could not be read.
    #[serde(rename = "read_failed")]
    ReadFailed,
}

/// `BashShellSnapshotRestore["status"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BashShellSnapshotRestoreStatus {
    /// `"restored"`
    Restored,
    /// `"fallback"`
    Fallback,
    /// `"stale"`
    Stale,
    /// `"missing"`
    Missing,
    /// `"invalid"`
    Invalid,
    /// `"read_failed"`
    ReadFailed,
}

impl BashShellSnapshotRestore {
    /// The `status` of the restore.
    pub fn status(&self) -> BashShellSnapshotRestoreStatus {
        match self {
            BashShellSnapshotRestore::Restored { .. } => BashShellSnapshotRestoreStatus::Restored,
            BashShellSnapshotRestore::Fallback { .. } => BashShellSnapshotRestoreStatus::Fallback,
            BashShellSnapshotRestore::Stale { .. } => BashShellSnapshotRestoreStatus::Stale,
            BashShellSnapshotRestore::Missing => BashShellSnapshotRestoreStatus::Missing,
            BashShellSnapshotRestore::Invalid => BashShellSnapshotRestoreStatus::Invalid,
            BashShellSnapshotRestore::ReadFailed => BashShellSnapshotRestoreStatus::ReadFailed,
        }
    }
}

/// The options of `persistBashShellSelectionSnapshot`.
pub struct PersistBashShellSelectionSnapshotOptions<'a> {
    /// `logger?`.
    pub logger: Option<&'a dyn Logger>,
    /// `selection`.
    pub selection: Option<&'a ExecutionShellSelection>,
    /// `sessionId`.
    pub session_id: &'a SessionId,
    /// `sessionStore`.
    pub session_store: Option<&'a dyn SessionStorePort>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
}

/// `persistBashShellSelectionSnapshot(options)`: a failed write is logged, not thrown.
pub fn persist_bash_shell_selection_snapshot(
    options: PersistBashShellSelectionSnapshotOptions<'_>,
) {
    let Some(selection) = options.selection else {
        return;
    };
    let Some(session_store) = options
        .session_store
        .filter(|store| store.implements(SessionStoreOptionalMethod::SaveSessionEntry))
    else {
        return;
    };

    let timestamp = SystemClock::new().wall_ms();
    let saved = session_store.save_session_entry(&SessionEntryInfo {
        id: format!(
            "{}:{BASH_SHELL_SELECTION_ENTRY_ID_SUFFIX}",
            options.session_id
        ),
        session_id: options.session_id.clone(),
        type_: SESSION_ENTRY_BASH_SHELL_SELECTION.to_string(),
        touch_session: None,
        time: EntryTime {
            created: timestamp,
            updated: timestamp,
        },
        // A change of the Bash shell setting affects only new sessions; the snapshot taken at
        // creation must be persisted, so that a cold resume keeps running the same shell
        // instead of reading the latest settings again.
        data: serde_json::to_value(serialize_bash_shell_selection(selection))
            .expect("a shell selection serializes to JSON"),
    });
    if let Err(error) = saved
        && let Some(logger) = options.logger
    {
        logger.warn(
            "Failed to persist Bash shell selection snapshot",
            Some(&trace_log_context(
                options.trace_context,
                json!({
                    "errorMessage": RuntimeError::from(error).message(),
                    "event": "session_entry.bash_shell_selection.persist_failed",
                    "module": "core.runtime",
                    "status": "failed",
                }),
            )),
        );
    }
}

/// The options of `readPersistedBashShellSelectionSnapshot`.
pub struct ReadPersistedBashShellSelectionSnapshotOptions<'a> {
    /// `logger?`.
    pub logger: Option<&'a dyn Logger>,
    /// `sessionId`.
    pub session_id: &'a SessionId,
    /// `sessionStore`.
    pub session_store: Option<&'a dyn SessionStorePort>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
}

/// `readPersistedBashShellSelectionSnapshot(options)`.
pub fn read_persisted_bash_shell_selection_snapshot(
    options: ReadPersistedBashShellSelectionSnapshotOptions<'_>,
) -> BashShellSnapshotRestore {
    let Some(session_store) = options
        .session_store
        .filter(|store| store.implements(SessionStoreOptionalMethod::SessionEntries))
    else {
        return BashShellSnapshotRestore::Missing;
    };

    match session_store
        .session_entries(options.session_id, Some(SESSION_ENTRY_BASH_SHELL_SELECTION))
    {
        Ok(entries) => {
            let Some(latest_entry) = entries.last() else {
                return BashShellSnapshotRestore::Missing;
            };
            if let Some(selection) = parse_persisted_bash_shell_selection(&latest_entry.data) {
                return BashShellSnapshotRestore::Restored { selection };
            }
            if let Some(logger) = options.logger {
                logger.warn(
                    "Ignored invalid persisted Bash shell selection snapshot",
                    Some(&trace_log_context(
                        options.trace_context,
                        json!({
                            "event": "session_entry.bash_shell_selection.invalid",
                            "module": "core.runtime",
                        }),
                    )),
                );
            }
            BashShellSnapshotRestore::Invalid
        }
        Err(error) => {
            if let Some(logger) = options.logger {
                logger.warn(
                    "Failed to read persisted Bash shell selection snapshot",
                    Some(&trace_log_context(
                        options.trace_context,
                        json!({
                            "errorMessage": RuntimeError::from(error).message(),
                            "event": "session_entry.bash_shell_selection.read_failed",
                            "module": "core.runtime",
                            "status": "failed",
                        }),
                    )),
                );
            }
            BashShellSnapshotRestore::ReadFailed
        }
    }
}

/// The options of `resolveBashShellSnapshotForResume`.
pub struct ResolveBashShellSnapshotForResumeOptions<'a> {
    /// `currentSelection`.
    pub current_selection: Option<&'a ExecutionShellSelection>,
    /// `logger?`.
    pub logger: Option<&'a dyn Logger>,
    /// `restore`.
    pub restore: BashShellSnapshotRestore,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
}

/// `resolveBashShellSnapshotForResume(options)`: a restored selection whose shell is no longer
/// usable falls back to the current selection, or is reported stale without one.
pub fn resolve_bash_shell_snapshot_for_resume(
    options: ResolveBashShellSnapshotForResumeOptions<'_>,
) -> BashShellSnapshotRestore {
    let ResolveBashShellSnapshotForResumeOptions {
        current_selection,
        logger,
        restore,
        trace_context,
    } = options;
    let BashShellSnapshotRestore::Restored { selection } = &restore else {
        return restore;
    };
    if is_persisted_bash_shell_selection_usable(selection) {
        return restore;
    }

    if let Some(logger) = logger {
        logger.warn(
            "Ignored stale persisted Bash shell selection snapshot",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "session_entry.bash_shell_selection.stale",
                    "module": "core.runtime",
                    "persistedShellName": selection.display.name,
                    "persistedShellPath": selection.path,
                }),
            )),
        );
    }

    if let Some(current_selection) = current_selection {
        return BashShellSnapshotRestore::Fallback {
            reason: BashShellSnapshotFallbackReason::StaleSnapshot,
            selection: current_selection.clone(),
            stale_selection: selection.clone(),
        };
    }
    BashShellSnapshotRestore::Stale {
        stale_selection: selection.clone(),
    }
}

/// `serializeBashShellSelection(selection)`: a copy with its own display.
fn serialize_bash_shell_selection(selection: &ExecutionShellSelection) -> ExecutionShellSelection {
    selection.clone()
}

/// `parsePersistedBashShellSelection(value)`: a selection when the value is an object with a
/// string `display.name`, a known dialect and a known source; `id`, `label`, `path` are kept
/// when they are strings.
fn parse_persisted_bash_shell_selection(value: &Value) -> Option<ExecutionShellSelection> {
    let record = value.as_object()?;
    let display = record.get("display")?.as_object()?;
    let display_name = display.get("name")?.as_str()?;
    let dialect = is_execution_shell_dialect(record.get("dialect")?)?;
    let source = is_execution_shell_source(record.get("source")?)?;

    let string_field = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    Some(ExecutionShellSelection {
        id: string_field("id"),
        label: string_field("label"),
        path: string_field("path"),
        dialect,
        source,
        display: ExecutionShellDisplay {
            name: display_name.to_string(),
        },
    })
}

/// `isPersistedBashShellSelectionUsable(selection)`.
fn is_persisted_bash_shell_selection_usable(selection: &ExecutionShellSelection) -> bool {
    if selection.dialect == ExecutionShellSelectionDialect::LegacyShell {
        return selection.path.as_deref().is_none_or(|path| {
            path.trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        });
    }

    let Some(path) = selection.path.as_deref().filter(|path| !path.is_empty()) else {
        return false;
    };

    if is_windows_cmd_fallback_selection(selection) {
        return true;
    }

    is_executable(path)
}

/// `accessSync(path, X_OK)` succeeds: the path exists and has an execute bit.
fn is_executable(path: &str) -> bool {
    match std::fs::metadata(path) {
        Ok(metadata) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                metadata.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                let _ = metadata;
                true
            }
        }
        Err(_) => false,
    }
}

/// `isWindowsCmdFallbackSelection(selection)`: a bare `cmd.exe` of the cmd dialect.
fn is_windows_cmd_fallback_selection(selection: &ExecutionShellSelection) -> bool {
    let Some(shell_path) = selection.path.as_deref() else {
        return false;
    };
    selection.dialect == ExecutionShellSelectionDialect::Cmd
        && !shell_path.contains('\\')
        && !shell_path.contains('/')
        && shell_path.to_lowercase() == "cmd.exe"
}

/// `isExecutionShellDialect(value)`: the dialect the value names.
fn is_execution_shell_dialect(value: &Value) -> Option<ExecutionShellSelectionDialect> {
    match value.as_str()? {
        "cmd" => Some(ExecutionShellSelectionDialect::Cmd),
        "posix" => Some(ExecutionShellSelectionDialect::Posix),
        "git-bash" => Some(ExecutionShellSelectionDialect::GitBash),
        "legacy-shell" => Some(ExecutionShellSelectionDialect::LegacyShell),
        _ => None,
    }
}

/// `isExecutionShellSource(value)`: the source the value names.
fn is_execution_shell_source(value: &Value) -> Option<ExecutionShellSource> {
    match value.as_str()? {
        "auto-detected" => Some(ExecutionShellSource::AutoDetected),
        "user-config" => Some(ExecutionShellSource::UserConfig),
        "legacy-fallback" => Some(ExecutionShellSource::LegacyFallback),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace() -> TraceContext {
        TraceContext {
            trace_id: "trace_probe".to_string(),
            query_id: None,
            span_id: None,
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: None,
            attributes: None,
        }
    }

    fn selection(value: Value) -> ExecutionShellSelection {
        serde_json::from_value(value).expect("the selection fixture parses")
    }

    /// Pinned by `lanes/t5/part2_probe.ts` (section `bash snapshot`): the entries the original
    /// reads back as a selection and the ones it refuses.
    #[test]
    fn persisted_selections_parse_as_the_original_parses_them() {
        let cases = [
            (
                json!({ "dialect": "posix", "source": "user-config", "display": { "name": "bash", "x": 1 }, "path": "/p", "id": 7, "label": "L" }),
                Some(
                    r#"{"label":"L","path":"/p","dialect":"posix","source":"user-config","display":{"name":"bash"}}"#,
                ),
            ),
            (
                json!({ "dialect": "legacy-shell", "source": "legacy-fallback", "display": { "name": "sh" } }),
                Some(
                    r#"{"dialect":"legacy-shell","source":"legacy-fallback","display":{"name":"sh"}}"#,
                ),
            ),
            (
                json!({ "dialect": "fish", "source": "user-config", "display": { "name": "f" } }),
                None,
            ),
            (
                json!({ "dialect": "posix", "source": "env", "display": { "name": "f" } }),
                None,
            ),
            (
                json!({ "dialect": "posix", "source": "user-config", "display": { "name": 1 } }),
                None,
            ),
            (
                json!({ "dialect": "posix", "source": "user-config", "display": [] }),
                None,
            ),
            (json!([]), None),
            (json!("posix"), None),
        ];
        for (value, expected) in cases {
            // Compared as values: the original builds the object in another key order than the
            // contracts' struct declares.
            let parsed = parse_persisted_bash_shell_selection(&value)
                .map(|selection| serde_json::to_value(&selection).expect("selection serializes"));
            let expected = expected.map(|text| {
                serde_json::from_str::<Value>(text).expect("the expected text is JSON")
            });
            assert_eq!(parsed, expected, "{value}");
        }
    }

    /// Pinned by `lanes/t5/part2_probe.ts` (section `bash snapshot`): a usable restore stays, a
    /// stale one falls back to the current selection or is reported stale, every other status
    /// passes through. The usable shell is the test executable itself (no machine path).
    #[test]
    fn a_stale_restore_falls_back_as_the_original_decides() {
        let current_exe = std::env::current_exe().expect("the test executable has a path");
        let usable_path = current_exe.to_string_lossy().into_owned();
        let missing_path = format!("{usable_path}.missing-{}", std::process::id());
        let usable = selection(
            json!({ "dialect": "posix", "source": "user-config", "display": { "name": "ok" }, "path": usable_path }),
        );
        let stale = selection(
            json!({ "dialect": "posix", "source": "user-config", "display": { "name": "gone" }, "path": missing_path }),
        );
        let current = selection(
            json!({ "dialect": "posix", "source": "auto-detected", "display": { "name": "now" } }),
        );
        let resolve = |restore: BashShellSnapshotRestore,
                       current: Option<&ExecutionShellSelection>| {
            resolve_bash_shell_snapshot_for_resume(ResolveBashShellSnapshotForResumeOptions {
                current_selection: current,
                logger: None,
                restore,
                trace_context: &trace(),
            })
        };
        let kept = resolve(
            BashShellSnapshotRestore::Restored {
                selection: usable.clone(),
            },
            Some(&current),
        );
        assert_eq!(kept.status(), BashShellSnapshotRestoreStatus::Restored);
        let fallback = resolve(
            BashShellSnapshotRestore::Restored {
                selection: stale.clone(),
            },
            Some(&current),
        );
        assert_eq!(
            serde_json::to_value(&fallback).expect("restore serializes"),
            json!({ "status": "fallback", "reason": "stale_snapshot", "selection": current, "staleSelection": stale })
        );
        let stale_only = resolve(
            BashShellSnapshotRestore::Restored {
                selection: stale.clone(),
            },
            None,
        );
        assert_eq!(
            serde_json::to_value(&stale_only).expect("restore serializes"),
            json!({ "status": "stale", "staleSelection": stale })
        );
        assert_eq!(
            resolve(BashShellSnapshotRestore::Missing, Some(&current)),
            BashShellSnapshotRestore::Missing
        );
        let usable_cases = [
            (
                json!({ "dialect": "legacy-shell", "source": "legacy-fallback", "display": { "name": "s" } }),
                true,
            ),
            (
                json!({ "dialect": "legacy-shell", "source": "legacy-fallback", "display": { "name": "s" }, "path": "  " }),
                true,
            ),
            (
                json!({ "dialect": "legacy-shell", "source": "legacy-fallback", "display": { "name": "s" }, "path": "x" }),
                false,
            ),
            (
                json!({ "dialect": "posix", "source": "user-config", "display": { "name": "s" } }),
                false,
            ),
            (
                json!({ "dialect": "cmd", "source": "auto-detected", "display": { "name": "c" }, "path": "CMD.EXE" }),
                true,
            ),
            (
                json!({ "dialect": "cmd", "source": "auto-detected", "display": { "name": "c" }, "path": "C:\\cmd.exe" }),
                false,
            ),
        ];
        for (value, expected) in usable_cases {
            assert_eq!(
                is_persisted_bash_shell_selection_usable(&selection(value.clone())),
                expected,
                "{value}"
            );
        }
    }
}
