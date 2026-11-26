//! Port of `apps/zcode-cli/packages/tui/src/app-mode-command.ts`: the `/mode` command, its mode
//! options with their descriptions, and which options a draft lists.
//!
//! Difference: the React hook `useModeCommandController` (selection state of the mode panel) is
//! the screen's command-panel selection in the port; [`selected_mode_option`] is the hook's
//! `selectedOption`.

use zc_contracts::interfaces::session_port::CollaborationMode;

use crate::app_mode::{TUI_SWITCHABLE_MODES, format_tui_mode_label};

const MODE_COMMAND_NAME: &str = "/mode";
const MODE_COMMAND_WITH_SPACE: &str = "/mode ";

/// One option of the mode panel (`TuiModeOption`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiModeOption {
    /// What the mode does.
    pub description: &'static str,
    /// The mode.
    pub id: CollaborationMode,
    /// `Build`.
    pub label: String,
}

/// The description of a switchable mode (`MODE_DESCRIPTIONS`).
pub fn mode_description(mode: CollaborationMode) -> &'static str {
    match mode {
        CollaborationMode::Build => "Ask before each file changes.",
        CollaborationMode::Plan => "Inspect the code and present a plan before editing.",
        CollaborationMode::Yolo => "Edit and run commands with fewer confirmations.",
        CollaborationMode::Guarded => {
            "Full access with single-use confirmation for explicit dangerous commands."
        }
        CollaborationMode::Edit | CollaborationMode::Auto => "",
    }
}

/// The options of the four switchable modes, in cycle order.
pub fn tui_mode_options() -> Vec<TuiModeOption> {
    TUI_SWITCHABLE_MODES
        .iter()
        .map(|mode| TuiModeOption {
            description: mode_description(*mode),
            id: *mode,
            label: format_tui_mode_label(mode.as_str()),
        })
        .collect()
}

/// The query of a `/mode` draft (`/mode` alone: empty; `/mode x`: `x`; `/modeb`: `b` when it
/// starts a mode's id or label); `None` for any other draft.
pub fn mode_command_query(draft: &str) -> Option<String> {
    if draft == MODE_COMMAND_NAME {
        return Some(String::new());
    }
    if let Some(query) = draft.strip_prefix(MODE_COMMAND_WITH_SPACE) {
        return Some(query.to_string());
    }
    if let Some(compact) = draft.strip_prefix(MODE_COMMAND_NAME)
        && !draft.chars().any(is_js_space)
    {
        return is_compact_mode_query(compact).then(|| compact.to_string());
    }
    None
}

/// The options a draft lists: those whose id, label, description or `/mode <id>` contains the
/// query (case-insensitive); none when the draft is not a `/mode` draft.
pub fn filter_mode_options(draft: &str) -> Vec<TuiModeOption> {
    let Some(query) = mode_command_query(draft) else {
        return Vec::new();
    };
    tui_mode_options()
        .into_iter()
        .filter(|mode| {
            matches_text(
                &query,
                &[
                    mode.id.as_str(),
                    &mode.label,
                    mode.description,
                    &format!("{MODE_COMMAND_WITH_SPACE}{}", mode.id.as_str()),
                ],
            )
        })
        .collect()
}

/// The option an Enter on `submitted_value` picks: the selected one, clamped to the list.
pub fn selected_mode_option(
    submitted_value: &str,
    selected_index: Option<usize>,
    modes: &[TuiModeOption],
) -> Option<TuiModeOption> {
    let selected_index = selected_index?;
    if mode_command_query(submitted_value).is_none() || modes.is_empty() {
        return None;
    }
    modes.get(selected_index.min(modes.len() - 1)).cloned()
}

fn is_compact_mode_query(query: &str) -> bool {
    let normalized = query.to_lowercase();
    tui_mode_options().iter().any(|mode| {
        mode.id.as_str().starts_with(&normalized)
            || mode.label.to_lowercase().starts_with(&normalized)
    })
}

/// `matchesText` (state.ts): a blank query matches everything; else a case-insensitive
/// substring of one of the values.
fn matches_text(query: &str, values: &[&str]) -> bool {
    let normalized = query.trim_matches(is_js_space).to_lowercase();
    if normalized.is_empty() {
        return true;
    }
    values
        .iter()
        .any(|value| value.to_lowercase().contains(&normalized))
}

fn is_js_space(c: char) -> bool {
    zc_json::number::is_js_whitespace(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t3/mode_probe.ts, `query` and `filter` lines.
    #[test]
    fn drafts_list_the_originals_options() {
        let queries = [
            ("/mode", Some("")),
            ("/mode ", Some("")),
            ("/mode gu", Some("gu")),
            ("/modeb", Some("b")),
            ("/modex", None),
            ("/mod", None),
            ("/model", None),
            ("hello", None),
        ];
        for (draft, expected) in queries {
            assert_eq!(mode_command_query(draft).as_deref(), expected, "{draft}");
        }
        let ids = |draft: &str| -> Vec<&'static str> {
            filter_mode_options(draft)
                .iter()
                .map(|mode| mode.id.as_str())
                .collect()
        };
        assert_eq!(ids("/mode"), ["plan", "build", "guarded", "yolo"]);
        assert_eq!(ids("/mode y"), ["yolo"]);
        assert_eq!(ids("/mode dangerous"), ["guarded"]);
        assert_eq!(ids("/mode confirm"), ["guarded", "yolo"]);
        // `g` is also in "editing" and "changes".
        assert_eq!(ids("/modeg"), ["plan", "build", "guarded"]);
        let options = filter_mode_options("/mode");
        assert_eq!(
            selected_mode_option("/mode", Some(9), &options).map(|mode| mode.id),
            Some(CollaborationMode::Yolo)
        );
        assert_eq!(selected_mode_option("/mode", None, &options), None);
        assert_eq!(options[2].label, "Guarded");
        assert_eq!(
            options[2].description,
            "Full access with single-use confirmation for explicit dangerous commands."
        );
    }
}
