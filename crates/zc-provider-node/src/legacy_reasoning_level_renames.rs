//! Port of `packages/provider-node/src/legacy-reasoning-level-renames.ts`: the one-time rename
//! table of reasoning levels (`legacy_reasoning_level.rs` reads it).

/// One built-in model rule whose reasoning level `"disabled"` used to have another name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyReasoningLevelRename {
    /// The `modelMatch` the built-in rule had before the pattern was simplified.
    pub model_match: &'static str,
    /// The `modelMatch` the built-in rule has now.
    pub simplified_model_match: &'static str,
    /// The old name of the level (`"off"` or `"nothink"`).
    pub old_level: &'static str,
}

/// The rename list. The selectors must match the built-in rules exactly; models are not guessed
/// by name.
pub const LEGACY_REASONING_LEVEL_RENAMES: &[LegacyReasoningLevelRename] = &[
    LegacyReasoningLevelRename {
        model_match: r".*glm-5(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-5.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*GLM-5\.2(?:[.\-:/\[].*)?",
        simplified_model_match: r".*GLM-5\.2.*",
        old_level: "nothink",
    },
    LegacyReasoningLevelRename {
        model_match: r".*GLM-5-Turbo(?:[.\-:/\[].*)?",
        simplified_model_match: r".*GLM-5-Turbo.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-5\.1(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-5\.1.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-5\.1-highspeed(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-5\.1-highspeed.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-5v-turbo(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-5v-turbo.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-4\.7(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-4\.7.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-4\.7-flashx(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-4\.7-flashx.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-4\.7-flash(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-4\.7-flash.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-4\.6(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-4\.6.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-4\.5(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-4\.5.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*glm-4\.5-air(?:[.\-:/\[].*)?",
        simplified_model_match: r".*glm-4\.5-air.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*kimi-k2\.7-code(?:[.\-:/\[].*)?",
        simplified_model_match: r".*kimi-k2\.7-code.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*kimi-k2\.6(?:[.\-:/\[].*)?",
        simplified_model_match: r".*kimi-k2\.6.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*kimi-k2\.5(?:[.\-:/\[].*)?",
        simplified_model_match: r".*kimi-k2\.5.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*deepseek-v4-flash(?:[.\-:/\[].*)?",
        simplified_model_match: r".*deepseek-v4-flash.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*deepseek-v4-pro(?:[.\-:/\[].*)?",
        simplified_model_match: r".*deepseek-v4-pro.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*qwen3\.5-plus(?:[.\-:/\[].*)?",
        simplified_model_match: r".*qwen3\.5-plus.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*qwen3\.5-flash(?:[.\-:/\[].*)?",
        simplified_model_match: r".*qwen3\.5-flash.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*qwen-plus(?:[.\-:/\[].*)?",
        simplified_model_match: r".*qwen-plus.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*qwen-flash(?:[.\-:/\[].*)?",
        simplified_model_match: r".*qwen-flash.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*qwen3-vl-plus(?:[.\-:/\[].*)?",
        simplified_model_match: r".*qwen3-vl-plus.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*mimo-v2\.5(?:[.\-:/\[].*)?",
        simplified_model_match: r".*mimo-v2\.5.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*mimo-v2\.5-pro(?:[.\-:/\[].*)?",
        simplified_model_match: r".*mimo-v2\.5-pro.*",
        old_level: "off",
    },
    LegacyReasoningLevelRename {
        model_match: r".*mimo-v2-flash(?:[.\-:/\[].*)?",
        simplified_model_match: r".*mimo-v2-flash.*",
        old_level: "off",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_the_reference_size_and_ends() {
        assert_eq!(LEGACY_REASONING_LEVEL_RENAMES.len(), 25);
        assert_eq!(
            LEGACY_REASONING_LEVEL_RENAMES[1],
            LegacyReasoningLevelRename {
                model_match: ".*GLM-5\\.2(?:[.\\-:/\\[].*)?",
                simplified_model_match: ".*GLM-5\\.2.*",
                old_level: "nothink",
            }
        );
        assert_eq!(
            LEGACY_REASONING_LEVEL_RENAMES[24].simplified_model_match,
            ".*mimo-v2-flash.*"
        );
    }

    #[test]
    fn only_one_entry_renames_nothink() {
        let names: Vec<&str> = LEGACY_REASONING_LEVEL_RENAMES
            .iter()
            .filter(|entry| entry.old_level != "off")
            .map(|entry| entry.old_level)
            .collect();
        assert_eq!(names, ["nothink"]);
    }

    #[test]
    fn every_old_selector_is_a_simplified_selector_with_a_suffix_group() {
        for entry in LEGACY_REASONING_LEVEL_RENAMES {
            assert!(
                entry.model_match.ends_with(r"(?:[.\-:/\[].*)?"),
                "{entry:?}"
            );
            assert!(entry.simplified_model_match.ends_with(".*"), "{entry:?}");
            assert!(entry.model_match.starts_with(".*"), "{entry:?}");
        }
    }
}
