//! Port of `apps/zcode-cli/packages/contracts/src/tools/read-state.ts`: the read state contract
//! (what the Read tool remembers about a file it read).
//!
//! Differences from the TypeScript:
//! - `mtime` (always floored by `normalizeReadFileStateMtimeMs`), `offset` and `limit` are `i64`.
//! - `readAt: Date` is epoch milliseconds in Rust and an ISO string in JSON.

use serde::{Deserialize, Serialize};

use crate::events::session_events::iso_date;

/// What the Read tool remembers about one file it read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadFileState {
    /// The file path.
    pub path: String,
    /// The modification time of the file when it was read (epoch milliseconds, floored).
    pub mtime: i64,
    /// The content that was read.
    pub content: String,
    /// The first line that was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    /// The number of lines that were read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    /// Whether only a part of the file was read.
    pub is_partial_view: bool,
    /// When the file was read (epoch milliseconds; an ISO string in JSON).
    #[serde(with = "iso_date")]
    pub read_at: i64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_state_round_trips_with_an_iso_date() {
        let value = json!({
            "path": "/work/a.ts",
            "mtime": 1_700_000_000_123_i64,
            "content": "x",
            "offset": 3,
            "limit": 10,
            "isPartialView": true,
            "readAt": "2026-05-11T00:00:00.000Z"
        });
        let state: ReadFileState = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(state.read_at, 1_778_457_600_000);
        assert_eq!(serde_json::to_value(&state).unwrap(), value);
    }

    #[test]
    fn absent_window_fields_stay_absent() {
        let value = json!({
            "path": "/work/a.ts",
            "mtime": 1,
            "content": "",
            "isPartialView": false,
            "readAt": "1970-01-01T00:00:00.001Z"
        });
        let state: ReadFileState = serde_json::from_value(value.clone()).unwrap();
        assert_eq!((state.offset, state.limit), (None, None));
        assert_eq!(serde_json::to_value(&state).unwrap(), value);
    }
}
