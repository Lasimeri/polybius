//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-retune.port.ts`:
//! the types of retuning the concurrency bound of a live run in place
//! (docs/dynamic-workflow/concurrency.md, "Retuning a live run").
//!
//! The same split reason as the situation snapshot (dynamic-workflow-run-roster.port.ts):
//! dynamic-workflow-run.port.ts hit the oxlint max-lines limit (400 lines), and these three
//! types form a group of their own. The public surface is unchanged: that file re-exports them
//! as they are.
//!
//! Differences from the TypeScript: `DynamicWorkflowRunRetuneResult` (a union on `ok`) is an
//! enum with [`DynamicWorkflowRunRetuneResult::to_json`] writing the TypeScript object.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The request of `DynamicWorkflowRunPort::retune_concurrency`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunRetuneRequest {
    /// The run.
    pub run_id: String,
    /// The new concurrency bound. `None` is the ceiling, lifting the run's own limit (the same
    /// as `max_concurrency: null` of `AmendWorkflow`). A number is clamped to `[1, ceiling]`, by
    /// the port's own implementation; the tool layer need not and must not clamp again to a
    /// second answer.
    pub max_concurrency: Option<i64>,
}

/// The structured reason of a refused retune. They are **two different next steps** for the
/// caller, so they must be distinguishable:
///
///   - `not_live`: this service holds no such live run (never this process's, already
///     settled), or it settled between the liveness check and this call. The caller falls back
///     to a real revision (the existing path of `AmendWorkflow`).
///   - `unchanged`: the value equals the bound in effect. Nothing was written or stopped;
///     `current` is that value, and the caller writes "it is already n".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunRetuneRefusalReason {
    /// `"not_live"`
    #[serde(rename = "not_live")]
    NotLive,
    /// `"unchanged"`
    #[serde(rename = "unchanged")]
    Unchanged,
}

impl DynamicWorkflowRunRetuneRefusalReason {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            DynamicWorkflowRunRetuneRefusalReason::NotLive => "not_live",
            DynamicWorkflowRunRetuneRefusalReason::Unchanged => "unchanged",
        }
    }
}

/// The structured result of a retune. Failures travel in `reason` rather than as errors, the same
/// argument as `DynamicWorkflowRunAmendResult`: both reasons are business branches the caller
/// expects.
///
/// `default_concurrency` and `previous` are no decoration: the model-facing reply says "at most n
/// subagents run at once", and when n equals the default concurrency it notes "(default)" (the
/// same criterion as `CreateWorkflow`'s reply); the event log says "8 -> 2", and the previous
/// value cannot be derived from the new one. Only the port knows both; leaving them to the caller
/// would be a second implementation of the default concurrency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicWorkflowRunRetuneResult {
    /// `ok: true`.
    Retuned {
        /// The bound now in effect.
        max_concurrency: i64,
        /// The bound before.
        previous: i64,
        /// The default concurrency.
        default_concurrency: i64,
    },
    /// `ok: false`.
    Refused {
        /// Why.
        reason: DynamicWorkflowRunRetuneRefusalReason,
        /// The bound in effect; always present for `unchanged`, for `not_live` only when still
        /// readable.
        current: Option<i64>,
    },
}

impl DynamicWorkflowRunRetuneResult {
    /// `ok`.
    pub fn is_ok(&self) -> bool {
        matches!(self, DynamicWorkflowRunRetuneResult::Retuned { .. })
    }

    /// The TypeScript object.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        match self {
            DynamicWorkflowRunRetuneResult::Retuned {
                max_concurrency,
                previous,
                default_concurrency,
            } => {
                map.insert("ok".to_string(), Value::Bool(true));
                map.insert("maxConcurrency".to_string(), Value::from(*max_concurrency));
                map.insert("previous".to_string(), Value::from(*previous));
                map.insert(
                    "defaultConcurrency".to_string(),
                    Value::from(*default_concurrency),
                );
            }
            DynamicWorkflowRunRetuneResult::Refused { reason, current } => {
                map.insert("ok".to_string(), Value::Bool(false));
                map.insert(
                    "reason".to_string(),
                    Value::String(reason.as_str().to_string()),
                );
                if let Some(current) = current {
                    map.insert("current".to_string(), Value::from(*current));
                }
            }
        }
        Value::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_write_the_typescript_objects() {
        let retuned = DynamicWorkflowRunRetuneResult::Retuned {
            max_concurrency: 2,
            previous: 8,
            default_concurrency: 4,
        };
        assert_eq!(
            serde_json::to_string(&retuned.to_json()).expect("a result encodes"),
            r#"{"ok":true,"maxConcurrency":2,"previous":8,"defaultConcurrency":4}"#
        );
        let refused = DynamicWorkflowRunRetuneResult::Refused {
            reason: DynamicWorkflowRunRetuneRefusalReason::NotLive,
            current: None,
        };
        assert_eq!(
            serde_json::to_string(&refused.to_json()).expect("a result encodes"),
            r#"{"ok":false,"reason":"not_live"}"#
        );
    }
}
