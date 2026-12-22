//! Port of `apps/zcode-cli/packages/adapters/src/plugins/version-compare.ts`: whether an installed
//! plugin is behind the entry of its marketplace.

use serde::{Deserialize, Serialize};
use zc_libs::semver;

/// The update state of an installed plugin (`PluginUpdateStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginUpdateStatus {
    /// Nothing newer is known.
    #[serde(rename = "none")]
    None,
    /// The marketplace has a newer one.
    #[serde(rename = "update-available")]
    UpdateAvailable,
    /// The marketplace has another one that cannot be proven newer.
    #[serde(rename = "version-changed")]
    VersionChanged,
}

/// Compares an installed plugin version with the latest manifest version:
/// - both parse and the latest is greater: `update-available`,
/// - both parse and it is not greater (equal or older): `none`,
/// - one does not parse and the texts differ: `version-changed` (it cannot be proven newer),
/// - one does not parse and the texts are equal, or either is missing: `none`.
pub fn compare_plugin_versions(
    installed: Option<&str>,
    latest: Option<&str>,
) -> PluginUpdateStatus {
    let (Some(installed), Some(latest)) = (non_empty(installed), non_empty(latest)) else {
        return PluginUpdateStatus::None;
    };
    if let (Some(installed_valid), Some(latest_valid)) = (coerced(installed), coerced(latest)) {
        return if semver::gt(&latest_valid, &installed_valid) == Some(true) {
            PluginUpdateStatus::UpdateAvailable
        } else {
            PluginUpdateStatus::None
        };
    }
    if installed == latest {
        PluginUpdateStatus::None
    } else {
        PluginUpdateStatus::VersionChanged
    }
}

/// `semver.valid(semver.coerce(version) ?? version)`.
fn coerced(version: &str) -> Option<String> {
    match semver::coerce(version) {
        Some(version) => semver::valid(&version.to_string()),
        None => semver::valid(version),
    }
}

/// What [`compare_plugin_update`] compares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ComparePluginUpdateInput<'a> {
    /// The installed version.
    pub installed_version: Option<&'a str>,
    /// The pin of the installed source.
    pub installed_sha: Option<&'a str>,
    /// The version of the marketplace entry.
    pub latest_version: Option<&'a str>,
    /// The pin of the marketplace entry's source.
    pub latest_sha: Option<&'a str>,
}

/// The update state along the axis the latest entry offers: a version that can be read first, the
/// identity pin of the source when it has none. With neither, `none`: an order that cannot be
/// proven is not reported as an update.
pub fn compare_plugin_update(input: &ComparePluginUpdateInput<'_>) -> PluginUpdateStatus {
    if let Some(latest_version) = non_empty(input.latest_version) {
        return compare_plugin_versions(input.installed_version, Some(latest_version));
    }
    let Some(latest_sha) = non_empty(input.latest_sha) else {
        return PluginUpdateStatus::None;
    };
    match non_empty(input.installed_sha) {
        None => PluginUpdateStatus::VersionChanged,
        Some(installed_sha) if installed_sha == latest_sha => PluginUpdateStatus::None,
        Some(_) => PluginUpdateStatus::UpdateAvailable,
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::plugins::helpers::probe::rows;

    /// The rows `comparePluginVersions` and `comparePluginUpdate` of the original.
    #[test]
    fn versions_compare_as_the_original_compares_them() {
        let text = |input: &Value, index: usize| input[index].as_str().map(str::to_string);
        for (input, expected) in rows("comparePluginVersions", 196) {
            let status =
                compare_plugin_versions(text(&input, 0).as_deref(), text(&input, 1).as_deref());
            assert_eq!(json!(status), expected, "{input}");
        }
        for (input, expected) in rows("comparePluginUpdate", 10) {
            let status = compare_plugin_update(&ComparePluginUpdateInput {
                installed_version: text(&input, 0).as_deref(),
                installed_sha: text(&input, 1).as_deref(),
                latest_version: text(&input, 2).as_deref(),
                latest_sha: text(&input, 3).as_deref(),
            });
            assert_eq!(json!(status), expected, "{input}");
        }
    }
}
