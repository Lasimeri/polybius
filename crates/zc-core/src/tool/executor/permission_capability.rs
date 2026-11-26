//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-capability.ts`: the
//! capability the permission service decides on for one call: the tool's metadata, overridden by
//! the tool's runtime reading of the input, with the permission spec merged the same way.
//!
//! Difference: the TypeScript calls the entry's `resolvePermissionCapability` itself; the port's
//! `ToolEntry` does not carry that resolver yet (the Bash one is lane t2's), so the caller passes
//! the runtime capability it obtained (`None` for a tool without one, which is what the
//! TypeScript computes for such a tool). `resolveToolCallCapabilityFlags` and
//! `resolveRuntimePermissionContext` need the executor's dependencies (not ported); the chat
//! screen builds the context itself.

use crate::permission::service::{PermissionCapabilitySpec, PermissionToolCapability};
use crate::tool::types::{ToolEntry, ToolRuntimePermissionCapability};

/// `{ ...entry.metadata, ...runtimeCapability, permissionCapabilityGroup, permission: {
/// ...entry.permission, ...runtimeCapability.permission } }`.
pub fn resolve_runtime_permission_capability(
    entry: &ToolEntry,
    runtime_capability: Option<&ToolRuntimePermissionCapability>,
) -> PermissionToolCapability {
    let metadata = &entry.metadata;
    let spec = &entry.declaration.permission;
    let runtime = runtime_capability.cloned().unwrap_or_default();
    let runtime_permission = runtime.permission.unwrap_or_default();
    PermissionToolCapability {
        user_approval_rule: runtime.user_approval_rule,
        allowed_in_plan_mode: runtime
            .allowed_in_plan_mode
            .or(metadata.allowed_in_plan_mode),
        // `alwaysAsk` is not a metadata field; it lives in the permission spec.
        always_ask: None,
        read_only: Some(runtime.read_only.unwrap_or(metadata.read_only)),
        destructive: Some(runtime.destructive.unwrap_or(metadata.destructive)),
        requires_user_interaction: runtime
            .requires_user_interaction
            .or(metadata.requires_user_interaction),
        side_effect_scope: Some(
            runtime
                .side_effect_scope
                .unwrap_or(metadata.side_effect_scope),
        ),
        risk_level: Some(runtime.risk_level.unwrap_or(metadata.risk_level)),
        needs_approval: Some(runtime.needs_approval.unwrap_or(metadata.needs_approval)),
        permission_capability_group: None,
        permission: Some(PermissionCapabilitySpec {
            permission: runtime_permission
                .permission
                .or_else(|| Some(spec.permission.clone())),
            always_ask: runtime_permission
                .always_ask
                .or_else(|| spec.always_ask.map(|_| true)),
            side_effect_scope: runtime_permission
                .side_effect_scope
                .or(Some(spec.side_effect_scope)),
            risk_level: runtime_permission.risk_level.or(Some(spec.risk_level)),
            needs_approval: runtime_permission
                .needs_approval
                .or(Some(spec.needs_approval)),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::write::write_tool_entry;
    use zc_contracts::interfaces::session_port::RiskLevel;
    use zc_contracts::tools::contract::ToolSideEffectScope;

    /// The capability the original resolves for a Write call (lanes/t3/permission_probe.ts,
    /// `capability Write`), and a runtime override in the shape of Bash's read-only reading.
    #[test]
    fn metadata_runtime_and_spec_merge_as_the_original() {
        let entry = write_tool_entry();
        let capability = resolve_runtime_permission_capability(&entry, None);
        assert_eq!(
            serde_json::to_value(&capability).unwrap(),
            serde_json::json!({"readOnly": false, "destructive": false, "sideEffectScope": "workspace", "riskLevel": "medium", "needsApproval": true, "permission": {"permission": "edit", "sideEffectScope": "workspace", "riskLevel": "medium", "needsApproval": true}})
        );
        let read_only = ToolRuntimePermissionCapability {
            destructive: Some(false),
            needs_approval: Some(false),
            read_only: Some(true),
            risk_level: Some(RiskLevel::Low),
            side_effect_scope: Some(ToolSideEffectScope::None),
            permission: Some(PermissionCapabilitySpec {
                needs_approval: Some(false),
                risk_level: Some(RiskLevel::Low),
                side_effect_scope: Some(ToolSideEffectScope::None),
                ..PermissionCapabilitySpec::default()
            }),
            ..ToolRuntimePermissionCapability::default()
        };
        let merged = resolve_runtime_permission_capability(&entry, Some(&read_only));
        assert_eq!(merged.read_only, Some(true));
        assert_eq!(merged.risk_level, Some(RiskLevel::Low));
        let permission = merged.permission.unwrap();
        assert_eq!(permission.permission.as_deref(), Some("edit"));
        assert_eq!(permission.needs_approval, Some(false));
    }
}
