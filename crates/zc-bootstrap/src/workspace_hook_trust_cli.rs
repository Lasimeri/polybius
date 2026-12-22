//! Port of `apps/zcode-cli/packages/bootstrap/src/workspace-hook-trust-cli.ts` (290 lines): the
//! trust of a workspace's hooks as the command line sees it: inspect, grant, revoke.
//!
//! Differences from the TypeScript:
//! - [`WorkspaceHookTrustCliTarget::home`] is `os.homedir()`, which the original reads itself.
//! - The configuration of a workspace is found under this program's project names first and under
//!   the original's second (`zc_shared::project_names`, ruling R-ROOT-1).
//! - The text of a JSON syntax error in the user's file is serde's, not the runtime's.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_adapters::config::file_config_adapter::get_default_config_path;
use zc_adapters::storage::workspace_hook_trust_store::{
    FileWorkspaceHookTrustStore, FileWorkspaceHookTrustStoreOptions,
    WorkspaceHookTrustStoreLoadResult, WorkspaceHookTrustStorePathOptions,
    WorkspaceHookTrustStoreRevokeOptions, create_default_file_workspace_hook_trust_store,
};
use zc_contracts::config::index::default_runtime_config;
use zc_contracts::hooks::workspace_hook_trust::create_workspace_hook_bundle_snapshot;
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_rt::{Clock as _, SystemClock};
use zc_shared::workspace_hook_config::{
    ReadWorkspaceHookProjectSourcesOptions, WorkspaceHookEventName, WorkspaceHookRootSettings,
    WorkspaceHooksConfig, read_workspace_hook_project_sources, resolve_workspace_hook_runtime_root,
    workspace_hooks_config_schema,
};
use zc_shared::workspace_hook_digest::{
    BuildWorkspaceHookBundleSnapshotInput, CanonicalWorkspaceHookEntryData,
    CanonicalWorkspaceHookType, WorkspaceHookBundleSnapshotData as WorkspaceHookBundleSnapshot,
    build_workspace_hook_bundle_snapshot,
};
use zc_shared::workspace_hook_trust_store_file::{
    WorkspaceHookTrustDecision, WorkspaceHookTrustDigestAlgorithm, WorkspaceHookTrustRecord,
};

/// The reason of a store that did not parse; also the error of a grant into it.
const TRUST_STORE_CORRUPT: &str = "workspace_hooks_trust_store_corrupt";
const BUNDLE_CHANGED: &str = "workspace_hooks_bundle_changed";

/// `WorkspaceHookTrustCliTarget`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceHookTrustCliTarget {
    /// `workspacePath`.
    pub workspace_path: String,
    /// `workspaceIdentity`.
    pub workspace_identity: Option<String>,
    /// `userConfigPath`.
    pub user_config_path: Option<String>,
    /// `os.homedir()`.
    pub home: String,
}

/// The trust of one declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceHookTrustCliState {
    /// `"trusted_persistent"`.
    TrustedPersistent,
    /// `"pending_trust"`.
    PendingTrust,
}

impl WorkspaceHookTrustCliState {
    /// The wire text.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkspaceHookTrustCliState::TrustedPersistent => "trusted_persistent",
            WorkspaceHookTrustCliState::PendingTrust => "pending_trust",
        }
    }
}

/// `WorkspaceHookTrustCliItem`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustCliItem {
    /// `reviewItemId`.
    pub review_item_id: String,
    /// `event`.
    pub event: WorkspaceHookEventName,
    /// `matcher`.
    pub matcher: Option<String>,
    /// `displayCommand`.
    pub display_command: String,
    /// `sourcePath`.
    pub source_path: String,
    /// `configuredEnabled`.
    pub configured_enabled: bool,
    /// `hookDeclarationDigest`.
    pub hook_declaration_digest: String,
    /// `trustState`.
    pub trust_state: WorkspaceHookTrustCliState,
}

/// `WorkspaceHookTrustCliStatus`. `reasonCode` is one of the original's seven texts
/// (`workspace_hooks_not_applicable`, `..._no_enabled_hooks`, `..._pending_trust`,
/// `..._trusted_persistent`, `..._feature_disabled`, `..._require_trust_capable_host`,
/// `..._trust_store_corrupt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustCliStatus {
    /// `workspacePath`.
    pub workspace_path: String,
    /// `workspaceIdentity`.
    pub workspace_identity: String,
    /// `bundleDigest`.
    pub bundle_digest: Option<String>,
    /// `reasonCode`.
    pub reason_code: String,
    /// `items`.
    pub items: Vec<WorkspaceHookTrustCliItem>,
}

/// What `grantWorkspaceHookTrust` takes beside the target.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceHookTrustGrant {
    /// `hookDeclarationDigests`.
    pub hook_declaration_digests: Option<Vec<String>>,
    /// `allCurrent`.
    pub all_current: bool,
    /// `bundleDigest`.
    pub bundle_digest: Option<String>,
    /// `appVersion`.
    pub app_version: Option<String>,
}

/// What `revokeWorkspaceHookTrustCli` takes beside the target.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceHookTrustRevoke {
    /// `hookDeclarationDigests`.
    pub hook_declaration_digests: Option<Vec<String>>,
    /// `all`.
    pub all: bool,
}

/// A target with its resolved path and its identity.
struct NormalizedTarget {
    workspace_path: String,
    workspace_identity: String,
    user_config_path: Option<String>,
    home: String,
}

/// `inspectWorkspaceHookTrust(input)`.
pub fn inspect_workspace_hook_trust(
    input: &WorkspaceHookTrustCliTarget,
) -> Result<WorkspaceHookTrustCliStatus, String> {
    inspect(&normalize_target(input))
}

fn inspect(target: &NormalizedTarget) -> Result<WorkspaceHookTrustCliStatus, String> {
    let snapshot = discover_snapshot(target)?;
    let loaded = open_store(target)?
        .load()
        .map_err(|error| error.to_string())?;
    // A corrupt store comes before any computation of trust: no record can be believed (the
    // store's `load` fails closed with an empty list), and "grant it" would be the wrong advice.
    // `load` has moved the damaged file aside as `*.corrupt-<time>`; the user restores it from a
    // backup or deletes it.
    let (records, corrupt) = match loaded {
        WorkspaceHookTrustStoreLoadResult::Corrupt { .. } => (Vec::new(), true),
        WorkspaceHookTrustStoreLoadResult::Missing { records }
        | WorkspaceHookTrustStoreLoadResult::Ok { records } => (records, false),
    };
    let trusted: HashSet<&str> = records
        .iter()
        .filter(|record| record.workspace_identity == target.workspace_identity)
        .map(|record| record.hook_declaration_digest.as_str())
        .collect();
    let items: Vec<WorkspaceHookTrustCliItem> = snapshot
        .iter()
        .flat_map(|snapshot| &snapshot.hooks)
        .map(|entry| to_item(entry, &trusted))
        .collect();
    let mut enabled = items.iter().filter(|item| item.configured_enabled);
    let reason_code = if corrupt {
        TRUST_STORE_CORRUPT
    } else if snapshot.is_none() {
        "workspace_hooks_not_applicable"
    } else if enabled.clone().next().is_none() {
        "workspace_hooks_no_enabled_hooks"
    } else if enabled.all(|item| item.trust_state == WorkspaceHookTrustCliState::TrustedPersistent)
    {
        "workspace_hooks_trusted_persistent"
    } else {
        "workspace_hooks_pending_trust"
    };
    Ok(WorkspaceHookTrustCliStatus {
        workspace_path: target.workspace_path.clone(),
        workspace_identity: target.workspace_identity.clone(),
        bundle_digest: snapshot.map(|snapshot| snapshot.bundle_digest),
        reason_code: reason_code.to_string(),
        items,
    })
}

fn to_item(
    entry: &CanonicalWorkspaceHookEntryData,
    trusted: &HashSet<&str>,
) -> WorkspaceHookTrustCliItem {
    WorkspaceHookTrustCliItem {
        review_item_id: entry.review_item_id.clone(),
        event: entry.event,
        matcher: entry.matcher.clone(),
        display_command: format_command(entry),
        source_path: entry.source_relative_path.clone(),
        configured_enabled: entry.configured_enabled,
        hook_declaration_digest: entry.hook_declaration_digest.clone(),
        trust_state: if trusted.contains(entry.hook_declaration_digest.as_str()) {
            WorkspaceHookTrustCliState::TrustedPersistent
        } else {
            WorkspaceHookTrustCliState::PendingTrust
        },
    }
}

/// `grantWorkspaceHookTrust(input)`: trusts the selected declarations, then inspects.
pub fn grant_workspace_hook_trust(
    input: &WorkspaceHookTrustCliTarget,
    grant: &WorkspaceHookTrustGrant,
) -> Result<WorkspaceHookTrustCliStatus, String> {
    let target = normalize_target(input);
    let snapshot =
        discover_snapshot(&target)?.ok_or("No Workspace Hook declarations were discovered.")?;
    let selected = select_grant_entries(&snapshot, grant)?;
    let granted_at = zc_json::date::to_iso(SystemClock::new().wall_ms());
    let records: Vec<WorkspaceHookTrustRecord> = selected
        .into_iter()
        .map(|entry| WorkspaceHookTrustRecord {
            workspace_identity: snapshot.workspace_identity.clone(),
            hook_declaration_digest: entry.hook_declaration_digest.clone(),
            digest_algorithm: WorkspaceHookTrustDigestAlgorithm::Value,
            decision: WorkspaceHookTrustDecision::Value,
            granted_at: granted_at.clone(),
            last_used_at: None,
            bundle_digest_at_grant: Some(snapshot.bundle_digest.clone()),
            event_at_grant: entry.event,
            display_command_at_grant: format_command(entry),
            source_path_at_grant: entry.source_relative_path.clone(),
            source_discovery_order_at_grant: usize::try_from(entry.source_file_index)
                .ok()
                .and_then(|index| snapshot.source_files.get(index))
                .map(|source| source.discovery_order),
            matcher_at_grant: entry.matcher.clone().map_or(Maybe::Null, Maybe::Value),
            matcher_index_at_grant: Some(entry.matcher_index),
            hook_index_at_grant: Some(entry.hook_index),
            app_version_at_grant: grant.app_version.clone().filter(|text| !text.is_empty()),
        })
        .collect();
    let store = open_store(&target)?;
    // No session controller stops a grant into a damaged store here, and the store's own
    // recovery would take it for empty and overwrite it at once. The first explicit grant fails
    // closed, so that the user sees the damage instead of a success that hides it.
    let loaded = store.load().map_err(|error| error.to_string())?;
    if matches!(loaded, WorkspaceHookTrustStoreLoadResult::Corrupt { .. }) {
        return Err(TRUST_STORE_CORRUPT.to_string());
    }
    store.grant(&records).map_err(|error| error.to_string())?;
    inspect(&target)
}

/// `revokeWorkspaceHookTrustCli(input)`: takes the trust back, then inspects.
pub fn revoke_workspace_hook_trust_cli(
    input: &WorkspaceHookTrustCliTarget,
    revoke: &WorkspaceHookTrustRevoke,
) -> Result<WorkspaceHookTrustCliStatus, String> {
    let target = normalize_target(input);
    let digests = unique(revoke.hook_declaration_digests.as_deref());
    if revoke.all != digests.is_empty() {
        return Err("Specify exactly one of --all or --hook-digest.".to_string());
    }
    open_store(&target)?
        .revoke(&WorkspaceHookTrustStoreRevokeOptions {
            workspace_identity: target.workspace_identity.clone(),
            hook_declaration_digests: (!revoke.all).then_some(digests),
        })
        .map_err(|error| error.to_string())?;
    inspect(&target)
}

fn open_store(target: &NormalizedTarget) -> Result<FileWorkspaceHookTrustStore, String> {
    create_default_file_workspace_hook_trust_store(
        &WorkspaceHookTrustStorePathOptions {
            home_dir: Some(target.home.clone()),
            user_config_path: target.user_config_path.clone(),
        },
        FileWorkspaceHookTrustStoreOptions::default(),
    )
    .map_err(|error| error.to_string())
}

/// `discoverSnapshot(target)`: `None` when the workspace declares no hooks.
fn discover_snapshot(
    target: &NormalizedTarget,
) -> Result<Option<WorkspaceHookBundleSnapshot>, String> {
    let discovery = read_workspace_hook_project_sources(&ReadWorkspaceHookProjectSourcesOptions {
        working_directory: target.workspace_path.clone(),
        explicit_project_config_path: None,
    });
    if let Some(failed) = discovery.errors.first() {
        return Err(format!(
            "Unable to read Workspace Hook config: {}",
            failed.path
        ));
    }
    let user_config_path = target
        .user_config_path
        .clone()
        .unwrap_or_else(|| get_default_config_path(&target.home));
    let defaults = default_runtime_config().hooks;
    let mut roots = vec![
        Some(WorkspaceHookRootSettings {
            enabled: Some(defaults.enabled),
            timeout_ms: Some(defaults.timeout_ms as f64),
            max_output_bytes: Some(defaults.max_output_bytes as f64),
        }),
        read_user_hooks(&user_config_path)?
            .as_ref()
            .map(WorkspaceHookRootSettings::from),
    ];
    roots.extend(
        discovery
            .sources
            .iter()
            .map(|source| Some(WorkspaceHookRootSettings::from(&source.hooks))),
    );
    build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
        workspace_identity: &target.workspace_identity,
        workspace_path: &target.workspace_path,
        sources: &discovery.sources,
        runtime_root: resolve_workspace_hook_runtime_root(&roots),
        discovered_at: None,
    })
    .map(|data| {
        let value = serde_json::to_value(data).map_err(|error| error.to_string())?;
        create_workspace_hook_bundle_snapshot(&value).map_err(|error| error.to_string())
    })
    .transpose()
}

/// `selectGrantEntries(snapshot, input)`.
fn select_grant_entries<'a>(
    snapshot: &'a WorkspaceHookBundleSnapshot,
    grant: &WorkspaceHookTrustGrant,
) -> Result<Vec<&'a CanonicalWorkspaceHookEntryData>, String> {
    let digests = unique(grant.hook_declaration_digests.as_deref());
    if grant.all_current != digests.is_empty() {
        return Err("Specify exactly one of --all-current or --hook-digest.".to_string());
    }
    let expected = grant.bundle_digest.as_ref().filter(|text| !text.is_empty());
    if expected.is_some_and(|digest| *digest != snapshot.bundle_digest)
        || (grant.all_current && expected.is_none())
    {
        return Err(BUNDLE_CHANGED.to_string());
    }
    if grant.all_current {
        return Ok(snapshot
            .hooks
            .iter()
            .filter(|entry| entry.configured_enabled)
            .collect());
    }
    let selected: Vec<_> = snapshot
        .hooks
        .iter()
        .filter(|entry| digests.contains(&entry.hook_declaration_digest))
        .collect();
    let found: HashSet<&String> = selected
        .iter()
        .map(|entry| &entry.hook_declaration_digest)
        .collect();
    if found.len() != digests.len() {
        return Err("workspace_hooks_snapshot_mismatch".to_string());
    }
    Ok(selected)
}

/// `readUserHooks(path)`: `None` without a file or without `hooks` in it.
fn read_user_hooks(path: &str) -> Result<Option<WorkspaceHooksConfig>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let value: Value = serde_json::from_str(&String::from_utf8_lossy(&bytes))
        .map_err(|error| error.to_string())?;
    let Some(hooks) = value.as_object().and_then(|record| record.get("hooks")) else {
        return Ok(None);
    };
    let parsed = workspace_hooks_config_schema()
        .parse(hooks)
        .map_err(|error| error.to_string())?;
    zc_schema::typed::from_value(parsed)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// `normalizeTarget(input)`.
fn normalize_target(input: &WorkspaceHookTrustCliTarget) -> NormalizedTarget {
    let workspace_path = resolve(&input.workspace_path);
    let identity = input
        .workspace_identity
        .as_deref()
        .map(|identity| identity.trim_matches(is_js_whitespace))
        .filter(|identity| !identity.is_empty());
    NormalizedTarget {
        workspace_identity: identity.unwrap_or(&workspace_path).to_string(),
        workspace_path,
        user_config_path: input
            .user_config_path
            .clone()
            .filter(|path| !path.is_empty()),
        home: input.home.clone(),
    }
}

/// `path.resolve(path)`.
pub(crate) fn resolve(path: &str) -> String {
    let absolute = std::path::absolute(Path::new(if path.is_empty() { "." } else { path }))
        .unwrap_or_else(|_| PathBuf::from(path));
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    resolved.display().to_string()
}

/// `formatCommand(entry)`: a process hook with its arguments.
fn format_command(entry: &CanonicalWorkspaceHookEntryData) -> String {
    match &entry.args {
        Some(args) if entry.type_ == CanonicalWorkspaceHookType::Process && !args.is_empty() => {
            format!("{} {}", entry.command, args.join(" "))
        }
        _ => entry.command.clone(),
    }
}

/// `unique(values)`.
fn unique(values: Option<&[String]>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .unwrap_or_default()
        .iter()
        .filter(|value| seen.insert(*value))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_shared::project_names::ORIGINAL_PROJECT_DIR_NAME;

    fn case_dir(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("test executable");
        let dir = exe
            .parent()
            .expect("deps directory")
            .join(format!("zc-bootstrap-hook-trust-{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(dir.join("store/security")).expect("scratch directory");
        std::fs::create_dir_all(dir.join("workspace/.git")).expect("scratch directory");
        dir
    }

    fn digests(input: &Value) -> Option<Vec<String>> {
        let list = input.get("hookDeclarationDigests")?.as_array()?;
        Some(
            list.iter()
                .filter_map(|digest| digest.as_str().map(str::to_string))
                .collect(),
        )
    }

    /// Every case of lanes/t23/hook_trust_probe.out: the files are written and the calls made in
    /// the recorded order; each result and each error text is the original's.
    #[test]
    fn the_recorded_calls_answer_as_the_original() {
        let mut calls = 0;
        for line in include_str!("../../../lanes/t23/hook_trust_probe.out").lines() {
            let case: Value = serde_json::from_str(line).expect("a row");
            let name = case["case"].as_str().expect("a name");
            let dir = case_dir(name);
            let scratch = dir.display().to_string();
            let workspace = dir.join("workspace");
            if let Some(config) = case["config"].as_str() {
                let config_dir = workspace.join(ORIGINAL_PROJECT_DIR_NAME);
                std::fs::create_dir_all(&config_dir).expect("project directory");
                std::fs::write(config_dir.join("config.json"), config).expect("project file");
            }
            let user = case["user"].as_str().expect("a user file");
            let user_path = dir.join("user.json");
            std::fs::write(&user_path, user.replace("SCRATCH", &scratch)).expect("user file");
            let store = dir.join("store/security/workspace-hook-trust-v1.json");
            for (index, call) in case["calls"].as_array().expect("calls").iter().enumerate() {
                calls += 1;
                let op = call["op"].as_str().expect("an operation");
                if op == "corrupt" {
                    std::fs::write(&store, "{ no store").expect("a damaged store");
                    continue;
                }
                let text = |key: &str| call["input"].get(key)?.as_str().map(str::to_string);
                let target = WorkspaceHookTrustCliTarget {
                    workspace_path: workspace.display().to_string(),
                    workspace_identity: text("workspaceIdentity"),
                    user_config_path: Some(user_path.display().to_string()),
                    home: scratch.clone(),
                };
                let current = discover_snapshot(&normalize_target(&target)).ok().flatten();
                let bundle = current
                    .as_ref()
                    .map(|snapshot| snapshot.bundle_digest.clone())
                    .unwrap_or_default();
                let first = current
                    .and_then(|snapshot| snapshot.hooks.into_iter().next())
                    .map(|entry| entry.hook_declaration_digest)
                    .unwrap_or_default();
                let selected = digests(&call["input"]).map(|list| {
                    list.into_iter()
                        .map(|digest| digest.replace("FIRST", &first))
                        .collect()
                });
                let flag = |key: &str| call["input"][key] == Value::Bool(true);
                let result = match op {
                    "inspect" => inspect_workspace_hook_trust(&target),
                    "grant" => grant_workspace_hook_trust(
                        &target,
                        &WorkspaceHookTrustGrant {
                            hook_declaration_digests: selected,
                            all_current: flag("allCurrent"),
                            bundle_digest: text("bundleDigest")
                                .map(|digest| digest.replace("BUNDLE", &bundle)),
                            app_version: text("appVersion"),
                        },
                    ),
                    "revoke" => revoke_workspace_hook_trust_cli(
                        &target,
                        &WorkspaceHookTrustRevoke {
                            hook_declaration_digests: selected,
                            all: flag("all"),
                        },
                    ),
                    other => panic!("unknown operation {other}"),
                };
                let mask = |text: &str| {
                    let text = text.replace(&scratch, "SCRATCH");
                    if bundle.is_empty() {
                        return text;
                    }
                    text.replace(&bundle, "BUNDLE")
                };
                let actual = match result {
                    Ok(status) => {
                        let status = serde_json::to_value(status).expect("JSON");
                        mask(&status.to_string())
                    }
                    Err(message) => mask(&message),
                };
                let expected = match call.get("result") {
                    Some(result) => result.to_string(),
                    None => call["error"].as_str().expect("an error").to_string(),
                };
                assert_eq!(actual, expected, "{name}, call {index}: {op}");
            }
        }
        assert_eq!(calls, 33);
    }

    /// The record of a grant; values read from the source, not probed.
    #[test]
    fn a_grant_records_what_was_shown() {
        let dir = case_dir("record");
        let workspace = dir.join("workspace");
        let config_dir = workspace.join(ORIGINAL_PROJECT_DIR_NAME);
        std::fs::create_dir_all(&config_dir).expect("project directory");
        let hooks = r#"{"hooks":{"enabled":true,"events":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"process","command":"node","args":["a.js"]}]}]}}}"#;
        std::fs::write(config_dir.join("config.json"), hooks).expect("project file");
        let target = WorkspaceHookTrustCliTarget {
            workspace_path: workspace.display().to_string(),
            workspace_identity: Some("remote:box".to_string()),
            user_config_path: None,
            home: dir.display().to_string(),
        };
        let shown = inspect_workspace_hook_trust(&target).expect("a status");
        let digest = shown.items[0].hook_declaration_digest.clone();
        grant_workspace_hook_trust(
            &target,
            &WorkspaceHookTrustGrant {
                hook_declaration_digests: Some(vec![digest.clone()]),
                app_version: Some("1.2.3".to_string()),
                ..WorkspaceHookTrustGrant::default()
            },
        )
        .expect("a grant");
        let store = open_store(&normalize_target(&target)).expect("the store");
        let WorkspaceHookTrustStoreLoadResult::Ok { records } = store.load().expect("records")
        else {
            panic!("the store has records");
        };
        let mut record = serde_json::to_value(&records[0]).expect("JSON");
        record["grantedAt"] = Value::Null;
        assert_eq!(records.len(), 1);
        assert_eq!(
            record,
            serde_json::json!({
                "workspaceIdentity": "remote:box",
                "hookDeclarationDigest": digest,
                "digestAlgorithm": "sha256",
                "decision": "trusted",
                "grantedAt": null,
                "bundleDigestAtGrant": shown.bundle_digest,
                "eventAtGrant": "PreToolUse",
                "displayCommandAtGrant": "node a.js",
                "sourcePathAtGrant": format!("{ORIGINAL_PROJECT_DIR_NAME}/config.json"),
                "sourceDiscoveryOrderAtGrant": 0,
                "matcherAtGrant": "Bash",
                "matcherIndexAtGrant": 0,
                "hookIndexAtGrant": 0,
                "appVersionAtGrant": "1.2.3",
            })
        );
    }
}
