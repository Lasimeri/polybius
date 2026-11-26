//! Port of `packages/shared/src/source-server/release.ts`: the release descriptor of the source
//! server, the runtime asset settings and the offline import result.
//!
//! Differences from the TypeScript:
//! - The refine of the runtime mirror parses with `zc_net::url::Url`, which does not apply the
//!   UTS 46 host mapping (only the scheme, credentials, query and fragment are read, so nothing
//!   depends on it). A value that does not parse fails the refine; in the TypeScript `new URL`
//!   throws out of the refine there (the preceding `.url()` check already reports the value).
//! - The issues of the `superRefine` checks keep the TypeScript key order (`code`, `path`,
//!   `message`).

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_net::url::Url;
use zc_regex::JsRegex;
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, Schema, array, enum_, literal, number, object, string,
};

/// The release targets of the source server.
pub const SOURCE_SERVER_RELEASE_TARGETS: [&str; 4] =
    ["linux-x64", "linux-arm64", "darwin-x64", "darwin-arm64"];
/// The file name of the release descriptor.
pub const SOURCE_SERVER_RELEASE_DESCRIPTOR_FILE_NAME: &str = "source-server-release.json";

/// How release artifacts are addressed.
pub fn source_server_artifact_policy_schema() -> Schema {
    enum_(&["release-versioned", "development-content-addressed"])
}

/// The type inferred from [`source_server_artifact_policy_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceServerArtifactPolicy {
    /// `"release-versioned"`
    ReleaseVersioned,
    /// `"development-content-addressed"`
    DevelopmentContentAddressed,
}

/// One of [`SOURCE_SERVER_RELEASE_TARGETS`].
pub fn source_server_release_target_schema() -> Schema {
    enum_(&SOURCE_SERVER_RELEASE_TARGETS)
}

/// The type inferred from [`source_server_release_target_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceServerReleaseTarget {
    /// `"linux-x64"`
    LinuxX64,
    /// `"linux-arm64"`
    LinuxArm64,
    /// `"darwin-x64"`
    DarwinX64,
    /// `"darwin-arm64"`
    DarwinArm64,
}

fn http_prefix_regex() -> &'static JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX.get_or_init(|| JsRegex::new(r"^https?:\/\/", "u").expect("the http prefix is valid"))
}

fn release_url_schema() -> Schema {
    string().trim().min(1).refine(
        |value| {
            let value = value.as_str().unwrap_or_default();
            if http_prefix_regex().is_match(value) {
                return true;
            }
            !value.starts_with('/')
                && !value.contains('\\')
                && value
                    .split('/')
                    .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
        },
        "Source Server release URL must be HTTP(S) or a safe relative path",
    )
}

fn custom_issue(path: Vec<PathSegment>, message: impl Into<String>) -> IssueSpec {
    IssueSpec::new(IssueCode::Custom)
        .path(path)
        .message(message)
}

fn sha256_regex() -> JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX
        .get_or_init(|| JsRegex::new("^[a-f0-9]{64}$", "u").expect("the sha256 pattern is valid"))
        .clone()
}

/// One archive of a release.
pub fn source_server_release_archive_schema() -> Schema {
    object([
        ("target", source_server_release_target_schema()),
        ("version", string().trim().min(1)),
        ("fileName", string().trim().min(1)),
        ("sha256", string().regex(sha256_regex())),
        ("sizeBytes", number().int().positive()),
        ("urls", array(release_url_schema()).min(1)),
    ])
    .strict()
    .super_refine(|archive, context| {
        let expected_file_name = format!(
            "zcode-server-{}.tar.gz",
            archive["target"].as_str().unwrap_or_default()
        );
        if archive["fileName"].as_str() != Some(expected_file_name.as_str()) {
            context.add_issue(custom_issue(
                vec![PathSegment::Key("fileName".to_owned())],
                format!("Source Server release fileName must be {expected_file_name}"),
            ));
        }
    })
}

/// The type inferred from [`source_server_release_archive_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerReleaseArchive {
    /// The target.
    pub target: SourceServerReleaseTarget,
    /// The version.
    pub version: String,
    /// `zcode-server-<target>.tar.gz`.
    pub file_name: String,
    /// The SHA-256 of the archive.
    pub sha256: String,
    /// The archive size.
    pub size_bytes: u64,
    /// The download URLs (HTTP(S) or safe relative paths).
    pub urls: Vec<String>,
}

/// The release descriptor.
pub fn source_server_release_descriptor_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("version", string().trim().min(1)),
        (
            "archives",
            array(source_server_release_archive_schema()).min(1),
        ),
    ])
    .strict()
    .super_refine(|descriptor, context| {
        let version = descriptor["version"].as_str();
        let mut targets: HashSet<String> = HashSet::new();
        let archives = descriptor["archives"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for (index, archive) in archives.iter().enumerate() {
            if archive["version"].as_str() != version {
                context.add_issue(custom_issue(
                    vec![
                        PathSegment::Key("archives".to_owned()),
                        PathSegment::Index(index),
                        PathSegment::Key("version".to_owned()),
                    ],
                    "Source Server archive version must match descriptor version",
                ));
            }
            let target = archive["target"].as_str().unwrap_or_default().to_owned();
            if targets.contains(&target) {
                context.add_issue(custom_issue(
                    vec![
                        PathSegment::Key("archives".to_owned()),
                        PathSegment::Index(index),
                        PathSegment::Key("target".to_owned()),
                    ],
                    format!("Duplicate Source Server release target: {target}"),
                ));
            }
            targets.insert(target);
        }
    })
}

/// The type inferred from [`source_server_release_descriptor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceServerReleaseDescriptor {
    /// Always 1.
    pub schema_version: i64,
    /// The version.
    pub version: String,
    /// The archives (one per target).
    pub archives: Vec<SourceServerReleaseArchive>,
}

fn is_plain_http_mirror(value: &Value) -> bool {
    let Ok(url) = Url::parse(value.as_str().unwrap_or_default()) else {
        return false;
    };
    url.is_http()
        && url.username().is_empty()
        && url.password().is_empty()
        && url.search().is_empty()
        && url.hash().is_empty()
}

/// #68: the network policy of runtime assets is a controller setting and takes no part in the
/// workspace or remote route identity.
pub fn remote_runtime_asset_settings_schema() -> Schema {
    object([
        ("mode", enum_(&["online", "offline"])),
        (
            "baseUrl",
            string()
                .trim()
                .url()
                .refine(
                    is_plain_http_mirror,
                    "Runtime mirror must be an HTTP(S) URL without credentials, query or fragment",
                )
                .optional(),
        ),
    ])
    .strict()
}

/// Whether runtime assets are downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteRuntimeAssetMode {
    /// `"online"`
    Online,
    /// `"offline"`
    Offline,
}

/// The type inferred from [`remote_runtime_asset_settings_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRuntimeAssetSettings {
    /// Online or offline.
    pub mode: RemoteRuntimeAssetMode,
    /// The runtime mirror.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
}

/// The result of an offline runtime import.
pub fn offline_runtime_import_result_schema() -> Schema {
    object([
        ("version", string().min(1)),
        (
            "targets",
            array(source_server_release_target_schema()).min(1),
        ),
    ])
    .strict()
}

/// The type inferred from [`offline_runtime_import_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineRuntimeImportResult {
    /// The imported version.
    pub version: String,
    /// The imported targets.
    pub targets: Vec<SourceServerReleaseTarget>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn archive(target: &str, version: &str) -> Value {
        json!({
            "target": target, "version": version,
            "fileName": format!("zcode-server-{target}.tar.gz"),
            "sha256": "a".repeat(64), "sizeBytes": 10,
            "urls": ["https://cdn.example/a.tgz", "releases/1.0/a.tgz"]
        })
    }

    #[test]
    fn descriptors_check_versions_targets_and_file_names() {
        let schema = source_server_release_descriptor_schema();
        let valid = json!({"schemaVersion": 1, "version": "1.0",
                           "archives": [archive("linux-x64", "1.0"), archive("darwin-arm64", "1.0")]});
        let parsed = schema.parse(&valid).expect("valid");
        let typed: SourceServerReleaseDescriptor =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let invalid = json!({"schemaVersion": 1, "version": "1.0",
                             "archives": [archive("linux-x64", "1.1"), archive("linux-x64", "1.0")]});
        let error = schema.parse(&invalid).expect_err("invalid");
        let messages: Vec<&str> = error
            .issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect();
        assert_eq!(
            messages,
            [
                "Source Server archive version must match descriptor version",
                "Duplicate Source Server release target: linux-x64"
            ]
        );
        let mut wrong_name = archive("linux-x64", "1.0");
        wrong_name["fileName"] = json!("other.tgz");
        let error = source_server_release_archive_schema()
            .parse(&wrong_name)
            .expect_err("wrong file name");
        assert_eq!(
            error.issues[0].message,
            "Source Server release fileName must be zcode-server-linux-x64.tar.gz"
        );
        for bad_url in ["/abs", "a/../b", "a\\b", "a//b"] {
            let mut bad = archive("linux-x64", "1.0");
            bad["urls"] = json!([bad_url]);
            assert!(
                !source_server_release_archive_schema()
                    .safe_parse(&bad)
                    .success,
                "{bad_url}"
            );
        }
    }

    // Values printed by the original under `./x js lanes/o1/pin3.ts`.
    #[test]
    fn runtime_mirrors_must_be_plain_http() {
        let schema = remote_runtime_asset_settings_schema();
        let accepted = [
            ("https://mirror.example/", "https://mirror.example/"),
            (" http://m.example/a ", "http://m.example/a"),
        ];
        for (input, output) in accepted {
            let parsed = schema
                .parse(&json!({"mode": "online", "baseUrl": input}))
                .expect("valid mirror");
            assert_eq!(parsed["baseUrl"], json!(output));
        }
        for input in [
            "https://u@mirror.example",
            "https://m.example/?q",
            "https://m.example/#x",
            "ftp://m.example",
        ] {
            let error = schema
                .parse(&json!({"mode": "online", "baseUrl": input}))
                .expect_err("rejected mirror");
            assert_eq!(
                error.issues[0].message,
                "Runtime mirror must be an HTTP(S) URL without credentials, query or fragment",
                "{input}"
            );
        }
        let parsed = offline_runtime_import_result_schema()
            .parse(&json!({"version": "1", "targets": ["darwin-x64"]}))
            .expect("valid");
        let typed: OfflineRuntimeImportResult =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }
}
