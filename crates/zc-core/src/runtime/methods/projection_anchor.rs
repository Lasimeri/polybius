//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/projection-anchor.ts` (39 lines):
//! the v4 transcript anchor of a persisted message.
//!
//! The anchor is additive JSON: old data has none and the read side degrades gracefully;
//! `turnId` comes ready from the trace. `sourceCommandId` is written with the command's
//! execution context once the v4 command inbox is wired.

use zc_contracts::interfaces::session_store_port::{
    MessageAnchorOrigin, MessageProjectionAnchor, SyntheticUserMessageSource,
};
use zc_contracts::tracing::tracer::TraceContext;

/// `buildProjectionAnchor(traceContext, origin?, sourceCommandId?)`: `None` when the trace has
/// no turn and neither an origin nor a command id is given; otherwise the anchor with each
/// truthy value.
pub fn build_projection_anchor(
    trace_context: &TraceContext,
    origin: Option<MessageAnchorOrigin>,
    source_command_id: Option<&str>,
) -> Option<MessageProjectionAnchor> {
    if trace_context.turn_id.is_none() && origin.is_none() && source_command_id.is_none() {
        return None;
    }
    Some(MessageProjectionAnchor {
        turn_id: trace_context
            .turn_id
            .clone()
            .filter(|turn_id| !turn_id.is_empty()),
        origin,
        source_command_id: source_command_id
            .filter(|source_command_id| !source_command_id.is_empty())
            .map(str::to_string),
        ..MessageProjectionAnchor::default()
    })
}

/// `mapSyntheticSourceToAnchorOrigin(source)`: the read-only mapping of the old
/// `SyntheticUserMessageSource` onto the v4 `userInput.origin` vocabulary.
pub fn map_synthetic_source_to_anchor_origin(
    source: SyntheticUserMessageSource,
) -> MessageAnchorOrigin {
    match source {
        SyntheticUserMessageSource::BackgroundTask | SyntheticUserMessageSource::Subagent => {
            MessageAnchorOrigin::BackgroundResult
        }
        SyntheticUserMessageSource::GoalContinuation => MessageAnchorOrigin::GoalContinuation,
        _ => MessageAnchorOrigin::Synthetic,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(turn_id: Option<&str>) -> TraceContext {
        TraceContext {
            trace_id: "trace_probe".to_string(),
            query_id: None,
            span_id: Some("span_probe".to_string()),
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: turn_id.map(str::to_string),
            attributes: None,
        }
    }

    fn printed(anchor: Option<MessageProjectionAnchor>) -> String {
        serde_json::to_string(&anchor).expect("the anchor serializes")
    }

    /// Pinned by `lanes/t5/part2_probe.ts` (section `anchor`).
    #[test]
    fn the_anchor_and_the_origin_mapping_answer_as_the_original() {
        assert_eq!(
            printed(build_projection_anchor(&trace(None), None, None)),
            "null"
        );
        assert_eq!(
            printed(build_projection_anchor(&trace(Some("turn_1")), None, None)),
            r#"{"turnId":"turn_1"}"#
        );
        assert_eq!(
            printed(build_projection_anchor(
                &trace(Some("turn_1")),
                Some(MessageAnchorOrigin::RealUser),
                Some("cmd_1")
            )),
            r#"{"turnId":"turn_1","origin":"realUser","sourceCommandId":"cmd_1"}"#
        );
        assert_eq!(
            printed(build_projection_anchor(&trace(None), None, Some(""))),
            "{}"
        );
        assert_eq!(
            printed(build_projection_anchor(&trace(Some("")), None, None)),
            "{}"
        );
        let origins = [
            (
                SyntheticUserMessageSource::BackgroundTask,
                "backgroundResult",
            ),
            (SyntheticUserMessageSource::Subagent, "backgroundResult"),
            (
                SyntheticUserMessageSource::GoalContinuation,
                "goalContinuation",
            ),
            (SyntheticUserMessageSource::Rewind, "synthetic"),
            (SyntheticUserMessageSource::WorkflowLaunch, "synthetic"),
        ];
        for (source, expected) in origins {
            assert_eq!(
                map_synthetic_source_to_anchor_origin(source).as_str(),
                expected,
                "{source:?}"
            );
        }
    }
}
