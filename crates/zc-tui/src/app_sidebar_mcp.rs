//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar-mcp.tsx` (141 lines): the MCP section of
//! the sidebar: how many servers are connected, then at most five of them with their state,
//! transport and tool count, a failed one with its error below.
//!
//! The React component becomes a [`SidebarSectionView`]. The row helpers the original repeats in
//! this file (`rowLine`, `textLine`, `padEndDisplay`) are those of [`crate::app_sidebar`].

use std::cmp::Ordering;

use zc_contracts::interfaces::mcp_port::{
    McpServerStatus, McpServerStatusKind, McpServerTransportType,
};
use zc_i18n::types::{TuiCopy, TuiSidebarMcpSummaryInput};

use crate::app_model::McpSidebarState;
use crate::app_sidebar::{SidebarRow, SidebarSectionView, pad_end_display, sidebar_row, text_row};
use crate::app_sidebar_layout::{SIDEBAR_CONTENT_WIDTH, SidebarSectionId};
use crate::app_sidebar_section_header::sidebar_section_header;
use crate::app_terminal_width::truncate_display;
use crate::theme::PaletteColor;

const MCP_SERVER_ROW_LIMIT: usize = 5;
const MCP_STATUS_WIDTH: usize = 12;
const MCP_META_WIDTH: usize = 13;
const MCP_NAME_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - MCP_STATUS_WIDTH - MCP_META_WIDTH - 2;

/// `McpSection`.
pub fn mcp_section(
    copy: &TuiCopy,
    expanded: bool,
    mcp_status: &McpSidebarState,
) -> SidebarSectionView {
    SidebarSectionView {
        section: Some(SidebarSectionId::Mcp),
        header: sidebar_section_header(copy.sidebar.sections.mcp, expanded),
        rows: if expanded {
            mcp_lines(copy, mcp_status)
        } else {
            Vec::new()
        },
    }
}

fn mcp_lines(copy: &TuiCopy, state: &McpSidebarState) -> Vec<SidebarRow> {
    let labels = &copy.sidebar.mcp;
    let mut entries: Vec<(&String, &McpServerStatus)> = state.servers.iter().collect();
    entries.sort_by(|(left, _), (right, _)| locale_compare(left, right));
    let connected = entries
        .iter()
        .filter(|(_, server)| server.status == McpServerStatusKind::Connected)
        .count();
    let summary = (labels.summary)(&TuiSidebarMcpSummaryInput {
        connected: connected as i64,
        total: entries.len() as i64,
    });
    let mut lines = vec![sidebar_row(labels.servers, &summary, "mcp-summary")];

    if state.loading && entries.is_empty() {
        lines.push(text_row(labels.loading, PaletteColor::Muted, "mcp-loading"));
        return lines;
    }
    // An empty error text counts as none.
    let error = state.error.as_deref().filter(|error| !error.is_empty());
    if entries.is_empty() {
        let (text, color) = match error {
            Some(_) => (labels.load_failed, PaletteColor::Warning),
            None => (labels.empty, PaletteColor::Muted),
        };
        lines.push(text_row(text, color, "mcp-empty"));
        lines.extend(error.map(|error| text_row(error, PaletteColor::Danger, "mcp-error")));
        return lines;
    }

    for (name, status) in entries.iter().take(MCP_SERVER_ROW_LIMIT) {
        lines.push(mcp_server_line(copy, name, status));
        if let Some(error) = status.error.as_deref().filter(|error| !error.is_empty()) {
            lines.push(text_row(
                &truncate_display(error, SIDEBAR_CONTENT_WIDTH),
                PaletteColor::Warning,
                &format!("mcp-{name}-error"),
            ));
        }
    }
    if entries.len() > MCP_SERVER_ROW_LIMIT {
        lines.push(text_row(
            &(labels.more)((entries.len() - MCP_SERVER_ROW_LIMIT) as i64),
            PaletteColor::Muted,
            "mcp-more",
        ));
    }
    if error.is_some() {
        lines.push(text_row(
            labels.load_failed,
            PaletteColor::Warning,
            "mcp-refresh-error",
        ));
    }
    lines
}

fn mcp_server_line(copy: &TuiCopy, name: &str, status: &McpServerStatus) -> SidebarRow {
    let labels = &copy.sidebar.mcp;
    let (label, color) = match status.status {
        McpServerStatusKind::Connected => (labels.status.connected, PaletteColor::Success),
        McpServerStatusKind::Connecting => (labels.status.connecting, PaletteColor::Accent),
        McpServerStatusKind::Disabled => (labels.status.disabled, PaletteColor::Muted),
        McpServerStatusKind::Disconnected => (labels.status.disconnected, PaletteColor::Muted),
        McpServerStatusKind::Failed => (labels.status.failed, PaletteColor::Danger),
        McpServerStatusKind::Untrusted => (labels.status.untrusted, PaletteColor::Warning),
    };
    let transport = match status.transport {
        McpServerTransportType::Stdio => "stdio",
        McpServerTransportType::Http => "http",
        McpServerTransportType::Sse => "sse",
    };
    let meta = format!("{transport} {}", (labels.tools)(status.tool_count));
    text_row(
        &format!(
            "{} {} {}",
            pad_end_display(label, MCP_STATUS_WIDTH),
            truncate_display(name, MCP_NAME_WIDTH),
            truncate_display(&meta, MCP_META_WIDTH)
        ),
        color,
        &format!("mcp-{name}"),
    )
}

/// `left.localeCompare(right)` for the names of servers.
fn locale_compare(left: &str, right: &str) -> Ordering {
    zc_libs::locale_compare::locale_compare(left, right, Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::{record, section_texts};
    use serde_json::{Value, json};

    /// A recorded state: the probe's servers have no `updatedAt`, which nothing shows.
    pub(crate) fn mcp_state(value: &Value) -> McpSidebarState {
        let mut value = value.clone();
        for server in value["servers"].as_object_mut().unwrap().values_mut() {
            server["updatedAt"] = json!("");
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_section_is_the_originals() {
        let cases = record("mcpSection");
        assert_eq!(cases.len(), 6);
        for case in cases {
            let state = mcp_state(&case["mcpStatus"]);
            let view = mcp_section(default_tui_copy(), case["expanded"] == json!(true), &state);
            assert_eq!(json!(section_texts(&view)), case["rows"], "{case}");
        }
    }

    /// `locale_compare` answers every pair of lanes/t23/locale_compare_probe.out as real node does,
    /// in both directions. The configuration takes every text as the name of a server
    /// (`servers: z.record(z.string(), ...)`), so every pair can be asked.
    #[test]
    fn names_are_compared_as_node_compares_them() {
        /// The sign of `left.localeCompare(right)` among the six of a pair.
        const DEFAULT: usize = 3;
        let (mut asked, mut wrong) = ((0, 0), (0, 0));
        for line in include_str!("../../../lanes/t23/locale_compare_probe.out").lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            if row["kind"] != "pair" {
                continue;
            }
            let (left, right) = (
                row["left"].as_str().unwrap(),
                row["right"].as_str().unwrap(),
            );
            let node = row["signs"][DEFAULT].as_i64().unwrap().cmp(&0);
            let differs = locale_compare(left, right) != node
                || locale_compare(right, left) != node.reverse();
            let ascii = left.is_ascii() && right.is_ascii();
            asked = (asked.0 + 1, asked.1 + usize::from(ascii));
            wrong = (
                wrong.0 + usize::from(differs),
                wrong.1 + usize::from(differs && ascii),
            );
        }
        // All pairs, and those of ASCII alone.
        assert_eq!((asked, wrong), ((2103, 324), (0, 0)));
    }

    #[test]
    fn names_sort_without_case_first() {
        let mut names = ["b", "B", "a_b", "a-b", "a1", "ab", "A", "a", "10", "9"];
        names.sort_by(|left, right| locale_compare(left, right));
        assert_eq!(
            names,
            ["10", "9", "a", "A", "a_b", "a-b", "a1", "ab", "b", "B"]
        );
    }
}
