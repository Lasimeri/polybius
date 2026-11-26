//! Port of `packages/shared/src/workspace-hook-trust-store-file.ts`: the single authoritative
//! schema of the workspace hook trust store file (`workspace-hook-trust-v1.json`).
//!
//! The full schema cannot live only in contracts (the CLI side, zod 3): the services layer cannot
//! depend on a package under apps and validated only a few fields by hand (the workspace
//! identity and the digest shape). A store file that is valid JSON but structurally invalid was
//! then judged corrupt by runtime/adapters (fail closed, everything blocked) while services
//! showed its digests as trusted: the UI said "trusted" and the execution layer refused forever,
//! with no common path to diagnose it. The trust store is a permission boundary, so every
//! consumer must reach the same verdict on the same file; the schema therefore lives here as the
//! single source, and contracts re-exports this module to keep its import path.
//!
//! Note: contracts and this module use two different zod instances (zod 3 and zod 4); this schema
//! must not be composed into a zod 3 schema inside contracts (it is only re-exported).
//!
//! Differences from the TypeScript:
//! - `eventAtGrant` is the type of `workspace_hook_config::WorkspaceHookEventName` (the same
//!   seven names; the schema keeps its own list, as the TypeScript does, and a test pins that
//!   the two agree).
//! - `matcherAtGrant` (`string | null`, optional) is a `Maybe<String>`; the literal fields are
//!   one-variant enums; the parse result is a tagged enum on `status`.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use zc_json::Maybe;
use zc_regex::JsRegex;
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, Schema, array, enum_, literal, number, object, string,
};

use crate::workspace_hook_config::WorkspaceHookEventName;
use crate::zcode_task_types_core::literal_tag;

/// The schema version of the trust store file.
pub const WORKSPACE_HOOK_TRUST_STORE_SCHEMA_VERSION: i64 = 1;

/// The `schemaVersion` of a trust store file: the number `1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct WorkspaceHookTrustStoreSchemaVersion;

impl Serialize for WorkspaceHookTrustStoreSchemaVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(WORKSPACE_HOOK_TRUST_STORE_SCHEMA_VERSION)
    }
}

impl<'de> Deserialize<'de> for WorkspaceHookTrustStoreSchemaVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if f64::deserialize(deserializer)? == WORKSPACE_HOOK_TRUST_STORE_SCHEMA_VERSION as f64 {
            Ok(WorkspaceHookTrustStoreSchemaVersion)
        } else {
            Err(serde::de::Error::custom(
                "expected the trust store schema version 1",
            ))
        }
    }
}

literal_tag! {
    /// The `digestAlgorithm` of a record: `"sha256"`.
    WorkspaceHookTrustDigestAlgorithm => "sha256"
}

literal_tag! {
    /// The `decision` of a record: `"trusted"`.
    WorkspaceHookTrustDecision => "trusted"
}

/// Same as contracts' `workspaceHookEventNameSchema` (the seven existing events).
fn workspace_hook_event_name_schema() -> Schema {
    enum_(&[
        "SessionStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PermissionRequest",
        "PostToolUse",
        "PostToolUseFailure",
        "Stop",
    ])
}

fn non_empty_string_schema() -> Schema {
    string().trim().min(1)
}

fn sha256_digest_schema() -> Schema {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    let regex = REGEX
        .get_or_init(|| JsRegex::new("^[a-f0-9]{64}$", "u").expect("the digest pattern is valid"))
        .clone();
    string().regex(regex)
}

fn nonnegative_integer_schema() -> Schema {
    number().int().nonnegative()
}

/// One trusted hook declaration.
pub fn workspace_hook_trust_record_schema() -> Schema {
    object([
        ("workspaceIdentity", non_empty_string_schema()),
        ("hookDeclarationDigest", sha256_digest_schema()),
        ("digestAlgorithm", literal("sha256")),
        ("decision", literal("trusted")),
        ("grantedAt", string().datetime()),
        ("lastUsedAt", string().datetime().optional()),
        ("bundleDigestAtGrant", sha256_digest_schema().optional()),
        ("eventAtGrant", workspace_hook_event_name_schema()),
        ("displayCommandAtGrant", non_empty_string_schema()),
        ("sourcePathAtGrant", non_empty_string_schema()),
        (
            "sourceDiscoveryOrderAtGrant",
            nonnegative_integer_schema().optional(),
        ),
        ("matcherAtGrant", string().nullable().optional()),
        (
            "matcherIndexAtGrant",
            nonnegative_integer_schema().optional(),
        ),
        ("hookIndexAtGrant", nonnegative_integer_schema().optional()),
        ("appVersionAtGrant", non_empty_string_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`workspace_hook_trust_record_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustRecord {
    /// The workspace the trust was granted in.
    pub workspace_identity: String,
    /// The SHA-256 of the hook declaration.
    pub hook_declaration_digest: String,
    /// Always `"sha256"`.
    pub digest_algorithm: WorkspaceHookTrustDigestAlgorithm,
    /// Always `"trusted"`.
    pub decision: WorkspaceHookTrustDecision,
    /// When trust was granted (ISO 8601).
    pub granted_at: String,
    /// When the trust was last used (ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
    /// The SHA-256 of the whole hook bundle at the time of the grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_digest_at_grant: Option<String>,
    /// The event of the hook at the time of the grant.
    pub event_at_grant: WorkspaceHookEventName,
    /// The command line shown to the user at the time of the grant.
    pub display_command_at_grant: String,
    /// The path of the configuration file at the time of the grant.
    pub source_path_at_grant: String,
    /// The discovery order of the source at the time of the grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_discovery_order_at_grant: Option<u64>,
    /// The matcher at the time of the grant (`null` for none).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub matcher_at_grant: Maybe<String>,
    /// The matcher index at the time of the grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher_index_at_grant: Option<u64>,
    /// The hook index at the time of the grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_index_at_grant: Option<u64>,
    /// The application version at the time of the grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version_at_grant: Option<String>,
}

/// The trust store file: a version and unique (identity, digest) records.
pub fn workspace_hook_trust_store_file_schema() -> Schema {
    object([
        (
            "schemaVersion",
            literal(WORKSPACE_HOOK_TRUST_STORE_SCHEMA_VERSION),
        ),
        ("records", array(workspace_hook_trust_record_schema())),
    ])
    .strict()
    .super_refine(|store, context| {
        let keys: Vec<String> = store
            .get("records")
            .and_then(Value::as_array)
            .map(|records| {
                records
                    .iter()
                    .map(|record| {
                        format!(
                            "{}\u{0}{}",
                            record["workspaceIdentity"].as_str().unwrap_or_default(),
                            record["hookDeclarationDigest"].as_str().unwrap_or_default()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let unique: HashSet<&String> = keys.iter().collect();
        if unique.len() != keys.len() {
            context.add_issue(
                IssueSpec::new(IssueCode::Custom)
                    .path(vec![PathSegment::Key("records".to_owned())])
                    .message("workspace identity and declaration digest keys must be unique"),
            );
        }
    })
}

/// The type inferred from [`workspace_hook_trust_store_file_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustStoreFile {
    /// Always 1.
    pub schema_version: WorkspaceHookTrustStoreSchemaVersion,
    /// The trusted declarations.
    pub records: Vec<WorkspaceHookTrustRecord>,
}

/// The result of reading a trust store file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum WorkspaceHookTrustStoreParseResult {
    /// `status: "ok"`: a valid file.
    #[serde(rename = "ok")]
    Ok {
        /// The parsed file.
        file: WorkspaceHookTrustStoreFile,
    },
    /// `status: "invalid"`: not JSON, or not a valid store.
    #[serde(rename = "invalid")]
    Invalid,
}

/// Parses the content of a trust store file. A JSON syntax error and a schema failure are both
/// `invalid`: they mean the same to the consumer (the file is not trustworthy and must fail
/// closed), and no partial result is ever returned.
pub fn parse_workspace_hook_trust_store_content(
    content: &str,
) -> WorkspaceHookTrustStoreParseResult {
    let Ok(parsed) = serde_json::from_str::<Value>(content) else {
        return WorkspaceHookTrustStoreParseResult::Invalid;
    };
    let Some(data) = workspace_hook_trust_store_file_schema()
        .safe_parse(&parsed)
        .data
    else {
        return WorkspaceHookTrustStoreParseResult::Invalid;
    };
    match zc_schema::typed::from_value(data) {
        Ok(file) => WorkspaceHookTrustStoreParseResult::Ok { file },
        Err(_) => WorkspaceHookTrustStoreParseResult::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use crate::workspace_hook_config::WORKSPACE_HOOK_EVENT_NAMES;

    use super::*;

    fn valid_digest() -> String {
        "a".repeat(64)
    }

    fn other_digest() -> String {
        "b".repeat(64)
    }

    fn valid_record(overrides: Value) -> Value {
        let mut record = json!({
            "workspaceIdentity": "/repo/workspace-a",
            "hookDeclarationDigest": valid_digest(),
            "digestAlgorithm": "sha256",
            "decision": "trusted",
            "grantedAt": "2026-08-17T09:00:00.000Z",
            "eventAtGrant": "SessionStart",
            "displayCommandAtGrant": "node recorder.mjs",
            "sourcePathAtGrant": ".zcode/config.json"
        });
        for (key, value) in overrides.as_object().cloned().unwrap_or_default() {
            record[key] = value;
        }
        record
    }

    fn valid_file(records: Vec<Value>) -> Value {
        json!({"schemaVersion": WORKSPACE_HOOK_TRUST_STORE_SCHEMA_VERSION, "records": records})
    }

    fn accepts(value: &Value) -> bool {
        workspace_hook_trust_store_file_schema()
            .safe_parse(value)
            .success
    }

    // From test/workspaceHookTrustStoreFile.test.ts.
    #[test]
    fn accepts_valid_complete_records() {
        let content = zc_json::stringify::to_string(&valid_file(vec![
            valid_record(json!({})),
            valid_record(
                json!({"workspaceIdentity": "/repo/other", "hookDeclarationDigest": other_digest()}),
            ),
        ]));
        let WorkspaceHookTrustStoreParseResult::Ok { file } =
            parse_workspace_hook_trust_store_content(&content)
        else {
            panic!("a valid store parses");
        };
        assert_eq!(file.records.len(), 2);
        assert_eq!(file.records[0].hook_declaration_digest, valid_digest());
        assert_eq!(
            file.records[0].event_at_grant,
            WorkspaceHookEventName::SessionStart
        );
    }

    #[test]
    fn rejects_invalid_json() {
        assert_eq!(
            parse_workspace_hook_trust_store_content("{ not json"),
            WorkspaceHookTrustStoreParseResult::Invalid
        );
        assert_eq!(
            parse_workspace_hook_trust_store_content(""),
            WorkspaceHookTrustStoreParseResult::Invalid
        );
    }

    #[test]
    fn rejects_a_missing_schema_version_and_a_wrong_one() {
        let mut file = valid_file(vec![valid_record(json!({}))]);
        file.as_object_mut()
            .expect("object")
            .remove("schemaVersion");
        assert!(!accepts(&file));
        let mut file = valid_file(vec![valid_record(json!({}))]);
        file["schemaVersion"] = json!(2);
        assert!(!accepts(&file));
    }

    #[test]
    fn rejects_records_that_are_not_an_array() {
        let mut file = valid_file(vec![]);
        file["records"] = json!("nope");
        assert!(!accepts(&file));
    }

    #[test]
    fn rejects_unknown_top_level_fields() {
        let mut file = valid_file(vec![valid_record(json!({}))]);
        file["extra"] = json!(1);
        assert!(!accepts(&file));
    }

    #[test]
    fn rejects_records_missing_a_required_field() {
        let keys = [
            "grantedAt",
            "digestAlgorithm",
            "eventAtGrant",
            "displayCommandAtGrant",
            "sourcePathAtGrant",
            "decision",
            "workspaceIdentity",
            "hookDeclarationDigest",
        ];
        for key in keys {
            let mut record = valid_record(json!({}));
            record.as_object_mut().expect("object").remove(key);
            assert!(!accepts(&valid_file(vec![record])), "{key}");
        }
    }

    #[test]
    fn rejects_an_invalid_decision_algorithm_timestamp_digest_and_event() {
        let cases = [
            json!({"decision": "maybe"}),
            json!({"digestAlgorithm": "md5"}),
            json!({"grantedAt": "yesterday"}),
            json!({"lastUsedAt": "2026-08-17"}),
            json!({"hookDeclarationDigest": "xyz"}),
            json!({"bundleDigestAtGrant": "A".repeat(64)}),
            json!({"eventAtGrant": "OnShutdown"}),
            json!({"sourceDiscoveryOrderAtGrant": -1}),
            json!({"matcherIndexAtGrant": 1.5}),
            json!({"appVersionAtGrant": "   "}),
            json!({"surprise": true}),
        ];
        for overrides in cases {
            assert!(
                !accepts(&valid_file(vec![valid_record(overrides.clone())])),
                "{overrides}"
            );
        }
    }

    #[test]
    fn rejects_duplicate_identity_and_digest_keys() {
        assert!(!accepts(&valid_file(vec![
            valid_record(json!({})),
            valid_record(json!({}))
        ])));
        assert!(accepts(&valid_file(vec![
            valid_record(json!({})),
            valid_record(json!({"hookDeclarationDigest": other_digest()})),
            valid_record(json!({"workspaceIdentity": "/repo/b"})),
        ])));
    }

    #[test]
    fn the_duplicate_issue_is_a_custom_issue_on_records() {
        let error = workspace_hook_trust_store_file_schema()
            .parse(&valid_file(vec![
                valid_record(json!({})),
                valid_record(json!({})),
            ]))
            .expect_err("duplicates are rejected");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            r#"[{"code":"custom","path":["records"],"message":"workspace identity and declaration digest keys must be unique"}]"#
        );
    }

    #[test]
    fn optional_fields_and_a_null_matcher_round_trip() {
        // Keys in schema order: a zod parse outputs the shape order, so only an input in that
        // order serializes back byte for byte.
        let record = json!({
            "workspaceIdentity": "/repo/workspace-a",
            "hookDeclarationDigest": valid_digest(),
            "digestAlgorithm": "sha256",
            "decision": "trusted",
            "grantedAt": "2026-08-17T09:00:00.000Z",
            "lastUsedAt": "2026-08-18T10:00:00.000Z",
            "bundleDigestAtGrant": other_digest(),
            "eventAtGrant": "SessionStart",
            "displayCommandAtGrant": "node recorder.mjs",
            "sourcePathAtGrant": ".zcode/config.json",
            "sourceDiscoveryOrderAtGrant": 0,
            "matcherAtGrant": null,
            "matcherIndexAtGrant": 2,
            "hookIndexAtGrant": 3,
            "appVersionAtGrant": "1.2.3"
        });
        let file = valid_file(vec![record.clone()]);
        let content = zc_json::stringify::to_string(&file);
        let WorkspaceHookTrustStoreParseResult::Ok { file: parsed } =
            parse_workspace_hook_trust_store_content(&content)
        else {
            panic!("a valid store parses");
        };
        let typed = &parsed.records[0];
        assert_eq!(typed.matcher_at_grant, Maybe::Null);
        assert_eq!(typed.source_discovery_order_at_grant, Some(0));
        assert_eq!(typed.hook_index_at_grant, Some(3));
        assert_eq!(
            zc_json::stringify::stringify(&parsed).expect("serializes"),
            content
        );
    }

    #[test]
    fn an_absent_matcher_stays_absent_and_a_string_matcher_is_kept() {
        let content = zc_json::stringify::to_string(&valid_file(vec![
            valid_record(json!({})),
            valid_record(
                json!({"hookDeclarationDigest": other_digest(), "matcherAtGrant": "Bash"}),
            ),
        ]));
        let WorkspaceHookTrustStoreParseResult::Ok { file } =
            parse_workspace_hook_trust_store_content(&content)
        else {
            panic!("a valid store parses");
        };
        assert_eq!(file.records[0].matcher_at_grant, Maybe::Absent);
        assert_eq!(
            file.records[1].matcher_at_grant,
            Maybe::Value("Bash".to_owned())
        );
        assert_eq!(
            zc_json::stringify::stringify(&file).expect("serializes"),
            content
        );
    }

    #[test]
    fn the_result_serializes_with_its_status_tag() {
        assert_eq!(
            zc_json::stringify::stringify(&WorkspaceHookTrustStoreParseResult::Invalid)
                .expect("serializes"),
            r#"{"status":"invalid"}"#
        );
    }

    #[test]
    fn the_event_list_is_the_one_of_the_hook_configuration() {
        let schema = workspace_hook_event_name_schema();
        let names: Vec<String> = match schema.kind() {
            zc_schema::Kind::Enum(values) => values.clone(),
            other => panic!("an enum schema, not {other:?}"),
        };
        assert_eq!(names, WORKSPACE_HOOK_EVENT_NAMES.to_vec());
        let mut object = Map::new();
        for name in WORKSPACE_HOOK_EVENT_NAMES {
            object.insert("eventAtGrant".to_owned(), Value::String(name.to_owned()));
            let record = valid_record(Value::Object(object.clone()));
            let parsed = workspace_hook_trust_record_schema()
                .parse(&record)
                .expect("every event name is accepted");
            let typed: WorkspaceHookTrustRecord =
                zc_schema::typed::from_value(parsed).expect("typed");
            assert_eq!(
                zc_json::stringify::stringify(&typed.event_at_grant).expect("serializes"),
                format!("\"{name}\"")
            );
        }
    }
}
