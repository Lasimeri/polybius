//! Port of `packages/shared/src/node/officialPluginCache.ts`: the official plugins seeded into
//! the plugin cache.
//!
//! The scan blocks instead of awaiting.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use zc_libs::locale_compare::{CompareOptions, Sensitivity, locale_compare};

use crate::plugin_marketplaces::ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID;

/// One seeded official plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPluginCacheRoot {
    /// The cache directory name, which is the official plugin name.
    pub name: String,
    /// The usable version directories in number-aware descending order; the first is the
    /// latest version.
    pub version_roots: Vec<String>,
}

/// `path.join(directory, name)` for POSIX paths: an empty part is skipped, `.` and `..` are folded,
/// a trailing separator stays, `.` when nothing is left.
fn join(directory: &str, name: &str) -> String {
    let joined = match (directory, name) {
        ("", only) | (only, "") => only.to_owned(),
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
        (true, true) => "/".to_owned(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

/// The directories below `path`, sorted by the bytes of their names as node's readdir gives them.
fn directory_names(path: &str) -> Option<Vec<String>> {
    let entries = std::fs::read_dir(path).ok()?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    Some(names)
}

/// Scans `<plugins storage>/cache/zcode-plugins-official/<name>/<version>/`. The CLI seeds the
/// built-in official plugins here without an installed_plugins.json record, so services that
/// only read install records would miss them. Version directories skip the CLI's backups, seed
/// locks and temporary directories, and sort number-aware descending, the same choice as the
/// CLI's fallback.
pub fn scan_official_plugin_cache_roots(plugin_storage_root: &str) -> Vec<OfficialPluginCacheRoot> {
    let cache_root = join(
        &join(plugin_storage_root, "cache"),
        ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID,
    );
    let Some(plugin_names) = directory_names(&cache_root) else {
        return Vec::new();
    };
    let mut roots: Vec<OfficialPluginCacheRoot> = Vec::new();
    for name in plugin_names {
        let plugin_dir = join(&cache_root, &name);
        let Some(mut versions) = directory_names(&plugin_dir) else {
            continue;
        };
        versions.retain(|version| !is_transient_cache_entry_name(version));
        versions.sort_by(|left, right| compare_versions(right, left));
        let version_roots: Vec<String> = versions
            .iter()
            .map(|version| join(&plugin_dir, version))
            .collect();
        if !version_roots.is_empty() {
            roots.push(OfficialPluginCacheRoot {
                name,
                version_roots,
            });
        }
    }
    roots.sort_by(|left, right| compare_names(&left.name, &right.name));
    roots
}

fn is_transient_cache_entry_name(name: &str) -> bool {
    name.contains(".backup") || name.contains(".seed-lock") || name.contains(".tmp-")
}

/// `left.localeCompare(right, undefined, { numeric: true, sensitivity: "base" })`.
fn compare_versions(left: &str, right: &str) -> Ordering {
    let options = CompareOptions {
        numeric: true,
        sensitivity: Sensitivity::Base,
        ..CompareOptions::default()
    };
    locale_compare(left, right, options)
}

/// `left.localeCompare(right)`.
fn compare_names(left: &str, right: &str) -> Ordering {
    locale_compare(left, right, CompareOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_store_ordering::node_rows;

    /// A name of a directory can hold every character but the slash and U+0000.
    fn directory_name(text: &str) -> bool {
        !matches!(text, "" | "." | "..") && !text.contains(['/', '\0'])
    }

    #[test]
    fn plugin_names_stand_in_the_order_of_node() {
        let asked = node_rows::judge(node_rows::DEFAULT, directory_name, compare_names);
        assert_eq!(asked, 2024);
    }

    #[test]
    fn versions_stand_in_the_order_of_node() {
        let asked = node_rows::judge(node_rows::NUMERIC_BASE, directory_name, compare_versions);
        assert_eq!(asked, 2024);
    }

    #[test]
    fn versions_sort_number_aware_descending() {
        let mut versions = vec!["1.2.0", "1.10.0", "1.9.3", "2.0.0-beta"];
        versions.sort_by(|left, right| compare_versions(right, left));
        assert_eq!(versions, ["2.0.0-beta", "1.10.0", "1.9.3", "1.2.0"]);
        assert!(is_transient_cache_entry_name("1.0.0.backup-1"));
        assert!(is_transient_cache_entry_name("x.tmp-3"));
        assert!(!is_transient_cache_entry_name("1.0.0"));
    }

    /// The rows of site `cache` of lanes/t23/listing_order_probe.out: versions that compare equal
    /// stay in the order of node's sorted listing.
    #[test]
    fn the_order_of_a_listing_equals_the_original() {
        let base = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("official-plugin-order-{}", std::process::id()));
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/listing_order_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
            if row["site"] != "cache" {
                continue;
            }
            rows += 1;
            let root = base.join(row["case"].as_str().expect("a case"));
            for file in row["files"].as_array().expect("files") {
                let path = root.join(file[0].as_str().expect("a path"));
                std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
                std::fs::write(path, "").expect("write");
            }
            let root_text = root.to_string_lossy();
            let answer = serde_json::to_value(scan_official_plugin_cache_roots(&root_text))
                .expect("the answer is JSON");
            assert_eq!(
                answer.to_string().replace(&*root_text, "SCRATCH"),
                row["out"].to_string(),
                "{}",
                row["case"]
            );
        }
        assert_eq!(rows, 2);
        std::fs::remove_dir_all(&base).expect("cleaned up");
    }

    /// Node's answers for `join` of two parts (lanes/t23/path_join_probe.out). The callers hand in
    /// a storage root as the environment writes it and one plain name, so the rows they can
    /// produce are those whose second part is a plain name; the others hold too.
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut reachable) = (0, 0);
        let (mut wrong, mut wrong_reachable) = (Vec::new(), 0);
        for line in include_str!("../../../../lanes/t23/path_join_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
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

    #[test]
    fn scans_seeded_plugins() {
        let base = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("official-plugin-cache-{}", std::process::id()));
        let cache = base
            .join("cache")
            .join(ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID);
        for dir in [
            "pdf/1.2.0",
            "pdf/1.10.0",
            "pdf/1.10.0.backup",
            "browser-use/0.1.0",
            "empty",
        ] {
            std::fs::create_dir_all(cache.join(dir)).expect("created");
        }
        let roots = scan_official_plugin_cache_roots(&base.to_string_lossy());
        let names: Vec<&str> = roots.iter().map(|root| root.name.as_str()).collect();
        assert_eq!(names, ["browser-use", "pdf"]);
        assert!(roots[1].version_roots[0].ends_with("1.10.0"));
        assert_eq!(roots[1].version_roots.len(), 2);
        assert!(scan_official_plugin_cache_roots("/nonexistent-zcode-root").is_empty());
        std::fs::remove_dir_all(&base).expect("cleaned up");
    }
}
