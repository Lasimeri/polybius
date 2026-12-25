//! Port of `packages/services/src/session/sessionModeOptions.ts` (99 lines): which of the modes
//! that a session offers stands for a mode that was asked for.
//!
//! As in the original, `provider` is taken and read by nothing.
//!
//! No Debug: [`ResolveProviderModeIdParams`], which borrows the free values of config options.
//!
//! Proven by the 751 `mode` rows of lanes/t26/group_k_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use zc_json::number::is_js_whitespace;
use zc_shared::zcode_task_types_core::{
    ZCodeConfigOption, ZCodeConfigOptionType, ZCodeProvider, ZCodeTaskMode,
};

fn read_trimmed(value: &str) -> Option<&str> {
    Some(value.trim_matches(is_js_whitespace)).filter(|it| !it.is_empty())
}

/// The mode of this program that a mode id means. A provider's own mode ids and the modes that are
/// stored here are two lists, so the stored meaning is looked up among the options that exist.
///
/// `agent` belonged to a provider that is gone and means nothing any more. The original's second
/// line for `autoEdit` (51) is never reached: the name is one of this program's own.
fn normalize_persisted_session_mode(mode_id: &str) -> Option<ZCodeTaskMode> {
    Some(match read_trimmed(mode_id)? {
        "default" => ZCodeTaskMode::Default,
        "yolo" | "full-auto" | "full_auto" => ZCodeTaskMode::Yolo,
        "guarded" => ZCodeTaskMode::Guarded,
        "plan" | "read-only" | "read_only" => ZCodeTaskMode::Plan,
        "edit" => ZCodeTaskMode::Edit,
        "acceptEdits" | "auto_edit" | "auto-edit" | "accept_edits" | "accept-edits" => {
            ZCodeTaskMode::AcceptEdits
        }
        "auto" => ZCodeTaskMode::Auto,
        "dontAsk" => ZCodeTaskMode::DontAsk,
        "bypassPermissions" | "agent-full-access" | "agent_full_access" | "full-access"
        | "full_access" => ZCodeTaskMode::BypassPermissions,
        "autoEdit" => ZCodeTaskMode::AutoEdit,
        "build" => ZCodeTaskMode::Build,
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub struct ResolveProviderModeIdParams<'a> {
    pub config_options: &'a [ZCodeConfigOption],
    pub mode_id: Option<&'a str>,
    pub provider: Option<ZCodeProvider>,
}

/// The value of the session's own option that is, or means, the mode asked for.
pub fn resolve_provider_mode_id_from_config_options(
    params: &ResolveProviderModeIdParams<'_>,
) -> Option<String> {
    let requested = read_trimmed(params.mode_id?)?;
    let candidates = params
        .config_options
        .iter()
        .find(|it| {
            it.category.as_deref() == Some("mode") && it.type_ == ZCodeConfigOptionType::Select
        })?
        .options
        .as_deref()?;
    if candidates.iter().any(|it| it.value == requested) {
        return Some(requested.to_owned());
    }
    let mode = normalize_persisted_session_mode(requested)?;
    candidates
        .iter()
        .find(|it| normalize_persisted_session_mode(&it.value) == Some(mode))
        .map(|it| it.value.clone())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_k_probe.out");

    #[test]
    fn every_mode_finds_the_option_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "mode")
            .collect();
        assert_eq!(rows.len(), 751);
        for (at, row) in rows.iter().enumerate() {
            let config_options: Vec<ZCodeConfigOption> =
                serde_json::from_value(row["configOptions"].clone()).expect("the options");
            let answer =
                resolve_provider_mode_id_from_config_options(&ResolveProviderModeIdParams {
                    config_options: &config_options,
                    mode_id: row["modeId"].as_str(),
                    provider: None,
                });
            assert!(answer.as_deref() == row["answer"].as_str(), "mode row {at}");
        }
    }
}
