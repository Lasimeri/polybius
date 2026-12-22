//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/mcp.ts` (101 lines): `/mcp`.
//!
//! `localeCompare` is the comparison of tool names (zc-core tool/search/exposure.rs).

use zc_core::tool::search::exposure::locale_compare;
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::types::{CommandCenterDeps, CommandCenterMcpStatus};
use crate::command_center::utils::split_args;

const MCP_COMMAND_USAGE: &str = "Usage: /mcp [list|status|connect <server>|disconnect <server>]";
const NO_CONNECTIONS: &str = "MCP connection management is not available in this client.";

/// `handleMcpCommand(args, deps)`.
pub fn handle_mcp_command(
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    let mut words = split_args(args).into_iter();
    let action = words.next().unwrap_or_else(|| "list".to_string());
    let server_name = words.next();
    let response = match (action.as_str(), server_name) {
        ("list" | "status", _) => match &app.list_mcp_servers {
            None => "MCP is not available in this client.".to_string(),
            Some(list) => format_mcp_status_list(list()?),
        },
        ("connect", Some(name)) => match &app.connect_mcp_server {
            None => NO_CONNECTIONS.to_string(),
            Some(connect) => match connect(name.clone()) {
                Ok(status) => format!("MCP server {}.", format_mcp_status_line(&name, &status)),
                Err(message) => format!("Unable to connect MCP server {name}: {message}"),
            },
        },
        ("disconnect", Some(name)) => match &app.disconnect_mcp_server {
            None => NO_CONNECTIONS.to_string(),
            Some(disconnect) => match disconnect(name.clone())? {
                Some(status) => format!("MCP server {}.", format_mcp_status_line(&name, &status)),
                None => format!("MCP server is not connected: {name}"),
            },
        },
        _ => MCP_COMMAND_USAGE.to_string(),
    };
    Ok(deps.respond(response))
}

fn format_mcp_status_list(mut statuses: Vec<(String, CommandCenterMcpStatus)>) -> String {
    if statuses.is_empty() {
        return "No MCP servers configured.".to_string();
    }
    statuses.sort_by(|(a, _), (b, _)| locale_compare(a, b));
    let mut lines = vec!["MCP servers:".to_string()];
    lines.extend(
        statuses
            .iter()
            .map(|(name, status)| format!("- {}", format_mcp_status_line(name, status))),
    );
    lines.join("\n")
}

fn format_mcp_status_line(name: &str, status: &CommandCenterMcpStatus) -> String {
    let tools = match status.tool_count {
        1 => "1 tool".to_string(),
        count => format!("{count} tools"),
    };
    let error = match status.error.as_deref() {
        Some(error) if !error.is_empty() => format!(" ({error})"),
        _ => String::new(),
    };
    format!(
        "{name}: {} via {}; {tools}{error}",
        status.status, status.transport
    )
}
