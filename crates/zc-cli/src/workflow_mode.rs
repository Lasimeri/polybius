//! Port of `apps/zcode-cli/packages/cli/src/workflow-mode.ts` (51 lines): the `--workflow-mode`
//! option of the CLI.

use serde_json::Value;
use zc_shared::dynamic_workflow_feature::{
    DYNAMIC_WORKFLOW_MODES, DynamicWorkflowMode, normalize_dynamic_workflow_mode,
};

/// The CLI's default: dynamic workflows off unless `--workflow-mode` turns them on.
pub const DEFAULT_CLI_WORKFLOW_MODE: DynamicWorkflowMode = DynamicWorkflowMode::Disabled;

/// The scope error of `--workflow-mode`.
pub const WORKFLOW_MODE_SCOPE_ERROR: &str =
    "--workflow-mode can only be used with --prompt, --target, or tui.";

/// The notice when `/workflow` is used with workflows disabled.
pub const WORKFLOW_DISABLED_NOTICE: &str = "Dynamic workflows are disabled in this session. Restart with --workflow-mode onDemand or --workflow-mode alwaysOn to use them.";

/// `CliWorkflowRuntimeConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliWorkflowRuntimeConfig {
    /// `dynamicWorkflowEnabled`.
    pub dynamic_workflow_enabled: bool,
    /// `dynamicWorkflowToolsOnDemand`.
    pub dynamic_workflow_tools_on_demand: bool,
}

/// `normalizeWorkflowModeOption(value)`: an invalid value is an error (formatted by the entry);
/// no default is filled in here, so the entry can tell "not given" apart for its scope check.
pub fn normalize_workflow_mode_option(
    value: Option<&str>,
) -> Result<Option<DynamicWorkflowMode>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    if let Some(mode) = normalize_dynamic_workflow_mode(Some(&Value::String(value.to_string()))) {
        return Ok(Some(mode));
    }
    let modes: Vec<&str> = DYNAMIC_WORKFLOW_MODES
        .iter()
        .map(|mode| mode.as_str())
        .collect();
    Err(format!(
        "Unsupported --workflow-mode value: {value}. Supported modes: {}.",
        modes.join(", ")
    ))
}

/// `resolveWorkflowModeRuntimeConfig(mode)`: both fields are written out; core reads an absent
/// field as on (subagents and in-process embedders rely on that polarity), so a standalone CLI
/// that left them empty would bypass its disabled default.
pub fn resolve_workflow_mode_runtime_config(mode: DynamicWorkflowMode) -> CliWorkflowRuntimeConfig {
    CliWorkflowRuntimeConfig {
        dynamic_workflow_enabled: mode != DynamicWorkflowMode::Disabled,
        dynamic_workflow_tools_on_demand: mode == DynamicWorkflowMode::OnDemand,
    }
}

/// `isWorkflowModeEnabled(mode)`.
pub fn is_workflow_mode_enabled(mode: Option<DynamicWorkflowMode>) -> bool {
    mode != Some(DynamicWorkflowMode::Disabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `workflow-mode` row of lanes/t23/parse_args_probe.out.
    #[test]
    fn every_recorded_mode_value_gives_the_recorded_answer() {
        let record = include_str!("../../../lanes/t23/parse_args_probe.out");
        let mut rows = 0;
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            if row[0] != "workflow-mode" {
                continue;
            }
            rows += 1;
            let answer = match normalize_workflow_mode_option(row[1].as_str()) {
                Ok(mode) => serde_json::json!({ "mode": mode.map(|mode| mode.as_str()) }),
                Err(error) => serde_json::json!({ "error": error }),
            };
            assert_eq!(answer, row[2], "row {line}");
        }
        assert_eq!(rows, 8);
    }

    #[test]
    fn modes_resolve_to_both_runtime_fields() {
        assert_eq!(normalize_workflow_mode_option(None), Ok(None));
        assert_eq!(
            normalize_workflow_mode_option(Some("onDemand")),
            Ok(Some(DynamicWorkflowMode::OnDemand))
        );
        assert_eq!(
            normalize_workflow_mode_option(Some("x")),
            Err("Unsupported --workflow-mode value: x. Supported modes: disabled, onDemand, alwaysOn.".to_string())
        );
        let off = resolve_workflow_mode_runtime_config(DEFAULT_CLI_WORKFLOW_MODE);
        assert!(!off.dynamic_workflow_enabled && !off.dynamic_workflow_tools_on_demand);
        let on = resolve_workflow_mode_runtime_config(DynamicWorkflowMode::OnDemand);
        assert!(on.dynamic_workflow_enabled && on.dynamic_workflow_tools_on_demand);
        assert!(!is_workflow_mode_enabled(Some(
            DynamicWorkflowMode::Disabled
        )));
        assert!(is_workflow_mode_enabled(None));
    }
}
