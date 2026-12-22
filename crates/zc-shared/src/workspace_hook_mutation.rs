//! Port of `packages/shared/src/workspace-hook-mutation.ts`: the atomic write of a workspace
//! hook configuration and the guarded toggle of one reviewed hook declaration.
//!
//! Differences from the TypeScript:
//! - The asynchronous file system calls are blocking `std::fs` calls.
//! - `beforeRename` is an optional `&dyn Fn() -> io::Result<()>`.
//! - `writeWorkspaceHookConfiguredToggle` throws either a `WorkspaceHookMutationError` or the
//!   raw error of the atomic write; here that is [`WriteWorkspaceHookConfiguredToggleError`].
//!   The `cause` of a mutation error is kept as its message text.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;

use serde_json::{Map, Value};

use crate::workspace_hook_config::{
    WorkspaceHooksConfig, basename, resolve_path, workspace_hooks_config_schema,
};
use crate::workspace_hook_digest::{
    CreateWorkspaceHookDeclarationDigestInput, WorkspaceHookBundleSnapshotData,
    create_workspace_hook_declaration_digest, event_name, matchers_for,
};

/// The options of [`atomic_write_workspace_hook_config`].
#[derive(Clone, Copy, Default)]
pub struct AtomicWorkspaceHookConfigWriteOptions<'a> {
    /// Runs after the temp file is closed and before it is renamed into place.
    pub before_rename: Option<&'a dyn Fn() -> io::Result<()>>,
}

impl std::fmt::Debug for AtomicWorkspaceHookConfigWriteOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AtomicWorkspaceHookConfigWriteOptions")
            .field("before_rename", &self.before_rename.is_some())
            .finish()
    }
}

crate::wire_string_enum! {
    /// The code of a [`WorkspaceHookMutationError`].
    pub enum WorkspaceHookMutationErrorCode {
        /// `"workspace_hooks_snapshot_mismatch"`
        SnapshotMismatch = "workspace_hooks_snapshot_mismatch",
        /// `"workspace_hooks_bundle_changed"`
        BundleChanged = "workspace_hooks_bundle_changed",
        /// `"workspace_hooks_config_unreadable"`
        ConfigUnreadable = "workspace_hooks_config_unreadable",
        /// `"workspace_hooks_config_write_failed"`
        ConfigWriteFailed = "workspace_hooks_config_write_failed",
    }
}

/// A refused or failed hook mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceHookMutationError {
    /// The code.
    pub code: WorkspaceHookMutationErrorCode,
    /// The message.
    pub message: String,
    /// The message of the underlying error.
    pub cause: Option<String>,
}

impl WorkspaceHookMutationError {
    /// The error name.
    pub const NAME: &'static str = "WorkspaceHookMutationError";

    /// A mutation error without a cause.
    pub fn new(code: WorkspaceHookMutationErrorCode, message: impl Into<String>) -> Self {
        WorkspaceHookMutationError {
            code,
            message: message.into(),
            cause: None,
        }
    }
}

impl std::fmt::Display for WorkspaceHookMutationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WorkspaceHookMutationError {}

/// What [`write_workspace_hook_configured_toggle`] can fail with.
#[derive(Debug)]
pub enum WriteWorkspaceHookConfiguredToggleError {
    /// The toggle was refused.
    Mutation(WorkspaceHookMutationError),
    /// The atomic write failed.
    Write(io::Error),
}

impl std::fmt::Display for WriteWorkspaceHookConfiguredToggleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteWorkspaceHookConfiguredToggleError::Mutation(error) => error.fmt(f),
            WriteWorkspaceHookConfiguredToggleError::Write(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for WriteWorkspaceHookConfiguredToggleError {}

impl From<WorkspaceHookMutationError> for WriteWorkspaceHookConfiguredToggleError {
    fn from(error: WorkspaceHookMutationError) -> Self {
        WriteWorkspaceHookConfiguredToggleError::Mutation(error)
    }
}

fn dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(index) => trimmed[..index].to_owned(),
        None if path.starts_with('/') => "/".to_owned(),
        None => ".".to_owned(),
    }
}

fn date_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Workspace Hook settings writes must never expose a partially-written config to Runtime
/// watchers. The temp file is written in the destination directory, flushed, closed, then
/// atomically renamed.
pub fn atomic_write_workspace_hook_config(
    file_path: &str,
    value: &Map<String, Value>,
    options: AtomicWorkspaceHookConfigWriteOptions<'_>,
) -> io::Result<()> {
    let directory = dirname(file_path);
    fs::create_dir_all(&directory)?;
    let temp_path = resolve_path(&[
        &directory,
        &format!(
            ".{}.{}.{}.{}.tmp",
            basename(file_path),
            std::process::id(),
            date_now(),
            zc_libs::ids::random_hex(6)
        ),
    ]);
    let text = format!(
        "{}\n",
        zc_json::stringify::to_string_pretty(&Value::Object(value.clone()), 2)
    );
    let result = (|| -> io::Result<()> {
        let mut handle = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp_path)?;
        handle.write_all(text.as_bytes())?;
        handle.sync_all()?;
        drop(handle);
        if let Some(before_rename) = options.before_rename {
            before_rename()?;
        }
        fs::rename(&temp_path, file_path)
    })();
    if result.is_err() {
        // `rm(tempPath, { force: true })`: a missing temp file is not an error.
        if let Err(error) = fs::remove_file(&temp_path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    result
}

/// The input of [`write_workspace_hook_configured_toggle`].
#[derive(Debug, Clone, Copy)]
pub struct WriteWorkspaceHookConfiguredToggleInput<'a> {
    /// The project configuration to change.
    pub config_path: &'a str,
    /// The reviewed bundle snapshot.
    pub snapshot: &'a WorkspaceHookBundleSnapshotData,
    /// The hook entry to toggle.
    pub review_item_id: &'a str,
    /// The new `enabled`.
    pub enabled: bool,
    /// The write options.
    pub write_options: AtomicWorkspaceHookConfigWriteOptions<'a>,
}

/// `writeWorkspaceHookConfiguredToggle`: sets `enabled` of one reviewed declaration, refusing
/// when the file no longer matches what was reviewed.
pub fn write_workspace_hook_configured_toggle(
    input: WriteWorkspaceHookConfiguredToggleInput<'_>,
) -> Result<(), WriteWorkspaceHookConfiguredToggleError> {
    let config_path = resolve_path(&[input.config_path]);
    let entry = input
        .snapshot
        .hooks
        .iter()
        .find(|item| item.review_item_id == input.review_item_id);
    let source = entry.and_then(|entry| {
        input
            .snapshot
            .source_files
            .get(entry.source_file_index as usize)
    });
    let (Some(entry), Some(source)) = (entry, source) else {
        return Err(mismatch(TARGET_MISMATCH).into());
    };
    if !entry.editable
        || !source.editable
        || !source.config_file_kind.is_project_dir_config()
        || resolve_path(&[&source.canonical_path]) != config_path
    {
        return Err(mismatch(TARGET_MISMATCH).into());
    }

    let mut raw: Value = fs::read_to_string(&config_path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
        .map_err(|cause| {
            // A failure here is readFile / JSON.parse, and must not be reported as
            // config_write_failed: the user would retry "writing" again and again while the
            // real cause is that the config cannot be read or is not valid JSON.
            WorkspaceHookMutationError {
                code: WorkspaceHookMutationErrorCode::ConfigUnreadable,
                message: "Workspace Hook config could not be read".to_string(),
                cause: Some(cause),
            }
        })?;
    let Value::Object(raw_object) = &mut raw else {
        return Err(mismatch("Workspace Hook config root is not an object").into());
    };
    let parsed_hooks = workspace_hooks_config_schema().safe_parse_opt(raw_object.get("hooks"));
    let parsed_hooks: WorkspaceHooksConfig = match parsed_hooks.data {
        Some(data) if parsed_hooks.success => zc_schema::typed::from_value(data)
            .map_err(|_| mismatch("Workspace Hook config no longer matches its schema"))?,
        _ => return Err(mismatch("Workspace Hook config no longer matches its schema").into()),
    };

    let Some(Value::Object(raw_hooks)) = raw_object.get_mut("hooks") else {
        return Err(mismatch("Workspace Hook config has no hooks object").into());
    };
    let Some(Value::Object(events)) = raw_hooks.get_mut("events") else {
        return Err(mismatch("Workspace Hook config has no events object").into());
    };
    let Some(Value::Array(matchers)) = events.get_mut(event_name(entry.event)) else {
        return Err(mismatch("Workspace Hook event no longer exists").into());
    };
    let Some(Value::Object(matcher)) = matchers.get_mut(entry.matcher_index as usize) else {
        return Err(mismatch("Workspace Hook matcher no longer exists").into());
    };
    let Some(Value::Array(matcher_hooks)) = matcher.get_mut("hooks") else {
        return Err(mismatch("Workspace Hook matcher no longer exists").into());
    };
    let Some(Value::Object(raw_declaration)) = matcher_hooks.get_mut(entry.hook_index as usize)
    else {
        return Err(mismatch("Workspace Hook declaration no longer exists").into());
    };
    let parsed_matcher =
        matchers_for(parsed_hooks.events.as_ref(), entry.event).get(entry.matcher_index as usize);
    let Some(parsed_declaration) =
        parsed_matcher.and_then(|matcher| matcher.hooks.get(entry.hook_index as usize))
    else {
        return Err(mismatch("Workspace Hook declaration no longer matches its schema").into());
    };

    // The entry's own resolvedTimeoutMs / resolvedMaxOutputBytes are deliberately fed back as
    // the "default" of the digest: the aim is to verify that "the declaration on disk is what
    // the review saw", i.e. that the declaration fields proper (source / command / event /
    // matcher / hookIndex ...) were not changed by a third party after the review.
    // Known limit: when only a root-level default (hooks.timeoutMs / hooks.maxOutputBytes)
    // changes on disk, entry.resolvedTimeoutMs is still the old value resolved at review time,
    // so the digest recomputed with it necessarily equals entry.hookDeclarationDigest, and this
    // guard does not catch a change of the root default (even though resolvedTimeoutMs takes
    // part in the digest precisely so a root change triggers "declaration changed, review
    // again"). Admission is not affected: hook execution is evaluated against the current
    // snapshot and does not depend on this digest comparison, so there is no escalation risk.
    let current_digest =
        create_workspace_hook_declaration_digest(CreateWorkspaceHookDeclarationDigestInput {
            source_relative_path: &entry.source_relative_path,
            source_discovery_order: source.discovery_order,
            event: entry.event,
            matcher: parsed_matcher.and_then(|matcher| matcher.matcher.as_deref()),
            matcher_index: entry.matcher_index,
            hook_index: entry.hook_index,
            hook: parsed_declaration,
            default_timeout_ms: entry.resolved_timeout_ms as f64,
            resolved_max_output_bytes: entry.resolved_max_output_bytes,
        });
    if current_digest != entry.hook_declaration_digest {
        return Err(mismatch("Workspace Hook declaration changed after review").into());
    }

    raw_declaration.insert("enabled".to_string(), Value::Bool(input.enabled));
    let Value::Object(raw_object) = raw else {
        return Err(mismatch("Workspace Hook config root is not an object").into());
    };
    // Ruling R-ROOT-1 / R-ROOT-3: the write goes to this program's name. A source under the
    // original's `.zcode/config.json` is read as it is and written, with the change, to
    // `.polybius/config.json` beside it; the original's file keeps its bytes.
    let target = crate::project_names::port_path(std::path::Path::new(&config_path))
        .display()
        .to_string();
    atomic_write_workspace_hook_config(&target, &raw_object, input.write_options)
        .map_err(WriteWorkspaceHookConfiguredToggleError::Write)
}

const TARGET_MISMATCH: &str =
    "Workspace Hook toggle target is not the current editable project config";

fn mismatch(message: &str) -> WorkspaceHookMutationError {
    WorkspaceHookMutationError::new(WorkspaceHookMutationErrorCode::SnapshotMismatch, message)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::workspace_hook_config::WorkspaceHookConfigFileKind;
    use crate::workspace_hook_config::{WorkspaceHookRuntimeRoot, WorkspaceHookSourceInput};
    use crate::workspace_hook_digest::{
        BuildWorkspaceHookBundleSnapshotInput, build_workspace_hook_bundle_snapshot,
    };

    fn scratch(name: &str) -> PathBuf {
        let base = std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("the test executable has a directory")
            .join(format!("q2-hook-mutation-{name}-{}", std::process::id()));
        if base.exists() {
            fs::remove_dir_all(&base).expect("the old scratch directory is removable");
        }
        fs::create_dir_all(&base).expect("the scratch directory is creatable");
        base
    }

    #[test]
    fn toggles_a_reviewed_declaration_and_refuses_changes() {
        let workspace = scratch("toggle");
        let workspace_path = workspace.to_string_lossy().into_owned();
        let config_path = format!("{workspace_path}/.zcode/config.json");
        let config = json!({"other": 1, "hooks": {"enabled": true, "events": {
            "SessionStart": [{"hooks": [{"type": "command", "command": "echo hello"}]}]}}});
        atomic_write_workspace_hook_config(
            &config_path,
            config.as_object().expect("object"),
            AtomicWorkspaceHookConfigWriteOptions::default(),
        )
        .expect("writes");
        let sources = [WorkspaceHookSourceInput {
            canonical_path: config_path.clone(),
            base_dir: workspace_path.clone(),
            discovery_order: 0,
            config_file_kind: WorkspaceHookConfigFileKind::ZcodeConfigJson,
            explicit_project_config: false,
            editable: true,
            hooks: serde_json::from_value(config["hooks"].clone()).expect("hooks"),
        }];
        let snapshot =
            build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
                workspace_identity: "id",
                workspace_path: &workspace_path,
                sources: &sources,
                runtime_root: WorkspaceHookRuntimeRoot {
                    enabled: true,
                    timeout_ms: 60_000,
                    max_output_bytes: 32_768,
                },
                discovered_at: Some("2026-01-01T00:00:00.000Z"),
            })
            .expect("hooks exist");
        let review_item_id = snapshot.hooks[0].review_item_id.clone();
        write_workspace_hook_configured_toggle(WriteWorkspaceHookConfiguredToggleInput {
            config_path: &config_path,
            snapshot: &snapshot,
            review_item_id: &review_item_id,
            enabled: false,
            write_options: AtomicWorkspaceHookConfigWriteOptions::default(),
        })
        .expect("toggles");
        // Rulings R-ROOT-1 and R-ROOT-3: the source under the original's `.zcode/config.json`
        // keeps its bytes; the change lands in `.polybius/config.json` beside it.
        let original_bytes = fs::read_to_string(&config_path).expect("readable");
        assert_eq!(
            serde_json::from_str::<Value>(&original_bytes).expect("json"),
            config
        );
        let ported_path = format!("{workspace_path}/.polybius/config.json");
        let written = fs::read_to_string(&ported_path).expect("readable");
        assert!(written.ends_with("}\n"));
        let written: Value = serde_json::from_str(&written).expect("json");
        assert_eq!(
            written["hooks"]["events"]["SessionStart"][0]["hooks"][0]["enabled"],
            json!(false)
        );
        assert_eq!(written["other"], json!(1));

        let changed = json!({"hooks": {"events": {
            "SessionStart": [{"hooks": [{"type": "command", "command": "echo other"}]}]}}});
        atomic_write_workspace_hook_config(
            &config_path,
            changed.as_object().expect("object"),
            AtomicWorkspaceHookConfigWriteOptions::default(),
        )
        .expect("writes");
        let refused =
            write_workspace_hook_configured_toggle(WriteWorkspaceHookConfiguredToggleInput {
                config_path: &config_path,
                snapshot: &snapshot,
                review_item_id: &review_item_id,
                enabled: true,
                write_options: AtomicWorkspaceHookConfigWriteOptions::default(),
            });
        match refused {
            Err(WriteWorkspaceHookConfiguredToggleError::Mutation(error)) => {
                assert_eq!(error.code, WorkspaceHookMutationErrorCode::SnapshotMismatch);
                assert_eq!(
                    error.message,
                    "Workspace Hook declaration changed after review"
                );
            }
            other => panic!("expected a mismatch, got {other:?}"),
        }
        fs::write(&config_path, "not json").expect("writes");
        let unreadable =
            write_workspace_hook_configured_toggle(WriteWorkspaceHookConfiguredToggleInput {
                config_path: &config_path,
                snapshot: &snapshot,
                review_item_id: &review_item_id,
                enabled: true,
                write_options: AtomicWorkspaceHookConfigWriteOptions::default(),
            });
        assert!(matches!(
            unreadable,
            Err(WriteWorkspaceHookConfiguredToggleError::Mutation(
                WorkspaceHookMutationError {
                    code: WorkspaceHookMutationErrorCode::ConfigUnreadable,
                    ..
                }
            ))
        ));
        fs::remove_dir_all(&workspace).expect("the scratch directory is removable");
    }
}
