//! Port of `packages/shared/src/official-glm-model-id.ts`: the canonical ids of the official GLM
//! models.

/// The canonical ids, in the order of the TypeScript list.
const CANONICAL_IDS: [&str; 22] = [
    "GLM-5.3",
    "GLM-5.3-Flash",
    "GLM-5V-Turbo",
    "GLM-5.2",
    "GLM-5.1",
    "GLM-5.1-Highspeed",
    "GLM-5",
    "GLM-5-Turbo",
    "GLM-4.7",
    "GLM-4.7-FlashX",
    "GLM-4.7-Flash",
    "GLM-4.6",
    "GLM-4.5-Air",
    "GLM-4.5",
    "GLM-4.6V",
    "GLM-4.6V-Flash",
    "GLM-4.6V-FlashX",
    "GLM-4.1V-Thinking-FlashX",
    "GLM-4.1V-Thinking-Flash",
    "GLM-4-FlashX-250414",
    "GLM-4-Flash-250414",
    "GLM-4V-Flash",
];

/// The list of canonical ids of the official GLM models.
pub const OFFICIAL_GLM_MODEL_IDS: &[&str] = &CANONICAL_IDS;

/// The canonical spelling of an official GLM model id, matched without regard to case; any other
/// id is returned as it is. Only for the official model list and the one-way migration entry; not
/// for registry comparison or general request rewriting.
pub fn normalize_official_glm_model_id(model_id: &str) -> &str {
    let lower = model_id.to_lowercase();
    CANONICAL_IDS
        .iter()
        .copied()
        .find(|canonical| canonical.to_lowercase() == lower)
        .unwrap_or(model_id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    // From test/official-glm-model-id.test.ts ("only normalizes known models, guesses no unknown
    // suffix"); the migration half of that test belongs to legacy_model_provider_identity.rs.
    #[test]
    fn normalizes_only_known_models() {
        let cases = [
            ("glm-5.3-FLASH", "GLM-5.3-Flash"),
            ("glm-4.7-flashx", "GLM-4.7-FlashX"),
            ("glm-future-preview", "glm-future-preview"),
            ("vendor/glm-5.3-flash", "vendor/glm-5.3-flash"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_official_glm_model_id(input), expected, "{input}");
        }
    }

    #[test]
    fn canonical_ids_map_to_themselves_and_are_distinct_ignoring_case() {
        let mut seen = HashSet::new();
        for id in OFFICIAL_GLM_MODEL_IDS {
            assert_eq!(normalize_official_glm_model_id(id), *id);
            assert!(seen.insert(id.to_lowercase()), "{id} repeats");
        }
        assert_eq!(OFFICIAL_GLM_MODEL_IDS.len(), 22);
    }

    #[test]
    fn an_upper_case_id_returns_the_canonical_spelling() {
        assert_eq!(
            normalize_official_glm_model_id("GLM-4.6V-FLASHX"),
            "GLM-4.6V-FlashX"
        );
        assert_eq!(normalize_official_glm_model_id(""), "");
    }
}
