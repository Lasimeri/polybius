//! Port of `apps/zcode-cli/packages/contracts/src/model/content-protection.ts`: model content
//! protection (generic host vocabulary).

use serde::{Deserialize, Serialize};

/// Host-issued atomicity marker for protected model content. Values are opaque policy
/// identifiers owned by whichever authority verified the tool that produced the content; the
/// generic host pipeline only compares them for equality (registry wiring, budget gates, hook
/// projection). Domain semantics (what the marker protects, how to attest it) live with the
/// owning producer.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelContentProtection {
    /// The opaque policy identifier.
    pub kind: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_marker_crosses_json_as_a_plain_object() {
        let value = json!({ "kind": "attested-readonly" });
        let marker: ModelContentProtection = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(marker.kind, "attested-readonly");
        assert_eq!(serde_json::to_value(&marker).unwrap(), value);
        assert_eq!(marker.clone(), marker);
    }
}
