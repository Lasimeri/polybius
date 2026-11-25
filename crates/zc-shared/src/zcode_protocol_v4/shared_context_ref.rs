//! Port of `packages/shared/src/zcode-protocol-v4/shared-context-ref.ts`: a reference to an
//! imported shared context.
//!
//! The literal `kind` is the one-variant enum [`SharedContextRefKind`].

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, literal, object, string};

/// The schema of a shared context reference.
pub fn shared_context_ref_schema() -> Schema {
    object([
        ("kind", literal("shared_context_import")),
        ("context_id", string().trim().min(1)),
    ])
    .strict()
}

/// The literal `kind` of [`SharedContextRef`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SharedContextRefKind {
    /// `"shared_context_import"`
    #[default]
    #[serde(rename = "shared_context_import")]
    SharedContextImport,
}

/// The type inferred from [`shared_context_ref_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedContextRef {
    /// Always `"shared_context_import"`.
    pub kind: SharedContextRefKind,
    /// The trimmed, non-empty context id.
    pub context_id: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn round_trips_and_trims_the_id() {
        let parsed = shared_context_ref_schema()
            .parse(&json!({"kind": "shared_context_import", "context_id": " ctx_1 "}))
            .expect("valid reference");
        assert_eq!(
            parsed,
            json!({"kind": "shared_context_import", "context_id": "ctx_1"})
        );
        let typed: SharedContextRef =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(typed.context_id, "ctx_1");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
    }

    #[test]
    fn rejects_blank_ids_unknown_keys_and_other_kinds() {
        let schema = shared_context_ref_schema();
        let rejected = [
            json!({"kind": "shared_context_import", "context_id": "  "}),
            json!({"kind": "shared_context_import", "context_id": "a", "x": 1}),
            json!({"kind": "other", "context_id": "a"}),
        ];
        for value in rejected {
            assert!(!schema.safe_parse(&value).success, "{value}");
        }
        assert!(
            serde_json::from_value::<SharedContextRef>(json!({"kind": "other", "context_id": "a"}))
                .is_err()
        );
    }
}
