//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-shortcut.ts`: Ctrl+X arms the sidebar's
//! keys for two seconds, then B, M or A folds the sidebar or one of its sections.
//!
//! Differences: the optional modifiers of the original's key type are plain flags here (absent and
//! false mean the same to every reader).

use crate::app_selection_keyboard::TuiKeyEvent;

const SIDEBAR_LEADER_TIMEOUT_MS: f64 = 2_000.0;
/// The status while the keys are armed.
pub const SIDEBAR_LEADER_HINT: &str = "Press B for sidebar, M for files, A for APIs.";
/// The status after hiding the sidebar.
pub const SIDEBAR_HIDDEN_STATUS: &str = "Sidebar hidden.";
/// The status after showing the sidebar.
pub const SIDEBAR_SHOWN_STATUS: &str = "Sidebar shown.";
/// The status after folding the API calls.
pub const SIDEBAR_APIS_COLLAPSED_STATUS: &str = "APIs collapsed.";
/// The status after unfolding the API calls.
pub const SIDEBAR_APIS_EXPANDED_STATUS: &str = "APIs expanded.";
/// The status after folding the modified files.
pub const SIDEBAR_FILES_COLLAPSED_STATUS: &str = "Modified files collapsed.";
/// The status after unfolding the modified files.
pub const SIDEBAR_FILES_EXPANDED_STATUS: &str = "Modified files expanded.";

/// `SidebarShortcutKey`: what the shortcut reads of a key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SidebarShortcutKey {
    /// Ctrl was held.
    pub ctrl: bool,
    /// Meta was held.
    pub meta: bool,
    /// The key's name.
    pub name: String,
    /// Option was held.
    pub option: bool,
    /// Shift was held (it changes nothing here).
    pub shift: bool,
}

impl From<&TuiKeyEvent> for SidebarShortcutKey {
    /// [`TuiKeyEvent`] reports Option as Meta.
    fn from(key: &TuiKeyEvent) -> SidebarShortcutKey {
        SidebarShortcutKey {
            ctrl: key.ctrl,
            meta: key.meta,
            name: key.name.clone(),
            option: false,
            shift: key.shift,
        }
    }
}

/// `SidebarShortcutState` (`createSidebarShortcutState` is its default).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SidebarShortcutState {
    /// `leaderArmedUntilMs`: until when the keys are armed.
    pub leader_armed_until_ms: Option<f64>,
}

/// `SidebarShortcutIntent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarShortcutIntent {
    /// `arm`.
    Arm,
    /// `pass`: not a key of the sidebar.
    Pass,
    /// `toggle-apis`.
    ToggleApis,
    /// `toggle-files`.
    ToggleFiles,
    /// `toggle`.
    Toggle,
}

/// `createSidebarShortcutState`.
pub fn create_sidebar_shortcut_state() -> SidebarShortcutState {
    SidebarShortcutState::default()
}

/// `resolveSidebarShortcut` with the original's default timeout.
pub fn resolve_sidebar_shortcut(
    state: &mut SidebarShortcutState,
    key: &SidebarShortcutKey,
    now_ms: f64,
) -> SidebarShortcutIntent {
    resolve_sidebar_shortcut_within(state, key, now_ms, SIDEBAR_LEADER_TIMEOUT_MS)
}

/// `resolveSidebarShortcut`: what `key` at `now_ms` means; Ctrl+X arms for `timeout_ms`, every
/// other key disarms.
pub fn resolve_sidebar_shortcut_within(
    state: &mut SidebarShortcutState,
    key: &SidebarShortcutKey,
    now_ms: f64,
    timeout_ms: f64,
) -> SidebarShortcutIntent {
    let leader_active = state
        .leader_armed_until_ms
        .is_some_and(|until| now_ms <= until);
    let followup = if !leader_active {
        None
    } else if is_sidebar_toggle_key(key) {
        Some(SidebarShortcutIntent::Toggle)
    } else if is_modified_files_toggle_key(key) {
        Some(SidebarShortcutIntent::ToggleFiles)
    } else if is_apis_toggle_key(key) {
        Some(SidebarShortcutIntent::ToggleApis)
    } else {
        None
    };
    if let Some(intent) = followup {
        state.leader_armed_until_ms = None;
        return intent;
    }
    if is_sidebar_leader_key(key) {
        state.leader_armed_until_ms = Some(now_ms + timeout_ms);
        return SidebarShortcutIntent::Arm;
    }
    state.leader_armed_until_ms = None;
    SidebarShortcutIntent::Pass
}

fn is_sidebar_leader_key(key: &SidebarShortcutKey) -> bool {
    key.name.to_lowercase() == "x" && key.ctrl
}

fn is_sidebar_toggle_key(key: &SidebarShortcutKey) -> bool {
    is_plain_leader_followup_key(key, "b")
}

fn is_modified_files_toggle_key(key: &SidebarShortcutKey) -> bool {
    is_plain_leader_followup_key(key, "m")
}

fn is_apis_toggle_key(key: &SidebarShortcutKey) -> bool {
    is_plain_leader_followup_key(key, "a")
}

fn is_plain_leader_followup_key(key: &SidebarShortcutKey, name: &str) -> bool {
    key.name.to_lowercase() == name && !key.ctrl && !key.meta && !key.option
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;

    /// A key as a row writes it.
    pub(crate) fn shortcut_key(row: &Value) -> SidebarShortcutKey {
        let flag = |name: &str| row[name].as_bool().unwrap_or(false);
        SidebarShortcutKey {
            ctrl: flag("ctrl"),
            meta: flag("meta"),
            name: row["name"].as_str().unwrap().to_string(),
            option: flag("option"),
            shift: flag("shift"),
        }
    }

    #[test]
    fn the_recorded_keys_have_the_originals_meaning() {
        let rows = components_record("sidebarKeys");
        assert_eq!(rows.len(), 26);
        for row in rows {
            let mut state = create_sidebar_shortcut_state();
            let presses = row["presses"].as_array().unwrap();
            for (press, expected) in presses.iter().zip(row["rows"].as_array().unwrap()) {
                let at = press[1].as_f64().unwrap();
                let intent = resolve_sidebar_shortcut(&mut state, &shortcut_key(&press[0]), at);
                let intent = match intent {
                    SidebarShortcutIntent::Arm => "arm",
                    SidebarShortcutIntent::Pass => "pass",
                    SidebarShortcutIntent::ToggleApis => "toggle-apis",
                    SidebarShortcutIntent::ToggleFiles => "toggle-files",
                    SidebarShortcutIntent::Toggle => "toggle",
                };
                assert_eq!(expected["intent"], intent, "{press} of {row}");
                assert_eq!(
                    state.leader_armed_until_ms,
                    expected["until"].as_f64(),
                    "{press} of {row}"
                );
            }
        }
    }

    #[test]
    fn the_status_texts_are_the_originals() {
        let texts = json!({
            "SIDEBAR_APIS_COLLAPSED_STATUS": SIDEBAR_APIS_COLLAPSED_STATUS,
            "SIDEBAR_APIS_EXPANDED_STATUS": SIDEBAR_APIS_EXPANDED_STATUS,
            "SIDEBAR_FILES_COLLAPSED_STATUS": SIDEBAR_FILES_COLLAPSED_STATUS,
            "SIDEBAR_FILES_EXPANDED_STATUS": SIDEBAR_FILES_EXPANDED_STATUS,
            "SIDEBAR_HIDDEN_STATUS": SIDEBAR_HIDDEN_STATUS,
            "SIDEBAR_LEADER_HINT": SIDEBAR_LEADER_HINT,
            "SIDEBAR_SHOWN_STATUS": SIDEBAR_SHOWN_STATUS
        });
        assert_eq!(components_record("shortcutTexts"), [texts]);
    }
}
