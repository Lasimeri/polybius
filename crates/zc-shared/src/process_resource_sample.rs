//! Port of `packages/shared/src/processResourceSample.ts`: the source tags of process resource
//! samples and the sampling period of the CLI.

use serde::{Deserialize, Serialize};

/// The lanes of a process resource sample, in the order of the TypeScript tuple
/// (`PROCESS_RESOURCE_CLI_LANES`).
pub const PROCESS_RESOURCE_CLI_LANES: [ProcessResourceCliLane; 3] = [
    ProcessResourceCliLane::Chat,
    ProcessResourceCliLane::Plugin,
    ProcessResourceCliLane::McpStatus,
];

/// The source tag of a process resource sample; compatible with the server resource query
/// protocol, and carries no event reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProcessResourceCliLane {
    /// `"chat"`
    #[serde(rename = "chat")]
    Chat,
    /// `"plugin"`
    #[serde(rename = "plugin")]
    Plugin,
    /// `"mcp-status"`
    #[serde(rename = "mcp-status")]
    McpStatus,
}

impl ProcessResourceCliLane {
    /// The lane as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            ProcessResourceCliLane::Chat => "chat",
            ProcessResourceCliLane::Plugin => "plugin",
            ProcessResourceCliLane::McpStatus => "mcp-status",
        }
    }
}

/// The sampling period of the CLI process resources in milliseconds; it shares one beat with
/// the aggregation on the app side, so the two sides cannot drift apart.
pub const ZCODE_CLI_RESOURCE_SAMPLE_INTERVAL_MS: u64 = 60_000;

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn lanes_keep_the_tuple_order_and_wire_names() {
        let names: Vec<&str> = PROCESS_RESOURCE_CLI_LANES
            .iter()
            .map(|lane| lane.as_str())
            .collect();
        assert_eq!(names, ["chat", "plugin", "mcp-status"]);
        for lane in PROCESS_RESOURCE_CLI_LANES {
            let value = serde_json::to_value(lane).expect("a unit variant serializes");
            assert_eq!(value, Value::String(lane.as_str().to_owned()));
            let back: ProcessResourceCliLane =
                serde_json::from_value(value).expect("the wire name reads back");
            assert_eq!(back, lane);
        }
    }

    #[test]
    fn sample_interval_is_one_minute() {
        assert_eq!(ZCODE_CLI_RESOURCE_SAMPLE_INTERVAL_MS, 60_000);
    }
}
