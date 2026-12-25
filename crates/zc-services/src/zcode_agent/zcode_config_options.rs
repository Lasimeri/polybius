//! Port of `packages/services/src/zcode-agent/zcodeConfigOptions.ts` (64 lines).
//!
//! Difference: `Pick<ZCodeSessionStateSnapshot, "messages" | "settings">` is two arguments.
//!
//! No type of its own. The messages that [`format_task_meta_model_selection_from_snapshot`] reads
//! hold the text of a conversation: nothing here formats them.
//!
//! Proven by the rows `config-constants` (1), `picker` (4), `mode` (6), `options` (5) and
//! `task-meta` (6) of lanes/t26/group_b_probe.out (node 26.15.0; 24.14.0, which the original pins,
//! is not measured). The `options` rows list no model: how a model becomes an option is proven
//! where the shared function stands.

use zc_shared::model_selection::ModelSelection;
use zc_shared::zcode_agent_model_state;
use zc_shared::zcode_protocol::ZCodeSessionSettingsState;
use zc_shared::zcode_protocol_legacy_types::{
    ZCodeMessageInfo, ZCodeMessageWithParts, ZCodeSessionMode,
};
use zc_shared::zcode_task_types_core::{ZCodeConfigOption, ZCodeTaskModeInfo};

/// The id of the option that chooses the model.
pub const MODEL_CONFIG_ID: &str = "model";
/// The id of the option that chooses the mode.
pub const MODE_CONFIG_ID: &str = "mode";
/// The id of the option that chooses the reasoning level.
pub const THOUGHT_LEVEL_CONFIG_ID: &str = "thought_level";

/// The text by which a model picker names a model; empty when there is none.
pub fn format_model_picker_value(model: Option<&ModelSelection>) -> String {
    zc_shared::model_selection::format_model_picker_value(model)
}

/// The model of the last message that names one.
fn find_latest_message_model(messages: &[ZCodeMessageWithParts]) -> Option<&ModelSelection> {
    messages
        .iter()
        .rev()
        .find_map(|message| match &message.info {
            ZCodeMessageInfo::User(info) => info.model.as_ref(),
            ZCodeMessageInfo::Assistant(info) => info.model.as_ref(),
        })
}

/// The model of a session as the task index keeps it, in the picker's form.
///
/// The model of the last message that names one goes before `settings.model.current`: when an old
/// session is resumed, the current setting can already be the app's default model, while a message
/// keeps the model that was used.
pub fn format_task_meta_model_selection_from_snapshot(
    messages: &[ZCodeMessageWithParts],
    settings: &ZCodeSessionSettingsState,
) -> String {
    format_model_picker_value(
        find_latest_message_model(messages).or(settings.model.current.as_ref()),
    )
}

/// The mode as the interface shows it: one that is not offered shows as `build`.
pub fn normalize_available_zcode_mode(mode: ZCodeSessionMode) -> String {
    zcode_agent_model_state::normalize_available_zcode_mode(mode)
}

/// The modes that are offered.
pub fn get_zcode_agent_available_modes() -> Vec<ZCodeTaskModeInfo> {
    zcode_agent_model_state::get_zcode_agent_available_modes()
}

/// The settings of a session as the options of its configuration.
pub fn settings_to_config_options(settings: &ZCodeSessionSettingsState) -> Vec<ZCodeConfigOption> {
    zcode_agent_model_state::zcode_session_settings_to_zcode_config_options(settings)
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_b_probe.out");

    /// The rows of one kind; `count` is how many the record holds.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    fn read<T: DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("the row's value has the port's shape")
    }

    #[test]
    fn the_ids_and_the_offered_modes_are_those_of_the_original() {
        let row = &rows("config-constants", 1)[0];
        assert_eq!(
            serde_json::json!([MODEL_CONFIG_ID, MODE_CONFIG_ID, THOUGHT_LEVEL_CONFIG_ID]),
            row["values"]
        );
        assert_eq!(
            serde_json::to_string(&get_zcode_agent_available_modes()).expect("modes are JSON"),
            row["modes"].to_string()
        );
    }

    #[test]
    fn a_model_and_a_mode_are_written_as_the_original_writes_them() {
        for row in rows("picker", 4) {
            let model: Option<ModelSelection> = read(&row["model"]);
            assert_eq!(format_model_picker_value(model.as_ref()), row["answer"]);
        }
        for row in rows("mode", 6) {
            assert_eq!(
                normalize_available_zcode_mode(read(&row["mode"])),
                row["answer"]
            );
        }
    }

    #[test]
    fn settings_become_the_options_of_the_original() {
        for (index, row) in rows("options", 5).iter().enumerate() {
            let options = settings_to_config_options(&read(&row["settings"]));
            assert_eq!(
                serde_json::to_string(&options).expect("options are JSON"),
                row["answer"].to_string(),
                "row {index}"
            );
        }
    }

    #[test]
    fn a_task_keeps_the_model_of_its_last_message() {
        for row in rows("task-meta", 6) {
            let messages: Vec<ZCodeMessageWithParts> = read(&row["messages"]);
            let answer =
                format_task_meta_model_selection_from_snapshot(&messages, &read(&row["settings"]));
            assert_eq!(answer, row["answer"], "{}", row["name"]);
        }
    }
}
