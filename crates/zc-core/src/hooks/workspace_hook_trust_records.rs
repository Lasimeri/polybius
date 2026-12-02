//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-records.ts` (38 lines):
//! persistent trust records built only from an immutable snapshot and opaque review item ids.
//!
//! Differences: the object parameter is [`CreateWorkspaceHookTrustRecordsInput`]; a thrown
//! `Error` or `ZodError` is a [`ContractsError`] (the zod 4 schema of shared reports its error
//! text as `ContractsError::Failed`). `new Map(...)` keeps the last entry of a repeated review
//! item id, as JavaScript does.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::ContractsError;
use zc_contracts::hooks::workspace_hook_trust::{
    CanonicalWorkspaceHookEntry, CanonicalWorkspaceHookType, WorkspaceHookBundleSnapshot,
};
use zc_shared::workspace_hook_trust_store_file::{
    WorkspaceHookTrustRecord, workspace_hook_trust_record_schema,
};

/// The object parameter of [`create_workspace_hook_trust_records`].
#[derive(Debug, Clone, Copy)]
pub struct CreateWorkspaceHookTrustRecordsInput<'a> {
    /// The snapshot the user reviewed.
    pub snapshot: &'a WorkspaceHookBundleSnapshot,
    /// The review items the user trusted.
    pub review_item_ids: &'a [String],
    /// When the trust was granted (ISO string).
    pub granted_at: &'a str,
    /// The app version.
    pub app_version: Option<&'a str>,
}

/// `createWorkspaceHookTrustRecords`: one trust record per distinct review item id.
pub fn create_workspace_hook_trust_records(
    input: CreateWorkspaceHookTrustRecordsInput<'_>,
) -> Result<Vec<WorkspaceHookTrustRecord>, ContractsError> {
    let items: HashMap<&str, &CanonicalWorkspaceHookEntry> = input
        .snapshot
        .hooks
        .iter()
        .map(|entry| (entry.review_item_id.as_str(), entry))
        .collect();
    unique(input.review_item_ids)
        .into_iter()
        .map(|review_item_id| {
            let entry = items.get(review_item_id.as_str()).ok_or_else(|| {
                ContractsError::Failed(format!(
                    "Unknown Workspace Hook review item: {review_item_id}"
                ))
            })?;
            let source = input
                .snapshot
                .source_files
                .get(entry.source_file_index as usize)
                .ok_or_else(|| {
                    ContractsError::Failed(format!(
                        "Workspace Hook source is missing for {review_item_id}"
                    ))
                })?;
            let display_command_at_grant = match entry.type_ {
                CanonicalWorkspaceHookType::Process => {
                    let mut parts = vec![entry.command.clone()];
                    parts.extend(entry.args.clone().unwrap_or_default());
                    parts.join(" ")
                }
                CanonicalWorkspaceHookType::Command => entry.command.clone(),
            };
            let mut record = Map::new();
            record.insert(
                "workspaceIdentity".to_string(),
                json!(input.snapshot.workspace_identity),
            );
            record.insert(
                "hookDeclarationDigest".to_string(),
                json!(entry.hook_declaration_digest),
            );
            record.insert("digestAlgorithm".to_string(), json!("sha256"));
            record.insert("decision".to_string(), json!("trusted"));
            record.insert("grantedAt".to_string(), json!(input.granted_at));
            record.insert(
                "bundleDigestAtGrant".to_string(),
                json!(input.snapshot.bundle_digest),
            );
            record.insert(
                "eventAtGrant".to_string(),
                serde_json::to_value(entry.event)
                    .map_err(|error| ContractsError::Failed(error.to_string()))?,
            );
            record.insert(
                "displayCommandAtGrant".to_string(),
                json!(display_command_at_grant),
            );
            record.insert(
                "sourcePathAtGrant".to_string(),
                json!(entry.source_relative_path),
            );
            record.insert(
                "sourceDiscoveryOrderAtGrant".to_string(),
                json!(source.discovery_order),
            );
            record.insert("matcherAtGrant".to_string(), json!(entry.matcher));
            record.insert(
                "matcherIndexAtGrant".to_string(),
                json!(entry.matcher_index),
            );
            record.insert("hookIndexAtGrant".to_string(), json!(entry.hook_index));
            if let Some(app_version) = input.app_version.filter(|version| !version.is_empty()) {
                record.insert("appVersionAtGrant".to_string(), json!(app_version));
            }
            let parsed = workspace_hook_trust_record_schema()
                .parse(&Value::Object(record))
                .map_err(|error| ContractsError::Failed(error.to_string()))?;
            zc_schema::typed::from_value(parsed)
                .map_err(|error| ContractsError::Failed(error.to_string()))
        })
        .collect()
}

fn unique(values: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for value in values {
        if !seen.contains(value) {
            seen.push(value.clone());
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::hooks::workspace_hook_trust::create_workspace_hook_bundle_snapshot;
    use zc_json::maybe::Maybe;

    // Ported from tests/workspace-hook-trust-domain.test.ts ("persistent record ...").

    const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const BUNDLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    const WORKSPACE: &str = "local:/workspace";

    fn snapshot() -> WorkspaceHookBundleSnapshot {
        create_workspace_hook_bundle_snapshot(&json!({
            "schemaVersion": 1,
            "workspaceIdentity": WORKSPACE,
            "discoveredAt": "2026-08-06T00:00:00.000Z",
            "sourceFiles": [{
                "canonicalPath": "/workspace/.zcode/config.json",
                "baseDir": "/workspace",
                "discoveryOrder": 0,
                "configFileKind": ".zcode/config.json",
                "explicitProjectConfig": false,
                "editable": true,
                "hooksRoot": {"enabled": true}
            }],
            "hooks": [{
                "reviewItemId": "item-0",
                "event": "SessionStart",
                "matcherIndex": 0,
                "hookIndex": 0,
                "sourceFileIndex": 0,
                "sourceRelativePath": ".zcode/config.json",
                "matcher": "startup",
                "type": "command",
                "command": "echo one",
                "resolvedTimeoutMs": 60000,
                "resolvedMaxOutputBytes": 32768,
                "sourceRootEnabled": true,
                "declarationEnabled": true,
                "runtimeHooksEnabled": true,
                "configuredEnabled": true,
                "editable": true,
                "declarationDigestAlgorithm": "sha256",
                "hookDeclarationDigest": DIGEST_A
            }],
            "digestAlgorithm": "sha256",
            "bundleDigest": BUNDLE
        }))
        .expect("the fixture snapshot parses")
    }

    #[test]
    fn persistent_records_come_only_from_the_snapshot_and_opaque_item_ids() {
        let snapshot = snapshot();
        let ids = ["item-0".to_string()];
        let records = create_workspace_hook_trust_records(CreateWorkspaceHookTrustRecordsInput {
            snapshot: &snapshot,
            review_item_ids: &ids,
            granted_at: "2026-08-06T00:00:00.000Z",
            app_version: Some("3.6.4"),
        })
        .expect("the records build");
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.workspace_identity, WORKSPACE);
        assert_eq!(record.hook_declaration_digest, DIGEST_A);
        assert_eq!(record.source_discovery_order_at_grant, Some(0));
        assert_eq!(record.matcher_at_grant, Maybe::Value("startup".to_string()));
        assert_eq!(record.matcher_index_at_grant, Some(0));
        assert_eq!(record.hook_index_at_grant, Some(0));

        let invented = ["renderer-invented-item".to_string()];
        let error = create_workspace_hook_trust_records(CreateWorkspaceHookTrustRecordsInput {
            snapshot: &snapshot,
            review_item_ids: &invented,
            granted_at: "2026-08-06T00:00:00.000Z",
            app_version: None,
        })
        .expect_err("an unknown item is refused");
        assert!(
            error
                .to_string()
                .contains("Unknown Workspace Hook review item")
        );
    }
}
