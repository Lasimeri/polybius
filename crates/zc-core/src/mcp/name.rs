//! Port of `apps/zcode-cli/packages/core/src/mcp/name.ts`: the model-visible names of MCP tools.
//!
//! A part keeps `[a-zA-Z0-9_-]`; every other UTF-16 unit becomes `_` (JavaScript's
//! `replace(/[^a-zA-Z0-9_-]/g, "_")` works per unit, so a character outside the Basic
//! Multilingual Plane becomes two underscores before the runs collapse to one).

use zc_contracts::interfaces::mcp_port::McpToolDescriptor;

/// `toMcpToolName`: the descriptor's own `name`, else `mcp__<server>__<tool>` with both parts
/// made model-visible.
pub fn to_mcp_tool_name(descriptor: &McpToolDescriptor) -> String {
    descriptor.name.clone().unwrap_or_else(|| {
        format!(
            "mcp__{}__{}",
            to_model_visible_mcp_name_part(&descriptor.server_name),
            to_model_visible_mcp_name_part(&descriptor.tool_name)
        )
    })
}

/// `toModelVisibleMcpNamePart`: every unit outside `[a-zA-Z0-9_-]` becomes `_`, runs of `_`
/// collapse to one, an empty result is `unknown`.
pub fn to_model_visible_mcp_name_part(name: &str) -> String {
    let mut sanitized = String::with_capacity(name.len());
    for unit in name.encode_utf16() {
        let keep = u8::try_from(unit)
            .ok()
            .filter(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-');
        let next = keep.map_or('_', char::from);
        if next == '_' && sanitized.ends_with('_') {
            continue;
        }
        sanitized.push(next);
    }
    if sanitized.is_empty() {
        "unknown".to_string()
    } else {
        sanitized
    }
}

/// `matchesModelVisibleMcpServerName`: the required name (trimmed, lower case, not empty)
/// equals or is contained in the raw or the model-visible server name (both lower case).
pub fn matches_model_visible_mcp_server_name(required_name: &str, server_name: &str) -> bool {
    let trim = |text: &str| {
        text.trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase()
    };
    let expected = trim(required_name);
    if expected.is_empty() {
        return false;
    }
    let raw_server_name = trim(server_name);
    let model_visible_server_name = to_model_visible_mcp_name_part(server_name).to_lowercase();
    raw_server_name == expected
        || model_visible_server_name == expected
        || raw_server_name.contains(&expected)
        || model_visible_server_name.contains(&expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn descriptor(server: &str, tool: &str) -> McpToolDescriptor {
        serde_json::from_value(json!({
            "serverName": server,
            "toolName": tool,
            "inputSchema": {"type": "object"},
        }))
        .expect("a descriptor")
    }

    /// Pinned by lanes/t2/mcp_probe.ts (`P.name`): `toMcpToolName` of the server names below
    /// and the tool `t.o.o-l`.
    #[test]
    fn tool_names_are_the_originals() {
        let cases = [
            ("stand-in", "mcp__stand-in__t_o_o-l"),
            ("probe.two", "mcp__probe_two__t_o_o-l"),
            ("a b/c", "mcp__a_b_c__t_o_o-l"),
            ("___", "mcp_____t_o_o-l"),
            ("", "mcp__unknown__t_o_o-l"),
            ("x..y", "mcp__x_y__t_o_o-l"),
            ("Uni\u{e9}", "mcp__Uni___t_o_o-l"),
        ];
        for (server, expected) in cases {
            assert_eq!(to_mcp_tool_name(&descriptor(server, "t.o.o-l")), expected);
        }
        let mut named = descriptor("s", "t");
        named.name = Some("given".to_string());
        assert_eq!(to_mcp_tool_name(&named), "given");
        assert_eq!(to_model_visible_mcp_name_part("a\u{1F600}b"), "a_b");
    }

    #[test]
    fn server_names_match_raw_or_model_visible() {
        assert!(matches_model_visible_mcp_server_name(
            " Probe.Two ",
            "probe.two"
        ));
        assert!(matches_model_visible_mcp_server_name(
            "probe_two",
            "probe.two"
        ));
        assert!(matches_model_visible_mcp_server_name("two", "probe.two"));
        assert!(!matches_model_visible_mcp_server_name("  ", "probe.two"));
        assert!(!matches_model_visible_mcp_server_name("three", "probe.two"));
    }
}
