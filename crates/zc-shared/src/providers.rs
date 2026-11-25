//! Port of `packages/shared/src/providers.ts`: the single source of truth of the ZCode agent
//! providers.

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::enum_;

/// Every ZCode agent provider.
///
/// The type `ZCodeProvider` and the runtime schema `zcodeProviderSchema` both derive from it, so
/// that no inline `z.enum([...])` copy drifts when a provider is added or removed. This module
/// depends only on zod (a leaf), so validation / zcode-protocol can import it without a cycle.
pub const ZCODE_PROVIDERS: [ZCodeProvider; 1] = [ZCodeProvider::Glm];

/// `z.enum(ZCODE_PROVIDERS)`.
pub fn zcode_provider_schema() -> Schema {
    let names: Vec<&str> = ZCODE_PROVIDERS.iter().map(|p| p.as_str()).collect();
    enum_(&names)
}

/// One of [`ZCODE_PROVIDERS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeProvider {
    /// `"glm"`
    #[serde(rename = "glm")]
    Glm,
}

impl ZCodeProvider {
    /// The provider as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            ZCodeProvider::Glm => "glm",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn schema_accepts_exactly_the_providers() {
        let schema = zcode_provider_schema();
        assert_eq!(schema.parse(&json!("glm")).expect("accepted"), json!("glm"));
        assert!(!schema.safe_parse(&json!("openai")).success);
        assert_eq!(
            serde_json::to_value(ZCodeProvider::Glm).expect("serializes"),
            json!("glm")
        );
    }
}
