//! Port of `apps/zcode-cli/packages/core/src/subagent/mcp-config.ts` (99 lines).
//!
//! The MCP side of a subagent profile: the servers its `mcpServers` list scopes in, the
//! servers its `allowedTools` require, and whether a required server is connected.
//!
//! One place where one to one cannot hold: the original keeps an inline server spec that
//! passes `isMcpServerConfig` as the raw object it is. The port holds typed configs, so a spec
//! that passes the check but does not deserialize into `McpServerConfig` (a mistyped optional
//! field, for instance) is reported among `invalid_server_names` instead.

use serde_json::Value;
use zc_contracts::interfaces::mcp_port::{McpServerConfig, McpServerStatus, McpServerStatusKind};
use zc_contracts::interfaces::shared::JsRecord;
use zc_json::number::is_js_whitespace;

use crate::mcp::name::matches_model_visible_mcp_server_name;

/// `ParsedAgentMcpServers`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedAgentMcpServers {
    /// `invalidServerNames`.
    pub invalid_server_names: Vec<String>,
    /// `missingServerNames`.
    pub missing_server_names: Vec<String>,
    /// `scopedServers`.
    pub scoped_servers: JsRecord<McpServerConfig>,
}

/// `parseAgentMcpServers`. A configured server is typed already, so it always passes the
/// original's shape check.
pub fn parse_agent_mcp_servers(
    mcp_servers: Option<&[Value]>,
    configured_servers: &JsRecord<McpServerConfig>,
) -> ParsedAgentMcpServers {
    let mut parsed = ParsedAgentMcpServers::default();
    for spec in mcp_servers.unwrap_or_default() {
        if let Value::String(spec) = spec {
            let server_name = js_trim(spec);
            if !server_name.is_empty() {
                match configured_servers.get(server_name) {
                    None => parsed.missing_server_names.push(server_name.to_string()),
                    Some(config) => {
                        parsed
                            .scoped_servers
                            .insert(server_name.to_string(), config.clone());
                    }
                }
                continue;
            }
        }
        let Value::Object(spec) = spec else {
            continue;
        };
        for (server_name, config) in spec {
            let normalized_server_name = js_trim(server_name);
            if normalized_server_name.is_empty() {
                continue;
            }
            let typed = is_mcp_server_config(config)
                .then(|| serde_json::from_value::<McpServerConfig>(config.clone()).ok())
                .flatten();
            match typed {
                Some(config) => {
                    parsed
                        .scoped_servers
                        .insert(normalized_server_name.to_string(), config);
                }
                None => parsed
                    .invalid_server_names
                    .push(normalized_server_name.to_string()),
            }
        }
    }
    parsed
}

/// `matchesRequiredMcpServer`. The required-server check uses the same model-visible naming
/// as MCP tool names (`plugin:a:b` becomes `plugin_a_b`), so a connected plugin server is not
/// reported missing.
pub fn matches_required_mcp_server(
    required_name: &str,
    statuses: &JsRecord<McpServerStatus>,
) -> bool {
    if required_name == "*" {
        return statuses
            .values()
            .any(|status| status.status == McpServerStatusKind::Connected);
    }
    let expected = required_name.to_lowercase();
    statuses.iter().any(|(server_name, status)| {
        status.status == McpServerStatusKind::Connected
            && matches_model_visible_mcp_server_name(&expected, server_name)
    })
}

/// `matchesScopedMcpServer`.
pub fn matches_scoped_mcp_server(
    required_name: &str,
    scoped_servers: &JsRecord<McpServerConfig>,
) -> bool {
    if required_name == "*" {
        return !scoped_servers.is_empty();
    }
    scoped_servers
        .keys()
        .any(|server_name| matches_model_visible_mcp_server_name(required_name, server_name))
}

/// `extractRequiredMcpServerNames`: distinct, in first-seen order.
pub fn extract_required_mcp_server_names(allowed_tools: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for tool in allowed_tools {
        if let Some(required_name) = extract_required_mcp_server_name(tool)
            && !names.contains(&required_name)
        {
            names.push(required_name);
        }
    }
    names
}

/// `extractRequiredMcpServerName`: `trimmed.split("__")[1]`, when not empty.
fn extract_required_mcp_server_name(tool: &str) -> Option<String> {
    let trimmed = js_trim(tool);
    if trimmed == "mcp__*" || trimmed == "mcp" {
        return Some("*".to_string());
    }
    let rest = trimmed.strip_prefix("mcp__")?;
    let server_name = rest.split("__").next().unwrap_or("");
    (!server_name.is_empty()).then(|| server_name.to_string())
}

/// `isMcpServerConfig`.
fn is_mcp_server_config(value: &Value) -> bool {
    let Value::Object(value) = value else {
        return false;
    };
    match value.get("type").and_then(Value::as_str) {
        Some("stdio") => value.get("command").is_some_and(Value::is_string),
        Some("http" | "sse") => value.get("url").is_some_and(Value::is_string),
        _ => false,
    }
}

/// `String.prototype.trim`.
fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn statuses(value: Value) -> JsRecord<McpServerStatus> {
        serde_json::from_value(value).unwrap()
    }

    fn st(status: &str) -> Value {
        json!({"status": status, "transport": "stdio", "toolCount": 1, "updatedAt": "t"})
    }

    // Every expected value is the output of lanes/t8/step15_probe.ts.
    #[test]
    fn required_names_match_the_original() {
        let tools = strings(&[
            "mcp__*",
            " mcp ",
            "mcp__a__b",
            "mcp__a__c",
            "mcp__",
            "mcp____x",
            "mcp__B",
            "Read",
            "mcp_x",
            " mcp__plugin:x:y__z ",
        ]);
        assert_eq!(
            extract_required_mcp_server_names(&tools),
            strings(&["*", "a", "B", "plugin:x:y"])
        );
        assert!(extract_required_mcp_server_names(&[]).is_empty());

        let record = statuses(json!({
            "plugin:android-emulator:android-emulator": st("connected"),
            "Github": st("connected"),
            "down": st("failed"),
        }));
        let names = [
            "*",
            "github",
            "GIT",
            "android-emulator",
            "plugin_android-emulator",
            "down",
            "missing",
            "",
            " github ",
        ];
        let got: Vec<bool> = names
            .iter()
            .map(|name| matches_required_mcp_server(name, &record))
            .collect();
        assert_eq!(
            got,
            [true, true, true, true, true, false, false, false, true]
        );
        assert!(!matches_required_mcp_server(
            "*",
            &statuses(json!({"down": st("failed")}))
        ));
        assert!(!matches_required_mcp_server("*", &JsRecord::new()));
    }

    #[test]
    fn parsing_and_scope_match_the_original() {
        // The original's `bad` and `s` entries fail its shape check; typed configs cannot hold
        // them, so only the two valid ones are configured here.
        let configured: JsRecord<McpServerConfig> = serde_json::from_value(json!({
            "a": {"type": "stdio", "command": "x"},
            "h": {"type": "http", "url": "u"},
        }))
        .unwrap();
        assert_eq!(
            [
                matches_scoped_mcp_server("*", &configured),
                matches_scoped_mcp_server("*", &JsRecord::new()),
                matches_scoped_mcp_server("A", &configured),
                matches_scoped_mcp_server("zz", &configured),
            ],
            [true, false, true, false]
        );
        assert_eq!(
            parse_agent_mcp_servers(None, &configured),
            ParsedAgentMcpServers::default()
        );
        let specs = json!([" a ", "", "  ", "nope", 5, null, ["a"],
            {" r ": {"type": "http", "url": "v"}, "  ": {"type": "stdio", "command": "c"},
             "x": {"type": "ws"}, "y": [], "h": {"type": "sse", "url": "w"}}, "h"]);
        let parsed = parse_agent_mcp_servers(Some(specs.as_array().unwrap()), &configured);
        assert_eq!(parsed.invalid_server_names, strings(&["x", "y"]));
        assert_eq!(parsed.missing_server_names, strings(&["nope"]));
        assert_eq!(
            serde_json::to_value(&parsed.scoped_servers).unwrap(),
            json!({"a": {"type": "stdio", "command": "x"}, "r": {"type": "http", "url": "v"},
                "h": {"type": "http", "url": "u"}})
        );
        let keys: Vec<&str> = parsed.scoped_servers.keys().map(String::as_str).collect();
        assert_eq!(keys, ["a", "r", "h"]);
    }
}
