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

/// The original's shapes for the executor (lane t7, 2026-12-07): the entry's own runtime
/// resolver is called with the input, and the executor's dependencies give the context. The
/// merge is the function above.
pub mod on_executor {
    use serde_json::Value;
    use zc_contracts::tools::contract::ToolSideEffectScope;

    use crate::permission::service::PermissionToolCapability;
    use crate::tool::executor::types::ToolExecutorDeps;
    use crate::tool::types::{ToolEntry, ToolRuntimePermissionCapabilityContext};

    /// `resolveRuntimePermissionCapability(entry, input, context)`: the runtime capability is
    /// `entry.resolvePermissionCapability?.(input, context)`; the capability group is the
    /// entry's (provenance, never a runtime or model override).
    pub fn resolve_runtime_permission_capability(
        entry: &ToolEntry,
        input: &Value,
        context: &ToolRuntimePermissionCapabilityContext,
    ) -> PermissionToolCapability {
        let runtime_capability = entry
            .resolve_permission_capability
            .as_ref()
            .and_then(|resolve| resolve(input, Some(context)));
        let mut capability =
            super::resolve_runtime_permission_capability(entry, runtime_capability.as_ref());
        capability.permission_capability_group = entry.permission_capability_group;
        capability
    }

    /// `{ readOnly?, sideEffectScope? }` of `resolveToolCallCapabilityFlags`.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct ToolCallCapabilityFlags {
        /// `readOnly`
        pub read_only: Option<bool>,
        /// `sideEffectScope`
        pub side_effect_scope: Option<ToolSideEffectScope>,
    }

    /// `resolveToolCallCapabilityFlags`: the side-effect flags of one call as resolved for the
    /// permission decision (carried on `ToolCallStarted`).
    pub fn resolve_tool_call_capability_flags(
        deps: &ToolExecutorDeps,
        entry: &ToolEntry,
        input: &Value,
    ) -> ToolCallCapabilityFlags {
        let capability = resolve_runtime_permission_capability(
            entry,
            input,
            &resolve_runtime_permission_context(deps),
        );
        ToolCallCapabilityFlags {
            read_only: capability.read_only,
            side_effect_scope: capability.side_effect_scope,
        }
    }

    /// `resolveRuntimePermissionContext(deps)`.
    pub fn resolve_runtime_permission_context(
        deps: &ToolExecutorDeps,
    ) -> ToolRuntimePermissionCapabilityContext {
        ToolRuntimePermissionCapabilityContext {
            runtime_scope: Some(deps.runtime_scope),
            working_directory: Some((deps.get_working_directory)()),
            workspace_root: Some((deps.get_workspace_root)()),
            ..ToolRuntimePermissionCapabilityContext::default()
        }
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

    /// The context, flags and capability the original printed for a Write call
    /// (lanes/t7/response_capability_probe.ts, `context`, `flags`, `capability`; the port's
    /// capability holds only the permission fields, not the metadata's name or description).
    #[test]
    fn on_executor_context_flags_and_capability_match_the_original() {
        use crate::tool::executor::permission_rules_persistence::tests::bare_deps;
        use crate::tool::types::ToolRuntimeScope;
        use std::sync::Arc;

        let mut deps = bare_deps();
        deps.runtime_scope = ToolRuntimeScope::Main;
        deps.get_working_directory = Arc::new(|| "/w/sub".to_string());
        deps.get_workspace_root = Arc::new(|| "/w".to_string());
        let context = on_executor::resolve_runtime_permission_context(&deps);
        assert_eq!(context.runtime_scope, Some(ToolRuntimeScope::Main));
        assert_eq!(context.working_directory.as_deref(), Some("/w/sub"));
        assert_eq!(context.workspace_root.as_deref(), Some("/w"));
        assert_eq!(context.mode, None);
        assert_eq!(context.bash_shell_selection, None);
        let entry = write_tool_entry();
        let input = serde_json::json!({"file_path": "a.txt", "content": "x"});
        let flags = on_executor::resolve_tool_call_capability_flags(&deps, &entry, &input);
        assert_eq!(flags.read_only, Some(false));
        assert_eq!(
            flags.side_effect_scope,
            Some(ToolSideEffectScope::Workspace)
        );
        let capability =
            on_executor::resolve_runtime_permission_capability(&entry, &input, &context);
        assert_eq!(capability.read_only, Some(false));
        assert_eq!(capability.destructive, Some(false));
        assert_eq!(capability.risk_level, Some(RiskLevel::Medium));
        assert_eq!(capability.needs_approval, Some(true));
        assert_eq!(capability.permission_capability_group, None);
        let permission = capability.permission.unwrap();
        assert_eq!(permission.permission.as_deref(), Some("edit"));
        assert_eq!(permission.risk_level, Some(RiskLevel::Medium));
        assert_eq!(
            permission.side_effect_scope,
            Some(ToolSideEffectScope::Workspace)
        );
        assert_eq!(permission.needs_approval, Some(true));
    }
}
