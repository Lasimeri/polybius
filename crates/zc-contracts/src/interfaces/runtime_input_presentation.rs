//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/runtime-input-presentation.ts`: the
//! single marker of where a runtime input came from and how it is consumed.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, enum_};

/// The single marker of the source and the form in which an input is actually consumed; old
/// history without it is not converted retroactively.
pub fn runtime_input_presentation_schema() -> Schema {
    enum_(&[
        "user_steer",
        "coordinator_steer",
        "coordinator_input",
        "subagent_reply_steer",
        "subagent_reply",
        "task_notification_steer",
        "task_notification",
    ])
}

/// The type inferred from [`runtime_input_presentation_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeInputPresentation {
    /// `"user_steer"`
    #[serde(rename = "user_steer")]
    UserSteer,
    /// `"coordinator_steer"`
    #[serde(rename = "coordinator_steer")]
    CoordinatorSteer,
    /// `"coordinator_input"`
    #[serde(rename = "coordinator_input")]
    CoordinatorInput,
    /// `"subagent_reply_steer"`
    #[serde(rename = "subagent_reply_steer")]
    SubagentReplySteer,
    /// `"subagent_reply"`
    #[serde(rename = "subagent_reply")]
    SubagentReply,
    /// `"task_notification_steer"`
    #[serde(rename = "task_notification_steer")]
    TaskNotificationSteer,
    /// `"task_notification"`
    #[serde(rename = "task_notification")]
    TaskNotification,
}

/// `parseRuntimeInputPresentation(value)`: the presentation when `value` is one of the listed
/// strings, otherwise `None`.
pub fn parse_runtime_input_presentation(value: &Value) -> Option<RuntimeInputPresentation> {
    let parsed = zc_schema::zod3::safe_parse(&runtime_input_presentation_schema(), value)
        .into_result()
        .ok()?;
    zc_schema::typed::from_value(parsed).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_every_listed_presentation_and_nothing_else() {
        let cases = [
            ("user_steer", RuntimeInputPresentation::UserSteer),
            (
                "coordinator_steer",
                RuntimeInputPresentation::CoordinatorSteer,
            ),
            (
                "coordinator_input",
                RuntimeInputPresentation::CoordinatorInput,
            ),
            (
                "subagent_reply_steer",
                RuntimeInputPresentation::SubagentReplySteer,
            ),
            ("subagent_reply", RuntimeInputPresentation::SubagentReply),
            (
                "task_notification_steer",
                RuntimeInputPresentation::TaskNotificationSteer,
            ),
            (
                "task_notification",
                RuntimeInputPresentation::TaskNotification,
            ),
        ];
        for (text, presentation) in cases {
            assert_eq!(
                parse_runtime_input_presentation(&json!(text)),
                Some(presentation)
            );
            assert_eq!(
                serde_json::to_value(presentation).expect("serializes"),
                json!(text)
            );
        }
        for other in [
            json!("USER_STEER"),
            json!(""),
            json!(1),
            json!(null),
            json!({}),
        ] {
            assert_eq!(parse_runtime_input_presentation(&other), None);
        }
    }
}
