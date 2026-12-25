//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-mutation.ts` (120
//! lines): switching one reviewed hook on or off in the project's configuration file, refused when
//! the workspace is no longer what was reviewed.
//!
//! Differences:
//! - The lock of the process (`workspaceMutationTails`) is a map of the controller's waiting lines
//!   ([`Turn`]): first come, first served. `cancel` in the options is the life of the app that
//!   makes the port; it ends a wait for the lock with `Err(Cancelled)`, before anything was read
//!   or written. The original's wait cannot be ended. Once the lock is held the call runs to its
//!   end.
//! - The project's file has two names here (ruling R-ROOT-3, zc-shared `project_names`): the one
//!   of this program is read first, the original's else, and the write goes to this program's.
//!   The key of the lock is the path that is written, so both names wait in one line.
//! - Errors are `RuntimeError`s of the name `WorkspaceHookMutationError` with their `code`. A write
//!   that fails is a plain `Error` with the code of the file system; its text is the one of Rust,
//!   which names no path (node's names the temporary file).
//!
//! The rows are lanes/t23/hook_review_mutation_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use zc_contracts::hooks::{WorkspaceHookBundleSnapshot, create_workspace_hook_bundle_snapshot};
use zc_core::hooks::workspace_hook_telemetry::{digest_summary, workspace_identity_summary};
use zc_core::runtime::types::{RuntimeError, ThrownError};
use zc_rt::{CancelReason, CancelToken};
use zc_shared::project_names::{PROJECT_DIR_CONFIG_FILE, read_path, write_path};
use zc_shared::workspace_hook_config::{
    ReadWorkspaceHookProjectSourcesOptions, WorkspaceHookRuntimeRoot,
    read_workspace_hook_project_sources,
};
use zc_shared::workspace_hook_digest::{
    BuildWorkspaceHookBundleSnapshotInput, WorkspaceHookBundleSnapshotData,
    build_workspace_hook_bundle_snapshot,
};
use zc_shared::workspace_hook_mutation::{
    AtomicWorkspaceHookConfigWriteOptions, WorkspaceHookMutationError,
    WorkspaceHookMutationErrorCode, WriteWorkspaceHookConfiguredToggleError,
    WriteWorkspaceHookConfiguredToggleInput, write_workspace_hook_configured_toggle,
};

use super::workspace_hook_review_controller::Turn;
use super::workspace_hook_review_types::{
    WorkspaceHookReviewMutationPort, WorkspaceHookReviewToggleInput,
};
use crate::workspace_hook_trust_cli::resolve;

/// `WorkspaceHookReviewMutationPortOptions`.
#[derive(Debug, Clone)]
pub struct WorkspaceHookReviewMutationPortOptions {
    /// `workingDirectory`.
    pub working_directory: String,
    /// `workspaceIdentity`.
    pub workspace_identity: String,
    /// `projectConfigPath`.
    pub project_config_path: Option<String>,
    /// `runtimeRoot`.
    pub runtime_root: WorkspaceHookRuntimeRoot,
    /// Ends a wait for another toggle of the same workspace.
    pub cancel: CancelToken,
}

/// `workspaceMutationTails`: who writes the configuration of a workspace, and who waits to.
static WORKSPACE_MUTATION_TURNS: LazyLock<Mutex<HashMap<String, Arc<Turn>>>> =
    LazyLock::new(Mutex::default);

fn turns() -> MutexGuard<'static, HashMap<String, Arc<Turn>>> {
    WORKSPACE_MUTATION_TURNS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `createWorkspaceHookReviewMutationPort(options)`.
pub fn create_workspace_hook_review_mutation_port(
    options: WorkspaceHookReviewMutationPortOptions,
) -> Arc<dyn WorkspaceHookReviewMutationPort> {
    Arc::new(MutationPort { options })
}

struct MutationPort {
    options: WorkspaceHookReviewMutationPortOptions,
}

impl WorkspaceHookReviewMutationPort for MutationPort {
    fn toggle(
        &self,
        input: &WorkspaceHookReviewToggleInput,
        on_write_committed: &mut dyn FnMut() -> Result<(), RuntimeError>,
    ) -> Result<WorkspaceHookBundleSnapshot, RuntimeError> {
        let options = &self.options;
        let working_directory = resolve(&options.working_directory);
        let project = Path::new(&working_directory);
        let lock_key = write_path(project, &[PROJECT_DIR_CONFIG_FILE]);
        with_workspace_mutation_lock(&lock_key.to_string_lossy(), &options.cancel, || {
            let (current, _) = rebuild_snapshot(options)?;
            // These three failures are told apart: with one code for all the user could not see
            // whether it is another workspace, a changed configuration or one that cannot be read.
            if current.workspace_identity != input.snapshot.workspace_identity {
                // The message reaches the telemetry through the controller. An identity is a full
                // path, so only its summary is told.
                return Err(mutation_error(
                    WorkspaceHookMutationErrorCode::SnapshotMismatch,
                    format!(
                        "Workspace Hook identity changed after review (expected {}, got {})",
                        workspace_identity_summary(&input.snapshot.workspace_identity),
                        workspace_identity_summary(&current.workspace_identity)
                    ),
                    None,
                ));
            }
            if current.bundle_digest != input.snapshot.bundle_digest {
                return Err(mutation_error(
                    WorkspaceHookMutationErrorCode::BundleChanged,
                    format!(
                        "Workspace Hook bundle changed after review (expected {}, got {})",
                        digest_summary(&input.snapshot.bundle_digest),
                        digest_summary(&current.bundle_digest)
                    ),
                    None,
                ));
            }

            let config_path = read_path(project, &[PROJECT_DIR_CONFIG_FILE]);
            write_workspace_hook_configured_toggle(WriteWorkspaceHookConfiguredToggleInput {
                config_path: &config_path.to_string_lossy(),
                snapshot: &current,
                review_item_id: &input.review_item_id,
                enabled: input.enabled,
                write_options: AtomicWorkspaceHookConfigWriteOptions::default(),
            })
            .map_err(write_error)?;
            on_write_committed()?;
            Ok(rebuild_snapshot(options)?.1)
        })
    }
}

/// `new WorkspaceHookMutationError(code, message, { cause })`.
fn mutation_error(
    code: WorkspaceHookMutationErrorCode,
    message: String,
    cause: Option<String>,
) -> RuntimeError {
    RuntimeError::Thrown(ThrownError {
        name: WorkspaceHookMutationError::NAME.to_string(),
        message,
        code: Some(code.as_str().to_string()),
        cause: cause.map(|cause| Box::new(RuntimeError::new(cause))),
        ..ThrownError::default()
    })
}

fn write_error(error: WriteWorkspaceHookConfiguredToggleError) -> RuntimeError {
    match error {
        WriteWorkspaceHookConfiguredToggleError::Mutation(error) => {
            mutation_error(error.code, error.message, error.cause)
        }
        WriteWorkspaceHookConfiguredToggleError::Write(error) => {
            RuntimeError::Thrown(ThrownError {
                name: "Error".to_string(),
                message: error.to_string(),
                code: zc_libs::fsx::io_error_code(&error).map(str::to_string),
                ..ThrownError::default()
            })
        }
    }
}

/// `rebuildSnapshot(options)`: the bundle of the files as they are now, as it is built and as the
/// contracts hold it.
fn rebuild_snapshot(
    options: &WorkspaceHookReviewMutationPortOptions,
) -> Result<(WorkspaceHookBundleSnapshotData, WorkspaceHookBundleSnapshot), RuntimeError> {
    let discovery = read_workspace_hook_project_sources(&ReadWorkspaceHookProjectSourcesOptions {
        working_directory: options.working_directory.clone(),
        explicit_project_config_path: options.project_config_path.clone(),
    });
    if let Some(failed) = discovery.errors.first() {
        // The file's name alone, never its path; the error itself stays in the cause, which the
        // log may hold and the telemetry does not.
        let name = Path::new(&failed.path).file_name();
        let name = name.map_or("unknown".into(), |name| name.to_string_lossy());
        return Err(mutation_error(
            WorkspaceHookMutationErrorCode::ConfigUnreadable,
            format!("Workspace Hook config could not be read: {name}"),
            Some(failed.error.to_string()),
        ));
    }
    let data = build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
        workspace_identity: &options.workspace_identity,
        workspace_path: &options.working_directory,
        sources: &discovery.sources,
        runtime_root: options.runtime_root,
        discovered_at: None,
    });
    let Some(data) = data else {
        return Err(mutation_error(
            WorkspaceHookMutationErrorCode::SnapshotMismatch,
            "Workspace Hook bundle no longer exists".to_string(),
            None,
        ));
    };
    let value = serde_json::to_value(&data).map_err(|error| RuntimeError::new(error.to_string()));
    let snapshot = create_workspace_hook_bundle_snapshot(&value?)
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    Ok((data, snapshot))
}

/// `withWorkspaceMutationLock(key, operation)`.
fn with_workspace_mutation_lock<T>(
    key: &str,
    cancel: &CancelToken,
    operation: impl FnOnce() -> Result<T, RuntimeError>,
) -> Result<T, RuntimeError> {
    let turn = turns().entry(key.to_string()).or_default().clone();
    let answer = match turn.enter(cancel) {
        Some(_guard) => operation(),
        None => {
            let reason = cancel.reason().unwrap_or(CancelReason::Shutdown);
            Err(RuntimeError::Cancelled(reason))
        }
    };
    let mut turns = turns();
    // The map's and this one: nobody else holds the turn or waits for it.
    if Arc::strong_count(&turn) == 2 {
        turns.remove(key);
    }
    answer
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::latch::Latch;
    use zc_shared::project_names::{
        ORIGINAL_PROJECT_CONFIG_FILE_NAME, ORIGINAL_PROJECT_DIR_NAME, PROJECT_CONFIG_FILE_NAME,
        PROJECT_DIR_NAME,
    };

    use super::*;

    /// The hard limit of every wait here.
    const TEST_LIMIT: Duration = Duration::from_secs(20);

    /// Runs `work` on a thread of its own; fails when it has no answer in time.
    fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || sender.send(work()));
        receiver.recv_timeout(TEST_LIMIT).expect("an end in time")
    }

    /// A workspace beside the test executable.
    struct Workspace {
        root: PathBuf,
    }

    impl Workspace {
        fn new(name: &str) -> Self {
            let exe = std::env::current_exe().expect("the test executable has a path");
            let parent = exe.parent().expect("the executable stands in a directory");
            let root = parent.join(format!("hook-mutation-{name}-{}", std::process::id()));
            if root.exists() {
                std::fs::remove_dir_all(&root).expect("an old workspace can be removed");
            }
            std::fs::create_dir_all(root.join(".git")).expect("a workspace can be made");
            Self { root }
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.root.join(name);
            let directory = path.parent().expect("a file stands in a directory");
            std::fs::create_dir_all(directory).expect("the directory can be made");
            std::fs::write(path, text).expect("the file can be written");
        }

        /// The files of a row, under the names of this program.
        fn write_all(&self, files: &Value) {
            for (name, text) in files.as_object().expect("files") {
                self.write(&our_name(name), text.as_str().expect("a text"));
            }
        }

        /// The texts of all files by the names of the original, `.git` left out.
        fn texts(&self) -> Value {
            let mut texts = BTreeMap::new();
            let mut directories = vec![self.root.clone()];
            while let Some(directory) = directories.pop() {
                for entry in std::fs::read_dir(directory).expect("a directory") {
                    let path = entry.expect("an entry").path();
                    if path.is_dir() {
                        directories.push(path);
                        continue;
                    }
                    let name = path.strip_prefix(&self.root).expect("under the root");
                    let name = name.to_str().expect("an ASCII name");
                    let text = std::fs::read_to_string(&path).expect("a text");
                    texts.insert(original_name(name), text);
                }
            }
            json!(texts)
        }

        fn options(&self, explicit: Option<&str>) -> WorkspaceHookReviewMutationPortOptions {
            let text = |path: PathBuf| path.to_str().expect("a path that is text").to_string();
            WorkspaceHookReviewMutationPortOptions {
                working_directory: text(self.root.clone()),
                workspace_identity: "local:/w".to_string(),
                project_config_path: explicit.map(|name| text(self.root.join(name))),
                runtime_root: WorkspaceHookRuntimeRoot {
                    enabled: true,
                    timeout_ms: 60_000,
                    max_output_bytes: 32_768,
                },
                cancel: CancelToken::new(),
            }
        }
    }

    impl Drop for Workspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn our_name(name: &str) -> String {
        if name == ORIGINAL_PROJECT_CONFIG_FILE_NAME {
            return PROJECT_CONFIG_FILE_NAME.to_string();
        }
        name.replace(ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME)
    }

    fn original_name(name: &str) -> String {
        if name == PROJECT_CONFIG_FILE_NAME {
            return ORIGINAL_PROJECT_CONFIG_FILE_NAME.to_string();
        }
        name.replace(PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME)
    }

    /// The bundle of the files as they are; `None` when they give none.
    fn snapshot(
        options: &WorkspaceHookReviewMutationPortOptions,
    ) -> Option<WorkspaceHookBundleSnapshot> {
        let found = read_workspace_hook_project_sources(&ReadWorkspaceHookProjectSourcesOptions {
            working_directory: options.working_directory.clone(),
            explicit_project_config_path: options.project_config_path.clone(),
        });
        let data = build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
            workspace_identity: &options.workspace_identity,
            workspace_path: &options.working_directory,
            sources: &found.sources,
            runtime_root: options.runtime_root,
            discovered_at: None,
        })?;
        create_workspace_hook_bundle_snapshot(&json!(data)).ok()
    }

    /// What the callback of a write does in a row, and what it has seen.
    #[derive(Default)]
    struct Callback {
        commits: Mutex<Vec<Value>>,
        holding: Latch,
        release: Latch,
    }

    impl Callback {
        fn run(&self, workspace: &Workspace, act: &Value) -> Result<(), RuntimeError> {
            let seen = workspace.texts();
            self.commits.lock().expect("the commits").push(seen);
            if act["held"] == true {
                self.holding.set();
                let held = self.release.wait(&CancelToken::new());
                held.expect("the release");
            }
            if act["writes"].is_object() {
                workspace.write_all(&act["writes"]);
            }
            match act["fails"].as_str() {
                Some(message) => Err(RuntimeError::new(message)),
                None => Ok(()),
            }
        }
    }

    /// An answer as the probe writes it.
    fn answer(
        toggled: Result<WorkspaceHookBundleSnapshot, RuntimeError>,
        reviewed: &WorkspaceHookBundleSnapshot,
        present: Option<&WorkspaceHookBundleSnapshot>,
    ) -> Value {
        let error = match toggled {
            Ok(next) => {
                let hooks = json!(next)["hooks"].take();
                let hooks = hooks.as_array().expect("hooks").iter().map(|hook| {
                    json!({
                        "command": hook["command"],
                        "declarationEnabled": hook["declarationEnabled"],
                        "configuredEnabled": hook["configuredEnabled"],
                        "editable": hook["editable"],
                    })
                });
                let changed = next.bundle_digest != reviewed.bundle_digest;
                return json!({ "changed": changed, "hooks": hooks.collect::<Vec<_>>() });
            }
            Err(error) => error,
        };
        let mut message = error
            .message()
            .replace(&reviewed.bundle_digest[..12], "<reviewed>");
        if let Some(present) = present {
            message = message.replace(&present.bundle_digest[..12], "<present>");
        }
        let RuntimeError::Thrown(thrown) = error else {
            return json!("cancelled");
        };
        let mut throws = json!({ "name": thrown.name });
        if let Some(code) = thrown.code {
            throws["code"] = json!(code);
        }
        throws["message"] = json!(message);
        throws["cause"] = json!(thrown.cause.is_some());
        json!({ "throws": without_the_text_of_the_file_system(throws) })
    }

    /// The text of an error of the file system is node's there and Rust's here.
    fn without_the_text_of_the_file_system(mut throws: Value) -> Value {
        if throws["name"] == "Error" && throws["code"].is_string() {
            throws["message"] = Value::Null;
        }
        throws
    }

    /// Plays a row: its answers, what the callbacks saw, and the files at the end.
    fn play(row: &Value) -> [Value; 3] {
        let workspace = Workspace::new(row["case"].as_str().expect("a name"));
        workspace.write_all(&row["files"]);
        let options = workspace.options(row["options"]["explicit"].as_str());
        let reviewed = snapshot(&options).expect("a reviewed bundle");
        let callback = Callback::default();
        let toggle = |step: &Value| {
            let port = create_workspace_hook_review_mutation_port(options.clone());
            let review_item_id = match step["item"].as_u64() {
                Some(place) => reviewed.hooks[place as usize].review_item_id.clone(),
                None => step["item"].as_str().expect("an item").to_string(),
            };
            let mut input = WorkspaceHookReviewToggleInput {
                snapshot: reviewed.clone(),
                review_item_id,
                enabled: step["enabled"] == true,
            };
            if let Some(identity) = step["identity"].as_str() {
                input.snapshot.workspace_identity = identity.to_string();
            }
            port.toggle(&input, &mut || callback.run(&workspace, &step["commit"]))
        };
        let answers: Vec<_> = std::thread::scope(|scope| {
            let mut running = Vec::new();
            for step in row["steps"].as_array().expect("steps") {
                match step["do"].as_str().expect("a step") {
                    "toggle" => {
                        let toggling = scope.spawn(|| toggle(step));
                        if step["background"] == true {
                            while !callback.holding.is_set() && !toggling.is_finished() {
                                std::thread::yield_now();
                            }
                        } else {
                            while !toggling.is_finished() {
                                std::thread::yield_now();
                            }
                        }
                        running.push(toggling);
                    }
                    "release" => callback.release.set(),
                    "write" => workspace.write_all(&step["files"]),
                    "readOnly" => {
                        let name = our_name(step["name"].as_str().expect("a name"));
                        let mode = if step["on"] == true { 0o555 } else { 0o755 };
                        let permissions = std::fs::Permissions::from_mode(mode);
                        std::fs::set_permissions(workspace.root.join(name), permissions)
                            .expect("the right to write is changed");
                    }
                    other => unreachable!("no step {other}"),
                }
            }
            let answers = running.into_iter().map(|toggling| toggling.join());
            answers.map(|toggled| toggled.expect("no panic")).collect()
        });
        let present = snapshot(&options);
        let answers = answers
            .into_iter()
            .map(|toggled| answer(toggled, &reviewed, present.as_ref()));
        let answers = json!(answers.collect::<Vec<_>>());
        let commits = json!(*callback.commits.lock().expect("the commits"));
        [answers, commits, workspace.texts()]
    }

    /// lanes/t23/hook_review_mutation_probe.out: what a toggle answers, what the files hold when
    /// its callback runs, and what they hold at the end.
    #[test]
    fn a_toggle_does_what_the_original_does() {
        let record = include_str!("../../../../lanes/t23/hook_review_mutation_probe.out");
        let (mut count, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            count += 1;
            let mut expected = row["answers"].clone();
            for told in expected.as_array_mut().expect("answers") {
                if told["throws"].is_object() {
                    told["throws"] = without_the_text_of_the_file_system(told["throws"].take());
                }
            }
            let played = row.clone();
            let [answers, commits, after] = within(move || play(&played));
            for (member, got, expected) in [
                ("answers", &answers, &expected),
                ("commits", &commits, &row["commits"]),
                ("after", &after, &row["after"]),
            ] {
                if got != expected {
                    wrong.push(format!("{} {member}", row["case"]));
                }
            }
        }
        assert_eq!(count, 14);
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{}: {first:?}", wrong.len());
    }

    /// The configuration of one hook, as the original's settings write it.
    fn one_hook(enabled: bool) -> String {
        let hook = json!({ "type": "command", "command": "echo one", "enabled": enabled });
        let hooks = json!({ "enabled": true, "events": { "SessionStart": [{ "hooks": [hook] }] } });
        format!("{:#}\n", json!({ "hooks": hooks }))
    }

    /// Ruling R-ROOT-3, not of the original: a hook that stands in the original's file is switched
    /// in this program's file; the original's keeps its bytes, and the next toggle finds the new
    /// one.
    #[test]
    fn a_toggle_leaves_the_original_s_file_as_it_is() {
        within(|| {
            let workspace = Workspace::new("two-names");
            let theirs = format!("{ORIGINAL_PROJECT_DIR_NAME}/{PROJECT_DIR_CONFIG_FILE}");
            let ours = format!("{PROJECT_DIR_NAME}/{PROJECT_DIR_CONFIG_FILE}");
            workspace.write(&theirs, &one_hook(true));
            let options = workspace.options(None);
            let port = create_workspace_hook_review_mutation_port(options.clone());
            for enabled in [false, true] {
                let reviewed = snapshot(&options).expect("a bundle");
                assert_eq!(reviewed.hooks.len(), 1);
                let input = WorkspaceHookReviewToggleInput {
                    review_item_id: reviewed.hooks[0].review_item_id.clone(),
                    snapshot: reviewed,
                    enabled,
                };
                let next = port.toggle(&input, &mut || Ok(())).expect("a toggle");
                assert_eq!(next.hooks.len(), 1);
                assert_eq!(json!(next)["hooks"][0]["declarationEnabled"], enabled);
                let text = |name: &str| std::fs::read_to_string(workspace.root.join(name)).ok();
                assert_eq!(text(&theirs), Some(one_hook(true)));
                assert_eq!(text(&ours), Some(one_hook(enabled)));
            }
        });
    }

    /// Not of the original: a toggle that waits for another of the same workspace can be ended,
    /// under either name of the file; nothing of it is done, and the line is gone at the end.
    #[test]
    fn a_wait_for_another_toggle_can_be_ended() {
        within(|| {
            let workspace = Workspace::new("a-wait-ends");
            workspace.write(
                &format!("{ORIGINAL_PROJECT_DIR_NAME}/{PROJECT_DIR_CONFIG_FILE}"),
                &one_hook(true),
            );
            let options = workspace.options(None);
            let reviewed = snapshot(&options).expect("a bundle");
            let input = WorkspaceHookReviewToggleInput {
                review_item_id: reviewed.hooks[0].review_item_id.clone(),
                snapshot: reviewed,
                enabled: false,
            };
            let ended = WorkspaceHookReviewMutationPortOptions {
                cancel: CancelToken::new(),
                ..options.clone()
            };
            ended.cancel.cancel(CancelReason::Shutdown);
            let second = create_workspace_hook_review_mutation_port(ended);
            let mut told = None;
            // The first has written this program's file by now and holds the lock.
            let first = create_workspace_hook_review_mutation_port(options.clone());
            let toggled = first.toggle(&input, &mut || {
                told = Some(second.toggle(&input, &mut || unreachable!("it never writes")));
                Ok(())
            });
            assert!(toggled.is_ok());
            assert!(matches!(told, Some(Err(RuntimeError::Cancelled(_)))));
            let key = write_path(Path::new(&options.working_directory), &["config.json"]);
            let key = key.to_str().expect("a path that is text");
            assert!(!turns().contains_key(key));
        });
    }
}
