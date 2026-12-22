//! Port of `apps/zcode-cli/packages/cli/src/command-center/modes.ts` (18 lines): the modes
//! `/mode` switches to.

use crate::command_center::types::CommandCenterMode;

const SWITCHABLE_COMMAND_CENTER_MODES: [CommandCenterMode; 5] = [
    CommandCenterMode::Plan,
    CommandCenterMode::Build,
    CommandCenterMode::Edit,
    CommandCenterMode::Guarded,
    CommandCenterMode::Yolo,
];

/// `formatAvailableCommandCenterModes()`: the list no longer recommends `edit`; the old command
/// with the name is still accepted and moves no session to another mode.
pub fn format_available_command_center_modes() -> String {
    SWITCHABLE_COMMAND_CENTER_MODES
        .iter()
        .filter(|mode| **mode != CommandCenterMode::Edit)
        .map(|mode| mode.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `isSwitchableCommandCenterMode(value)`: the mode of that name.
pub fn switchable_command_center_mode(value: &str) -> Option<CommandCenterMode> {
    SWITCHABLE_COMMAND_CENTER_MODES
        .into_iter()
        .find(|mode| mode.as_str() == value)
}
