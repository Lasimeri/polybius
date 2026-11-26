//! Port of `packages/shared/src/execution-state.ts`: the permission mode and plan flag of a
//! request, fixed at the admission boundary.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::Schema;
use zc_schema::schema::{boolean, enum_, object};

/// `auto` stays an internal permission; `plan` is accepted only at the boundary that reads the
/// old format.
pub fn execution_permission_mode_schema() -> Schema {
    enum_(&["build", "edit", "yolo", "guarded", "auto"])
}

/// One value of [`execution_permission_mode_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionPermissionMode {
    /// `"build"`
    Build,
    /// `"edit"`
    Edit,
    /// `"yolo"`
    Yolo,
    /// `"guarded"`
    Guarded,
    /// `"auto"`
    Auto,
}

impl ExecutionPermissionMode {
    /// The mode as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            ExecutionPermissionMode::Build => "build",
            ExecutionPermissionMode::Edit => "edit",
            ExecutionPermissionMode::Yolo => "yolo",
            ExecutionPermissionMode::Guarded => "guarded",
            ExecutionPermissionMode::Auto => "auto",
        }
    }

    /// The mode named `text`, if it is one (`executionPermissionModeSchema.safeParse`).
    pub fn parse(text: &str) -> Option<ExecutionPermissionMode> {
        match text {
            "build" => Some(ExecutionPermissionMode::Build),
            "edit" => Some(ExecutionPermissionMode::Edit),
            "yolo" => Some(ExecutionPermissionMode::Yolo),
            "guarded" => Some(ExecutionPermissionMode::Guarded),
            "auto" => Some(ExecutionPermissionMode::Auto),
            _ => None,
        }
    }
}

/// The schema of [`ExecutionState`].
pub fn execution_state_schema() -> Schema {
    object([
        ("mode", execution_permission_mode_schema()),
        ("planEnabled", boolean()),
    ])
}

/// The permission mode and the independent plan flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionState {
    /// The permission mode.
    pub mode: ExecutionPermissionMode,
    /// Whether planning is on.
    pub plan_enabled: bool,
}

impl Default for ExecutionState {
    /// `{ mode: "build", planEnabled: false }`.
    fn default() -> Self {
        ExecutionState {
            mode: ExecutionPermissionMode::Build,
            plan_enabled: false,
        }
    }
}

/// The request fields [`resolve_execution_state`] reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionStateInput {
    /// The requested mode, possibly the legacy `"plan"` or an unknown value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The explicit plan flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
}

/// Fixes the meaning of an old request at the admission boundary; it must not be reinterpreted
/// against the current configuration when the queue consumes it. `current` defaults to
/// `{ mode: "build", planEnabled: false }`.
pub fn resolve_execution_state(
    input: &ExecutionStateInput,
    current: Option<ExecutionState>,
) -> ExecutionState {
    let current = current.unwrap_or_default();
    let mode = input
        .mode
        .as_deref()
        .and_then(ExecutionPermissionMode::parse);
    ExecutionState {
        mode: mode.unwrap_or(current.mode),
        plan_enabled: input
            .plan_enabled
            .unwrap_or(if input.mode.as_deref() == Some("plan") {
                true
            } else if mode.is_some() {
                false
            } else {
                current.plan_enabled
            }),
    }
}

/// Reads [`ExecutionStateInput`] from a JSON request; non-string `mode` and non-boolean
/// `planEnabled` count as absent, as the TypeScript type check would treat them.
pub fn execution_state_input_from_value(value: &Value) -> ExecutionStateInput {
    ExecutionStateInput {
        mode: value.get("mode").and_then(Value::as_str).map(str::to_owned),
        plan_enabled: value.get("planEnabled").and_then(Value::as_bool),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn input(mode: Option<&str>, plan_enabled: Option<bool>) -> ExecutionStateInput {
        ExecutionStateInput {
            mode: mode.map(str::to_owned),
            plan_enabled,
        }
    }

    fn state(mode: ExecutionPermissionMode, plan_enabled: bool) -> ExecutionState {
        ExecutionState { mode, plan_enabled }
    }

    // From test/executionState.test.ts.
    #[test]
    fn explicit_false_is_not_missing() {
        let current = state(ExecutionPermissionMode::Yolo, true);
        assert_eq!(
            resolve_execution_state(&input(None, Some(false)), Some(current)),
            state(ExecutionPermissionMode::Yolo, false)
        );
        assert_eq!(
            resolve_execution_state(&input(None, None), Some(current)),
            current
        );
    }

    #[test]
    fn legacy_plan_keeps_the_base_permission() {
        let current = state(ExecutionPermissionMode::Yolo, true);
        assert_eq!(
            resolve_execution_state(&input(Some("plan"), None), Some(current)),
            current
        );
        assert_eq!(
            resolve_execution_state(&input(Some("edit"), None), Some(current)),
            state(ExecutionPermissionMode::Edit, false)
        );
    }

    #[test]
    fn explicit_flag_is_independent_and_cold_plan_does_not_guess_full_access() {
        let current = state(ExecutionPermissionMode::Yolo, true);
        assert_eq!(
            resolve_execution_state(&input(Some("edit"), Some(true)), Some(current)),
            state(ExecutionPermissionMode::Edit, true)
        );
        assert_eq!(
            resolve_execution_state(&input(Some("plan"), None), None),
            state(ExecutionPermissionMode::Build, true)
        );
    }

    #[test]
    fn schema_round_trip() {
        let value = json!({"mode": "guarded", "planEnabled": true});
        let parsed = execution_state_schema().parse(&value).expect("accepted");
        let typed: ExecutionState = zc_schema::typed::from_value(parsed).expect("deserializes");
        assert_eq!(serde_json::to_value(typed).expect("serializes"), value);
        assert!(
            !execution_permission_mode_schema()
                .safe_parse(&json!("plan"))
                .success
        );
        assert_eq!(
            execution_state_input_from_value(&json!({"mode": 3, "planEnabled": true})),
            input(None, Some(true))
        );
    }
}
