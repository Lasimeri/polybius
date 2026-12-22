//! Port of `packages/shared/src/onboardingRecord.ts`: the onboarding completion record (a
//! three-step wizard: occupation / mode / preferences).
//!
//! Design constraints:
//! - A separate local JSON file (`~/.polybius/v2/onboarding-record.json`), not mixed into
//!   AppSettings.
//! - Anchored on `deviceMid`; entries support several user ids (several logins) and `null`
//!   (API key / not signed in).
//! - `uploadState` is reserved for a later upload to a server: pending, then uploaded.
//! - Skipping is an explicit answer: a skipped page records `null` for its field, distinct from
//!   an explicitly chosen value.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::Schema;
use zc_schema::schema::{array, boolean, enum_, literal, object, string, union};

use crate::zcode_task_types_core::literal_tag;

/// The occupation is a non-empty string rather than an enum: the list of occupations evolves,
/// and old records must not fail validation because an enum was narrowed.
pub fn onboarding_occupation_schema() -> Schema {
    string().min(1).nullable()
}

/// The interface mode the user picked, `null` when skipped.
pub fn onboarding_interface_mode_schema() -> Schema {
    enum_(&["coding", "office"]).nullable()
}

/// The schema of [`OnboardingRecordEntry`].
pub fn onboarding_record_entry_schema() -> Schema {
    object([
        ("userId", string().min(1).nullable()),
        ("occupation", onboarding_occupation_schema()),
        ("interfaceMode", onboarding_interface_mode_schema()),
        ("memoryEnabled", boolean().nullable()),
        ("proactiveSuggestionsEnabled", boolean().nullable()),
        ("completedAt", string().min(1)),
        ("uploadState", literal("pending")),
    ])
}

/// The schema of [`OnboardingDecision`].
pub fn onboarding_decision_schema() -> Schema {
    object([
        ("userId", string().min(1).nullable()),
        ("status", enum_(&["dismissed", "existing_local_user"])),
        ("reason", enum_(&["user_closed", "existing_local_task"])),
        ("decidedAt", string().min(1)),
    ])
}

fn onboarding_record_file_v1_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("deviceMid", string().min(1)),
        ("entries", array(onboarding_record_entry_schema())),
    ])
}

fn onboarding_record_file_v2_schema() -> Schema {
    object([
        ("version", literal(2)),
        ("deviceMid", string().min(1)),
        ("entries", array(onboarding_record_entry_schema())),
        ("decisions", array(onboarding_decision_schema())),
    ])
}

/// A v1 file needs no startup migration: reading fills in empty decisions, and the next
/// business write naturally stores v2.
pub fn onboarding_record_file_schema() -> Schema {
    union(vec![
        onboarding_record_file_v1_schema(),
        onboarding_record_file_v2_schema(),
    ])
    .transform(|file| {
        let Some(map) = file.as_object() else {
            return file.clone();
        };
        if map.get("version") != Some(&Value::from(1)) {
            return file.clone();
        }
        let mut upgraded = Map::new();
        for (key, value) in map {
            if key == "version" {
                upgraded.insert(key.clone(), Value::from(2));
            } else {
                upgraded.insert(key.clone(), value.clone());
            }
        }
        upgraded.insert("decisions".to_owned(), Value::Array(Vec::new()));
        Value::Object(upgraded)
    })
}

/// The interface mode of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnboardingInterfaceMode {
    /// `"coding"`
    Coding,
    /// `"office"`
    Office,
}

literal_tag!(
    /// The upload state of an entry (only `"pending"` so far).
    OnboardingUploadState => "pending"
);

/// The type of [`onboarding_record_entry_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingRecordEntry {
    /// The user, `null` for API-key users and when not signed in.
    pub user_id: Option<String>,
    /// The occupation, `null` when skipped.
    pub occupation: Option<String>,
    /// The interface mode, `null` when skipped.
    pub interface_mode: Option<OnboardingInterfaceMode>,
    /// Whether memory is on, `null` when skipped.
    pub memory_enabled: Option<bool>,
    /// Whether proactive suggestions are on, `null` when skipped.
    pub proactive_suggestions_enabled: Option<bool>,
    /// When the wizard was completed (ISO string).
    pub completed_at: String,
    /// Always `"pending"`.
    pub upload_state: OnboardingUploadState,
}

/// What the user decided instead of completing the wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingDecisionStatus {
    /// `"dismissed"`
    Dismissed,
    /// `"existing_local_user"`
    ExistingLocalUser,
}

/// Why the decision was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingDecisionReason {
    /// `"user_closed"`
    UserClosed,
    /// `"existing_local_task"`
    ExistingLocalTask,
}

/// The type of [`onboarding_decision_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingDecision {
    /// The user, `null` when not signed in.
    pub user_id: Option<String>,
    /// The decision.
    pub status: OnboardingDecisionStatus,
    /// Its reason.
    pub reason: OnboardingDecisionReason,
    /// When it was decided (ISO string).
    pub decided_at: String,
}

/// The input of `appendRecord`: the host fills in `userId`, callers do not pass it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingRecordEntryInput {
    /// The occupation, `null` when skipped.
    pub occupation: Option<String>,
    /// The interface mode, `null` when skipped.
    pub interface_mode: Option<OnboardingInterfaceMode>,
    /// Whether memory is on, `null` when skipped.
    pub memory_enabled: Option<bool>,
    /// Whether proactive suggestions are on, `null` when skipped.
    pub proactive_suggestions_enabled: Option<bool>,
    /// When the wizard was completed (ISO string).
    pub completed_at: String,
}

/// The type of [`onboarding_record_file_schema`] (its output: always version 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingRecordFile {
    /// Always `2` after parsing.
    pub version: u64,
    /// The device anchor.
    pub device_mid: String,
    /// The completion records.
    pub entries: Vec<OnboardingRecordEntry>,
    /// The decisions.
    pub decisions: Vec<OnboardingDecision>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry() -> Value {
        json!({
            "userId": null, "occupation": "engineer", "interfaceMode": "coding",
            "memoryEnabled": null, "proactiveSuggestionsEnabled": true,
            "completedAt": "2026-01-01T00:00:00.000Z", "uploadState": "pending"
        })
    }

    #[test]
    fn v1_files_read_as_v2_with_empty_decisions() {
        let v1 = json!({"version": 1, "deviceMid": "mid", "entries": [entry()]});
        let parsed = onboarding_record_file_schema()
            .parse(&v1)
            .expect("accepted");
        assert_eq!(
            zc_json::stringify::to_string(&parsed),
            zc_json::stringify::to_string(
                &json!({"version": 2, "deviceMid": "mid", "entries": [entry()], "decisions": []})
            )
        );
        let typed: OnboardingRecordFile = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.version, 2);
        assert_eq!(
            typed.entries[0].interface_mode,
            Some(OnboardingInterfaceMode::Coding)
        );
    }

    #[test]
    fn v2_files_round_trip_and_bad_entries_fail() {
        let v2 = json!({"version": 2, "deviceMid": "mid", "entries": [], "decisions": [
            {"userId": "u", "status": "dismissed", "reason": "user_closed",
             "decidedAt": "2026-01-01T00:00:00.000Z"}]});
        let parsed = onboarding_record_file_schema()
            .parse(&v2)
            .expect("accepted");
        let typed: OnboardingRecordFile = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), v2);
        let mut bad = entry();
        bad["occupation"] = json!("");
        assert!(!onboarding_record_entry_schema().safe_parse(&bad).success);
        assert!(
            !onboarding_record_file_schema()
                .safe_parse(&json!({"version": 3, "deviceMid": "m", "entries": []}))
                .success
        );
    }
}
