//! Port of `apps/zcode-cli/packages/core/src/repl/browser-turn-state.ts` (80 lines).
//!
//! The per-turn browser screenshot candidate: a process-wide map keyed by
//! `<sessionId>:<turnId>`, as the original's module-level `Map`. One lock around the map; no
//! function awaits, so every call is one critical section.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::{Map, Value};
use zc_contracts::interfaces::browser_control_port::BrowserResponseMeta;

/// `BrowserTurnScreenshotCandidate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserTurnScreenshotCandidate {
    pub browser_generation: i64,
    pub browser_id: String,
}

/// `BrowserTurnState` (module-private in the original; returned by `consume`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserTurnState {
    pub candidate: Option<BrowserTurnScreenshotCandidate>,
}

fn states() -> MutexGuard<'static, HashMap<String, BrowserTurnState>> {
    static STATES: OnceLock<Mutex<HashMap<String, BrowserTurnState>>> = OnceLock::new();
    STATES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn state_key(session_id: &str, turn_id: &str) -> String {
    format!("{session_id}:{turn_id}")
}

/// `readState(...).candidate = candidate`: creates the entry when absent.
fn set_candidate(session_id: &str, turn_id: &str, candidate: BrowserTurnScreenshotCandidate) {
    states()
        .entry(state_key(session_id, turn_id))
        .or_default()
        .candidate = Some(candidate);
}

/// Input of `recordBrowserTurnPageActivity`.
pub struct RecordBrowserTurnPageActivityInput<'a> {
    pub meta: &'a BrowserResponseMeta,
    pub session_id: String,
    pub turn_id: Option<String>,
}

/// `recordBrowserTurnPageActivity`.
pub fn record_browser_turn_page_activity(input: RecordBrowserTurnPageActivityInput<'_>) {
    let Some(turn_id) = input.turn_id.as_deref().filter(|id| !id.is_empty()) else {
        return;
    };
    if input.meta.tab_id.as_deref().is_none_or(str::is_empty) {
        return;
    }
    set_candidate(
        &input.session_id,
        turn_id,
        BrowserTurnScreenshotCandidate {
            browser_generation: input.meta.browser_generation,
            browser_id: input.meta.browser_id.clone(),
        },
    );
}

/// `asRecord`: a non-array object.
fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// `Number.isInteger` over a JSON number, as an `i64`. An integral number outside the `i64`
/// range (|x| >= 2^63) is refused (the original accepts it as a float).
fn integer_of(value: &Value) -> Option<i64> {
    if let Some(n) = value.as_i64() {
        return Some(n);
    }
    let f = value.as_f64()?;
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    (f.is_finite() && f.fract() == 0.0 && (-LIMIT..LIMIT).contains(&f)).then_some(f as i64)
}

/// Input of `recordBrowserTurnToolResult`.
pub struct RecordBrowserTurnToolResultInput<'a> {
    pub output: &'a Value,
    pub session_id: String,
    pub tool_name: String,
    pub turn_id: String,
}

/// `recordBrowserTurnToolResult`.
pub fn record_browser_turn_tool_result(input: RecordBrowserTurnToolResultInput<'_>) {
    if input.tool_name != "js" && input.tool_name != "mcp__node_repl__js" {
        return;
    }
    let output = as_record(Some(input.output));
    let response_meta = as_record(output.and_then(|o| o.get("_meta")))
        .or_else(|| as_record(output.and_then(|o| o.get("responseMeta"))));
    let candidate = as_record(response_meta.and_then(|m| m.get("zcode/browserTurnScreenshot")));
    let Some(candidate) = candidate else {
        return;
    };
    let Some(browser_id) = candidate.get("browserId").and_then(Value::as_str) else {
        return;
    };
    let Some(browser_generation) = candidate.get("browserGeneration").and_then(integer_of) else {
        return;
    };
    set_candidate(
        &input.session_id,
        &input.turn_id,
        BrowserTurnScreenshotCandidate {
            browser_generation,
            browser_id: browser_id.to_string(),
        },
    );
}

/// `consumeBrowserTurnState`: removes and returns the entry.
pub fn consume_browser_turn_state(session_id: &str, turn_id: &str) -> Option<BrowserTurnState> {
    states().remove(&state_key(session_id, turn_id))
}

/// `clearBrowserTurnState`.
pub fn clear_browser_turn_state(session_id: &str, turn_id: &str) {
    states().remove(&state_key(session_id, turn_id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Expected values pinned by lanes/t10/browser_turn_state_probe.ts (the original, 2026-12-08).
    // Session ids are unique to this test: the map is process-wide.
    fn cand(id: &str, generation: i64) -> Option<BrowserTurnState> {
        Some(BrowserTurnState {
            candidate: Some(BrowserTurnScreenshotCandidate {
                browser_generation: generation,
                browser_id: id.to_string(),
            }),
        })
    }

    #[test]
    fn records_consumes_and_clears_like_the_original() {
        let s = "bts-test";
        let c =
            json!({ "zcode/browserTurnScreenshot": { "browserId": "b1", "browserGeneration": 3 } });
        let cases: Vec<(&str, &str, Value, Option<BrowserTurnState>)> = vec![
            ("js", "_meta", c.clone(), cand("b1", 3)),
            (
                "mcp__node_repl__js",
                "responseMeta",
                c.clone(),
                cand("b1", 3),
            ),
            ("shell", "_meta", c.clone(), None),
            (
                "js",
                "_meta",
                json!({ "zcode/browserTurnScreenshot": { "browserId": "b1", "browserGeneration": 3.5 } }),
                None,
            ),
            (
                "js",
                "_meta",
                json!({ "zcode/browserTurnScreenshot": { "browserId": 7, "browserGeneration": 3 } }),
                None,
            ),
            (
                "js",
                "_meta",
                json!({ "zcode/browserTurnScreenshot": [1] }),
                None,
            ),
            ("js", "_meta", json!([]), None),
        ];
        for (i, (tool, key, meta, expected)) in cases.into_iter().enumerate() {
            let turn = format!("t{i}");
            let mut output = Map::new();
            output.insert(key.to_string(), meta);
            record_browser_turn_tool_result(RecordBrowserTurnToolResultInput {
                output: &Value::Object(output),
                session_id: s.to_string(),
                tool_name: tool.to_string(),
                turn_id: turn.clone(),
            });
            assert_eq!(consume_browser_turn_state(s, &turn), expected, "case {i}");
        }
        record_browser_turn_tool_result(RecordBrowserTurnToolResultInput {
            output: &json!({ "_meta": [], "responseMeta": c }),
            session_id: s.to_string(),
            tool_name: "js".to_string(),
            turn_id: "a".to_string(),
        });
        assert_eq!(consume_browser_turn_state(s, "a"), cand("b1", 3));

        let meta = |id: &str, generation: i64, tab: Option<&str>| {
            serde_json::from_value::<BrowserResponseMeta>(json!({
                "browserUse": true, "backendType": "cdp", "browserId": id,
                "browserGeneration": generation, "openTabIds": [], "tabId": tab,
            }))
        };
        let (Ok(p), Ok(q), Ok(r)) = (
            meta("p", 9, Some("x")),
            meta("q", 9, None),
            meta("r", 1, Some("x")),
        ) else {
            panic!("BrowserResponseMeta fixture does not parse");
        };
        for (m, turn) in [(&p, "p"), (&q, "q"), (&r, "r")] {
            record_browser_turn_page_activity(RecordBrowserTurnPageActivityInput {
                meta: m,
                session_id: s.to_string(),
                turn_id: Some(turn.to_string()),
            });
        }
        assert_eq!(consume_browser_turn_state(s, "p"), cand("p", 9));
        assert_eq!(consume_browser_turn_state(s, "q"), None);
        assert_eq!(consume_browser_turn_state(s, "p"), None);
        clear_browser_turn_state(s, "r");
        assert_eq!(consume_browser_turn_state(s, "r"), None);
    }
}
