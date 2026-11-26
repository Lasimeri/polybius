//! Port of `packages/shared/src/update.ts`: the payloads of the desktop auto-update channel
//! (release notes shown after an update, the result of a manual "check for updates", and the
//! persistent state of the updater that drives the native menu).
//!
//! Differences from the TypeScript:
//! - `Partial<Record<Locale, { title, markdown }>>` is [`ReleaseNotesByLocale`] of
//!   `protocol.rs` (one optional entry per locale).
//! - The unions discriminated by `kind` are enums tagged `kind`; the fields of every variant
//!   are camelCase on the wire.

use serde::{Deserialize, Serialize};

use crate::protocol::{ElectronReleaseChannel, ReleaseNotesByLocale};

/// The release notes shown after an update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostUpdateReleaseNotesPayload {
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

/// The result the main process sends back to the renderer after the user clicked "check for
/// updates" in the menu. The renderer shows the toast that belongs to the `kind`; do not mix it
/// up with the automatic check at startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum UpdateCheckResultPayload {
    /// Already on the newest version.
    #[serde(rename = "up-to-date")]
    UpToDate {
        /// The running version.
        current_version: String,
    },
    /// A newer version exists.
    #[serde(rename = "available")]
    Available {
        /// The new version.
        version: String,
        /// The release channel.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<ElectronReleaseChannel>,
        /// The release notes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        release_notes: Option<Box<PostUpdateReleaseNotesPayload>>,
    },
    /// The download started.
    #[serde(rename = "downloading")]
    Downloading {
        /// The version being downloaded.
        version: String,
    },
    /// A download is already running.
    #[serde(rename = "already-downloading")]
    AlreadyDownloading {
        /// The version being downloaded.
        version: String,
        /// The progress text.
        progress: String,
    },
    /// The download finished and the update is ready to install.
    #[serde(rename = "ready")]
    Ready {
        /// The downloaded version.
        version: String,
    },
    /// Checking is skipped in a development build.
    #[serde(rename = "dev-skipped")]
    DevSkipped,
    /// The check failed.
    #[serde(rename = "error")]
    Error {
        /// The error message.
        message: String,
    },
}

/// The persistent state of the desktop auto-updater, used to keep the native menu and the
/// self-drawn Windows title bar menu in sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum UpdateStatePayload {
    /// Nothing is happening.
    #[serde(rename = "idle")]
    Idle {
        /// Whether the updater is enabled.
        enabled: bool,
    },
    /// A check is running.
    #[serde(rename = "checking")]
    Checking {
        /// Whether the updater is enabled.
        enabled: bool,
    },
    /// An update was found.
    #[serde(rename = "update-available")]
    UpdateAvailable {
        /// Whether the updater is enabled.
        enabled: bool,
        /// The new version.
        version: String,
        /// The release channel.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<ElectronReleaseChannel>,
        /// Main decided that this package only supports opening the download page for a manual
        /// install; absent still goes through the native upgrade.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        manual_install: Option<bool>,
        /// The release notes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        release_notes: Option<PostUpdateReleaseNotesPayload>,
    },
    /// The download is running.
    #[serde(rename = "download-progress")]
    DownloadProgress {
        /// Whether the updater is enabled.
        enabled: bool,
        /// The progress text.
        progress: String,
        /// The bytes transferred so far.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transferred_bytes: Option<u64>,
        /// The total bytes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_bytes: Option<u64>,
        /// The version being downloaded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        /// The release channel.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<ElectronReleaseChannel>,
        /// The release notes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        release_notes: Option<PostUpdateReleaseNotesPayload>,
    },
    /// The update is downloaded and waits for installation.
    #[serde(rename = "update-downloaded")]
    UpdateDownloaded {
        /// Whether the updater is enabled.
        enabled: bool,
        /// The downloaded version.
        version: String,
        /// The release channel.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<ElectronReleaseChannel>,
        /// The release notes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        release_notes: Option<PostUpdateReleaseNotesPayload>,
    },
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
        assert_eq!(&again, value);
        assert_eq!(
            serde_json::to_string(&again).unwrap_or_default(),
            serde_json::to_string(value).unwrap_or_default()
        );
        parsed
    }

    #[test]
    fn check_results_round_trip_in_declared_key_order() {
        let cases = [
            json!({"kind": "up-to-date", "currentVersion": "1.2.3"}),
            json!({"kind": "available", "version": "1.3.0"}),
            json!({
                "kind": "available",
                "version": "1.3.0",
                "channel": "preview",
                "releaseNotes": {
                    "version": "1.3.0",
                    "title": "t",
                    "markdown": "m",
                    "releaseDate": "2026-01-01",
                    "releaseNotesByLocale": {"en-US": {"title": "T", "markdown": "M"}}
                }
            }),
            json!({"kind": "downloading", "version": "1.3.0"}),
            json!({"kind": "already-downloading", "version": "1.3.0", "progress": "42%"}),
            json!({"kind": "ready", "version": "1.3.0"}),
            json!({"kind": "dev-skipped"}),
            json!({"kind": "error", "message": "offline"}),
        ];
        for case in &cases {
            let _: UpdateCheckResultPayload = round_trip(case);
        }
        let ready: UpdateCheckResultPayload = round_trip(&cases[5]);
        assert_eq!(
            ready,
            UpdateCheckResultPayload::Ready {
                version: "1.3.0".to_string()
            }
        );
    }

    #[test]
    fn state_payloads_round_trip_in_declared_key_order() {
        let cases = [
            json!({"kind": "idle", "enabled": true}),
            json!({"kind": "checking", "enabled": false}),
            json!({
                "kind": "update-available",
                "enabled": true,
                "version": "2.0.0",
                "channel": "stable",
                "manualInstall": true
            }),
            json!({
                "kind": "download-progress",
                "enabled": true,
                "progress": "10%",
                "transferredBytes": 10,
                "totalBytes": 100,
                "version": "2.0.0",
                "channel": "preview"
            }),
            json!({"kind": "download-progress", "enabled": true, "progress": "0%"}),
            json!({"kind": "update-downloaded", "enabled": true, "version": "2.0.0"}),
        ];
        for case in &cases {
            let _: UpdateStatePayload = round_trip(case);
        }
    }

    #[test]
    fn unknown_kinds_and_missing_fields_are_rejected() {
        assert!(serde_json::from_value::<UpdateStatePayload>(json!({"kind": "other"})).is_err());
        assert!(
            serde_json::from_value::<UpdateStatePayload>(json!({"kind": "idle"})).is_err(),
            "enabled is required"
        );
        assert!(
            serde_json::from_value::<UpdateCheckResultPayload>(json!({"kind": "up-to-date"}))
                .is_err()
        );
    }
}
