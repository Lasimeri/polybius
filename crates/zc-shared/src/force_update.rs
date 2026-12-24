//! Port of `packages/shared/src/forceUpdate.ts`: whether the running version is below the
//! minimal version the server requires.
//!
//! `localeCompare` of two prerelease identifiers is the ICU root order of the identifier
//! characters (hyphen before digits before letters, letters first without case, then lower case
//! first), as in `source_server/compatibility.rs`.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;

use crate::coding_plan_subscription::ForceUpdateConfig;

/// A required update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForceUpdateRequirement {
    /// The running version.
    pub current_version: String,
    /// The minimal version.
    pub minimal_version: String,
}

struct ParsedSemver {
    major: f64,
    minor: f64,
    patch: f64,
    prerelease: Vec<String>,
}

fn digits(text: &str) -> Option<f64> {
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| zc_json::number::parse_js_number(text))
}

fn is_identifier_text(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

fn parse_semver(version: &str) -> Option<ParsedSemver> {
    let trimmed = version.trim_matches(is_js_whitespace);
    let normalized = match trimmed.chars().next() {
        Some('v' | 'V') => &trimmed[1..],
        _ => trimmed,
    };
    // Remote configuration may send only a major version ("45") or major.minor ("4.5"); strict
    // semver (X.Y.Z) parsing would return null and never trigger the requirement, so the
    // standard form and the padded forms are tried in turn, accepting the server's shorthand.
    let (core, build) = match normalized.split_once('+') {
        Some((core, build)) => (core, Some(build)),
        None => (normalized, None),
    };
    if build.is_some_and(|build| !is_identifier_text(build)) {
        return None;
    }
    let (numbers, prerelease) = match core.split_once('-') {
        Some((numbers, prerelease)) => (numbers, Some(prerelease)),
        None => (core, None),
    };
    if prerelease.is_some_and(|prerelease| !is_identifier_text(prerelease)) {
        return None;
    }
    let parts: Vec<&str> = numbers.split('.').collect();
    match parts.as_slice() {
        [major, minor, patch] => Some(ParsedSemver {
            major: digits(major)?,
            minor: digits(minor)?,
            patch: digits(patch)?,
            prerelease: prerelease
                .map(|prerelease| prerelease.split('.').map(str::to_owned).collect())
                .unwrap_or_default(),
        }),
        // The padded forms carry no prerelease or build suffix.
        [major] if prerelease.is_none() && build.is_none() => Some(ParsedSemver {
            major: digits(major)?,
            minor: 0.0,
            patch: 0.0,
            prerelease: Vec::new(),
        }),
        [major, minor] if prerelease.is_none() && build.is_none() => Some(ParsedSemver {
            major: digits(major)?,
            minor: digits(minor)?,
            patch: 0.0,
            prerelease: Vec::new(),
        }),
        _ => None,
    }
}

fn primary_weight(c: char) -> (u8, u32) {
    if c == '-' {
        (0, 0)
    } else if c.is_ascii_digit() {
        (1, c as u32)
    } else if c.is_ascii_alphabetic() {
        (2, c.to_ascii_lowercase() as u32)
    } else {
        (3, c as u32)
    }
}

fn locale_compare(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(primary_weight)
        .cmp(right.chars().map(primary_weight))
        .then_with(|| {
            left.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
        })
}

fn sign(ordering: Ordering) -> i32 {
    match ordering {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn compare_prerelease(left: &[String], right: &[String]) -> i32 {
    match (left.is_empty(), right.is_empty()) {
        (true, true) => return 0,
        (true, false) => return 1,
        (false, true) => return -1,
        (false, false) => {}
    }
    let length = left.len().max(right.len());
    for index in 0..length {
        let (Some(left_part), Some(right_part)) = (left.get(index), right.get(index)) else {
            return if left.get(index).is_none() { -1 } else { 1 };
        };
        match (digits(left_part), digits(right_part)) {
            (Some(a), Some(b)) => {
                if a != b {
                    return if a > b { 1 } else { -1 };
                }
            }
            (Some(_), None) => return -1,
            (None, Some(_)) => return 1,
            (None, None) => {
                let delta = sign(locale_compare(left_part, right_part));
                if delta != 0 {
                    return delta;
                }
            }
        }
    }
    0
}

/// Compares two versions: `-1`, `0` or `1`; `None` when either does not parse.
pub fn compare_semver_versions(left_version: &str, right_version: &str) -> Option<i32> {
    let left = parse_semver(left_version)?;
    let right = parse_semver(right_version)?;
    for (a, b) in [
        (left.major, right.major),
        (left.minor, right.minor),
        (left.patch, right.patch),
    ] {
        if a != b {
            return Some(if a > b { 1 } else { -1 });
        }
    }
    Some(compare_prerelease(&left.prerelease, &right.prerelease))
}

/// The input of [`resolve_force_update_requirement`].
#[derive(Debug, Clone, Copy)]
pub struct ResolveForceUpdateRequirementParams<'a> {
    /// The running version.
    pub current_version: &'a str,
    /// The force update configuration, when the server sent one.
    pub force_update: Option<&'a ForceUpdateConfig>,
}

/// The required update, when the running version is below the server's minimal version.
pub fn resolve_force_update_requirement(
    params: ResolveForceUpdateRequirementParams<'_>,
) -> Option<ForceUpdateRequirement> {
    let minimal_version = params
        .force_update
        .map(|config| config.minimal_version.trim_matches(is_js_whitespace))
        .filter(|version| !version.is_empty())?;
    let comparison = compare_semver_versions(params.current_version, minimal_version)?;
    if comparison >= 0 {
        return None;
    }
    Some(ForceUpdateRequirement {
        current_version: params.current_version.to_owned(),
        minimal_version: minimal_version.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original's pattern lets only `0-9A-Za-z-` into a part of a prerelease, and a part can be
    /// empty: the pairs of the record that hold nothing else.
    #[test]
    fn prerelease_parts_stand_in_the_order_of_node() {
        use crate::plugin_store_ordering::node_rows;
        let reach = |part: &str| {
            let mut bytes = part.bytes();
            bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        };
        let asked = node_rows::judge(node_rows::DEFAULT, reach, locale_compare);
        assert_eq!(asked, 78);
    }

    fn resolve(current: &str, minimal: Option<&str>) -> Option<ForceUpdateRequirement> {
        let config = minimal.map(|minimal_version| ForceUpdateConfig {
            minimal_version: minimal_version.to_owned(),
        });
        resolve_force_update_requirement(ResolveForceUpdateRequirementParams {
            current_version: current,
            force_update: config.as_ref(),
        })
    }

    // From test/forceUpdate.test.ts.
    #[test]
    fn requirements() {
        assert_eq!(resolve("3.1.7", None), None);
        assert_eq!(
            resolve("3.9.9", Some("4.0.0")),
            Some(ForceUpdateRequirement {
                current_version: "3.9.9".to_owned(),
                minimal_version: "4.0.0".to_owned(),
            })
        );
        assert_eq!(resolve("4.0.0", Some("4.0.0")), None);
        assert_eq!(resolve("4.0.1", Some("4.0.0")), None);
        assert_eq!(resolve("3.1.7", Some("latest")), None);
        assert!(resolve("3.1.7", Some("45")).is_some());
        assert!(resolve("4.4.9", Some("4.5")).is_some());
        assert_eq!(resolve("v4.5.0", Some(" 4.5 ")), None);
    }

    #[test]
    fn prereleases_follow_semver() {
        assert_eq!(compare_semver_versions("4.0.0-beta.1", "4.0.0"), Some(-1));
        assert_eq!(
            compare_semver_versions("4.0.0-beta.2", "4.0.0-beta.1"),
            Some(1)
        );
        assert_eq!(
            compare_semver_versions("4.0.0-alpha", "4.0.0-Beta"),
            Some(-1)
        );
        assert_eq!(compare_semver_versions("1.0", "x"), None);
        assert_eq!(compare_semver_versions("1.0.0+build.1", "1.0.0"), Some(0));
    }
}
