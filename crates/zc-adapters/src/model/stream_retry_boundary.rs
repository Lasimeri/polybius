//! Port of `apps/zcode-cli/packages/adapters/src/model/stream-retry-boundary.ts` (24 lines).
//!
//! Note: these events are buffered, not yielded, until a committed stream boundary appears. If a
//! network reset happens first, the partial tool-input attempt can be discarded. A non-empty
//! `reasoning_delta` is the first output token the user perceives and is never held back until
//! a text or tool boundary.

use zc_contracts::model::index::ModelStreamEvent;

/// Whether an event may be held back as a retry-safe prelude (`isRetrySafePreludeStreamEvent`).
pub fn is_retry_safe_prelude_stream_event(event: &ModelStreamEvent) -> bool {
    // The SDK turns a bare signature into an empty reasoning_delta; counting it as output would
    // stop the adapter retry, while core cannot recover without text or a complete tool call. An
    // empty delta is buffered with the prelude and released in its original order on success.
    match event {
        ModelStreamEvent::ReasoningDelta { text, .. }
        | ModelStreamEvent::TextDelta { text, .. } => text.is_empty(),
        ModelStreamEvent::Start
        | ModelStreamEvent::TextStart { .. }
        | ModelStreamEvent::TextEnd { .. }
        | ModelStreamEvent::ReasoningStart { .. }
        | ModelStreamEvent::ReasoningEnd { .. }
        | ModelStreamEvent::ToolInputStart { .. }
        | ModelStreamEvent::ToolInputDelta { .. }
        | ModelStreamEvent::ToolInputEnd { .. } => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_deltas_and_boundaries_are_prelude_text_is_not() {
        let cases = [
            (ModelStreamEvent::Start, true),
            (
                ModelStreamEvent::TextDelta {
                    id: None,
                    text: String::new(),
                },
                true,
            ),
            (
                ModelStreamEvent::TextDelta {
                    id: None,
                    text: "a".into(),
                },
                false,
            ),
            (
                ModelStreamEvent::ReasoningDelta {
                    id: None,
                    text: "r".into(),
                    provider_metadata: None,
                },
                false,
            ),
            (ModelStreamEvent::TextStart { id: "t".into() }, true),
        ];
        for (event, expected) in cases {
            assert_eq!(
                is_retry_safe_prelude_stream_event(&event),
                expected,
                "{event:?}"
            );
        }
    }
}
