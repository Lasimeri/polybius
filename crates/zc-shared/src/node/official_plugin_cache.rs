//! Port of `packages/shared/src/node/officialPluginCache.ts`: the official plugins seeded into
//! the plugin cache.
//!
//! `localeCompare` (with `{ numeric: true, sensitivity: "base" }` for versions) is the ICU root
//! order of ASCII: punctuation before digits before letters, letters without case; the numeric
//! option compares digit runs by value. The scan blocks instead of awaiting.

use std::cmp::Ordering;
use std::path::Path;

use serde::{Deserialize, Serialize};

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

fn join(directory: &str, name: &str) -> String {
    Path::new(directory)
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn directory_names(path: &str) -> Option<Vec<String>> {
    let entries = std::fs::read_dir(path).ok()?;
    Some(
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect(),
    )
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
        versions.sort_by(|left, right| locale_compare(right, left, true));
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
    roots.sort_by(|left, right| locale_compare(&left.name, &right.name, false));
    roots
}

fn is_transient_cache_entry_name(name: &str) -> bool {
    name.contains(".backup") || name.contains(".seed-lock") || name.contains(".tmp-")
}

/// The ICU root primary rank of a non-digit character.
fn primary_rank(c: char) -> (u32, u32) {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(index) = PUNCTUATION.find(c) {
        return (0, index as u32);
    }
    if c.is_ascii_digit() {
        return (1, c as u32);
    }
    if c.is_ascii_alphabetic() {
        return (2, c.to_ascii_lowercase() as u32);
    }
    (3, c as u32)
}

/// One collation element: a digit run (numeric mode) or a single character.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Element {
    Char((u32, u32)),
    Number(usize, String),
}

fn elements(text: &str, numeric: bool) -> Vec<Element> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if numeric && c.is_ascii_digit() {
            let mut digits = String::from(c);
            while let Some(next) = chars.peek().copied().filter(char::is_ascii_digit) {
                digits.push(next);
                chars.next();
            }
            let trimmed = digits.trim_start_matches('0').to_owned();
            out.push(Element::Number(trimmed.len(), trimmed));
        } else {
            out.push(Element::Char(primary_rank(c)));
        }
    }
    out
}

/// `left.localeCompare(right)`; `numeric` adds `{ numeric: true, sensitivity: "base" }`
/// (no case level).
fn locale_compare(left: &str, right: &str, numeric: bool) -> Ordering {
    let primary = elements(left, numeric).cmp(&elements(right, numeric));
    if numeric {
        return primary;
    }
    primary.then_with(|| {
        left.chars()
            .map(|c| c.is_ascii_uppercase())
            .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_sort_number_aware_descending() {
        let mut versions = vec!["1.2.0", "1.10.0", "1.9.3", "2.0.0-beta"];
        versions.sort_by(|left, right| locale_compare(right, left, true));
        assert_eq!(versions, ["2.0.0-beta", "1.10.0", "1.9.3", "1.2.0"]);
        assert!(is_transient_cache_entry_name("1.0.0.backup-1"));
        assert!(is_transient_cache_entry_name("x.tmp-3"));
        assert!(!is_transient_cache_entry_name("1.0.0"));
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
