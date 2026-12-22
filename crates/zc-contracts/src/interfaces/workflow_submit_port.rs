//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/workflow-submit.port.ts`: the verdict
//! boundary of an actor's terminal result.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use zc_json::Maybe;

use super::session_port::PortError;
use super::shared::ToolCallId;
use crate::tracing::tracer::TraceContext;

/// One violation produced by the validator, shaped to go straight into a tool_result used for
/// repair: one line each, with the JSON path, what was expected and what was got.
///
/// The structure matches the Violation of the dynamic-workflow synthesis side; the driver maps
/// the engine's Violation onto this port unchanged, and contracts does not depend back on
/// dynamic-workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitViolation {
    /// The JSON path of the violation, such as `$`, `$.foo`, `$.items[0]`.
    pub path: String,
    /// A short description of the expected shape or value.
    pub expected: String,
    /// A short description of the value actually got.
    pub got: String,
}

/// A `submit_result` call to judge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitResultRequest {
    /// The tool call id inside the actor child session that made the `submit_result` call.
    pub tool_call_id: ToolCallId,
    /// The raw structured result the model submitted (any JSON, not validated by this port).
    /// `unknown` in the original: an input without `result` leaves the key out of the request
    /// (`Absent`), a present `null` stays `null`.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub result: Maybe<Value>,
    pub trace: TraceContext,
}

/// The engine's verdict: `{ accept: true }` (the actor turn should end once the result is
/// returned) or `{ accept: false, violations }` (the model repairs and retries in the same
/// session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitVerdict {
    /// `SubmitAccepted`
    Accepted,
    /// `SubmitRejected`
    Rejected { violations: Vec<SubmitViolation> },
}

#[derive(Serialize, Deserialize)]
struct SubmitVerdictWire {
    accept: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    violations: Option<Vec<SubmitViolation>>,
}

impl Serialize for SubmitVerdict {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let wire = match self {
            SubmitVerdict::Accepted => SubmitVerdictWire {
                accept: true,
                violations: None,
            },
            SubmitVerdict::Rejected { violations } => SubmitVerdictWire {
                accept: false,
                violations: Some(violations.clone()),
            },
        };
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SubmitVerdict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = SubmitVerdictWire::deserialize(deserializer)?;
        match (wire.accept, wire.violations) {
            (true, _) => Ok(SubmitVerdict::Accepted),
            (false, Some(violations)) => Ok(SubmitVerdict::Rejected { violations }),
            (false, None) => Err(D::Error::missing_field("violations")),
        }
    }
}

/// The verdict boundary of an actor's terminal result.
pub trait WorkflowSubmitPort: Send + Sync {
    /// Submits the actor's structured terminal result and waits for the engine's verdict.
    ///
    /// Unlike CoordinatorResponsePort this **blocks** until the engine finished validating:
    /// the engine may run several repair or budget rounds out of band, so it can take
    /// arbitrarily long. Cancellation is not expressed by this port: it is handled by aborting
    /// the tool call, and the driver turns an out-of-band ask cancellation into a turn abort.
    ///
    /// The routing identity (instance, actor, session) is bound by the port's closure; the
    /// model cannot override it.
    fn respond(&self, request: SubmitResultRequest) -> Result<SubmitVerdict, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn verdicts_cross_json() {
        let accepted = json!({ "accept": true });
        let rejected = json!({ "accept": false, "violations": [{ "path": "$.a", "expected": "string", "got": "number" }] });
        for value in [accepted, rejected] {
            let verdict: SubmitVerdict = serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&verdict).expect("writes"), value);
        }
        assert!(serde_json::from_value::<SubmitVerdict>(json!({ "accept": false })).is_err());
    }
}
