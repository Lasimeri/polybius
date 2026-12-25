//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-trust.ts` (232 lines): the
//! security of the workspace's hooks for one session, put together of the trust store, the
//! coordinator, the admission and the review controller.
//!
//! Differences:
//! - Every method blocks and takes a cancel token. `clock` and `cancel` (the life of the app, which
//!   ends a toggle's wait for another one) are inputs; [`WorkspaceHookRuntimeSecurity::dispose`]
//!   ends the threads of the controller, as does dropping the value.
//! - `ready` is a thread that loads the store at once, and a latch for its end. A reload waits for
//!   that latch and then for its turn, so that no older load takes the place of a newer one. The
//!   original has no code for this: the store itself runs its calls one after the other.
//! - RECORDED DEVIATION: `emit_admission_event` runs on the thread that changed the admission,
//!   which waits for its end; the original starts it and goes on (READ, NOT PROBED: line 125). That
//!   keeps its order with the events of the controller, and the controller still sees a command
//!   that comes from inside such an emit. No lock of the runtime is held there.
//! - The store lies under this program's data root, or in the storage directory of the user's
//!   configuration.
//!
//! The rows are lanes/t23/hook_review_trust_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use std::sync::{Arc, OnceLock};

use serde_json::{Map, json};
use zc_adapters::storage::session_store::errors::StorageError;
use zc_adapters::storage::workspace_hook_trust_store::{
    FileWorkspaceHookTrustStore, FileWorkspaceHookTrustStoreOptions,
    WorkspaceHookTrustStoreLoadResult, WorkspaceHookTrustStorePathOptions,
    WorkspaceHookTrustStoreRevokeOptions, create_default_file_workspace_hook_trust_store,
};
use zc_contracts::errors::index::ContractsError;
use zc_contracts::events::session_events::WorkspaceHookAdmissionUpdatedPayload;
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookBundleSnapshot, WorkspaceHookReasonCode,
};
use zc_contracts::hooks::workspace_hook_trust_store::{
    WorkspaceHookPolicy, WorkspaceHookTrustRecord,
};
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};
use zc_core::hooks::workspace_hook_policy::{
    InMemoryWorkspaceHookPolicyProvider, WorkspaceHookPolicyProvider,
};
use zc_core::hooks::workspace_hook_review_flow::WorkspaceHookReviewTarget;
use zc_core::hooks::workspace_hook_runtime_admission::{
    WorkspaceHookActivationSource, WorkspaceHookAdmissionState,
    WorkspaceHookAdmissionStateCallback, WorkspaceHookRuntimeAdmissionOptions,
    WorkspaceHookRuntimeAdmissionPort, create_workspace_hook_runtime_admission,
};
use zc_core::hooks::workspace_hook_telemetry::{
    WorkspaceHookTelemetryEvent, WorkspaceHookTelemetryFields, emit_workspace_hook_telemetry,
};
use zc_core::hooks::workspace_hook_trust_coordinator::{
    WorkspaceHookTrustCoordinator, WorkspaceHookTrustCoordinatorOptions,
};
use zc_core::hooks::workspace_hook_trust_types::{
    WorkspaceHookTrustStoreState, WorkspaceHookTrustStoreStatus,
};
use zc_core::runtime::types::RuntimeError;
use zc_rt::{CancelToken, Clock, Latch, registry};
use zc_shared::workspace_hook_config::WorkspaceHookRuntimeRoot;
use zc_shared::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewDecision, WorkspaceHookTrustRevokeTarget,
};

use super::types::WorkspaceHookReviewHostContext;
use super::workspace_hook_review_controller::{
    Turn, WorkspaceHookReviewController, WorkspaceHookReviewToggleResult,
};
use super::workspace_hook_review_mutation::{
    WorkspaceHookReviewMutationPortOptions, create_workspace_hook_review_mutation_port,
};
use super::workspace_hook_review_types::{
    WorkspaceHookReviewCommandResult, WorkspaceHookReviewControllerOptions,
    WorkspaceHookReviewHostPort, WorkspaceHookReviewLifecycleEvent,
    WorkspaceHookTrustStoreMutationPort,
};

const MODULE: &str = "bootstrap.workspace_hook_trust";

/// `emitAdmissionEvent`: appends the session event `WorkspaceHookAdmissionUpdated`.
pub type EmitWorkspaceHookAdmissionEvent =
    Arc<dyn Fn(WorkspaceHookAdmissionUpdatedPayload) -> Result<(), RuntimeError> + Send + Sync>;

/// `emitReviewEvent`: appends a session event of a review.
pub type EmitWorkspaceHookReviewEvent =
    Arc<dyn Fn(WorkspaceHookReviewLifecycleEvent) -> Result<(), RuntimeError> + Send + Sync>;

/// The input of [`create_workspace_hook_runtime_security`].
#[derive(Clone)]
pub struct WorkspaceHookRuntimeSecurityInput {
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `emitAdmissionEvent`.
    pub emit_admission_event: Option<EmitWorkspaceHookAdmissionEvent>,
    /// `emitReviewEvent`.
    pub emit_review_event: Option<EmitWorkspaceHookReviewEvent>,
    /// `logger`.
    pub logger: Arc<dyn Logger>,
    /// `projectConfigPath`.
    pub project_config_path: Option<String>,
    /// `policy`: that of the provider which is made when none is given.
    pub policy: Option<WorkspaceHookPolicy>,
    /// `policyProvider`.
    pub policy_provider: Option<Arc<dyn WorkspaceHookPolicyProvider>>,
    /// `reviewHost`.
    pub review_host: Option<WorkspaceHookReviewHostContext>,
    /// `workspaceHookTrustEnabled`.
    pub workspace_hook_trust_enabled: Option<bool>,
    /// `runtimeRoot`.
    pub runtime_root: WorkspaceHookRuntimeRoot,
    /// `sessionId`.
    pub session_id: String,
    /// `snapshot`.
    pub snapshot: Option<WorkspaceHookBundleSnapshot>,
    /// `userConfigPath`.
    pub user_config_path: String,
    /// `workingDirectory`.
    pub working_directory: String,
    /// `homeDir`: a test's own home. The program gives none: the store lies in the real one.
    pub home_dir: Option<String>,
    /// The clock of the reviews' time limits and of the store.
    pub clock: Arc<dyn Clock>,
    /// The life of the app.
    pub cancel: CancelToken,
}

/// `WorkspaceHookRuntimeSecurity`.
pub struct WorkspaceHookRuntimeSecurity {
    /// `admission`.
    pub admission: Arc<dyn WorkspaceHookRuntimeAdmissionPort>,
    /// `snapshot`.
    pub snapshot: WorkspaceHookBundleSnapshot,
    /// Present when `workspaceHookTrustEnabled` is true.
    trust: Option<Arc<TrustLoader>>,
    controller: Option<WorkspaceHookReviewController>,
}

impl WorkspaceHookRuntimeSecurity {
    /// `reloadTrust()`: the trust store is a file, the coordinator's records are the copy of one
    /// session, loaded once when the session is made. A trust given in the settings without a task
    /// writes the file and returns; a session that runs would go on refusing the hook, and its
    /// banner would keep the old count. So a grant from there must call this: it loads the file
    /// again and reports the state of the admission again, as a review's answer does.
    pub fn reload_trust(&self, cancel: &CancelToken) -> Result<(), RuntimeError> {
        let Some(trust) = &self.trust else {
            return Ok(());
        };
        trust.first_load.wait(cancel)?;
        trust.load(cancel)?;
        // The new records have raised the revision and emptied the evaluation. A second activation
        // only evaluates again and reports the state, a count of 0 too: that clears the banner.
        self.admission
            .activate(WorkspaceHookActivationSource::Resume, Some(cancel))
            .map_err(RuntimeError::Cancelled)
    }

    /// `requestReview(target)`, the soft gate: opens a review on demand; does nothing when no hook
    /// waits for trust.
    pub fn request_review(
        &self,
        workspace_identity: &str,
        bundle_digest: &str,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        match &self.controller {
            Some(controller) => {
                controller.request_review(workspace_identity, bundle_digest, cancel)
            }
            None => Ok(self.unavailable()),
        }
    }

    /// `respond(target, decision)`.
    pub fn respond(
        &self,
        target: &WorkspaceHookReviewTarget,
        decision: &WorkspaceHookReviewDecision,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        match &self.controller {
            Some(controller) => controller.respond(target, decision, cancel),
            None => Ok(self.unavailable()),
        }
    }

    /// `toggle(target, reviewItemId, enabled)`.
    pub fn toggle(
        &self,
        target: &WorkspaceHookReviewTarget,
        review_item_id: &str,
        enabled: bool,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewToggleResult, RuntimeError> {
        match &self.controller {
            Some(controller) => controller.toggle(target, review_item_id, enabled, cancel),
            None => Ok(self.unavailable().into()),
        }
    }

    /// `revoke(target, reviewItemIds)`.
    pub fn revoke(
        &self,
        target: &WorkspaceHookReviewTarget,
        review_item_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        match &self.controller {
            Some(controller) => controller.revoke(target, review_item_ids, cancel),
            None => Ok(self.unavailable()),
        }
    }

    /// `revokeCurrent(target)`.
    pub fn revoke_current(
        &self,
        target: &WorkspaceHookTrustRevokeTarget,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        match &self.controller {
            Some(controller) => controller.revoke_current(target, cancel),
            None => Ok(self.unavailable()),
        }
    }

    /// Ends the threads that watch reviews. The original has nothing of the kind.
    pub fn dispose(&self) {
        if let Some(controller) = &self.controller {
            controller.dispose();
        }
    }

    fn unavailable(&self) -> WorkspaceHookReviewCommandResult {
        let reason_code = if self.trust.is_some() {
            WorkspaceHookReasonCode::RequireTrustCapableHost
        } else {
            WorkspaceHookReasonCode::FeatureDisabled
        };
        WorkspaceHookReviewCommandResult::Refused { reason_code }
    }
}

/// `createWorkspaceHookRuntimeSecurity(input)`: `None` without a snapshot. The only error is a
/// policy that the schema refuses.
pub fn create_workspace_hook_runtime_security(
    input: WorkspaceHookRuntimeSecurityInput,
) -> Result<Option<WorkspaceHookRuntimeSecurity>, RuntimeError> {
    let Some(snapshot) = input.snapshot else {
        return Ok(None);
    };
    let policy_provider = match input.policy_provider {
        Some(provider) => provider,
        None => Arc::new(InMemoryWorkspaceHookPolicyProvider::new(input.policy).map_err(thrown)?),
    };
    let coordinator = WorkspaceHookTrustCoordinator::new(WorkspaceHookTrustCoordinatorOptions {
        coordinator_epoch: zc_shared::uuid::create_uuid(),
        policy_provider: Some(policy_provider),
    });
    let coordinator = Arc::new(coordinator.map_err(thrown)?);
    // With the feature off the old hard block stays, and an existing store must not be read. Its
    // file is kept: when the switch is on again the user's choices are still there.
    let trust = (input.workspace_hook_trust_enabled == Some(true)).then(|| {
        TrustLoader::start(TrustLoader {
            coordinator: coordinator.clone(),
            logger: input.logger.clone(),
            path_options: WorkspaceHookTrustStorePathOptions {
                home_dir: input.home_dir.filter(|home| !home.is_empty()),
                user_config_path: Some(input.user_config_path),
            },
            clock: input.clock.clone(),
            store: OnceLock::new(),
            first_load: Arc::default(),
            turn: Turn::default(),
        })
    });
    let on_admission_state_changed = input
        .emit_admission_event
        .map(|emit| admission_state_callback(emit, input.logger.clone()));
    let first_load = trust.as_ref().map(|trust| trust.first_load.clone());
    let admission: Arc<dyn WorkspaceHookRuntimeAdmissionPort> = Arc::new(
        create_workspace_hook_runtime_admission(WorkspaceHookRuntimeAdmissionOptions {
            coordinator: coordinator.clone(),
            enabled: Some(trust.is_some()),
            logger: Some(input.logger.clone()),
            ready: Arc::new(move |cancel| match &first_load {
                Some(first_load) => first_load.wait(cancel).map_err(|error| error.to_string()),
                None => Ok(()),
            }),
            on_admission_state_changed,
            snapshot: snapshot.clone(),
        }),
    );
    let controller = match (&trust, input.review_host, input.emit_review_event) {
        (Some(trust), Some(context), Some(emit)) => {
            let mutation = create_workspace_hook_review_mutation_port(
                WorkspaceHookReviewMutationPortOptions {
                    working_directory: input.working_directory,
                    workspace_identity: snapshot.workspace_identity.clone(),
                    project_config_path: input.project_config_path,
                    runtime_root: input.runtime_root,
                    cancel: input.cancel,
                },
            );
            let trust = trust.clone();
            let options = WorkspaceHookReviewControllerOptions {
                admission: admission.clone(),
                clock: input.clock,
                app_version: input.app_version,
                coordinator,
                host: Arc::new(ReviewHost { context, emit }),
                logger: Some(input.logger),
                mutation,
                session_id: input.session_id,
                store: Arc::new(move |cancel| {
                    trust.first_load.wait(cancel)?;
                    let store: Arc<dyn WorkspaceHookTrustStoreMutationPort> =
                        trust.store().map_err(storage_error)?;
                    Ok(store)
                }),
                now: None,
                create_id: None,
            };
            Some(WorkspaceHookReviewController::new(options))
        }
        _ => None,
    };
    Ok(Some(WorkspaceHookRuntimeSecurity {
        admission,
        snapshot,
        trust,
        controller,
    }))
}

/// `onAdmissionStateChanged`, the soft gate: called after an activation has evaluated and after a
/// snapshot was replaced. A failure of the emit is a warning and nothing else.
fn admission_state_callback(
    emit: EmitWorkspaceHookAdmissionEvent,
    logger: Arc<dyn Logger>,
) -> WorkspaceHookAdmissionStateCallback {
    Arc::new(move |state: &WorkspaceHookAdmissionState| {
        let payload = WorkspaceHookAdmissionUpdatedPayload {
            pending_count: state.pending_count as i64,
            bundle_digest: state.bundle_digest.clone(),
            workspace_identity: state.workspace_identity.clone(),
        };
        if let Err(error) = emit(payload) {
            let context = LogContext {
                event: Some("workspace_hook.admission_event_emit_failed".to_string()),
                module: Some(MODULE.to_string()),
                extra: Map::from_iter([("errorType".to_string(), json!(error.name()))]),
                ..LogContext::default()
            };
            logger.warn(
                "Failed to emit WorkspaceHookAdmissionUpdated",
                Some(&context),
            );
        }
    })
}

/// `{ ...input.reviewHost, emit: input.emitReviewEvent }`.
struct ReviewHost {
    context: WorkspaceHookReviewHostContext,
    emit: EmitWorkspaceHookReviewEvent,
}

impl WorkspaceHookReviewHostPort for ReviewHost {
    fn task_id(&self) -> &str {
        &self.context.task_id
    }
    fn run_id(&self) -> &str {
        &self.context.run_id
    }
    fn workspace_label(&self) -> &str {
        &self.context.workspace_label
    }
    fn remote_session_id(&self) -> Option<&str> {
        self.context.remote_session_id.as_deref()
    }
    fn emit(&self, event: WorkspaceHookReviewLifecycleEvent) -> Result<(), RuntimeError> {
        (self.emit)(event)
    }
}

impl WorkspaceHookTrustStoreMutationPort for FileWorkspaceHookTrustStore {
    fn grant(
        &self,
        records: &[WorkspaceHookTrustRecord],
    ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
        let file = FileWorkspaceHookTrustStore::grant(self, records).map_err(storage_error)?;
        Ok(file.records)
    }
    fn revoke(
        &self,
        workspace_identity: &str,
        hook_declaration_digests: Option<&[String]>,
    ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
        let options = WorkspaceHookTrustStoreRevokeOptions {
            workspace_identity: workspace_identity.to_string(),
            hook_declaration_digests: hook_declaration_digests.map(<[String]>::to_vec),
        };
        let file = FileWorkspaceHookTrustStore::revoke(self, &options).map_err(storage_error)?;
        Ok(file.records)
    }
}

/// The trust store of a session and its way into the coordinator.
struct TrustLoader {
    coordinator: Arc<WorkspaceHookTrustCoordinator>,
    logger: Arc<dyn Logger>,
    path_options: WorkspaceHookTrustStorePathOptions,
    clock: Arc<dyn Clock>,
    /// The store, or why there is none: made once, a failure stays, as the original's promise.
    store: OnceLock<Result<Arc<FileWorkspaceHookTrustStore>, StorageError>>,
    /// `ready`: set when the first load is over, however it ended.
    first_load: Arc<Latch>,
    /// The loads go one after the other.
    turn: Turn,
}

/// Sets the latch of the first load however its thread ends.
struct SetAtEnd(Arc<Latch>);

impl Drop for SetAtEnd {
    fn drop(&mut self) {
        self.0.set();
    }
}

impl TrustLoader {
    /// Begins the first load on a thread of its own, whose end is that of the store's file lock at
    /// the latest.
    fn start(self) -> Arc<Self> {
        let loader = Arc::new(self);
        let (own, at_end) = (loader.clone(), SetAtEnd(loader.first_load.clone()));
        registry::spawn("workspace-hook-trust", move || {
            let _at_end = at_end;
            // Nobody can end this wait: no other load begins before the latch is set.
            let _ = own.load(&CancelToken::new());
        });
        loader
    }

    fn store(&self) -> Result<Arc<FileWorkspaceHookTrustStore>, StorageError> {
        let made = self.store.get_or_init(|| {
            let options = FileWorkspaceHookTrustStoreOptions {
                clock: Some(self.clock.clone()),
                ..FileWorkspaceHookTrustStoreOptions::default()
            };
            create_default_file_workspace_hook_trust_store(&self.path_options, options)
                .map(Arc::new)
        });
        made.clone()
    }

    /// `loadWorkspaceHookTrustStore(input)`: a load that fails leaves nothing trusted. The error is
    /// only that of `cancel`, before anything was read.
    fn load(&self, cancel: &CancelToken) -> Result<(), RuntimeError> {
        let Some(_turn) = self.turn.enter(cancel) else {
            cancel.check()?;
            return Err(RuntimeError::new(
                "The load of the trust store was given up",
            ));
        };
        if let Err(error) = self.load_records() {
            // Without records there is nothing that the coordinator could refuse.
            let _ = self.coordinator.replace_persistent_trust_records(
                &[],
                &WorkspaceHookTrustStoreState {
                    status: WorkspaceHookTrustStoreStatus::Corrupt,
                    recovered_corrupt_path: None,
                },
            );
            let reason_code = WorkspaceHookReasonCode::TrustStoreCorrupt;
            emit_workspace_hook_telemetry(
                Some(self.logger.as_ref()),
                WorkspaceHookTelemetryEvent::TrustStoreFailure,
                Some(&WorkspaceHookTelemetryFields {
                    reason_code: Some(reason_code),
                    ..WorkspaceHookTelemetryFields::default()
                }),
            );
            let context = LogContext {
                event: Some("workspace_hook.trust_store.bootstrap_failed".to_string()),
                module: Some(MODULE.to_string()),
                status: Some(LogStatus::Completed),
                extra: Map::from_iter([
                    ("errorType".to_string(), json!(error.name())),
                    ("reasonCode".to_string(), json!(reason_code)),
                ]),
                ..LogContext::default()
            };
            self.logger.warn(
                "Workspace Hook Trust store bootstrap failed closed",
                Some(&context),
            );
        }
        Ok(())
    }

    fn load_records(&self) -> Result<(), RuntimeError> {
        let loaded = self.store().and_then(|store| store.load());
        let (status, records, recovered_corrupt_path) = match loaded.map_err(storage_error)? {
            WorkspaceHookTrustStoreLoadResult::Missing { records } => {
                (WorkspaceHookTrustStoreStatus::Missing, records, None)
            }
            WorkspaceHookTrustStoreLoadResult::Ok { records } => {
                (WorkspaceHookTrustStoreStatus::Ok, records, None)
            }
            WorkspaceHookTrustStoreLoadResult::Corrupt {
                records,
                recovered_corrupt_path,
            } => (
                WorkspaceHookTrustStoreStatus::Corrupt,
                records,
                Some(recovered_corrupt_path),
            ),
        };
        let state = WorkspaceHookTrustStoreState {
            status,
            recovered_corrupt_path,
        };
        self.coordinator
            .replace_persistent_trust_records(&records, &state)
            .map_err(thrown)
    }
}

fn storage_error(error: StorageError) -> RuntimeError {
    match error {
        StorageError::Cancelled(reason) => RuntimeError::Cancelled(reason),
        error => RuntimeError::named(error.name(), error.message()),
    }
}

fn thrown(error: ContractsError) -> RuntimeError {
    let name = match &error {
        ContractsError::Schema(_) => "ZodError",
        ContractsError::Failed(_) => "Error",
    };
    RuntimeError::named(name, error.to_string())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    use serde_json::Value;
    use zc_adapters::storage::workspace_hook_trust_store::resolve_workspace_hook_trust_store_path;
    use zc_contracts::hooks::create_workspace_hook_bundle_snapshot;
    use zc_core::hooks::workspace_hook_runtime_admission::{
        WorkspaceHookDispatchDecision, WorkspaceHookDispatchInput,
    };
    use zc_rt::{CancelReason, SystemClock};
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};
    use zc_shared::workspace_hook_config::{
        ReadWorkspaceHookProjectSourcesOptions, read_workspace_hook_project_sources,
    };
    use zc_shared::workspace_hook_digest::{
        BuildWorkspaceHookBundleSnapshotInput, build_workspace_hook_bundle_snapshot,
    };
    use zc_shared::zcode_protocol_v4::workspace_hook_review::{
        WorkspaceHookReviewAction, WorkspaceHookReviewRequestPayload,
    };

    use super::*;
    use crate::app::workspace_hook_review_request::to_workspace_hook_review_target;

    /// The hard limit of every wait here.
    const TEST_LIMIT: Duration = Duration::from_secs(20);
    /// The one time of the rows' fixtures.
    const TIME: &str = "2026-08-06T00:00:00.000Z";
    const ROOT: WorkspaceHookRuntimeRoot = WorkspaceHookRuntimeRoot {
        enabled: true,
        timeout_ms: 60_000,
        max_output_bytes: 32_768,
    };

    /// Runs `work` on a thread of its own; fails when it has no answer in time.
    fn within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || sender.send(work()));
        receiver.recv_timeout(TEST_LIMIT).expect("an end in time")
    }

    fn rows() -> impl Iterator<Item = Value> {
        include_str!("../../../../lanes/t23/hook_review_trust_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row"))
    }

    fn row(name: &str) -> Value {
        rows().find(|row| row["case"] == name).expect("the row")
    }

    fn text(path: &Path) -> String {
        path.to_str().expect("a path that is text").to_string()
    }

    fn strings(list: &Value) -> Vec<String> {
        serde_json::from_value(list.clone()).expect("a list of texts")
    }

    /// The directory of a case beside the test executable.
    struct Place {
        root: PathBuf,
        store: PathBuf,
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    impl Place {
        /// Lays the files of a row out, the project's under the names of this program.
        fn new(row: &Value) -> Self {
            let name = row["case"].as_str().expect("a name");
            let exe = std::env::current_exe().expect("the test executable has a path");
            let parent = exe.parent().expect("the executable stands in a directory");
            let thread = std::thread::current().id();
            let root = parent.join(format!(
                "hook-trust-{name}-{}-{thread:?}",
                std::process::id()
            ));
            let mut place = Self {
                store: PathBuf::new(),
                root,
            };
            for directory in ["home", "work/.git", "user"] {
                std::fs::create_dir_all(place.root.join(directory)).expect("a directory");
            }
            let files = &row["files"];
            let config = files["userConfig"].as_str().unwrap_or("{}");
            let readable = config.starts_with("{\"");
            if readable {
                place.write(&place.user_config(), config);
            }
            let path =
                resolve_workspace_hook_trust_store_path(&WorkspaceHookTrustStorePathOptions {
                    home_dir: Some(text(&place.root.join("home"))),
                    user_config_path: Some(text(&place.user_config())),
                });
            place.store = PathBuf::from(path.expect("the path of the store"));
            if !readable {
                place.write(&place.user_config(), config);
            }
            if let Some(store) = files["store"].as_str() {
                place.write(&place.store, store);
            }
            if files["securityIsAFile"] == true {
                place.write(place.store.parent().expect("a directory"), "a file");
            }
            for (name, text) in files["project"].as_object().into_iter().flatten() {
                place.write(&place.project_file(name), text.as_str().expect("a text"));
            }
            place
        }

        fn write(&self, path: &Path, content: &str) {
            let directory = path.parent().expect("a file stands in a directory");
            std::fs::create_dir_all(directory).expect("the directory can be made");
            let content = content.replace("SCRATCH", &text(&self.root));
            std::fs::write(path, content).expect("the file can be written");
        }

        fn user_config(&self) -> PathBuf {
            self.root.join("user/config.json")
        }

        fn work(&self) -> PathBuf {
            self.root.join("work")
        }

        fn project_file(&self, name: &str) -> PathBuf {
            self.work()
                .join(name.replace(ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME))
        }

        fn snapshot_of_the_files(&self, explicit: Option<String>) -> WorkspaceHookBundleSnapshot {
            let working_directory = text(&self.work());
            let found =
                read_workspace_hook_project_sources(&ReadWorkspaceHookProjectSourcesOptions {
                    working_directory: working_directory.clone(),
                    explicit_project_config_path: explicit,
                });
            let data =
                build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
                    workspace_identity: "local:/w",
                    workspace_path: &working_directory,
                    sources: &found.sources,
                    runtime_root: ROOT,
                    discovered_at: None,
                });
            let value = serde_json::to_value(data.expect("a bundle")).expect("JSON");
            create_workspace_hook_bundle_snapshot(&value).expect("a snapshot")
        }

        /// A value with the masks of the record: `real` hides the digests too.
        fn masked(&self, value: Value, key: &str, real: bool) -> Value {
            match value {
                Value::Array(list) => {
                    let list = list.into_iter();
                    list.map(|item| self.masked(item, "", real)).collect()
                }
                Value::Object(members) => {
                    let members = members.into_iter().map(|(key, item)| {
                        let item = self.masked(item, &key, real);
                        (key, item)
                    });
                    Value::Object(members.collect())
                }
                value if key.ends_with("At") && value != TIME => json!("<time>"),
                Value::String(content) => {
                    let content = content.replace(&text(&self.root), "SCRATCH");
                    let content = content.replace(PROJECT_DIR_NAME, ORIGINAL_PROJECT_DIR_NAME);
                    json!(without_random_parts(&content, real))
                }
                value => value,
            }
        }

        /// `after` of a row.
        fn after(&self, row: &Value, real: bool) -> Value {
            let directory = self.store.parent().expect("a directory");
            let names = std::fs::read_dir(directory).map_or(Vec::new(), |entries| {
                entries
                    .map(|entry| entry.expect("an entry").path())
                    .collect()
            });
            let store = std::fs::read_to_string(&self.store).map_or(Value::Null, |content| {
                serde_json::from_str(&content).unwrap_or(json!(content))
            });
            let mut project = Map::new();
            for name in row["files"]["project"].as_object().into_iter().flatten() {
                let content = std::fs::read_to_string(self.project_file(name.0));
                project.insert(name.0.clone(), json!(content.expect("a text")));
            }
            let beside = names.iter().filter(|name| **name != self.store).count();
            let after = json!({ "store": store, "beside": beside, "project": project });
            self.masked(after, "", real)
        }
    }

    /// `<id>` for a random UUID and, with `real`, `<digest>` for twelve or more hexadecimal digits.
    fn without_random_parts(content: &str, real: bool) -> String {
        let is_hex = |unit: &char| matches!(unit, '0'..='9' | 'a'..='f');
        let units: Vec<char> = content.chars().collect();
        let is_uuid = |units: &[char]| {
            units.len() == 36
                && units.iter().enumerate().all(|(place, unit)| match place {
                    8 | 13 | 18 | 23 => *unit == '-',
                    _ => is_hex(unit),
                })
        };
        let (mut out, mut place) = (String::new(), 0);
        while place < units.len() {
            let digits = units[place..]
                .iter()
                .take_while(|unit| is_hex(unit))
                .count();
            if is_uuid(&units[place..units.len().min(place + 36)]) {
                out.push_str("<id>");
                place += 36;
            } else if real && digits >= 12 {
                out.push_str("<digest>");
                place += digits;
            } else {
                out.push(units[place]);
                place += 1;
            }
        }
        out
    }

    /// Hears the events and the lines of a security.
    #[derive(Default)]
    struct World {
        log: Mutex<Vec<Value>>,
        requests: Mutex<Vec<WorkspaceHookReviewRequestPayload>>,
        admission_fails: Option<String>,
        /// Called from inside every emit of the admission.
        inside: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    }

    impl World {
        fn add(&self, entry: Value) {
            self.log.lock().expect("the log").push(entry);
        }

        fn line(&self, level: &str, message: &str, context: Option<&LogContext>) {
            self.add(json!({ "level": level, "message": message, "context": context }));
        }

        fn admission(
            &self,
            payload: &WorkspaceHookAdmissionUpdatedPayload,
        ) -> Result<(), RuntimeError> {
            self.add(json!({ "admission": payload }));
            let inside = self.inside.lock().expect("the callback").clone();
            if let Some(inside) = inside {
                inside();
            }
            match &self.admission_fails {
                Some(name) => Err(RuntimeError::named(name, "the emit fails")),
                None => Ok(()),
            }
        }

        fn review(&self, event: WorkspaceHookReviewLifecycleEvent) {
            use WorkspaceHookReviewLifecycleEvent as Event;
            let (name, payload) = match event {
                Event::Requested { request } => {
                    let payload = json!({ "request": request });
                    self.requests.lock().expect("the requests").push(*request);
                    ("workspace_hook_review_requested", payload)
                }
                Event::Settled(payload) => ("workspace_hook_review_settled", json!(payload)),
                Event::Superseded(payload) => ("workspace_hook_review_superseded", json!(payload)),
                Event::AdmissionUpdated(payload) => {
                    ("workspace_hook_admission_updated", json!(payload))
                }
            };
            self.add(json!({ "review": name, "payload": payload }));
        }
    }

    impl Logger for World {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.line("debug", message, context);
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.line("info", message, context);
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.line("warn", message, context);
        }
        fn error(
            &self,
            message: &str,
            _: Option<&(dyn Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            self.line("error", message, context);
        }
        fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
            unreachable!("no child is made")
        }
    }

    /// A security over the original's setting of a row.
    struct Setting {
        place: Place,
        world: Arc<World>,
        snapshot: Option<WorkspaceHookBundleSnapshot>,
        real: bool,
        made: Result<Option<WorkspaceHookRuntimeSecurity>, RuntimeError>,
    }

    impl Setting {
        fn new(row: &Value) -> Self {
            let options = &row["options"];
            let place = Place::new(row);
            let world = Arc::new(World {
                admission_fails: options["emitAdmission"]["fails"]
                    .as_str()
                    .map(str::to_string),
                ..World::default()
            });
            let explicit = options["explicit"].as_str();
            let explicit = explicit.map(|name| text(&place.project_file(name)));
            let real = options["real"] == true;
            let snapshot = if real {
                Some(place.snapshot_of_the_files(explicit.clone()))
            } else {
                let given = row.get("snapshot").cloned();
                given.map(|value| serde_json::from_value(value).expect("a snapshot"))
            };
            let policy = |value: &Value| -> Option<WorkspaceHookPolicy> {
                serde_json::from_value(value.clone()).expect("a policy")
            };
            let provider = policy(&options["provider"]).map(|policy| {
                let provider = InMemoryWorkspaceHookPolicyProvider::new(Some(policy));
                let provider: Arc<dyn WorkspaceHookPolicyProvider> =
                    Arc::new(provider.expect("a provider"));
                provider
            });
            let (admission, review) = (world.clone(), world.clone());
            let emit_admission: EmitWorkspaceHookAdmissionEvent =
                Arc::new(move |payload| admission.admission(&payload));
            let emit_review: EmitWorkspaceHookReviewEvent = Arc::new(move |event| {
                review.review(event);
                Ok(())
            });
            let made = create_workspace_hook_runtime_security(WorkspaceHookRuntimeSecurityInput {
                app_version: options["appVersion"].as_str().map(str::to_string),
                emit_admission_event: (options["emitAdmission"] != false).then_some(emit_admission),
                emit_review_event: (options["emitReview"] != false).then_some(emit_review),
                logger: world.clone(),
                project_config_path: explicit,
                policy: policy(&options["policy"]),
                policy_provider: provider,
                review_host: (options["host"] == true).then(|| WorkspaceHookReviewHostContext {
                    task_id: "task-1".to_string(),
                    run_id: "run-1".to_string(),
                    workspace_label: "w".to_string(),
                    remote_session_id: None,
                }),
                workspace_hook_trust_enabled: options["trust"].as_bool(),
                runtime_root: ROOT,
                session_id: "session-1".to_string(),
                snapshot: snapshot.clone(),
                user_config_path: text(&place.user_config()),
                working_directory: text(&place.work()),
                home_dir: Some(text(&place.root.join("home"))),
                clock: Arc::new(SystemClock::new()),
                cancel: CancelToken::new(),
            });
            Self {
                place,
                world,
                snapshot,
                real,
                made,
            }
        }

        fn security(&self) -> &WorkspaceHookRuntimeSecurity {
            let made = self.made.as_ref().expect("a policy that is one");
            made.as_ref().expect("a security")
        }

        fn made(&self) -> Value {
            match &self.made {
                Ok(Some(_)) => json!("security"),
                Ok(None) => json!("none"),
                Err(error) => json!({ "throws": error.name() }),
            }
        }

        /// The target of the last request that was emitted, or a made one.
        fn target(&self) -> WorkspaceHookReviewTarget {
            let requests = self.world.requests.lock().expect("the requests");
            if let Some(request) = requests.last() {
                return to_workspace_hook_review_target(request);
            }
            let snapshot = self.snapshot.as_ref().expect("a snapshot");
            WorkspaceHookReviewTarget {
                session_id: "session-1".to_string(),
                task_id: "task-1".to_string(),
                run_id: "run-1".to_string(),
                remote_session_id: None,
                workspace_identity: snapshot.workspace_identity.clone(),
                bundle_digest: snapshot.bundle_digest.clone(),
                review_flow_id: "flow".to_string(),
                generation: 1,
                interaction_id: "interaction".to_string(),
            }
        }

        fn request(&self) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
            let snapshot = self.snapshot.as_ref().expect("a snapshot");
            self.security().request_review(
                &snapshot.workspace_identity,
                &snapshot.bundle_digest,
                &CancelToken::new(),
            )
        }

        fn respond(
            &self,
            items: Vec<String>,
        ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
            let decision = WorkspaceHookReviewDecision {
                action: WorkspaceHookReviewAction::TrustSelected,
                review_item_ids: items,
            };
            self.security()
                .respond(&self.target(), &decision, &CancelToken::new())
        }

        /// One step; its answer as the record holds it.
        fn act(&self, step: &Value) -> Result<Value, RuntimeError> {
            let cancel = CancelToken::new();
            let security = self.security();
            let snapshot = self.snapshot.as_ref().expect("a snapshot");
            let hook = || &snapshot.hooks[step["item"].as_u64().expect("a place") as usize];
            match step["do"].as_str().expect("a step") {
                "activate" => {
                    let source = WorkspaceHookActivationSource::Startup;
                    let done = security.admission.activate(source, None);
                    done.map(|()| Value::Null).map_err(RuntimeError::Cancelled)
                }
                "dispatch" => {
                    let decision =
                        security
                            .admission
                            .evaluate_dispatch(&WorkspaceHookDispatchInput {
                                bundle_digest: None,
                                hook_declaration_digest: hook().hook_declaration_digest.clone(),
                                review_item_id: hook().review_item_id.clone(),
                            });
                    Ok(match decision.map_err(thrown)? {
                        WorkspaceHookDispatchDecision::Allowed => json!({ "allowed": true }),
                        WorkspaceHookDispatchDecision::Denied {
                            reason_code,
                            skip_lifecycle: None,
                        } => json!({ "allowed": false, "reasonCode": reason_code }),
                        WorkspaceHookDispatchDecision::Denied {
                            reason_code,
                            skip_lifecycle: Some(skip),
                        } => {
                            json!({ "allowed": false, "reasonCode": reason_code, "skipLifecycle": skip })
                        }
                    })
                }
                "write" => {
                    if let Some(store) = step["store"].as_str() {
                        self.place.write(&self.place.store, store);
                    }
                    if let Some(config) = step["userConfig"].as_str() {
                        self.place.write(&self.place.user_config(), config);
                    }
                    Ok(Value::Null)
                }
                "reload" => security.reload_trust(&cancel).map(|()| Value::Null),
                "request" => self.request().map(command_json),
                "respond" => self.respond(strings(&step["items"])).map(command_json),
                "toggle" => {
                    let enabled = step["enabled"] == true;
                    let item = &hook().review_item_id;
                    let answer = security.toggle(&self.target(), item, enabled, &cancel)?;
                    let mut value = command_json(answer.result);
                    if let Some(request) = answer.request {
                        value["request"] = json!(request);
                    }
                    Ok(value)
                }
                "revoke" => security
                    .revoke(&self.target(), &strings(&step["items"]), &cancel)
                    .map(command_json),
                "revokeCurrent" => {
                    let target = WorkspaceHookTrustRevokeTarget {
                        session_id: "session-1".to_string(),
                        remote_session_id: None,
                        workspace_identity: snapshot.workspace_identity.clone(),
                        bundle_digest: security.admission.get_current_snapshot().bundle_digest,
                        hook_declaration_digests: strings(&step["digests"]),
                    };
                    security.revoke_current(&target, &cancel).map(command_json)
                }
                other => panic!("no step {other}"),
            }
        }
    }

    fn command_json(result: WorkspaceHookReviewCommandResult) -> Value {
        match result {
            WorkspaceHookReviewCommandResult::Accepted { review_item_ids } => {
                json!({ "accepted": true, "reviewItemIds": review_item_ids })
            }
            WorkspaceHookReviewCommandResult::Refused { reason_code } => {
                json!({ "accepted": false, "reasonCode": reason_code })
            }
        }
    }

    /// Plays a row; the member in which it differs, and for the log the first such place.
    fn play(row: &Value) -> Option<String> {
        let setting = Setting::new(row);
        if setting.made() != row["made"] {
            return Some(format!("made: {}", setting.made()));
        }
        for step in row["steps"].as_array().expect("steps") {
            setting.world.add(match setting.act(step) {
                Ok(answer) => json!({ "answer": answer }),
                Err(error) => {
                    json!({ "throws": { "name": error.name(), "message": error.message() } })
                }
            });
        }
        let log = json!(*setting.world.log.lock().expect("the log"));
        let log = setting.place.masked(log, "", setting.real);
        let (log, expected) = (log.as_array()?, row["log"].as_array()?);
        let end = log.len().max(expected.len());
        if let Some(place) = (0..end).find(|place| log.get(*place) != expected.get(*place)) {
            let short = |entry: Option<&Value>| -> String {
                json!(entry).to_string().chars().take(200).collect()
            };
            let (got, wanted) = (short(log.get(place)), short(expected.get(place)));
            return Some(format!("log {place}: {got} against {wanted}"));
        }
        let after = setting.place.after(row, setting.real);
        let members = ["store", "beside", "project"];
        let differs = members
            .iter()
            .find(|name| after[**name] != row["after"][**name]);
        differs.map(|name| format!("after: {name}"))
    }

    #[test]
    fn the_security_is_that_of_the_original() {
        let mut played = 0;
        for row in rows() {
            let name = row["case"].to_string();
            let differs = within(move || play(&row));
            assert_eq!(differs, None, "{name}");
            played += 1;
        }
        assert_eq!(played, 26);
    }

    /// Not a row: another writer holds the store's file lock while the security is made.
    #[test]
    fn nothing_but_an_activation_waits_for_the_store() {
        within(|| {
            let row = row("trusted-before-the-start");
            let place = Place::new(&row);
            let (held, release) = (Arc::new(Latch::new()), Arc::new(Latch::new()));
            let (is_held, released) = (held.clone(), release.clone());
            let writer = FileWorkspaceHookTrustStore::new(FileWorkspaceHookTrustStoreOptions {
                file_path: text(&place.store),
                before_rename: Some(Box::new(move || {
                    is_held.set();
                    let _ = released.wait(&CancelToken::new());
                    Ok(())
                })),
                ..FileWorkspaceHookTrustStoreOptions::default()
            });
            let writing = std::thread::spawn(move || writer.grant(&[]).map(|_| ()));
            held.wait(&CancelToken::new()).expect("the lock is held");
            let world = Arc::new(World::default());
            let snapshot: WorkspaceHookBundleSnapshot =
                serde_json::from_value(row["snapshot"].clone()).expect("a snapshot");
            let made = create_workspace_hook_runtime_security(WorkspaceHookRuntimeSecurityInput {
                app_version: None,
                emit_admission_event: None,
                emit_review_event: None,
                logger: world,
                project_config_path: None,
                policy: None,
                policy_provider: None,
                review_host: None,
                workspace_hook_trust_enabled: Some(true),
                runtime_root: ROOT,
                session_id: "session-1".to_string(),
                snapshot: Some(snapshot),
                user_config_path: text(&place.user_config()),
                working_directory: text(&place.work()),
                home_dir: Some(text(&place.root.join("home"))),
                clock: Arc::new(SystemClock::new()),
                cancel: CancelToken::new(),
            });
            let security = made.expect("a policy").expect("a security");
            let trust = security.trust.as_ref().expect("trust is on");
            assert!(
                !trust.first_load.is_set(),
                "the first load waits for the lock"
            );
            let ended = CancelToken::new();
            ended.cancel(CancelReason::User);
            let source = WorkspaceHookActivationSource::Startup;
            assert!(security.admission.activate(source, Some(&ended)).is_err());
            assert!(
                security.reload_trust(&ended).is_err(),
                "a reload can be ended"
            );
            release.set();
            writing.join().expect("the writer").expect("a grant");
            assert_eq!(security.admission.activate(source, None), Ok(()));
            let hook = &security.snapshot.hooks[0];
            let decision = security
                .admission
                .evaluate_dispatch(&WorkspaceHookDispatchInput {
                    bundle_digest: None,
                    hook_declaration_digest: hook.hook_declaration_digest.clone(),
                    review_item_id: hook.review_item_id.clone(),
                });
            assert_eq!(
                decision.expect("a decision"),
                WorkspaceHookDispatchDecision::Allowed
            );
        });
    }

    /// Not a row: the emit of the admission runs inside the toggle that changed it, so a command
    /// from there is refused at once and never waits for the toggle.
    #[test]
    fn a_command_from_inside_the_emit_of_the_admission_never_waits() {
        within(|| {
            let row = row("a-toggle");
            let setting = Arc::new(Setting::new(&row));
            let steps = row["steps"].as_array().expect("steps");
            for step in &steps[..2] {
                setting.act(step).expect("an answer");
            }
            let answers = Arc::new(Mutex::new(Vec::new()));
            let (own, heard) = (Arc::downgrade(&setting), answers.clone());
            let inside: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                let setting = own.upgrade().expect("the setting");
                let refused = setting.respond(vec!["item-0".to_string()]).is_err();
                heard.lock().expect("the answers").push(refused);
            });
            *setting.world.inside.lock().expect("the callback") = Some(inside);
            let answer = setting.act(&steps[2]).expect("an answer");
            assert_eq!(answer["accepted"], true);
            assert_eq!(*answers.lock().expect("the answers"), [true]);
        });
    }

    /// Not a row: the port's own way to end the threads.
    #[test]
    fn after_dispose_every_command_fails() {
        within(|| {
            let setting = Setting::new(&row("the-commands-with-a-host"));
            assert!(setting.act(&json!({ "do": "activate" })).is_ok());
            assert!(setting.request().is_ok());
            setting.security().dispose();
            assert!(setting.request().is_err());
        });
    }
}
