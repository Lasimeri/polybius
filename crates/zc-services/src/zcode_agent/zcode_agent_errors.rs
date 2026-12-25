//! Port of `packages/services/src/zcode-agent/zcodeAgentErrors.ts` (20 lines): the error of an
//! agent that is too old to refresh the status of its MCP servers alone.
//!
//! An old agent answers that request with -32602 and a text of its schema, which a screen cannot
//! recognize safely; the stable code here tells the settings page to stop asking.
//!
//! The original's one test sends the error over its RPC channel; that glue between processes has
//! no port, and the rows take the error itself.
//!
//! Difference: [`is_zcode_agent_mcp_status_mode_unsupported_error`] takes a JSON value, the form in
//! which an error of another process arrives.
//!
//! Proven by the `unsupported` row and the 16 `is-unsupported` rows of lanes/t26/group_e_probe.out
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::fmt;

use serde_json::Value;

/// The code of [`ZCodeAgentMcpStatusModeUnsupportedError`].
pub const ZCODE_AGENT_MCP_STATUS_MODE_UNSUPPORTED_ERROR_CODE: &str =
    "ZCODE_AGENT_MCP_STATUS_MODE_UNSUPPORTED";

/// The agent cannot refresh the status of its MCP servers alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZCodeAgentMcpStatusModeUnsupportedError;

impl ZCodeAgentMcpStatusModeUnsupportedError {
    /// The error's name.
    pub const NAME: &'static str = "ZCodeAgentMcpStatusModeUnsupportedError";
    /// The error's code.
    pub const CODE: &'static str = ZCODE_AGENT_MCP_STATUS_MODE_UNSUPPORTED_ERROR_CODE;
}

impl fmt::Display for ZCodeAgentMcpStatusModeUnsupportedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The connected ZCode Agent does not support MCP status-only refresh")
    }
}

impl std::error::Error for ZCodeAgentMcpStatusModeUnsupportedError {}

/// Whether an error that arrived as JSON is that one, by its code alone.
pub fn is_zcode_agent_mcp_status_mode_unsupported_error(error: &Value) -> bool {
    error.get("code").and_then(Value::as_str)
        == Some(ZCODE_AGENT_MCP_STATUS_MODE_UNSUPPORTED_ERROR_CODE)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_e_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn the_error_and_its_code_are_those_of_the_rows() {
        type Error = ZCodeAgentMcpStatusModeUnsupportedError;
        let rows_of_error = rows("unsupported");
        assert_eq!(rows_of_error.len(), 1);
        let row = &rows_of_error[0];
        let error = ZCodeAgentMcpStatusModeUnsupportedError;
        assert_eq!(row["message"], error.to_string());
        assert_eq!(row["text"], format!("{}: {error}", Error::NAME));
        assert_eq!(row["name"], Error::NAME);
        assert_eq!(row["code"], Error::CODE);
        assert_eq!(row["constant"], Error::CODE);
        let arrived = json!({ "code": Error::CODE, "message": error.to_string() });
        assert_eq!(
            row["itself"],
            is_zcode_agent_mcp_status_mode_unsupported_error(&arrived)
        );

        let rows = rows("is-unsupported");
        assert_eq!(rows.len(), 16);
        for row in &rows {
            let answer = is_zcode_agent_mcp_status_mode_unsupported_error(&row["value"]);
            assert_eq!(row["answer"], answer, "{row}");
        }
    }
}
