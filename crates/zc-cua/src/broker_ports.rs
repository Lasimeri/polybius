//! Port of `packages/zcode-cua/broker-ports.js` (7 lines) with its `broker-ports.d.ts` (28 lines):
//! what a screen may ask about the permissions of Computer Use without the rest of the broker.
//!
//! It does nothing on a machine: one comparison and one constant answer.
//!
//! The types are those of [`crate::broker`], re-exported as the original does.
//!
//! Difference: the original's `isCuaPermissionStatusAvailable` also narrows the type for its
//! caller. Here it is a plain bool, and the caller matches the answer itself.
//!
//! Proven by the `available` and `capture` rows of lanes/t26/cua_ports_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured).

pub use crate::broker::{
    CuaPermissionRestartOptions, CuaPermissionRestartResult, CuaPermissionState,
    CuaPermissionStatus, CuaPermissionStatusQueryOptions, CuaPermissionStatusResult,
    ICuaPermissionService,
};

/// Whether an answer says that Computer Use is there. A status that leaves `available` out says
/// no.
pub fn is_cua_permission_status_available(result: Option<&CuaPermissionStatusResult>) -> bool {
    match result {
        Some(CuaPermissionStatusResult::Status(status)) => status.available == Some(true),
        Some(CuaPermissionStatusResult::Unavailable(status)) => status.available,
        None => false,
    }
}

/// Whether the screen is captured to see if that is allowed: never, whatever is asked for.
pub fn should_run_cua_screen_capture_probe(
    _state: Option<CuaPermissionState>,
    _options: Option<&CuaPermissionStatusQueryOptions>,
) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value};

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/cua_ports_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    #[test]
    fn only_a_status_that_says_so_is_available() {
        let mut wrong = Vec::new();
        for row in rows("available", 7) {
            let result: Option<CuaPermissionStatusResult> =
                serde_json::from_value(row["result"].clone()).expect("a row holds an answer");
            if row["answer"] != is_cua_permission_status_available(result.as_ref()) {
                wrong.push(row["case"].to_string());
            }
        }
        assert!(wrong.is_empty(), "{} cases: {wrong:?}", wrong.len());
    }

    #[test]
    fn the_screen_is_never_captured_to_find_out() {
        let mut wrong = Vec::new();
        for row in rows("capture", 20) {
            let state: Option<CuaPermissionState> =
                serde_json::from_value(row["state"].clone()).expect("a row holds a state");
            let options = row
                .get("options")
                .map(|options| CuaPermissionStatusQueryOptions {
                    probe_screen_capture: options["probeScreenCapture"].as_bool(),
                    extra: Map::new(),
                });
            if row["answer"] != should_run_cua_screen_capture_probe(state, options.as_ref()) {
                wrong.push(format!("{} {}", row["state"], row["options"]));
            }
        }
        assert!(wrong.is_empty(), "{} cases: {wrong:?}", wrong.len());
    }
}
