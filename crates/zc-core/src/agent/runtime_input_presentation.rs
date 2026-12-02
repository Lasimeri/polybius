//! Port of `apps/zcode-cli/packages/core/src/agent/runtime-input-presentation.ts` (12 lines):
//! the runtime metadata of an input from its presentation marker.
//!
//! WAITS ON: `RuntimeMessageMetadata`, `RuntimeMessageSource` of agent/message_history.rs
//! (lane t5), which waits on `SystemReminderSource`, `SYSTEM_REMINDER_SOURCES`
//! (system_reminder/source.rs, lane t3) and `build_prompt_attachment_reminder_bodies`,
//! `PromptAttachmentReminderInput` (system_reminder/prompt_attachment.rs, lane t3). Written, not
//! compiled.

#[cfg(any())]
mod unverified {
    use serde_json::Value;
    use zc_contracts::interfaces::runtime_input_presentation::{
        RuntimeInputPresentation, parse_runtime_input_presentation,
    };

    use crate::agent::message_history::{
        RuntimeMessageMetadata, RuntimeMessageSource, RuntimeOwnMessageSource,
    };

    /// `runtimeInputMetadata(value)`: the new marker decides the real input identity; a
    /// coordinator must not inherit a guide's `real_user`.
    pub fn runtime_input_metadata(value: &Value) -> Option<RuntimeMessageMetadata> {
        let input_presentation = parse_runtime_input_presentation(value)?;
        Some(RuntimeMessageMetadata {
            compact_boundary: None,
            tool_search_announcement: None,
            source: RuntimeMessageSource::Runtime(
                if input_presentation == RuntimeInputPresentation::UserSteer {
                    RuntimeOwnMessageSource::RealUser
                } else {
                    RuntimeOwnMessageSource::LegacySynthetic
                },
            ),
            agent_listing_delta: None,
            input_presentation: Some(input_presentation),
        })
    }
}
