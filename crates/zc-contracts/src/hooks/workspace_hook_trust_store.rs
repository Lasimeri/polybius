//! Port of `apps/zcode-cli/packages/contracts/src/hooks/workspace-hook-trust-store.ts`: the
//! trust store file schema and the workspace hook policy.
//!
//! The trust store file schema moved to `zc_shared::workspace_hook_trust_store_file` as the one
//! authoritative implementation (the services layer cannot depend on the contracts under apps and
//! had to hand-write a partial check, so the UI and the runtime reached different conclusions
//! about the same broken file). The re-export keeps the existing contracts import path (adapters,
//! bootstrap, core); shared and contracts belong to the zod 4 / zod 3 instances, and this
//! re-export must not be composed into the zod 3 schemas of contracts.
//!
//! Differences from the TypeScript: `WorkspaceHookPolicy` is an enum tagged by `mode`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, discriminated_union, literal, object, string};

pub use zc_shared::workspace_hook_trust_store_file::{
    WORKSPACE_HOOK_TRUST_STORE_SCHEMA_VERSION, WorkspaceHookTrustRecord,
    WorkspaceHookTrustStoreFile, workspace_hook_trust_record_schema,
    workspace_hook_trust_store_file_schema,
};

fn non_empty_string_schema() -> Schema {
    string().trim().min(1)
}

/// The workspace hook policy, by `mode`.
pub fn workspace_hook_policy_schema() -> Schema {
    discriminated_union(
        "mode",
        vec![
            object([
                ("mode", literal("deny")),
                ("reason", non_empty_string_schema()),
                ("policyRevision", non_empty_string_schema()),
            ])
            .strict(),
            object([
                ("mode", literal("user_decides")),
                ("policyRevision", non_empty_string_schema()),
            ])
            .strict(),
            object([
                ("mode", literal("allow_trusted_only")),
                ("reason", non_empty_string_schema().optional()),
                ("policyRevision", non_empty_string_schema()),
            ])
            .strict(),
        ],
    )
}

/// The type inferred from [`workspace_hook_policy_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode")]
pub enum WorkspaceHookPolicy {
    /// `mode: "deny"`: workspace hooks never run.
    #[serde(rename = "deny", rename_all = "camelCase")]
    Deny {
        /// Why.
        reason: String,
        /// The policy revision.
        policy_revision: String,
    },
    /// `mode: "user_decides"`: the user trusts hooks one by one.
    #[serde(rename = "user_decides", rename_all = "camelCase")]
    UserDecides {
        /// The policy revision.
        policy_revision: String,
    },
    /// `mode: "allow_trusted_only"`: only already trusted hooks run.
    #[serde(rename = "allow_trusted_only", rename_all = "camelCase")]
    AllowTrustedOnly {
        /// Why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// The policy revision.
        policy_revision: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn policies_are_trimmed_and_tagged_by_mode() {
        let parsed = zc_schema::zod3::parse(
            &workspace_hook_policy_schema(),
            &json!({"mode": "deny", "reason": " no ", "policyRevision": "r1"}),
        )
        .expect("a deny policy parses");
        let policy: WorkspaceHookPolicy =
            serde_json::from_value(parsed).expect("the policy decodes");
        assert_eq!(
            policy,
            WorkspaceHookPolicy::Deny {
                reason: "no".to_string(),
                policy_revision: "r1".to_string()
            }
        );
        assert!(
            zc_schema::zod3::parse(
                &workspace_hook_policy_schema(),
                &json!({"mode": "user_decides", "policyRevision": " "})
            )
            .is_err()
        );
    }
}
