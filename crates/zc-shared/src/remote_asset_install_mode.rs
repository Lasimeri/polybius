//! Port of `packages/shared/src/remoteAssetInstallMode.ts`: how assets reach a remote target.

use serde::{Deserialize, Serialize};

/// Every install mode, in the order of the TypeScript tuple.
pub const REMOTE_ASSET_INSTALL_MODES: [RemoteAssetInstallMode; 2] = [
    RemoteAssetInstallMode::LocalDownloadUpload,
    RemoteAssetInstallMode::RemoteDownload,
];

/// One of [`REMOTE_ASSET_INSTALL_MODES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RemoteAssetInstallMode {
    /// `"local-download-upload"`: download on this machine, then upload to the target.
    #[serde(rename = "local-download-upload")]
    LocalDownloadUpload,
    /// `"remote-download"`: the target downloads by itself.
    #[serde(rename = "remote-download")]
    RemoteDownload,
}

impl RemoteAssetInstallMode {
    /// The mode as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            RemoteAssetInstallMode::LocalDownloadUpload => "local-download-upload",
            RemoteAssetInstallMode::RemoteDownload => "remote-download",
        }
    }
}

/// The mode used when a target names none.
pub const DEFAULT_REMOTE_ASSET_INSTALL_MODE: RemoteAssetInstallMode =
    RemoteAssetInstallMode::LocalDownloadUpload;

/// `remote-download` when requested, the default otherwise.
pub fn normalize_remote_asset_install_mode(
    mode: Option<RemoteAssetInstallMode>,
) -> RemoteAssetInstallMode {
    if mode == Some(RemoteAssetInstallMode::RemoteDownload) {
        RemoteAssetInstallMode::RemoteDownload
    } else {
        DEFAULT_REMOTE_ASSET_INSTALL_MODE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // From test/remoteAssetInstallMode.test.ts (the schema cases belong to validation.rs).
    #[test]
    fn defaults_missing_mode_to_local_download_upload() {
        assert_eq!(
            normalize_remote_asset_install_mode(None),
            DEFAULT_REMOTE_ASSET_INSTALL_MODE
        );
        assert_eq!(
            normalize_remote_asset_install_mode(Some(RemoteAssetInstallMode::LocalDownloadUpload)),
            RemoteAssetInstallMode::LocalDownloadUpload
        );
        assert_eq!(
            normalize_remote_asset_install_mode(Some(RemoteAssetInstallMode::RemoteDownload)),
            RemoteAssetInstallMode::RemoteDownload
        );
    }

    #[test]
    fn wire_names_match_serde() {
        for mode in REMOTE_ASSET_INSTALL_MODES {
            assert_eq!(
                serde_json::to_value(mode).expect("serializes"),
                serde_json::Value::String(mode.as_str().to_owned())
            );
        }
    }
}
