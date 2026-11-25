//! Port of `packages/shared/src/data-root.ts`: the ZCodium user data root (`~/.zcodium`) and the
//! contract of its ownership file.
//!
//! It is isolated from the `~/.zcode` namespace of the official ZCode client; neither side reads
//! or writes the other. The old value `.zcode` is only for one-off migration logic; the project
//! level `.zcode` directory of a workspace (project skills / commands / plugins / config)
//! belongs to the project namespace and is not affected by this constant.
//!
//! The ownership file `{base}/.zcodium/.zcodium-root.json` is the only basis of a data root's
//! legitimacy:
//! - present, parsable, matching product, supported schemaVersion: reused;
//! - missing / product mismatch: unowned (backed up first to make way);
//! - unparsable / schemaVersion too new: corrupt (never silently reused).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;

/// The name of the data root directory.
pub const ZCODE_DATA_ROOT_DIR_NAME: &str = ".zcodium";
/// The old name of the data root directory.
pub const LEGACY_ZCODE_DATA_ROOT_DIR_NAME: &str = ".zcode";

/// The ownership file name; it lives in the data root (not in `v2/`), so clearing data does not
/// reset ownership.
pub const DATA_ROOT_MANIFEST_FILE_NAME: &str = ".zcodium-root.json";

/// The format version of the ownership file / layout. A higher version read back counts as
/// corrupt (no downgrade reads).
pub const DATA_ROOT_MANIFEST_SCHEMA_VERSION: i64 = 1;

/// The product family id of the ownership file.
///
/// The product appId family value (without the Preview channel suffix): Preview and release
/// share the data root and recognise each other's ownership; channel isolation is out of scope
/// for now (see docs/specs/zcodium-data-root.md).
pub const DATA_ROOT_PRODUCT_ID: &str = "dev.zcodium.app";

/// Who created the data root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataRootManifestCreatedBy {
    /// `"desktop"`
    Desktop,
    /// `"cli"`
    Cli,
    /// `"server"`
    Server,
}

/// How the data was migrated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataRootManifestMigrationMode {
    /// `"copy"`
    Copy,
    /// `"import"`
    Import,
}

/// The migration that filled the data root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootManifestMigration {
    /// The absolute path of the old root it came from (diagnostics only; the user home prefix
    /// is masked when shown).
    pub from: String,
    /// When it happened.
    pub at: String,
    /// How.
    pub mode: DataRootManifestMigrationMode,
}

/// The ownership file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRootManifest {
    /// The product family.
    pub product: String,
    /// The format version.
    pub schema_version: i64,
    /// Who created it.
    pub created_by: DataRootManifestCreatedBy,
    /// When.
    pub created_at: String,
    /// The first product version that saw it.
    pub first_seen_version: String,
    /// The migration that filled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<DataRootManifestMigration>,
}

fn non_empty_string(record: &Map<String, Value>, key: &str) -> Option<String> {
    record
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim_matches(is_js_whitespace).is_empty())
        .map(str::to_owned)
}

/// Parses and validates the ownership file content (pure, no I/O). `None` means unparsable or
/// invalid fields (the caller treats it as corrupt). A `schemaVersion` outside the `i64` range
/// counts as invalid.
pub fn parse_data_root_manifest(raw: &str) -> Option<DataRootManifest> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let record = parsed.as_object()?;
    let product = non_empty_string(record, "product")?;
    let schema_version = record.get("schemaVersion")?.as_f64()?;
    if !zc_json::number::is_integer(schema_version)
        || schema_version.abs() > i64::MAX as f64
    {
        return None;
    }
    let created_by = match record.get("createdBy").and_then(Value::as_str) {
        Some("desktop") => DataRootManifestCreatedBy::Desktop,
        Some("cli") => DataRootManifestCreatedBy::Cli,
        Some("server") => DataRootManifestCreatedBy::Server,
        _ => return None,
    };
    let created_at = non_empty_string(record, "createdAt")?;
    let first_seen_version = non_empty_string(record, "firstSeenVersion")?;
    let migration = match record.get("migration") {
        None => None,
        Some(migration) => {
            let migration = migration.as_object()?;
            let from = non_empty_string(migration, "from")?;
            let at = non_empty_string(migration, "at")?;
            let mode = match migration.get("mode").and_then(Value::as_str) {
                Some("copy") => DataRootManifestMigrationMode::Copy,
                Some("import") => DataRootManifestMigrationMode::Import,
                _ => return None,
            };
            Some(DataRootManifestMigration { from, at, mode })
        }
    };
    Some(DataRootManifest {
        product,
        // Checked above: an integer within the i64 range.
        schema_version: schema_version as i64,
        created_by,
        created_at,
        first_seen_version,
        migration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_manifests_and_rejects_invalid_ones() {
        let valid = r#"{"product":"dev.zcodium.app","schemaVersion":1,"createdBy":"cli","createdAt":"2026-01-01","firstSeenVersion":"1.0.0","migration":{"from":"/home/u/.zcode","at":"2026-01-02","mode":"copy"},"extra":true}"#;
        let manifest = parse_data_root_manifest(valid).expect("valid");
        assert_eq!(manifest.created_by, DataRootManifestCreatedBy::Cli);
        assert_eq!(
            manifest.migration.as_ref().map(|m| m.mode),
            Some(DataRootManifestMigrationMode::Copy)
        );
        assert_eq!(
            serde_json::to_string(&manifest).expect("serializes"),
            r#"{"product":"dev.zcodium.app","schemaVersion":1,"createdBy":"cli","createdAt":"2026-01-01","firstSeenVersion":"1.0.0","migration":{"from":"/home/u/.zcode","at":"2026-01-02","mode":"copy"}}"#
        );
        let invalid = [
            "not json",
            "[]",
            r#"{"product":" ","schemaVersion":1,"createdBy":"cli","createdAt":"a","firstSeenVersion":"b"}"#,
            r#"{"product":"p","schemaVersion":1.5,"createdBy":"cli","createdAt":"a","firstSeenVersion":"b"}"#,
            r#"{"product":"p","schemaVersion":1,"createdBy":"web","createdAt":"a","firstSeenVersion":"b"}"#,
            r#"{"product":"p","schemaVersion":1,"createdBy":"cli","createdAt":"a","firstSeenVersion":"b","migration":{"from":"x","at":"y","mode":"move"}}"#,
        ];
        for raw in invalid {
            assert_eq!(parse_data_root_manifest(raw), None, "{raw}");
        }
        let float_integer = r#"{"product":"p","schemaVersion":2.0,"createdBy":"server","createdAt":"a","firstSeenVersion":"b"}"#;
        assert_eq!(
            parse_data_root_manifest(float_integer).map(|m| m.schema_version),
            Some(2)
        );
    }
}
