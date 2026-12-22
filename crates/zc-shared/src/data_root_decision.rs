//! Port of `packages/shared/src/data-root-decision.ts`: the data root initialisation decision
//! protocol (the desktop decision window and the settings page importing again).
//!
//! The decision happens before the main window and the host exist: the renderer only displays
//! and collects the user's choice; every file operation and state decision is made by the
//! initialiser of the main process (the only owner).
//!
//! Differences from the TypeScript:
//! - `DataRootDecisionChannels` is the struct [`DataRootDecisionChannelNames`] and the constant
//!   [`DATA_ROOT_DECISION_CHANNELS`], with snake_case fields.
//! - `DataRootDecisionResult` is an untagged union of two structs whose `ok` field is the
//!   literal `true` or `false`.
//! - `DataRootDecisionBridge` is a trait. Its `Promise`s are blocking calls returning
//!   `Result<T, SharedError>`; a subscription takes a boxed handler and returns a disposer,
//!   like the subscriptions of `IPlatformService`.

use serde::{Deserialize, Serialize};

use crate::errors::SharedError;
use crate::platform::{Disposer, Handler};
use crate::protocol::Locale;
use crate::zcode_protocol::index::{False, True};

/// The IPC channel names of the decision window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataRootDecisionChannelNames {
    /// Renderer to main: fetch the decision state (status, candidates, disk precheck).
    pub get_state: &'static str,
    /// Renderer to main: submit the choice (migrate | fresh | quit).
    pub decide: &'static str,
    /// Main to renderer: migration progress.
    pub progress: &'static str,
    /// Main to renderer: state update (pushed after sizeBytes / the disk precheck finished).
    pub state_changed: &'static str,
}

/// The IPC channel names of the decision window (`DataRootDecisionChannels`).
pub const DATA_ROOT_DECISION_CHANNELS: DataRootDecisionChannelNames =
    DataRootDecisionChannelNames {
        get_state: "zcodium:data-root-decision:get-state",
        decide: "zcodium:data-root-decision:decide",
        progress: "zcodium:data-root-decision:progress",
        state_changed: "zcodium:data-root-decision:state-changed",
    };

crate::wire_string_enum! {
    /// Why the decision window opens.
    pub enum DataRootDecisionStatusKind {
        /// No data root yet, a legacy root exists.
        AbsentWithLegacy = "absent-with-legacy",
        /// The directory exists but is not owned by this product.
        Unowned = "unowned",
        /// The directory is damaged.
        Corrupt = "corrupt",
    }
}

/// The status of the data root decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootDecisionStatus {
    /// The kind.
    pub kind: DataRootDecisionStatusKind,
    /// unowned: manifest-missing | product-mismatch; corrupt: manifest-unreadable |
    /// schema-unsupported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The base directory that sent the pending decision.
    pub base_dir: String,
    /// The conflicting directory `{base}/.polybius` for unowned / corrupt; `undefined` for
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicting_root: Option<String>,
}

/// A candidate legacy root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootDecisionCandidate {
    /// The base directory.
    pub base_dir: String,
    /// The legacy root.
    pub legacy_root: String,
    /// `null` means the background measurement has not finished.
    pub size_bytes: Option<u64>,
    /// The modification time (ISO string), `null` when unknown.
    pub modified_at: Option<String>,
    /// The candidate of the base of the current start (the migration destination); the others
    /// are custom bases found in the old setting.json.
    pub is_primary_base: bool,
}

crate::wire_string_enum! {
    /// startup: the startup decision (migrate / fresh / quit); import: the settings page
    /// importing again (import / cancel).
    pub enum DataRootDecisionMode {
        /// The startup decision.
        Startup = "startup",
        /// Importing again from the settings page.
        Import = "import",
    }
}

/// The full state of the decision window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootDecisionState {
    /// The mode.
    pub mode: DataRootDecisionMode,
    /// The status.
    pub status: DataRootDecisionStatus,
    /// The candidates.
    pub candidates: Vec<DataRootDecisionCandidate>,
    /// Free bytes of the volume of the candidates; `null` when the measurement failed.
    pub disk_free_bytes: Option<u64>,
    /// The space the migration needs (the precheck value).
    pub required_bytes: Option<u64>,
    /// The interface language kept by the main process; the decision window must not read the
    /// system language or localStorage on its own.
    pub locale: Locale,
}

crate::wire_string_enum! {
    /// The choice the user submits.
    pub enum DataRootDecisionAction {
        /// Migrate the legacy data.
        Migrate = "migrate",
        /// Start fresh.
        Fresh = "fresh",
        /// Quit the application.
        Quit = "quit",
    }
}

/// The decision was accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootDecisionAccepted {
    /// Always true.
    pub ok: True,
    /// The accepted action.
    pub action: DataRootDecisionAction,
}

/// The decision failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootDecisionRejected {
    /// Always false.
    pub ok: False,
    /// The error text.
    pub error: String,
}

/// The result of submitting a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DataRootDecisionResult {
    /// `{ ok: true, action }`.
    Accepted(DataRootDecisionAccepted),
    /// `{ ok: false, error }`.
    Rejected(DataRootDecisionRejected),
}

crate::wire_string_enum! {
    /// The phase of a migration.
    pub enum DataRootDecisionProgressPhase {
        /// Preparing.
        Preparing = "preparing",
        /// Copying.
        Copying = "copying",
        /// Finalizing.
        Finalizing = "finalizing",
    }
}

/// The progress of a migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootDecisionProgress {
    /// The phase.
    pub phase: DataRootDecisionProgressPhase,
    /// The bytes copied so far.
    pub copied_bytes: u64,
    /// The total bytes, `null` when unknown.
    pub total_bytes: Option<u64>,
    /// The base being copied (shown when there are several candidates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_base_dir: Option<String>,
}

/// The API the preload of the decision window exposes (`window.zcodiumDataRootDecision`).
pub trait DataRootDecisionBridge: Send + Sync {
    /// Fetches the decision state.
    fn get_state(&self) -> Result<DataRootDecisionState, SharedError>;

    /// Submits the user's choice.
    fn decide(&self, action: DataRootDecisionAction)
    -> Result<DataRootDecisionResult, SharedError>;

    /// Subscribes to migration progress; the disposer unsubscribes.
    fn on_progress(&self, listener: Handler<DataRootDecisionProgress>) -> Disposer;

    /// Subscribes to state updates; the disposer unsubscribes.
    fn on_state_changed(&self, listener: Handler<DataRootDecisionState>) -> Disposer;
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn round_trip<T>(value: &Value) -> T
    where
        T: serde::de::DeserializeOwned + Serialize,
    {
        let parsed: T = serde_json::from_value(value.clone()).expect("the value parses");
        let again = serde_json::to_value(&parsed).expect("the value serializes");
        assert_eq!(
            zc_json::stringify::to_string(&again),
            zc_json::stringify::to_string(value)
        );
        parsed
    }

    #[test]
    fn channel_names_are_the_wire_strings() {
        assert_eq!(
            DATA_ROOT_DECISION_CHANNELS.get_state,
            "zcodium:data-root-decision:get-state"
        );
        assert_eq!(
            DATA_ROOT_DECISION_CHANNELS.decide,
            "zcodium:data-root-decision:decide"
        );
        assert_eq!(
            DATA_ROOT_DECISION_CHANNELS.progress,
            "zcodium:data-root-decision:progress"
        );
        assert_eq!(
            DATA_ROOT_DECISION_CHANNELS.state_changed,
            "zcodium:data-root-decision:state-changed"
        );
    }

    #[test]
    fn state_round_trips_with_nulls_and_optional_fields() {
        let state = json!({
            "mode": "startup",
            "status": {
                "kind": "unowned",
                "reason": "manifest-missing",
                "baseDir": "/home/u",
                "conflictingRoot": "/home/u/.polybius"
            },
            "candidates": [
                {
                    "baseDir": "/home/u",
                    "legacyRoot": "/home/u/.zcode",
                    "sizeBytes": null,
                    "modifiedAt": "2026-01-01T00:00:00.000Z",
                    "isPrimaryBase": true
                }
            ],
            "diskFreeBytes": 1024,
            "requiredBytes": null,
            "locale": "en-US"
        });
        let typed: DataRootDecisionState = round_trip(&state);
        assert_eq!(typed.status.kind, DataRootDecisionStatusKind::Unowned);
        assert_eq!(typed.candidates[0].size_bytes, None);
        let minimal = json!({
            "mode": "import",
            "status": {"kind": "absent-with-legacy", "baseDir": "/b"},
            "candidates": [],
            "diskFreeBytes": null,
            "requiredBytes": 5,
            "locale": "zh-CN"
        });
        let typed: DataRootDecisionState = round_trip(&minimal);
        assert_eq!(typed.mode, DataRootDecisionMode::Import);
        assert_eq!(typed.locale, Locale::ZhCn);
    }

    #[test]
    fn results_are_told_apart_by_the_ok_literal() {
        let accepted: DataRootDecisionResult =
            round_trip(&json!({"ok": true, "action": "migrate"}));
        assert_eq!(
            accepted,
            DataRootDecisionResult::Accepted(DataRootDecisionAccepted {
                ok: True,
                action: DataRootDecisionAction::Migrate
            })
        );
        let rejected: DataRootDecisionResult =
            round_trip(&json!({"ok": false, "error": "disk full"}));
        assert_eq!(
            rejected,
            DataRootDecisionResult::Rejected(DataRootDecisionRejected {
                ok: False,
                error: "disk full".to_string()
            })
        );
        assert!(
            serde_json::from_value::<DataRootDecisionResult>(json!({"ok": true, "error": "x"}))
                .is_err()
        );
        assert!(
            serde_json::from_value::<DataRootDecisionResult>(
                json!({"ok": false, "action": "quit"})
            )
            .is_err()
        );
    }

    #[test]
    fn progress_round_trips() {
        let _: DataRootDecisionProgress = round_trip(&json!({
            "phase": "copying",
            "copiedBytes": 10,
            "totalBytes": null,
            "currentBaseDir": "/b"
        }));
        let _: DataRootDecisionProgress = round_trip(&json!({
            "phase": "finalizing",
            "copiedBytes": 0,
            "totalBytes": 99
        }));
        assert!(
            serde_json::from_value::<DataRootDecisionProgress>(
                json!({"phase": "other", "copiedBytes": 0, "totalBytes": 1})
            )
            .is_err()
        );
        assert_eq!(
            DataRootDecisionAction::VALUES,
            &["migrate", "fresh", "quit"]
        );
    }
}
