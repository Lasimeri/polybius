//! Port of `packages/shared/src/zcode-agent-model-state.ts`: the old configOptions projection of
//! session settings and the mode catalogue.
//!
//! Compatibility surface of the old protocol (transition period): five exports left, the old
//! configOptions projection functions (formatModelPickerValue / normalizeAvailableZCodeMode /
//! getZCodeAgentModeSelectOptions / getZCodeAgentAvailableModes /
//! zcodeSessionSettingsToZCodeConfigOptions; class B, due in wave 3). Consumers: services
//! zcodeConfigOptions / botsService, UI zcodeSessionProjection and other old stacks.
//! After the 2026-09 Guarded wrap-up, ZCODE_AGENT_MODE_OPTIONS became the single mode catalogue
//! shared by the desktop / phone composer and the automation / off-peak forms (UI
//! zcodeSessionProjection / automationAgentConfigOptions consume getZCodeAgentAvailableModes /
//! getZCodeAgentModeSelectOptions / normalizeAvailableZCodeMode directly). Before wave 3 deletes
//! these exports, the mode catalogue must first move to a non-legacy place; the catalogue itself
//! must not be deleted with them.

use std::collections::HashSet;

use crate::model_selection::format_model_picker_value;
use crate::zcode_protocol::index::ZCodeSessionSettingsState;
use crate::zcode_protocol_legacy_types::ZCodeSessionMode;
use crate::zcode_task_types_core::{
    ZCodeConfigOption, ZCodeConfigOptionType, ZCodeConfigSelectValue, ZCodeConfigValue,
    ZCodeTaskModeInfo,
};

const MODEL_CONFIG_ID: &str = "model";
const MODEL_CONFIG_CATEGORY: &str = "model";
const MODE_CONFIG_ID: &str = "mode";
const MODE_CONFIG_CATEGORY: &str = "mode";
const THOUGHT_LEVEL_CONFIG_ID: &str = "thought_level";
const THOUGHT_LEVEL_CONFIG_CATEGORY: &str = "thought_level";

/// One entry of the mode catalogue (`satisfies readonly ZCodeTaskModeInfo[]`).
struct ModeOption {
    id: &'static str,
    name: &'static str,
    description: &'static str,
}

const ZCODE_AGENT_MODE_OPTIONS: [ModeOption; 4] = [
    ModeOption {
        id: "build",
        name: "Ask before changes",
        description: "Ask before each file changes.",
    },
    ModeOption {
        id: "guarded",
        name: "Autonomous mode",
        description: "Ask when there\u{2019}s risk",
    },
    ModeOption {
        id: "plan",
        name: "Plan mode",
        description: "Inspect the code and present a plan before editing.",
    },
    ModeOption {
        id: "yolo",
        name: "Full access",
        description: "Edit and run commands with fewer confirmations.",
    },
];

/// The mode ids kept as they are. Hiding Edit in the menu does not delete historical values;
/// restore / projection must not downgrade an old edit to build because the candidates changed.
fn zcode_agent_mode_id_set() -> HashSet<&'static str> {
    ZCODE_AGENT_MODE_OPTIONS
        .iter()
        .map(|mode| mode.id)
        .chain(["edit"])
        .collect()
}

fn session_mode_text(mode: ZCodeSessionMode) -> &'static str {
    match mode {
        ZCodeSessionMode::Plan => "plan",
        ZCodeSessionMode::Build => "build",
        ZCodeSessionMode::Edit => "edit",
        ZCodeSessionMode::Yolo => "yolo",
        ZCodeSessionMode::Guarded => "guarded",
        ZCodeSessionMode::Auto => "auto",
    }
}

/// `normalizeAvailableZCodeMode`: a mode outside the catalogue (plus edit) shows as build.
///
/// OpenRouter treats `:free` as part of the model id. The display state of UI / configOptions
/// can therefore no longer separate the thought level with a colon, or a draft selection would
/// silently truncate the real modelId.
pub fn normalize_available_zcode_mode(mode: ZCodeSessionMode) -> String {
    let text = session_mode_text(mode);
    if zcode_agent_mode_id_set().contains(text) {
        text.to_string()
    } else {
        "build".to_string()
    }
}

/// `getZCodeAgentModeSelectOptions`.
pub fn get_zcode_agent_mode_select_options() -> Vec<ZCodeConfigSelectValue> {
    ZCODE_AGENT_MODE_OPTIONS
        .iter()
        .map(|mode| ZCodeConfigSelectValue {
            value: mode.id.to_string(),
            name: mode.name.to_string(),
            description: Some(mode.description.to_string()),
            origin: None,
            model_provider_id: None,
            model_provider_name: None,
            model_thought_levels: None,
            model_default_thought_level: None,
        })
        .collect()
}

/// `getZCodeAgentAvailableModes`.
pub fn get_zcode_agent_available_modes() -> Vec<ZCodeTaskModeInfo> {
    ZCODE_AGENT_MODE_OPTIONS
        .iter()
        .map(|mode| ZCodeTaskModeInfo {
            id: mode.id.to_string(),
            name: mode.name.to_string(),
            description: Some(mode.description.to_string()),
        })
        .collect()
}

/// `zcodeSessionSettingsToZCodeConfigOptions`.
pub fn zcode_session_settings_to_zcode_config_options(
    settings: &ZCodeSessionSettingsState,
) -> Vec<ZCodeConfigOption> {
    let model_options = settings
        .model
        .available
        .iter()
        .map(|model| {
            let model_thought_levels: Option<Vec<String>> =
                model.reasoning.as_ref().map(|reasoning| {
                    reasoning
                        .levels
                        .iter()
                        .map(|level| level.value.clone())
                        .collect()
                });
            let model_default_thought_level = model
                .reasoning
                .as_ref()
                .and_then(|reasoning| reasoning.default_level.clone())
                .filter(|default_level| {
                    !default_level.is_empty()
                        && model_thought_levels
                            .as_ref()
                            .is_some_and(|levels| levels.contains(default_level))
                });
            ZCodeConfigSelectValue {
                value: format_model_picker_value(Some(&model.ref_)),
                name: model.label.clone(),
                description: model.description.clone(),
                origin: None,
                model_provider_id: Some(model.ref_.provider_id.clone()),
                model_provider_name: Some(
                    model
                        .provider_label
                        .clone()
                        .unwrap_or_else(|| model.ref_.provider_id.clone()),
                ),
                model_thought_levels,
                model_default_thought_level,
            }
        })
        .collect();
    let mut config_options = vec![
        ZCodeConfigOption {
            id: MODEL_CONFIG_ID.to_string(),
            name: "Model".to_string(),
            description: None,
            category: Some(MODEL_CONFIG_CATEGORY.to_string()),
            type_: ZCodeConfigOptionType::Select,
            current_value: ZCodeConfigValue::String(format_model_picker_value(
                settings.model.current.as_ref(),
            )),
            options: Some(model_options),
        },
        ZCodeConfigOption {
            id: MODE_CONFIG_ID.to_string(),
            name: "Mode".to_string(),
            description: None,
            category: Some(MODE_CONFIG_CATEGORY.to_string()),
            type_: ZCodeConfigOptionType::Select,
            current_value: ZCodeConfigValue::String(normalize_available_zcode_mode(
                settings.mode.current,
            )),
            options: Some(get_zcode_agent_mode_select_options()),
        },
    ];
    let thought_level = &settings.thought_level;
    if thought_level.enabled {
        let thought_level_values: HashSet<&str> = thought_level
            .available
            .iter()
            .map(|level| level.value.as_str())
            .collect();
        let default_thought_level = thought_level
            .default_level
            .as_deref()
            .filter(|level| !level.is_empty() && thought_level_values.contains(level));
        let current_value = thought_level
            .current
            .clone()
            .or_else(|| default_thought_level.map(str::to_string))
            .or_else(|| {
                thought_level
                    .available
                    .first()
                    .map(|level| level.value.clone())
            })
            .unwrap_or_default();
        config_options.push(ZCodeConfigOption {
            id: THOUGHT_LEVEL_CONFIG_ID.to_string(),
            name: "Thought Level".to_string(),
            description: None,
            category: Some(THOUGHT_LEVEL_CONFIG_CATEGORY.to_string()),
            type_: ZCodeConfigOptionType::Select,
            current_value: ZCodeConfigValue::String(current_value),
            options: Some(
                thought_level
                    .available
                    .iter()
                    .map(|level| ZCodeConfigSelectValue {
                        value: level.value.clone(),
                        name: level.label.clone(),
                        description: level.description.clone(),
                        origin: None,
                        model_provider_id: None,
                        model_provider_name: None,
                        model_thought_levels: None,
                        model_default_thought_level: None,
                    })
                    .collect(),
            ),
        });
    }
    config_options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_catalogue() {
        assert_eq!(
            normalize_available_zcode_mode(ZCodeSessionMode::Edit),
            "edit"
        );
        assert_eq!(
            normalize_available_zcode_mode(ZCodeSessionMode::Auto),
            "build"
        );
        let modes = get_zcode_agent_available_modes();
        assert_eq!(
            modes
                .iter()
                .map(|mode| mode.id.as_str())
                .collect::<Vec<_>>(),
            ["build", "guarded", "plan", "yolo"]
        );
        assert_eq!(
            get_zcode_agent_mode_select_options()[1]
                .description
                .as_deref(),
            Some("Ask when there\u{2019}s risk")
        );
    }
}
