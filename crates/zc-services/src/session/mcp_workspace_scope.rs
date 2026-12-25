//! Port of `packages/services/src/session/mcpWorkspaceScope.ts` (57 lines), but for its win32
//! branch.
//!
//! A user's own filesystem server may allow fixed directories only, and the agent then fails to
//! write files of the current project with "Access denied - path outside allowed directories". The
//! workspace is added to the server's arguments for this session and is stored nowhere. It is
//! added only when the path exists on this machine, so that a remote workspace never reaches a
//! local server.
//!
//! NOT PORTED: line 7, the comparison of paths in lower case on win32.
//!
//! Difference: the original answers the same array when it changes nothing; here the servers move
//! in and out, and an unchanged list is an equal one.
//!
//! The file has no type of its own. A server's arguments and environment can hold a secret:
//! nothing here writes them into a text, and a failing test names the number of its row alone.
//!
//! Proven by the 27 `mcp-scope` rows of lanes/t26/group_j_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::path::Path;

use zc_json::number::is_js_whitespace;
use zc_libs::posix_path::normalize;
use zc_shared::mcp::{ZCodeAgentMcpServer, ZCodeAgentMcpStdioServer};

/// The servers of a session, each filesystem server among them with the workspace allowed.
pub fn append_workspace_to_filesystem_mcp_servers(
    mcp_servers: Option<Vec<ZCodeAgentMcpServer>>,
    workspace_path: &str,
) -> Option<Vec<ZCodeAgentMcpServer>> {
    let mut servers = mcp_servers?;
    let workspace = workspace_path.trim_matches(is_js_whitespace);
    if servers.is_empty() || workspace.is_empty() || !Path::new(workspace).exists() {
        return Some(servers);
    }
    let workspace_key = normalize_path_for_compare(workspace);
    for server in &mut servers {
        let ZCodeAgentMcpServer::Stdio(server) = server else {
            continue;
        };
        let is_allowed = |arg: &String| normalize_path_for_compare(arg) == workspace_key;
        if is_filesystem_server(server) && !server.args.iter().any(is_allowed) {
            server.args.push(workspace.to_string());
        }
    }
    Some(servers)
}

fn is_filesystem_server(server: &ZCodeAgentMcpStdioServer) -> bool {
    server.name == "filesystem"
        && server
            .args
            .iter()
            .any(|arg| arg.contains("@modelcontextprotocol/server-filesystem"))
}

fn normalize_path_for_compare(value: &str) -> String {
    normalize(value.trim_matches(is_js_whitespace))
        .trim_end_matches(['/', '\\'])
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_j_probe.out");

    #[test]
    fn an_existing_workspace_is_allowed_once() {
        let scratch = std::env::current_exe()
            .expect("the test executable")
            .with_file_name(format!("mcp-workspace-scope-{}", std::process::id()));
        fs::create_dir(&scratch).expect("a directory of this test");
        let path = scratch.to_str().expect("a path in UTF-8");

        let mut count = 0;
        let mut wrong = Vec::new();
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "mcp-scope" {
                continue;
            }
            let read = |value: &Value| -> Option<Vec<ZCodeAgentMcpServer>> {
                let text = value.to_string().replace("SCRATCH", path);
                serde_json::from_str(&text).expect("the servers of a row")
            };
            let workspace = row["workspace"].as_str().expect("a workspace");
            let answer = append_workspace_to_filesystem_mcp_servers(
                read(&row["servers"]),
                &workspace.replace("SCRATCH", path),
            );
            if answer != read(&row["answer"]) {
                wrong.push(count);
            }
            count += 1;
        }
        fs::remove_dir(&scratch).expect("the directory of this test is empty");
        assert_eq!(count, 27);
        assert!(wrong.is_empty(), "rows that differ: {wrong:?}");
    }
}
