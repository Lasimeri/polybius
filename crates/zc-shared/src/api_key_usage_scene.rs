//! Port of `packages/shared/src/api-key-usage-scene.ts`: the purposes an API key is created for.
//!
//! The TypeScript `as const` object becomes the struct [`ApiKeyUsageScene`] with one field per
//! key (snake_case), held in the constant [`API_KEY_USAGE_SCENE`]; the union of its values is the
//! enum [`ApiKeyCreationUsageScene`], which crosses JSON as the bare number.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The usage scenes, one field per key of the TypeScript object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiKeyUsageScene {
    /// `CODING_PLAN: 1`
    pub coding_plan: ApiKeyCreationUsageScene,
    /// `STANDARD: 2`
    pub standard: ApiKeyCreationUsageScene,
}

/// The purpose a key is created for; independent of `keyType`, and without the values 3 and -1
/// that exist only for legacy mapping and as a cache sentinel.
pub const API_KEY_USAGE_SCENE: ApiKeyUsageScene = ApiKeyUsageScene {
    coding_plan: ApiKeyCreationUsageScene::CodingPlan,
    standard: ApiKeyCreationUsageScene::Standard,
};

/// One value of [`API_KEY_USAGE_SCENE`]: `1 | 2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiKeyCreationUsageScene {
    /// `1`
    CodingPlan,
    /// `2`
    Standard,
}

impl ApiKeyCreationUsageScene {
    /// The number the scene has on the wire.
    pub fn as_i64(self) -> i64 {
        match self {
            ApiKeyCreationUsageScene::CodingPlan => 1,
            ApiKeyCreationUsageScene::Standard => 2,
        }
    }

    /// The scene for a wire number, `None` for any other number.
    pub fn from_i64(value: i64) -> Option<Self> {
        match value {
            1 => Some(ApiKeyCreationUsageScene::CodingPlan),
            2 => Some(ApiKeyCreationUsageScene::Standard),
            _ => None,
        }
    }
}

impl Serialize for ApiKeyCreationUsageScene {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.as_i64())
    }
}

impl<'de> Deserialize<'de> for ApiKeyCreationUsageScene {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = i64::deserialize(deserializer)?;
        ApiKeyCreationUsageScene::from_i64(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid API key usage scene {value}")))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn scenes_cross_json_as_numbers() {
        assert_eq!(
            serde_json::to_value(API_KEY_USAGE_SCENE.coding_plan).expect("serializes"),
            json!(1)
        );
        assert_eq!(
            serde_json::to_value(API_KEY_USAGE_SCENE.standard).expect("serializes"),
            json!(2)
        );
        let back: ApiKeyCreationUsageScene =
            serde_json::from_value(json!(2)).expect("2 is a scene");
        assert_eq!(back, ApiKeyCreationUsageScene::Standard);
        assert!(serde_json::from_value::<ApiKeyCreationUsageScene>(json!(3)).is_err());
        assert!(serde_json::from_value::<ApiKeyCreationUsageScene>(json!(-1)).is_err());
    }
}
