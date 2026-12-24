//! Port of `packages/shared/src/source-server/compatibility.ts`: the compatibility manifest of
//! a source server and the comparison of product versions.
//!
//! Differences from the TypeScript:
//! - The bundler constant `__ZCODE_MIN_COMPATIBLE_VERSION__` is the compile-time environment
//!   variable `ZCODE_MIN_COMPATIBLE_VERSION` (as `version.rs` does for `ZCODE_VERSION`).
//! - `String.prototype.localeCompare` of two prerelease identifiers (only `0-9A-Za-z-` reach
//!   it) is the ICU root collation restricted to those characters: hyphen before digits before
//!   letters, letters compared case-insensitively first, then lower case before upper case.
//!   Vectors pinned with bun in `lanes/q1/pin_compat.ts`.
//! - Version arithmetic returns the JavaScript `number` (`f64`); callers look at its sign.

use std::cmp::Ordering;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use zc_regex::JsRegex;
use zc_schema::Schema;
use zc_schema::schema::{literal, object, string};

use crate::errors::SharedError;
use crate::version::ZCODE_VERSION;

/// The oldest version this build can talk to.
pub const ZCODE_MIN_COMPATIBLE_VERSION: &str = match option_env!("ZCODE_MIN_COMPATIBLE_VERSION") {
    Some(version) => version,
    None => ZCODE_VERSION,
};

/// The first version of the remote service that supports the device card stop / restart
/// contract (`zcode stop --wait` and friends, RDLC-01); the desktop gates on it. It is the first
/// release that contains the contract, 3.17.0. It does not raise the minimum compatible
/// version.
///
/// Bug history: it was 3.16.2 (a root version placeholder) and then 3.16.3 (assuming the next
/// release would contain the contract). v3.16.3 was actually released from a release branch
/// without the contract, so both values named released versions that do not support it: an old
/// CLI treated `stop --wait` as an ack-style stop and `restart` as a Core-only swap, the desktop
/// never got the final state and reported failure, while the remote had already stopped or
/// swapped Core. A version number cannot tell a development build from a released build of the
/// same number, so the value is the real first release; development builds show the control
/// disabled until the root version reaches 3.17.0.
pub const SOURCE_SERVER_LIFECYCLE_CONTROL_MIN_VERSION: &str = "3.17.0";

/// The schema of [`CompatibilityManifest`].
pub fn compatibility_manifest_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("productVersion", string().trim().min(1)),
        ("minCompatibleVersion", string().trim().min(1)),
    ])
    .strict()
}

/// What a build says about its version and the oldest version it accepts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompatibilityManifest {
    /// Always `1`.
    pub schema_version: u64,
    /// The product version.
    pub product_version: String,
    /// The oldest compatible version.
    pub min_compatible_version: String,
}

/// Builds and validates a manifest; the versions default to this build's.
pub fn create_compatibility_manifest(
    product_version: Option<&str>,
    min_compatible_version: Option<&str>,
) -> Result<CompatibilityManifest, SharedError> {
    let value = compatibility_manifest_schema().parse(&serde_json::json!({
        "schemaVersion": 1,
        "productVersion": product_version.unwrap_or(ZCODE_VERSION),
        "minCompatibleVersion": min_compatible_version.unwrap_or(ZCODE_MIN_COMPATIBLE_VERSION),
    }))?;
    Ok(zc_schema::typed::from_value(value)?)
}

/// This build's manifest.
pub static ZCODE_COMPATIBILITY_MANIFEST: LazyLock<CompatibilityManifest> = LazyLock::new(|| {
    create_compatibility_manifest(None, None)
        .expect("ZCODE_VERSION and ZCODE_MIN_COMPATIBLE_VERSION are non-empty build constants")
});

struct ParsedVersion {
    major: f64,
    minor: f64,
    patch: f64,
    prerelease: Vec<String>,
}

static VERSION_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(
        r"^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$",
        "u",
    )
    .expect("VERSION_PATTERN is a valid pattern")
});

fn parse_version(value: &str) -> Result<ParsedVersion, SharedError> {
    let trimmed = value.trim_matches(zc_json::number::is_js_whitespace);
    let captures = VERSION_PATTERN
        .captures(trimmed)
        .ok_or_else(|| SharedError::message(format!("Invalid compatibility version: {value}")))?;
    let number = |index: usize| {
        captures
            .get(index)
            .map_or(f64::NAN, |m| zc_json::number::parse_js_number(m.as_str()))
    };
    Ok(ParsedVersion {
        major: number(1),
        minor: number(2),
        patch: number(3),
        prerelease: captures
            .get(4)
            .map(|m| m.as_str().split('.').map(str::to_owned).collect())
            .unwrap_or_default(),
    })
}

fn is_numeric_identifier(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The primary collation weight of an identifier character.
fn primary_weight(c: char) -> (u8, u32) {
    if c.is_ascii_digit() {
        (1, c as u32)
    } else if c.is_ascii_alphabetic() {
        (2, c.to_ascii_lowercase() as u32)
    } else if c == '-' {
        (0, 0)
    } else {
        (3, c as u32)
    }
}

/// `left.localeCompare(right)` for identifiers made of `0-9A-Za-z-`.
fn locale_compare(left: &str, right: &str) -> f64 {
    let primary = left
        .chars()
        .map(primary_weight)
        .cmp(right.chars().map(primary_weight));
    let ordering = primary.then_with(|| {
        // Tertiary level: lower case sorts before upper case.
        left.chars()
            .map(|c| c.is_ascii_uppercase())
            .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
    });
    match ordering {
        Ordering::Less => -1.0,
        Ordering::Equal => 0.0,
        Ordering::Greater => 1.0,
    }
}

fn compare_identifier(left: &str, right: &str) -> f64 {
    let left_numeric = is_numeric_identifier(left);
    let right_numeric = is_numeric_identifier(right);
    if left_numeric && right_numeric {
        return zc_json::number::parse_js_number(left) - zc_json::number::parse_js_number(right);
    }
    if left_numeric != right_numeric {
        return if left_numeric { -1.0 } else { 1.0 };
    }
    locale_compare(left, right)
}

/// Compares two product versions (semver with an optional `v` prefix and build suffix): a
/// negative number when `left` is older, positive when newer, zero when equal.
pub fn compare_compatibility_versions(left: &str, right: &str) -> Result<f64, SharedError> {
    let a = parse_version(left)?;
    let b = parse_version(right)?;
    for (x, y) in [(a.major, b.major), (a.minor, b.minor), (a.patch, b.patch)] {
        if x != y {
            return Ok(x - y);
        }
    }
    if a.prerelease.is_empty() || b.prerelease.is_empty() {
        return Ok(if a.prerelease.len() == b.prerelease.len() {
            0.0
        } else if a.prerelease.is_empty() {
            1.0
        } else {
            -1.0
        });
    }
    let length = a.prerelease.len().max(b.prerelease.len());
    for index in 0..length {
        match (a.prerelease.get(index), b.prerelease.get(index)) {
            (Some(left_identifier), Some(right_identifier)) => {
                let comparison = compare_identifier(left_identifier, right_identifier);
                if comparison != 0.0 {
                    return Ok(comparison);
                }
            }
            (None, None) => return Ok(0.0),
            (None, Some(_)) => return Ok(-1.0),
            (Some(_), None) => return Ok(1.0),
        }
    }
    Ok(0.0)
}

/// Which end of a connection runs the newer version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerNewerEndpoint {
    /// `"controller"`
    Controller,
    /// `"server"`
    Server,
    /// `"equal"`
    Equal,
}

/// Which end must be upgraded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceServerUpgradeTarget {
    /// `"controller"`
    Controller,
    /// `"server"`
    Server,
}

/// The verdict of [`evaluate_source_server_compatibility`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerCompatibilityResult {
    /// Whether the older end satisfies the newer end's minimum.
    pub compatible: bool,
    /// Whether the versions differ.
    pub update_available: bool,
    /// The newer end.
    pub newer_endpoint: SourceServerNewerEndpoint,
    /// The end to upgrade, when incompatible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_target: Option<SourceServerUpgradeTarget>,
    /// The newer product version.
    pub newer_version: String,
    /// The older product version.
    pub older_version: String,
    /// The minimum the newer end requires.
    pub required_minimum_version: String,
}

/// Decides whether a controller and a server can work together.
pub fn evaluate_source_server_compatibility(
    controller: &CompatibilityManifest,
    server: &CompatibilityManifest,
) -> Result<SourceServerCompatibilityResult, SharedError> {
    let comparison =
        compare_compatibility_versions(&controller.product_version, &server.product_version)?;
    let newer_endpoint = if comparison > 0.0 {
        SourceServerNewerEndpoint::Controller
    } else if comparison < 0.0 {
        SourceServerNewerEndpoint::Server
    } else {
        SourceServerNewerEndpoint::Equal
    };
    let (newer, older) = if comparison >= 0.0 {
        (controller, server)
    } else {
        (server, controller)
    };
    let compatible =
        compare_compatibility_versions(&older.product_version, &newer.min_compatible_version)?
            >= 0.0;
    Ok(SourceServerCompatibilityResult {
        compatible,
        update_available: comparison != 0.0,
        newer_endpoint,
        upgrade_target: (!compatible).then_some(if comparison >= 0.0 {
            SourceServerUpgradeTarget::Server
        } else {
            SourceServerUpgradeTarget::Controller
        }),
        newer_version: newer.product_version.clone(),
        older_version: older.product_version.clone(),
        required_minimum_version: newer.min_compatible_version.clone(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
        let asked = node_rows::judge(node_rows::DEFAULT, reach, |left, right| {
            locale_compare(left, right).total_cmp(&0.0)
        });
        assert_eq!(asked, 78);
    }

    fn sign(left: &str, right: &str) -> i32 {
        let value = compare_compatibility_versions(left, right).expect("valid versions");
        if value > 0.0 {
            1
        } else if value < 0.0 {
            -1
        } else {
            0
        }
    }

    // Printed by `./x js lanes/q1/pin_compat.ts`.
    #[test]
    fn comparison_matches_bun() {
        let cases = [
            ("1.0.0-alpha", "1.0.0-Beta", -1),
            ("1.0.0-a", "1.0.0-A", -1),
            ("1.0.0-A", "1.0.0-a", 1),
            ("1.0.0-rc-1", "1.0.0-rc1", -1),
            ("1.0.0-a-b", "1.0.0-ab", -1),
            ("1.0.0-Zeta", "1.0.0-alpha", 1),
            ("1.0.0-x1", "1.0.0-x10", -1),
            ("1.0.0-x9", "1.0.0-x10", 1),
            ("1.0.0-1", "1.0.0-alpha", -1),
            ("1.0.0-alpha.1", "1.0.0-alpha", 1),
            ("1.0.0-alpha.2", "1.0.0-alpha.10", -1),
            ("1.0.0", "1.0.0-rc.1", 1),
            ("v3.17.0+build.5", "3.17.0", 0),
            ("3.16.3", "3.17.0", -1),
            ("10.0.0", "9.9.9", 1),
            ("1.0.0-ab", "1.0.0-aB", -1),
            ("1.0.0-a-", "1.0.0-a", 1),
            ("1.0.0--", "1.0.0-0", 1),
        ];
        for (left, right, expected) in cases {
            assert_eq!(sign(left, right), expected, "{left} vs {right}");
        }
        assert_eq!(
            compare_compatibility_versions("1.0", "1.0.0")
                .expect_err("invalid")
                .to_string(),
            "Invalid compatibility version: 1.0"
        );
    }

    fn manifest(product: &str, min: &str) -> CompatibilityManifest {
        create_compatibility_manifest(Some(product), Some(min)).expect("valid manifest")
    }

    #[test]
    fn evaluation_matches_bun() {
        let result = evaluate_source_server_compatibility(
            &manifest("3.17.0", "3.16.0"),
            &manifest("3.15.9", "3.10.0"),
        )
        .expect("valid");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&result).expect("serializes")),
            r#"{"compatible":false,"updateAvailable":true,"newerEndpoint":"controller","upgradeTarget":"server","newerVersion":"3.17.0","olderVersion":"3.15.9","requiredMinimumVersion":"3.16.0"}"#
        );
        let result = evaluate_source_server_compatibility(
            &manifest("3.16.1", "3.16.0"),
            &manifest("3.17.0", "3.16.0"),
        )
        .expect("valid");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&result).expect("serializes")),
            r#"{"compatible":true,"updateAvailable":true,"newerEndpoint":"server","newerVersion":"3.17.0","olderVersion":"3.16.1","requiredMinimumVersion":"3.16.0"}"#
        );
    }

    #[test]
    fn manifest_schema_trims_and_is_strict() {
        let parsed = compatibility_manifest_schema()
            .parse(&json!({"schemaVersion": 1, "productVersion": " 1.0.0 ",
                "minCompatibleVersion": "1.0.0"}))
            .expect("accepted");
        assert_eq!(parsed["productVersion"], json!("1.0.0"));
        assert!(
            !compatibility_manifest_schema()
                .safe_parse(&json!({"schemaVersion": 1, "productVersion": "1",
                "minCompatibleVersion": "1", "x": 1}))
                .success
        );
        assert_eq!(ZCODE_COMPATIBILITY_MANIFEST.product_version, ZCODE_VERSION);
        assert!(create_compatibility_manifest(Some("  "), None).is_err());
    }
}
