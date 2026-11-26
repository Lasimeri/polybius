//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-hole.port.ts`:
//! the read side and the fill side of holes in a dynamic workflow run.
//!
//! Split out of dynamic-workflow-run.port.ts (the oxlint max-lines gate of 400 lines), after the
//! retune precedent (dynamic-workflow-run-retune.port.ts): the hole entries of the snapshot and
//! the request and result of `fillHole` live here, the port method itself stays on
//! DynamicWorkflowRunPort; no public name changes, the main port file re-exports them. Spec:
//! docs/dynamic-workflow/launch.md, "The `FillWorkflowHole` tool";
//! apps/zcode-cli/packages/dynamic-workflow/docs/execution-engine.md, "Holes".
//!
//! Differences from the TypeScript: `FillWorkflowHoleResult` (a union on `ok`) is an enum with
//! [`FillWorkflowHoleResult::to_json`] writing the TypeScript object.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::shared::{SessionId, ToolCallId};
use crate::tracing::tracer::TraceContext;

/// Whether a hole waits or was filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunHoleState {
    /// `"waiting"`
    #[serde(rename = "waiting")]
    Waiting,
    /// `"filled"`
    #[serde(rename = "filled")]
    Filled,
}

/// The projection of one hole on the snapshot
/// (apps/zcode-cli/packages/dynamic-workflow/docs/execution-engine.md, "The run snapshot"):
/// projected from the `hole-reached` / `hole-filled` events plus the engine's in-memory parking
/// table. **`waiting` only holds while the engine says it waits** (after the process died no
/// promise waits, and events alone would report a hole nobody asks as waiting); `filled` comes
/// from the events. The field is absent with zero entries, at most 32.
///
/// `line` / `before` / `after` are the three things the hole notification (core's progress
/// emitter) reads out: the line of the hole call in the draft and the phase names around it,
/// all from the compile output; absent when unreadable, and the notification leaves that
/// sentence out. The draft path is not here: it is the snapshot's `scriptPath`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunHole {
    /// The hole's site id (`hole#21b40fca`, keyed by name); `fillHole` only accepts it.
    pub site_id: String,
    /// The ordinal of this occurrence (one site can be reached several times in a loop).
    pub ordinal: i64,
    /// The hole's literal name.
    pub name: String,
    /// The type argument as written in the script (`Verdict`).
    #[serde(rename = "type")]
    pub type_: String,
    /// Waiting or filled.
    pub state: DynamicWorkflowRunHoleState,
    /// When it was reached (epoch ms); present while `waiting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// When it was filled (epoch ms); present when `filled`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled_at: Option<i64>,
    /// The session that filled it (the `parentSessionId` of the `fillHole` request).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled_by: Option<String>,
    /// The line of the hole call in the run's draft (from 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    /// The phase name before the hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// The phase name after the hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

/// The request of `DynamicWorkflowRunPort::fill_hole` (docs/dynamic-workflow/launch.md, "The
/// `FillWorkflowHole` tool"; engine docs, "The fill service's checks"). `body` is the
/// **statements** of the hole's function, byte for byte; splicing, compiling, the site
/// stability check and rewriting the draft are on the port implementation side.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicWorkflowRunFillHoleRequest {
    /// The run.
    pub run_id: String,
    /// The hole's site id (`hole#21b40fca`, keyed by name).
    pub hole_id: String,
    /// The function body.
    pub body: String,
    /// The filling session, recorded as `hole-filled.filledBy`.
    pub parent_session_id: Option<SessionId>,
    /// The FillWorkflowHole tool call behind this fill.
    pub tool_call_id: Option<ToolCallId>,
    /// The trace.
    pub trace: TraceContext,
}

/// The structured reason of a refused fill. The four are four different next steps for the
/// model: another run id / look at the run's state (stopped: ResumeWorkflowRun first) / edit the
/// fill file and hand in `path` / change nothing, the host is at fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunFillHoleRefusalReason {
    /// The journal has no such run.
    #[serde(rename = "run_not_found")]
    RunNotFound,
    /// The run is not in flight, or the hole is not the one it waits at (already filled, not
    /// reached yet, unknown id); the message says which.
    #[serde(rename = "hole_not_waiting")]
    HoleNotWaiting,
    /// The effective script does not compile; `diagnostics` is present. Nothing was spliced or
    /// recorded, the hole keeps waiting.
    #[serde(rename = "compile_failed")]
    CompileFailed,
    /// The compiled effective script renumbered an existing site: the analyzer's numbering rule
    /// broke, a host fault rather than the model's; the hole keeps waiting.
    #[serde(rename = "fill_ids_unstable")]
    FillIdsUnstable,
}

impl DynamicWorkflowRunFillHoleRefusalReason {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            DynamicWorkflowRunFillHoleRefusalReason::RunNotFound => "run_not_found",
            DynamicWorkflowRunFillHoleRefusalReason::HoleNotWaiting => "hole_not_waiting",
            DynamicWorkflowRunFillHoleRefusalReason::CompileFailed => "compile_failed",
            DynamicWorkflowRunFillHoleRefusalReason::FillIdsUnstable => "fill_ids_unstable",
        }
    }
}

/// One fill diagnostic. With `in_fill` true, `line` / `column` are coordinates **inside the
/// function body** (the spliced piece), otherwise script coordinates; the tool layer anchors it
/// to the fill file or to the run's draft accordingly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunFillHoleDiagnostic {
    /// The line.
    pub line: i64,
    /// The column.
    pub column: i64,
    /// The message.
    pub message: String,
    /// The diagnostic code.
    pub code: i64,
    /// The coordinates are inside the body.
    pub in_fill: bool,
}

/// The structured result of `fillHole`. On success `script_text` is the **effective script**
/// (the body spliced in, the stored one), from which the tool layer mints the display;
/// `script_path` is the run's draft (rewritten in place to the effective script; minted by the
/// implementation when the run had none); `phases_added` are the phase names the body brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillWorkflowHoleResult {
    /// `ok: true`.
    Filled {
        /// The phase names the body brought.
        phases_added: Vec<String>,
        /// The run's draft.
        script_path: Option<String>,
        /// The effective script.
        script_text: String,
    },
    /// `ok: false`.
    Refused {
        /// Why.
        reason: DynamicWorkflowRunFillHoleRefusalReason,
        /// The explanation.
        message: String,
        /// The compile diagnostics.
        diagnostics: Option<Vec<DynamicWorkflowRunFillHoleDiagnostic>>,
    },
}

impl FillWorkflowHoleResult {
    /// `ok`.
    pub fn is_ok(&self) -> bool {
        matches!(self, FillWorkflowHoleResult::Filled { .. })
    }

    /// The TypeScript object.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        match self {
            FillWorkflowHoleResult::Filled {
                phases_added,
                script_path,
                script_text,
            } => {
                map.insert("ok".to_string(), Value::Bool(true));
                map.insert(
                    "phasesAdded".to_string(),
                    Value::Array(phases_added.iter().cloned().map(Value::String).collect()),
                );
                if let Some(script_path) = script_path {
                    map.insert("scriptPath".to_string(), Value::String(script_path.clone()));
                }
                map.insert("scriptText".to_string(), Value::String(script_text.clone()));
            }
            FillWorkflowHoleResult::Refused {
                reason,
                message,
                diagnostics,
            } => {
                map.insert("ok".to_string(), Value::Bool(false));
                map.insert(
                    "reason".to_string(),
                    Value::String(reason.as_str().to_string()),
                );
                map.insert("message".to_string(), Value::String(message.clone()));
                if let Some(diagnostics) = diagnostics {
                    map.insert(
                        "diagnostics".to_string(),
                        serde_json::to_value(diagnostics).unwrap_or(Value::Array(Vec::new())),
                    );
                }
            }
        }
        Value::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn holes_and_results_use_the_wire_names() {
        let hole: DynamicWorkflowRunHole = serde_json::from_value(json!({
            "siteId": "hole#1", "ordinal": 0, "name": "n", "type": "string", "state": "waiting", "since": 5
        }))
        .expect("a hole decodes");
        assert_eq!(hole.state, DynamicWorkflowRunHoleState::Waiting);
        let refused = FillWorkflowHoleResult::Refused {
            reason: DynamicWorkflowRunFillHoleRefusalReason::CompileFailed,
            message: "m".to_string(),
            diagnostics: Some(vec![DynamicWorkflowRunFillHoleDiagnostic {
                line: 1,
                column: 2,
                message: "x".to_string(),
                code: 2304,
                in_fill: true,
            }]),
        };
        assert_eq!(
            serde_json::to_string(&refused.to_json()).expect("a result encodes"),
            r#"{"ok":false,"reason":"compile_failed","message":"m","diagnostics":[{"line":1,"column":2,"message":"x","code":2304,"inFill":true}]}"#
        );
    }
}
