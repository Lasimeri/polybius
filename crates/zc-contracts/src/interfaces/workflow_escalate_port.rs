//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/workflow-escalate.port.ts`: the
//! boundary through which an actor escalates a blocking question to the main agent.
//!
//! Exactly the same shape as `WorkflowSubmitPort` and deliberately separate: submit settles
//! **the result of this ask** (the engine's verdict), escalate settles **one question and
//! answer** (the main agent answers). Their counterparts, lifetimes and failure shapes all
//! differ; merging them into one port would only make the two timelines explain each other
//! badly.

use serde::{Deserialize, Serialize};

use super::session_port::PortError;
use super::shared::ToolCallId;
use crate::tracing::tracer::TraceContext;

/// A blocking question to escalate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EscalateQuestionRequest {
    /// The tool call id inside the actor child session that made the `escalate` call.
    pub tool_call_id: ToolCallId,
    /// The blocking point itself: one focused question that can be answered in a sentence.
    pub question: String,
    /// Optional extra context (what the actor already tried, which line it is stuck on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    pub trace: TraceContext,
}

/// Why an escalation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowEscalateRefusalReason {
    /// `"budget_exhausted"`: this ask has used up its escalations (a per-ask limit, the same
    /// family as the nudge budget).
    #[serde(rename = "budget_exhausted")]
    BudgetExhausted,
    /// `"no_active_ask"`: this session has no ask in flight right now, so the question has
    /// nowhere to wait (should not happen, but never hangs).
    #[serde(rename = "no_active_ask")]
    NoActiveAsk,
}

/// The outcome of one escalation. **Both branches are ordinary tool results**, not errors: when
/// the budget is exhausted the result says "carry on by yourself" instead of throwing (an error
/// would make the model treat it as a retryable fault and hit the same wall again and again).
///
/// A discriminated union rather than plain text, because the caller (core's tool handler)
/// decides from it how to render the tool_result (house rule: flow decisions on error codes,
/// not on error text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WorkflowEscalateOutcome {
    /// `{ kind: "answered", answer, qid }`
    #[serde(rename = "answered")]
    Answered {
        /// The answer the main agent gave through `ResolveWorkflowQuestion`; it becomes the
        /// tool result as is.
        answer: String,
        /// The globally unique id of this question and answer (for logs and human tracing; the
        /// model does not need to read it).
        qid: String,
    },
    /// `{ kind: "refused", reason, message }`
    #[serde(rename = "refused")]
    Refused {
        reason: WorkflowEscalateRefusalReason,
        /// The model-facing text, stating the situation and the next step.
        message: String,
    },
}

/// The escalation boundary.
pub trait WorkflowEscalatePort: Send + Sync {
    /// Escalates a blocking question and **blocks** until the main agent answers.
    ///
    /// The same discipline as `WorkflowSubmitPort::respond`: it can take arbitrarily long (by
    /// design there is no timeout: "decide by yourself after a timeout" would reintroduce
    /// exactly the speculative bypass this feature exists to remove). The escape hatch is the
    /// existing cancellation: the driver's `cancelAsk` rejects the waiting escalation deferred
    /// together with the ask, so run cancellation and process death behave exactly as today.
    ///
    /// The routing identity (run, actor, session, instance) is bound by the port's closure; the
    /// model cannot override it.
    fn escalate(
        &self,
        request: EscalateQuestionRequest,
    ) -> Result<WorkflowEscalateOutcome, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn outcomes_are_tagged_by_kind() {
        let cases = [
            json!({ "kind": "answered", "answer": "use v2", "qid": "q1" }),
            json!({ "kind": "refused", "reason": "no_active_ask", "message": "m" }),
        ];
        for value in cases {
            let outcome: WorkflowEscalateOutcome =
                serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&outcome).expect("writes"), value);
        }
    }
}
