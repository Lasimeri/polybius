//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-layout.ts` (129 lines): the sidebar's
//! widths, whether it is shown (beside the transcript on a wide terminal, over it on a narrow
//! one) and which of its sections are unfolded.
//!
//! Differences: the hook `useSidebarController` is [`SidebarController`], a value that holds the
//! state and the terminal's width; the hook's width comes from the renderer, here from
//! [`SidebarController::set_terminal_width`]. The overlay's colour is its four bytes (`RGBA`).
//! The chat screen of `polybius` still has its own switch (F4) and breakpoint
//! (lanes/t3/STATUS.md).

use serde::{Deserialize, Serialize};

/// The sidebar's width in columns.
pub const SIDEBAR_WIDTH: usize = 42;
/// The padding on each side.
pub const SIDEBAR_HORIZONTAL_PADDING_COLUMNS: usize = 1;
/// The columns of text inside the padding.
pub const SIDEBAR_CONTENT_WIDTH: usize = SIDEBAR_WIDTH - SIDEBAR_HORIZONTAL_PADDING_COLUMNS * 2;
/// `SIDEBAR_AUTO_VISIBLE_BREAKPOINT`: a terminal wider than this shows the sidebar by itself.
const SIDEBAR_AUTO_VISIBLE_BREAKPOINT: f64 = 120.0;
/// `SIDEBAR_OVERLAY_BACKGROUND`: what covers the transcript behind an overlay (red, green, blue,
/// alpha).
pub const SIDEBAR_OVERLAY_BACKGROUND: [u8; 4] = [0, 0, 0, 70];

/// `SidebarPreference`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SidebarPreference {
    /// Shown when the terminal is wide.
    #[serde(rename = "auto")]
    Auto,
    /// Not shown.
    #[serde(rename = "hidden")]
    Hidden,
}

/// `SidebarSectionId`: a section that folds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SidebarSectionId {
    /// The API calls.
    #[serde(rename = "apis")]
    Apis,
    /// The MCP servers.
    #[serde(rename = "mcp")]
    Mcp,
    /// The modified files.
    #[serde(rename = "modifiedFiles")]
    ModifiedFiles,
    /// The todos.
    #[serde(rename = "todos")]
    Todos,
    /// The subagents.
    #[serde(rename = "subagents")]
    Subagents,
}

/// `SidebarSectionExpansion`: which sections are unfolded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarSectionExpansion {
    /// The subagents.
    pub subagents: bool,
    /// The API calls.
    pub apis: bool,
    /// The MCP servers.
    pub mcp: bool,
    /// The modified files.
    pub modified_files: bool,
    /// The todos.
    pub todos: bool,
}

impl SidebarSectionExpansion {
    /// `sections[section]`.
    pub fn get(&self, section: SidebarSectionId) -> bool {
        match section {
            SidebarSectionId::Apis => self.apis,
            SidebarSectionId::Mcp => self.mcp,
            SidebarSectionId::ModifiedFiles => self.modified_files,
            SidebarSectionId::Todos => self.todos,
            SidebarSectionId::Subagents => self.subagents,
        }
    }
}

/// `SidebarControllerState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarControllerState {
    /// The sidebar was opened over the transcript of a narrow terminal.
    pub narrow_overlay_open: bool,
    /// What the user asked for.
    pub preference: SidebarPreference,
    /// The unfolded sections.
    pub sections: SidebarSectionExpansion,
}

/// `SidebarLayout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarLayout {
    /// The sidebar covers the transcript.
    pub overlay: bool,
    /// The columns it takes from the transcript.
    pub reserved_width: usize,
    /// It is shown.
    pub visible: bool,
    /// The terminal is wide.
    pub wide: bool,
}

/// `DEFAULT_SIDEBAR_STATE`.
pub const DEFAULT_SIDEBAR_STATE: SidebarControllerState = SidebarControllerState {
    narrow_overlay_open: false,
    preference: SidebarPreference::Auto,
    sections: SidebarSectionExpansion {
        subagents: true,
        apis: true,
        mcp: true,
        modified_files: true,
        todos: true,
    },
};

/// `useSidebarController`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SidebarController {
    state: SidebarControllerState,
    terminal_width: f64,
}

impl SidebarController {
    /// The controller of a terminal `width` columns wide, in the default state.
    pub fn new(width: f64) -> SidebarController {
        SidebarController {
            state: DEFAULT_SIDEBAR_STATE,
            terminal_width: width.floor(),
        }
    }

    /// The terminal's size changed.
    pub fn set_terminal_width(&mut self, width: f64) {
        self.terminal_width = width.floor();
    }

    /// `terminalWidth`.
    pub fn terminal_width(&self) -> f64 {
        self.terminal_width
    }

    /// `layout`.
    pub fn layout(&self) -> SidebarLayout {
        sidebar_layout_for_terminal(self.terminal_width, &self.state)
    }

    /// `sections`.
    pub fn sections(&self) -> SidebarSectionExpansion {
        self.state.sections
    }

    /// `toggleSidebar`: whether the sidebar is shown now.
    pub fn toggle_sidebar(&mut self) -> bool {
        self.state = toggle_sidebar_state(&self.state, self.terminal_width);
        self.layout().visible
    }

    /// `toggleSidebarSection`: whether the section is unfolded now.
    pub fn toggle_sidebar_section(&mut self, section: SidebarSectionId) -> bool {
        self.state.sections = toggle_sidebar_section_state(&self.state.sections, section);
        self.state.sections.get(section)
    }
}

/// `sidebarLayoutForTerminal`.
pub fn sidebar_layout_for_terminal(
    terminal_width: f64,
    state: &SidebarControllerState,
) -> SidebarLayout {
    let wide = is_wide_sidebar_terminal(terminal_width);
    let visible =
        state.narrow_overlay_open || (state.preference == SidebarPreference::Auto && wide);
    let overlay = visible && !wide;
    SidebarLayout {
        overlay,
        reserved_width: if visible && !overlay {
            SIDEBAR_WIDTH
        } else {
            0
        },
        visible,
        wide,
    }
}

/// `toggleSidebarState`: a shown sidebar is hidden; a hidden one is shown, over the transcript
/// when the terminal is narrow.
pub fn toggle_sidebar_state(
    state: &SidebarControllerState,
    terminal_width: f64,
) -> SidebarControllerState {
    let layout = sidebar_layout_for_terminal(terminal_width, state);
    if layout.visible {
        return SidebarControllerState {
            narrow_overlay_open: false,
            preference: SidebarPreference::Hidden,
            sections: state.sections,
        };
    }
    SidebarControllerState {
        narrow_overlay_open: !layout.wide,
        preference: SidebarPreference::Auto,
        sections: state.sections,
    }
}

fn is_wide_sidebar_terminal(terminal_width: f64) -> bool {
    terminal_width.floor() > SIDEBAR_AUTO_VISIBLE_BREAKPOINT
}

/// `toggleSidebarSectionState`.
pub fn toggle_sidebar_section_state(
    sections: &SidebarSectionExpansion,
    section: SidebarSectionId,
) -> SidebarSectionExpansion {
    let mut next = *sections;
    let unfolded = match section {
        SidebarSectionId::Apis => &mut next.apis,
        SidebarSectionId::Mcp => &mut next.mcp,
        SidebarSectionId::ModifiedFiles => &mut next.modified_files,
        SidebarSectionId::Todos => &mut next.todos,
        SidebarSectionId::Subagents => &mut next.subagents,
    };
    *unfolded = !*unfolded;
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// The rows `label` of lanes/t18/tui_helpers_probe.out.
    fn rows(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/tui_helpers_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn the_layout_and_the_switch_are_the_originals() {
        assert_eq!(
            json!([
                SIDEBAR_WIDTH,
                SIDEBAR_HORIZONTAL_PADDING_COLUMNS,
                SIDEBAR_CONTENT_WIDTH,
                SIDEBAR_OVERLAY_BACKGROUND,
                DEFAULT_SIDEBAR_STATE
            ]),
            rows("sidebarConstants")[0]
        );
        let cases = rows("sidebarLayout");
        assert_eq!(cases.len(), 20);
        for case in cases {
            let width = case["width"].as_f64().unwrap();
            let state = SidebarControllerState {
                narrow_overlay_open: case["narrowOverlayOpen"] == json!(true),
                preference: serde_json::from_value(case["preference"].clone()).unwrap(),
                ..DEFAULT_SIDEBAR_STATE
            };
            let layout = sidebar_layout_for_terminal(width, &state);
            assert_eq!(json!(layout), case["layout"], "{case}");
            assert_eq!(
                json!(toggle_sidebar_state(&state, width)),
                case["toggled"],
                "{case}"
            );
        }
    }

    #[test]
    fn the_controller_is_the_originals() {
        let cases = rows("sidebarController");
        assert_eq!(cases.len(), 2);
        for case in cases {
            let mut controller = SidebarController::new(case["width"].as_f64().unwrap());
            for state in case["states"].as_array().unwrap() {
                let act = state["act"].as_str().unwrap();
                let answer = match act.strip_prefix("section ") {
                    Some(section) => {
                        let section = serde_json::from_value(json!(section)).unwrap();
                        Some(controller.toggle_sidebar_section(section))
                    }
                    None => (act == "toggle").then(|| controller.toggle_sidebar()),
                };
                assert_eq!(json!(answer), state["answer"], "{state}");
                assert_eq!(json!(controller.layout()), state["layout"], "{state}");
                assert_eq!(json!(controller.sections()), state["sections"], "{state}");
                assert_eq!(
                    Some(controller.terminal_width()),
                    state["terminalWidth"].as_f64()
                );
            }
        }
        let mut controller = SidebarController::new(80.0);
        controller.set_terminal_width(121.5);
        assert!(controller.layout().wide);
    }
}
