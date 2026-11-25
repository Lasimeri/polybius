//! Port of `packages/shared/src/zcode-task-mode-schema.ts`: the task mode enum.
//!
//! This schema is used both by the validation aggregate and by the legacy protocol, so it has to
//! live in a leaf module without reverse dependencies. Root cause: the protocol imports it from
//! validation while validation imports the resource sampling schema of the protocol; in a clean
//! Docker, ESM/Jiti would first read a binding that was not initialised yet, and `.optional()`
//! crashed at start-up.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_};

/// Every task mode value, in declaration order.
pub const ZCODE_TASK_MODES: [ZCodeTaskMode; 11] = [
    ZCodeTaskMode::Default,
    ZCodeTaskMode::Yolo,
    ZCodeTaskMode::Guarded,
    ZCodeTaskMode::Plan,
    ZCodeTaskMode::Edit,
    ZCodeTaskMode::AcceptEdits,
    ZCodeTaskMode::Auto,
    ZCodeTaskMode::DontAsk,
    ZCodeTaskMode::BypassPermissions,
    ZCodeTaskMode::AutoEdit,
    ZCodeTaskMode::Build,
];

/// `zcodeTaskModeSchema`.
pub fn zcode_task_mode_schema() -> Schema {
    enum_(&ZCODE_TASK_MODES.map(ZCodeTaskMode::as_str))
}

/// The type inferred from [`zcode_task_mode_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeTaskMode {
    /// `"default"`
    #[serde(rename = "default")]
    Default,
    /// `"yolo"`
    #[serde(rename = "yolo")]
    Yolo,
    /// `"guarded"`
    #[serde(rename = "guarded")]
    Guarded,
    /// `"plan"`
    #[serde(rename = "plan")]
    Plan,
    /// `"edit"`
    #[serde(rename = "edit")]
    Edit,
    /// `"acceptEdits"`
    #[serde(rename = "acceptEdits")]
    AcceptEdits,
    /// `"auto"`
    #[serde(rename = "auto")]
    Auto,
    /// `"dontAsk"`
    #[serde(rename = "dontAsk")]
    DontAsk,
    /// `"bypassPermissions"`
    #[serde(rename = "bypassPermissions")]
    BypassPermissions,
    /// `"autoEdit"`
    #[serde(rename = "autoEdit")]
    AutoEdit,
    /// `"build"`
    #[serde(rename = "build")]
    Build,
}

impl ZCodeTaskMode {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            ZCodeTaskMode::Default => "default",
            ZCodeTaskMode::Yolo => "yolo",
            ZCodeTaskMode::Guarded => "guarded",
            ZCodeTaskMode::Plan => "plan",
            ZCodeTaskMode::Edit => "edit",
            ZCodeTaskMode::AcceptEdits => "acceptEdits",
            ZCodeTaskMode::Auto => "auto",
            ZCodeTaskMode::DontAsk => "dontAsk",
            ZCodeTaskMode::BypassPermissions => "bypassPermissions",
            ZCodeTaskMode::AutoEdit => "autoEdit",
            ZCodeTaskMode::Build => "build",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn round_trips_every_mode_and_rejects_unknown() {
        for mode in ZCODE_TASK_MODES {
            let parsed = zcode_task_mode_schema()
                .parse(&json!(mode.as_str()))
                .expect("valid mode");
            let typed: ZCodeTaskMode =
                zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
            assert_eq!(typed, mode);
            assert_eq!(serde_json::to_value(typed).expect("serializes"), parsed);
        }
        assert!(!zcode_task_mode_schema().safe_parse(&json!("Yolo")).success);
        assert!(!zcode_task_mode_schema().safe_parse(&json!(1)).success);
    }
}
