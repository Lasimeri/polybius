//! Port of `apps/zcode-cli/packages/core/src/agent/runtime-input-presentation.ts` (12 lines):
//! the runtime metadata of an input from its presentation marker.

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

#[cfg(test)]
mod tests {
    //! Every expected value is printed by `lanes/t5/run3_probe.ts` (section
    //! `runtimeInputMetadata`).

    use serde_json::json;

    use super::*;

    #[test]
    fn metadata_follows_the_marker() {
        let cases = [
            (
                json!("user_steer"),
                json!({"source":"real_user","inputPresentation":"user_steer"}),
            ),
            (
                json!("coordinator_input"),
                json!({"source":"legacy_synthetic","inputPresentation":"coordinator_input"}),
            ),
            (json!("bogus"), Value::Null),
            (json!(17), Value::Null),
            (Value::Null, Value::Null),
        ];
        for (value, expected) in cases {
            let actual = runtime_input_metadata(&value)
                .map(|metadata| serde_json::to_value(metadata).expect("metadata serializes"))
                .unwrap_or(Value::Null);
            assert_eq!(actual, expected, "{value}");
        }
    }
}
