//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-keyboard.ts`: what a key of the sidebar
//! does, with the status line that says so.
//!
//! Differences: the callbacks of the input object are the trait [`SidebarShortcutHost`]; the time
//! and the shortcut's state are parameters.

use crate::app_sidebar_layout::SidebarSectionId;
use crate::app_sidebar_shortcut::{
    SIDEBAR_APIS_COLLAPSED_STATUS, SIDEBAR_APIS_EXPANDED_STATUS, SIDEBAR_FILES_COLLAPSED_STATUS,
    SIDEBAR_FILES_EXPANDED_STATUS, SIDEBAR_HIDDEN_STATUS, SIDEBAR_LEADER_HINT,
    SIDEBAR_SHOWN_STATUS, SidebarShortcutIntent, SidebarShortcutKey, SidebarShortcutState,
    resolve_sidebar_shortcut,
};

/// What a key of the sidebar acts on.
pub trait SidebarShortcutHost {
    /// `consumeKey`: nobody else gets the key.
    fn consume_key(&mut self, key: &SidebarShortcutKey);
    /// `setStatus`.
    fn set_status(&mut self, status: &str);
    /// `toggleSidebar`: whether the sidebar is shown now.
    fn toggle_sidebar(&mut self) -> bool;
    /// `toggleSidebarSection`: whether the section is unfolded now.
    fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool;
}

/// `handleSidebarShortcutKey`: whether `key` was one of the sidebar's.
pub fn handle_sidebar_shortcut_key(
    key: &SidebarShortcutKey,
    now_ms: f64,
    shortcut_state: &mut SidebarShortcutState,
    host: &mut dyn SidebarShortcutHost,
) -> bool {
    let intent = resolve_sidebar_shortcut(shortcut_state, key, now_ms);
    if intent == SidebarShortcutIntent::Pass {
        return false;
    }
    host.consume_key(key);
    let status = match intent {
        SidebarShortcutIntent::Arm | SidebarShortcutIntent::Pass => SIDEBAR_LEADER_HINT,
        SidebarShortcutIntent::Toggle => {
            if host.toggle_sidebar() {
                SIDEBAR_SHOWN_STATUS
            } else {
                SIDEBAR_HIDDEN_STATUS
            }
        }
        SidebarShortcutIntent::ToggleFiles => {
            if host.toggle_sidebar_section(SidebarSectionId::ModifiedFiles) {
                SIDEBAR_FILES_EXPANDED_STATUS
            } else {
                SIDEBAR_FILES_COLLAPSED_STATUS
            }
        }
        SidebarShortcutIntent::ToggleApis => {
            if host.toggle_sidebar_section(SidebarSectionId::Apis) {
                SIDEBAR_APIS_EXPANDED_STATUS
            } else {
                SIDEBAR_APIS_COLLAPSED_STATUS
            }
        }
    };
    host.set_status(status);
    true
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_sidebar_shortcut::tests::shortcut_key;

    struct Host {
        shown: bool,
        trace: Vec<Value>,
    }

    impl SidebarShortcutHost for Host {
        fn consume_key(&mut self, key: &SidebarShortcutKey) {
            self.trace.push(json!(["consume", key.name]));
        }
        fn set_status(&mut self, status: &str) {
            self.trace.push(json!(["status", status]));
        }
        fn toggle_sidebar(&mut self) -> bool {
            self.trace.push(json!("toggle"));
            self.shown
        }
        fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool {
            self.trace.push(json!(["section", section]));
            self.shown
        }
    }

    #[test]
    fn the_recorded_keys_do_what_the_originals_do() {
        let rows = components_record("sidebarKeys");
        assert_eq!(rows.len(), 26);
        for row in rows {
            let mut state = SidebarShortcutState::default();
            let presses = row["presses"].as_array().unwrap();
            for (press, expected) in presses.iter().zip(row["rows"].as_array().unwrap()) {
                let mut host = Host {
                    shown: row["shown"].as_bool().unwrap(),
                    trace: Vec::new(),
                };
                let key = shortcut_key(&press[0]);
                let at = press[1].as_f64().unwrap();
                let handled = handle_sidebar_shortcut_key(&key, at, &mut state, &mut host);
                assert_eq!(expected["handled"], handled, "{press} of {row}");
                assert_eq!(expected["trace"], json!(host.trace), "{press} of {row}");
                assert_eq!(state.leader_armed_until_ms, expected["until"].as_f64());
            }
        }
    }
}
