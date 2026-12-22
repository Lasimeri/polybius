//! Port of `apps/zcode-cli/packages/adapters/src/plugins/mcp-official-auth.ts`: the strict reading
//! of `auth: { type: "zcode_official" }` in a plugin's `.mcp.json`, and the provenance the host
//! writes. It is a file of its own because the rules hold for the http and the stdio transport
//! and have nothing to do with templates or transport fields.

use serde_json::Value;
use zc_contracts::interfaces::mcp_port::{
    McpOfficialProvenance, McpOfficialProvenanceSource, ZCodeOfficialMcpAuthConfig,
    ZCodeOfficialMcpAuthProvider, ZCodeOfficialMcpAuthType,
};

use super::helpers::js_string_of;
use super::source_errors::PluginError;

/// Reads `auth` strictly. Not declared: `None` (an ordinary MCP server). Declared with another
/// shape: always an error, never a lenient fallback, which would let a configuration that looks
/// authenticated go out with anonymous requests.
pub fn parse_zcode_official_auth(
    value: Option<&Value>,
    mcp_key: &str,
) -> Result<Option<ZCodeOfficialMcpAuthConfig>, PluginError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Value::Object(record) = value else {
        return Err(PluginError::new(format!(
            "MCP server {mcp_key}: auth must be an object"
        )));
    };
    // The exact value, case-sensitive; aliases such as zcode-official are refused.
    if record.get("type").and_then(Value::as_str) != Some("zcode_official") {
        return Err(PluginError::new(format!(
            "MCP server {mcp_key}: unsupported auth type: {}",
            js_string_of(record.get("type"))
        )));
    }
    if record.get("provider").and_then(Value::as_str) != Some("jwt_token") {
        return Err(PluginError::new(format!(
            "MCP server {mcp_key}: unsupported auth provider: {}",
            js_string_of(record.get("provider"))
        )));
    }
    Ok(Some(ZCodeOfficialMcpAuthConfig {
        type_: ZCodeOfficialMcpAuthType::ZcodeOfficial,
        provider: ZCodeOfficialMcpAuthProvider::JwtToken,
    }))
}

/// The provenance the host writes at run time. It replaces an `official` field of the
/// `.mcp.json`: the party under review does not declare its own official identity.
pub fn build_official_provenance(mcp_key: &str, plugin_id: &str) -> McpOfficialProvenance {
    McpOfficialProvenance {
        plugin_id: plugin_id.to_string(),
        mcp_key: mcp_key.to_string(),
        source: McpOfficialProvenanceSource::Plugin,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::rows;

    #[test]
    fn auth_is_read_as_strictly_as_the_original_reads_it() {
        for (input, expected) in rows("parseZCodeOfficialAuth", 16) {
            let result = match parse_zcode_official_auth(Some(&input), "srv") {
                Ok(auth) => json!(auth),
                Err(error) => json!({ "error": error.message }),
            };
            assert_eq!(result, expected, "{input}");
        }
        assert_eq!(parse_zcode_official_auth(None, "srv"), Ok(None));
        for (input, expected) in rows("buildOfficialProvenance", 1) {
            let text = |index: usize| input[index].as_str().expect("a text");
            assert_eq!(json!(build_official_provenance(text(0), text(1))), expected);
        }
    }
}
