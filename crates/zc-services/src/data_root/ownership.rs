//! Port of `packages/services/src/data-root/ownership.ts` (147 lines): reading and writing the
//! marker file of the data root, and the backup of a conflicting directory.
//!
//! Layer rule of the original: this is the only file that reads or writes the marker file; other
//! modules ask the initializer. The file system errors are `std::io` errors.

use std::io;
use std::path::Path;

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_libs::tz::Tz;
use zc_shared::data_root::{
    DATA_ROOT_MANIFEST_FILE_NAME, DATA_ROOT_MANIFEST_SCHEMA_VERSION, DATA_ROOT_PRODUCT_ID,
    DataRootManifest, ZCODE_DATA_ROOT_DIR_NAME, parse_data_root_manifest,
};

use super::types::{CorruptReason, DataRootStatus, UnownedReason};

/// `resolveDataRootDir(baseDir)`.
pub fn resolve_data_root_dir(base_dir: &str) -> String {
    join(base_dir, ZCODE_DATA_ROOT_DIR_NAME)
}

/// `path.join(directory, name)` for POSIX paths: an empty part is skipped, `.` and `..` are folded,
/// a trailing separator stays, `.` when nothing is left.
pub(super) fn join(directory: &str, name: &str) -> String {
    let joined = match (directory, name) {
        ("", only) | (only, "") => only.to_string(),
        _ => format!("{directory}/{name}"),
    };
    let absolute = joined.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            ".." if absolute => {}
            other => kept.push(other),
        }
    }
    let folded = kept.join("/");
    let trailing = if joined.ends_with('/') { "/" } else { "" };
    match (absolute, folded.is_empty()) {
        (true, true) => "/".to_string(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// `readDataRootStatus(baseDir)`:
/// - normal: the marker exists, parses, names this product and a supported format version;
/// - absent: there is no data root directory;
/// - corrupt: the marker cannot be read or parsed, or its version is higher than supported;
/// - unowned: there is no marker, or it names another product.
pub fn read_data_root_status(base_dir: &str) -> DataRootStatus {
    let root_dir = resolve_data_root_dir(base_dir);
    if !Path::new(&root_dir).exists() {
        return DataRootStatus::Absent;
    }
    let manifest_path = join(&root_dir, DATA_ROOT_MANIFEST_FILE_NAME);
    if !Path::new(&manifest_path).exists() {
        return DataRootStatus::Unowned {
            reason: UnownedReason::ManifestMissing,
            root_dir,
        };
    }
    let manifest = std::fs::read(&manifest_path)
        .ok()
        .and_then(|bytes| parse_data_root_manifest(&String::from_utf8_lossy(&bytes)));
    let Some(manifest) = manifest else {
        return DataRootStatus::Corrupt {
            reason: CorruptReason::ManifestUnreadable,
            root_dir,
        };
    };
    if manifest.schema_version > DATA_ROOT_MANIFEST_SCHEMA_VERSION {
        return DataRootStatus::Corrupt {
            reason: CorruptReason::SchemaUnsupported,
            root_dir,
        };
    }
    if manifest.product != DATA_ROOT_PRODUCT_ID {
        return DataRootStatus::Unowned {
            reason: UnownedReason::ProductMismatch,
            root_dir,
        };
    }
    DataRootStatus::Normal { manifest }
}

/// `writeDataRootManifestIntoRoot(rootDir, manifest)`: written beside its place and renamed. A
/// migration writes the marker into the staging directory, so that both arrive with one rename
/// and no legitimate root is ever without its marker.
pub fn write_data_root_manifest_into_root(
    root_dir: &str,
    manifest: &DataRootManifest,
) -> io::Result<String> {
    std::fs::create_dir_all(root_dir)?;
    let manifest_path = join(root_dir, DATA_ROOT_MANIFEST_FILE_NAME);
    let tmp_path = format!("{manifest_path}.{}.tmp", std::process::id());
    let value = serde_json::to_value(manifest)?;
    let text = format!("{}\n", zc_json::stringify::to_string_pretty(&value, 2));
    let written =
        std::fs::write(&tmp_path, text).and_then(|()| std::fs::rename(&tmp_path, &manifest_path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    written.map(|()| manifest_path)
}

/// `writeDataRootManifest(baseDir, manifest)`: an existing marker is overwritten; the caller
/// decides what that means.
pub fn write_data_root_manifest(base_dir: &str, manifest: &DataRootManifest) -> io::Result<String> {
    write_data_root_manifest_into_root(&resolve_data_root_dir(base_dir), manifest)
}

/// `yyyyMMdd-HHmmss` in local time.
fn format_backup_timestamp(ms: i64) -> String {
    let civil = Tz::local().civil_at(ms);
    format!(
        "{}{:02}{:02}-{:02}{:02}{:02}",
        civil.year, civil.month, civil.day, civil.hour, civil.minute, civil.second
    )
}

/// `forfeitDataRootByLabel(baseDir, label)`: renames the whole data root to
/// `<root>.<label>-<time>` (nothing deleted, nothing merged) and returns the new place; `None`
/// when there is no data root.
pub fn forfeit_data_root_by_label(base_dir: &str, label: &str) -> io::Result<Option<String>> {
    let root_dir = resolve_data_root_dir(base_dir);
    if !Path::new(&root_dir).exists() {
        return Ok(None);
    }
    let first = format!("{root_dir}.{label}-{}", format_backup_timestamp(now_ms()));
    let mut target = first.clone();
    let mut attempt = 1;
    while Path::new(&target).exists() {
        target = format!("{first}-{attempt}");
        attempt += 1;
        if attempt > 100 {
            return Err(io::Error::other(format!(
                "无法为冲突数据根生成唯一备份目录: {root_dir}"
            )));
        }
    }
    std::fs::rename(&root_dir, &target)?;
    Ok(Some(target))
}

/// `forfeitConflictingDataRoot(baseDir, status)`: the backup of an unowned or corrupt root.
pub fn forfeit_conflicting_data_root(
    base_dir: &str,
    status: &DataRootStatus,
) -> io::Result<Option<String>> {
    let label = match status {
        DataRootStatus::Corrupt { .. } => "corrupt",
        _ => "unowned",
    };
    forfeit_data_root_by_label(base_dir, label)
}

/// `readLegacyDataBaseDirFromSettings(legacyRoot)`: the custom base an old settings file names
/// (only to discover another source of a migration; it is not applied).
pub fn read_legacy_data_base_dir_from_settings(legacy_root: &str) -> Option<String> {
    let settings_path = Path::new(legacy_root).join("v2").join("setting.json");
    let bytes = std::fs::read(settings_path).ok()?;
    let parsed: Value = serde_json::from_str(&String::from_utf8_lossy(&bytes)).ok()?;
    let value = parsed.as_object()?.get("dataBaseDir")?.as_str()?;
    let value = value.trim_matches(is_js_whitespace);
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Node's answers for `join` of two parts (lanes/t23/path_join_probe.out). The callers hand in
    /// a base directory as the environment or a settings file writes it and one plain name, so the
    /// rows they can produce are those whose second part is a plain name; the others hold too.
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut reachable) = (0, 0);
        let (mut wrong, mut wrong_reachable) = (Vec::new(), 0);
        for line in include_str!("../../../../lanes/t23/path_join_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.len() != 2 {
                continue;
            }
            let part = |index: usize| args[index].as_str().expect("a text");
            let plain = !part(1).contains('/') && !["", ".", ".."].contains(&part(1));
            rows += 1;
            reachable += usize::from(plain);
            let answer = join(part(0), part(1));
            if row["out"] != answer.as_str() {
                wrong_reachable += usize::from(plain);
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!((rows, reachable), (1225, 210));
        assert!(
            wrong.is_empty(),
            "{} wrong, {wrong_reachable} of them reachable, first {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }
}
