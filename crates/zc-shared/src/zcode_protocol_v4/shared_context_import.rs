//! Port of `packages/shared/src/zcode-protocol-v4/shared-context-import.ts`: the persisted
//! provenance of a shared-context import (`snapshot.sharedContextImport`).
//!
//! Differences from the TypeScript:
//! - `new URL(value)` is `zc_net::url::Url::parse`, and `url.search` / `url.hash` / `url.pathname`
//!   are its accessors of the same names.
//! - The pathname test `/^\/cn\/share\/[^/]+$/u` is written out: the fixed prefix followed by a
//!   non-empty rest without a slash.
//! - The union is an untagged enum: the V2 state is tried first, then the legacy state.

use serde::{Deserialize, Serialize};
use zc_net::url::Url;
use zc_schema::{Schema, enum_, object, string, union};

/// Whether `value` is an http(s) URL without query and fragment whose path is
/// `/cn/share/<code>`.
fn is_canonical_share_url(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    (url.scheme() == "https" || url.scheme() == "http")
        && url.search().is_empty()
        && url.hash().is_empty()
        && url
            .pathname()
            .strip_prefix("/cn/share/")
            .is_some_and(|code| !code.is_empty() && !code.contains('/'))
}

/// The V2 state of a shared-context import.
///
/// `shareUrl` is hard-bound to `/cn/share/<code>`. If the domain changes, or the English site
/// `/share/<code>` becomes canonical, the persisted provenance of existing sessions will fail
/// this check (it is local persistence, not wire, so it is not covered by the "tolerate on
/// responses" discipline). When the canonical URL shape really changes, a legacy branch that
/// accepts the old shape must be added here first, the way
/// `legacySharedContextImportStateSchema` does it.
fn shared_context_import_v2_state_schema() -> Schema {
    object([
        ("contextId", string().trim().min(1)),
        ("title", string().trim().min(1)),
        (
            "shareUrl",
            string().url().refine(
                |value| value.as_str().is_some_and(is_canonical_share_url),
                "shareUrl must use the canonical /cn/share/<code> path",
            ),
        ),
        (
            "status",
            enum_(&["pending", "reserved", "attached", "discarded"]),
        ),
    ])
    .strict()
}

fn legacy_shared_context_import_state_schema() -> Schema {
    object([("title", string().trim().min(1))]).strict()
}

/// The persisted provenance of a shared-context import: the V2 state or the legacy state.
pub fn shared_context_import_state_schema() -> Schema {
    union(vec![
        shared_context_import_v2_state_schema(),
        legacy_shared_context_import_state_schema(),
    ])
}

/// The lifecycle of an import (`status` of the V2 state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SharedContextImportV2Status {
    /// Reserved by nobody yet.
    Pending,
    /// Reserved for the next send.
    Reserved,
    /// Attached to a message.
    Attached,
    /// Discarded by the user.
    Discarded,
}

/// The V2 state of a shared-context import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedContextImportV2State {
    /// The context id.
    pub context_id: String,
    /// The title of the share.
    pub title: String,
    /// The canonical `/cn/share/<code>` URL.
    pub share_url: String,
    /// The lifecycle of the import.
    pub status: SharedContextImportV2Status,
}

/// The legacy state: a title only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacySharedContextImportState {
    /// The title of the share.
    pub title: String,
}

/// The type inferred from [`shared_context_import_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SharedContextImportState {
    /// The V2 state.
    V2(SharedContextImportV2State),
    /// The legacy state.
    Legacy(LegacySharedContextImportState),
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn v2(url: &str, status: &str) -> Value {
        json!({
            "contextId": "context-1",
            "title": "share title",
            "shareUrl": url,
            "status": status
        })
    }

    #[test]
    fn accepts_the_persisted_handover_lifecycle() {
        let schema = shared_context_import_state_schema();
        for status in ["pending", "reserved", "attached", "discarded"] {
            let sample = v2("https://zcode.z.ai/cn/share/code-1", status);
            let parsed = schema.parse(&sample).expect("valid");
            assert_eq!(parsed, sample);
            let typed: SharedContextImportState =
                zc_schema::typed::from_value(parsed).expect("typed");
            assert!(matches!(typed, SharedContextImportState::V2(_)));
            assert_eq!(
                zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
                zc_json::stringify::to_string(&sample)
            );
        }
    }

    #[test]
    fn accepts_the_legacy_title_only_state() {
        let schema = shared_context_import_state_schema();
        let parsed = schema
            .parse(&json!({"title": "  padded  "}))
            .expect("legacy");
        assert_eq!(parsed, json!({"title": "padded"}));
        let typed: SharedContextImportState = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(
            typed,
            SharedContextImportState::Legacy(LegacySharedContextImportState {
                title: "padded".to_owned()
            })
        );
    }

    #[test]
    fn rejects_non_canonical_urls_and_unknown_fields() {
        let schema = shared_context_import_state_schema();
        let rejected = [
            "https://share.example.com/share/code-1",
            "https://zcode.z.ai/cn/share/",
            "https://zcode.z.ai/cn/share/a/b",
            "https://zcode.z.ai/cn/share/code-1?x=1",
            "https://zcode.z.ai/cn/share/code-1#top",
            "ftp://zcode.z.ai/cn/share/code-1",
            "not a url",
        ];
        for url in rejected {
            assert!(!schema.safe_parse(&v2(url, "pending")).success, "{url}");
        }
        let mut extra = v2("https://zcode.z.ai/cn/share/code-1", "pending");
        extra["markdown"] = json!("must-not-cross-projection");
        assert!(!schema.safe_parse(&extra).success);
        assert!(
            schema
                .safe_parse(&v2("http://localhost:3000/cn/share/x", "pending"))
                .success
        );
        assert!(
            !schema
                .safe_parse(&v2("https://zcode.z.ai/cn/share/code-1", "other"))
                .success
        );
    }
}
