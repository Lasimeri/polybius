//! Port of `apps/zcode-cli/packages/tui/src/app-mode.ts`: the permission modes the TUI switches
//! between (Shift+Tab cycles plan, build, guarded, yolo), their labels and the status texts of a
//! switch.
//!
//! Difference: the React hook `useTuiModeSwitcher` becomes [`switch_tui_mode`], which takes the
//! session's mode setter and returns the mode to show and the status text (the hook sets both
//! through React state; it shows the next mode at once and rolls back when the setter fails).

use zc_contracts::interfaces::session_port::CollaborationMode;

/// The modes Shift+Tab cycles through, in order.
pub const TUI_SWITCHABLE_MODES: [CollaborationMode; 4] = [
    CollaborationMode::Plan,
    CollaborationMode::Build,
    CollaborationMode::Guarded,
    CollaborationMode::Yolo,
];

/// The mode after `current` (a mode outside the cycle goes to the first one).
pub fn next_tui_switchable_mode(current: CollaborationMode) -> CollaborationMode {
    let next = TUI_SWITCHABLE_MODES
        .iter()
        .position(|mode| *mode == current)
        .map_or(0, |index| (index + 1) % TUI_SWITCHABLE_MODES.len());
    TUI_SWITCHABLE_MODES[next]
}

/// `Mode switched to Build.`
pub fn format_mode_switch_status(mode: CollaborationMode) -> String {
    format!("Mode switched to {}.", format_tui_mode_label(mode.as_str()))
}

/// `Mode switch failed: <message>`
pub fn format_mode_switch_failed_status(message: &str) -> String {
    format!("Mode switch failed: {message}")
}

/// What the session answers to a mode switch (`TuiSetMode`'s result).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiSetModeResult {
    /// The mode the session is in now.
    pub mode: CollaborationMode,
    /// The status text the session chose, if any.
    pub response: Option<String>,
}

/// One Shift+Tab: asks `set_mode` for the next mode and returns the mode to show and the status
/// text. Without a setter: `Mode switching is not available in this client.` and the mode stays.
pub fn switch_tui_mode(
    mode: CollaborationMode,
    set_mode: Option<&mut dyn FnMut(CollaborationMode) -> Result<TuiSetModeResult, String>>,
) -> (CollaborationMode, String) {
    let Some(set_mode) = set_mode else {
        return (
            mode,
            "Mode switching is not available in this client.".to_string(),
        );
    };
    let next_mode = next_tui_switchable_mode(mode);
    match set_mode(next_mode) {
        Ok(result) => {
            let status = result
                .response
                .unwrap_or_else(|| format_mode_switch_status(result.mode));
            (result.mode, status)
        }
        Err(message) => (mode, format_mode_switch_failed_status(&message)),
    }
}

/// `build` -> `Build`.
pub fn format_tui_mode_label(mode: &str) -> String {
    let mut chars = mode.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t3/mode_probe.ts, `next` and `switch` lines.
    #[test]
    fn modes_cycle_and_report_as_the_original() {
        use CollaborationMode::{Auto, Build, Edit, Guarded, Plan, Yolo};
        let next: Vec<CollaborationMode> = [Plan, Build, Guarded, Yolo, Edit, Auto]
            .into_iter()
            .map(next_tui_switchable_mode)
            .collect();
        assert_eq!(next, [Build, Guarded, Yolo, Plan, Plan, Plan]);
        let mut setter = |mode: CollaborationMode| {
            Ok(TuiSetModeResult {
                mode,
                response: None,
            })
        };
        assert_eq!(
            switch_tui_mode(Build, Some(&mut setter)),
            (Guarded, "Mode switched to Guarded.".to_string())
        );
        let mut failing = |_mode: CollaborationMode| -> Result<TuiSetModeResult, String> {
            Err("busy".to_string())
        };
        assert_eq!(
            switch_tui_mode(Yolo, Some(&mut failing)),
            (Yolo, "Mode switch failed: busy".to_string())
        );
        assert_eq!(
            switch_tui_mode(Plan, None),
            (
                Plan,
                "Mode switching is not available in this client.".to_string()
            )
        );
        assert_eq!(format_tui_mode_label("yolo"), "Yolo");
        assert_eq!(format_tui_mode_label(""), "");
    }
}
