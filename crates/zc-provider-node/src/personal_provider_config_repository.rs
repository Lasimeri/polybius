//! Port of `packages/provider-node/src/personal-provider-config-repository.ts`: the personal
//! provider configuration file (`provider_config.json`) as a repository with atomic updates and
//! change polling.
//!
//! Differences from the TypeScript:
//! - Methods block and take a cancel token; the update transform is the `FnMut` of
//!   `PersonalProviderConfigRepository::update` and may fail.
//! - The re-armed `setTimeout` poll is one polling thread (`zc_rt::registry`, named
//!   `personal-provider-config-poll`) that sleeps the interval, polls, and repeats; it starts at
//!   the first `read` or `update`, as the timer does, and stops at `dispose`.
//! - `withFileLock` / `atomicWritePrivateTextFile` are `zc_libs::fsx`; `createHash("sha256")` is
//!   `ring`; `JSON.stringify` is `zc_json::stringify`.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use serde_json::Value;
use zc_libs::fsx::{FileLockOptions, atomic_write_private, read_if_exists, with_file_lock};
use zc_provider::config::model_config::ModelConfigRules;
use zc_provider::config::provider_config::ProviderConfigMap;
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::{
    LayerTransform, PersonalProviderConfigRepository, ProviderConfigLayerSnapshot,
    ProviderConfigLayerUpdate,
};
use zc_provider::sources::{ChangeListener, Listeners, ProviderSource, Subscription};
use zc_rt::{CancelReason, CancelToken};

use crate::provider_config_file_codec::{
    ProviderNodeError, decode_provider_config_file, encode_provider_config_file,
};
use crate::zcode_builtin_cache_paths::sha256_hex;

/// Imports a legacy configuration when the file does not exist yet.
pub type ImportLegacy = Arc<
    dyn Fn(&CancelToken) -> Result<Option<ProviderConfigLayerUpdate>, ProviderNodeError>
        + Send
        + Sync,
>;

/// The polling interval of the file (`number | false`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PollingIntervalMs {
    /// Poll every so many milliseconds.
    Every(f64),
    /// Do not poll.
    Disabled,
}

/// A recovered invalid file.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonalProviderConfigRecoveryEvent {
    /// Why the file could not be read.
    pub error: ProviderNodeError,
}

/// Observes a recovery from an invalid file.
pub type RecoveryListener = Arc<dyn Fn(&PersonalProviderConfigRecoveryEvent) + Send + Sync>;

/// Observes the first failure of a polling streak.
pub type PollingErrorListener = Arc<dyn Fn(&ProviderNodeError) + Send + Sync>;

/// The options of [`NodePersonalProviderConfigRepository`].
#[derive(Clone, Default)]
pub struct NodePersonalProviderConfigRepositoryOptions {
    /// The file.
    pub file_path: String,
    /// Imports a legacy configuration when the file is missing.
    pub import_legacy: Option<ImportLegacy>,
    /// Observes a recovery from an invalid file.
    pub on_recovery: Option<RecoveryListener>,
    /// Observes the first failure of a polling streak.
    pub on_polling_error: Option<PollingErrorListener>,
    /// The polling interval (1 000 ms when absent).
    pub polling_interval_ms: Option<PollingIntervalMs>,
}

#[derive(Default)]
struct State {
    polling_started: bool,
    write_generation: u64,
    polling_error_active: bool,
    observed_revision: Option<String>,
    disposed: bool,
}

struct Inner {
    file_path: String,
    import_legacy: Option<ImportLegacy>,
    on_recovery: Option<RecoveryListener>,
    on_polling_error: Option<PollingErrorListener>,
    polling_interval_ms: Option<f64>,
    listeners: Listeners<str>,
    cancel: CancelToken,
    state: Mutex<State>,
}

/// The personal provider configuration repository.
pub struct NodePersonalProviderConfigRepository {
    inner: Arc<Inner>,
}

fn disposed_error() -> ProviderNodeError {
    ProviderNodeError::failed("NodePersonalProviderConfigRepository 已 dispose")
}

impl NodePersonalProviderConfigRepository {
    /// A repository; fails on a blank path or a non-positive interval.
    pub fn new(
        options: NodePersonalProviderConfigRepositoryOptions,
    ) -> Result<Self, ProviderNodeError> {
        if options.file_path.trim().is_empty() {
            return Err(ProviderNodeError::failed(
                "Personal Provider Config filePath 不能为空",
            ));
        }
        let polling_interval_ms = match options
            .polling_interval_ms
            .unwrap_or(PollingIntervalMs::Every(1_000.0))
        {
            PollingIntervalMs::Disabled => None,
            PollingIntervalMs::Every(interval) if interval > 0.0 => Some(interval),
            PollingIntervalMs::Every(_) => {
                return Err(ProviderNodeError::failed(
                    "Personal Provider Config pollingIntervalMs 必须大于 0",
                ));
            }
        };
        Ok(NodePersonalProviderConfigRepository {
            inner: Arc::new(Inner {
                file_path: options.file_path,
                import_legacy: options.import_legacy,
                on_recovery: options.on_recovery,
                on_polling_error: options.on_polling_error,
                polling_interval_ms,
                listeners: Listeners::new(),
                cancel: CancelToken::new(),
                state: Mutex::new(State::default()),
            }),
        })
    }

    /// Stops polling and drops the listeners.
    pub fn dispose(&self) {
        {
            let mut state = self.inner.lock();
            if state.disposed {
                return;
            }
            state.disposed = true;
        }
        self.inner.cancel.cancel(CancelReason::Other(
            "NodePersonalProviderConfigRepository 已 dispose".to_string(),
        ));
        self.inner.listeners.clear();
    }
}

/// `createNodePersonalProviderConfigRepository(options)`.
pub fn create_node_personal_provider_config_repository(
    options: NodePersonalProviderConfigRepositoryOptions,
) -> Result<NodePersonalProviderConfigRepository, ProviderNodeError> {
    NodePersonalProviderConfigRepository::new(options)
}

impl ProviderSource<Arc<ProviderConfigLayerSnapshot>> for NodePersonalProviderConfigRepository {
    fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let inner = &self.inner;
        inner.assert_not_disposed()?;
        let result = inner.read_current(cancel);
        Inner::ensure_polling(inner);
        let snapshot = match result {
            Ok(snapshot) => snapshot,
            Err(ProviderNodeError::Config(ProviderConfigError::Cancelled(reason))) => {
                return Err(ProviderConfigError::Cancelled(reason));
            }
            Err(error) => inner.recover_invalid_file(error)?,
        };
        let mut state = inner.lock();
        if state.observed_revision.is_none() {
            state.observed_revision = Some(snapshot.revision.clone());
        }
        Ok(Arc::new(snapshot))
    }

    fn on_did_change(&self, listener: ChangeListener) -> Subscription {
        if self.inner.lock().disposed {
            return Subscription::noop();
        }
        self.inner.listeners.add(listener)
    }
}

impl PersonalProviderConfigRepository for NodePersonalProviderConfigRepository {
    fn update(
        &self,
        transform: LayerTransform<'_>,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let inner = &self.inner;
        inner.assert_not_disposed()?;
        let result = with_file_lock(
            Path::new(&inner.file_path),
            cancel,
            &FileLockOptions::default(),
            || -> Result<ProviderConfigLayerSnapshot, ProviderNodeError> {
                let current = inner.read_locked(cancel)?;
                let next = transform(&current)?;
                let update = ProviderConfigLayerUpdate {
                    providers: next.providers,
                    provider_templates: None,
                    models: next.models,
                    provider_order: next.provider_order,
                    default_model_selection: next.default_model_selection,
                };
                let committed = inner.write_locked(&update, cancel)?;
                let snapshot = snapshot_from_update(&committed)?;
                // An atomic write can produce several file system events. The content revision
                // is recorded once the write is done, so polling that reads the same version
                // later does not publish another change.
                inner.lock().observed_revision = Some(snapshot.revision.clone());
                Ok(snapshot)
            },
        )
        .map_err(ProviderNodeError::from)
        .and_then(|result| result);
        let outcome = match result {
            Ok(snapshot) => {
                inner.emit("updated");
                Ok(Arc::new(snapshot))
            }
            Err(error) => Err(error.into()),
        };
        Inner::ensure_polling(inner);
        outcome
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn assert_not_disposed(&self) -> Result<(), ProviderNodeError> {
        if self.lock().disposed {
            Err(disposed_error())
        } else {
            Ok(())
        }
    }

    fn read_current(
        &self,
        cancel: &CancelToken,
    ) -> Result<ProviderConfigLayerSnapshot, ProviderNodeError> {
        // Even pure reads of several processes competing for the exclusive lock would let slow
        // IO turn polling into lock timeouts. The file is replaced atomically through a
        // temporary file in the same directory, so a pure read sees a complete committed
        // document.
        let file = read_json_file_if_exists(&self.file_path)?;
        if file.is_none() && self.import_legacy.is_none() {
            return snapshot_from_update(&empty_update());
        }
        if let Some(value) = &file {
            let update = decode_provider_config_file(value)?;
            if zc_json::stringify::to_string(value)
                == zc_json::stringify::to_string(&encode_provider_config_file(&update)?)
            {
                return snapshot_from_update(&update);
            }
        }
        // Import and normalization still write the file. The lock must be taken and the file
        // read again; old content read before the lock must not overwrite another writer.
        with_file_lock(
            Path::new(&self.file_path),
            cancel,
            &FileLockOptions::default(),
            || self.read_locked(cancel),
        )?
    }

    fn read_locked(
        &self,
        cancel: &CancelToken,
    ) -> Result<ProviderConfigLayerSnapshot, ProviderNodeError> {
        let Some(file) = read_json_file_if_exists(&self.file_path)? else {
            let imported = match &self.import_legacy {
                Some(import_legacy) => import_legacy(cancel)?,
                None => None,
            };
            return match imported {
                Some(update) => snapshot_from_update(&self.write_locked(&update, cancel)?),
                None => snapshot_from_update(&empty_update()),
            };
        };
        let update = decode_provider_config_file(&file)?;
        let encoded = encode_provider_config_file(&update)?;
        if zc_json::stringify::to_string(&file) != zc_json::stringify::to_string(&encoded) {
            self.write_locked(&update, cancel)?;
        }
        snapshot_from_update(&update)
    }

    fn write_locked(
        &self,
        update: &ProviderConfigLayerUpdate,
        cancel: &CancelToken,
    ) -> Result<ProviderConfigLayerUpdate, ProviderNodeError> {
        // Rules and the default selection are written through one entry; the whole result is
        // validated strictly first, so a source overreach or a bad value is never found only
        // after it is on disk. The version is computed from the same canonical form as reading,
        // so the outer key order of the rules cannot make a "successful" write read back as a
        // different version.
        let canonical = decode_provider_config_file(&encode_provider_config_file(update)?)?;
        let encoded = encode_provider_config_file(&canonical)?;
        let text = zc_json::stringify::to_string_pretty(&encoded, 2);
        atomic_write_private(Path::new(&self.file_path), text.as_bytes(), cancel)?;
        self.lock().write_generation += 1;
        Ok(canonical)
    }

    fn read_polling_snapshot(&self) -> Result<ProviderConfigLayerSnapshot, ProviderNodeError> {
        match read_json_file_if_exists(&self.file_path)? {
            None => snapshot_from_update(&empty_update()),
            Some(file) => snapshot_from_update(&decode_provider_config_file(&file)?),
        }
    }

    fn recover_invalid_file(
        &self,
        error: ProviderNodeError,
    ) -> Result<ProviderConfigLayerSnapshot, ProviderNodeError> {
        // An invalid file must be kept as it is, never backed up and overwritten with an empty
        // configuration; this process only degrades to an empty overlay in memory until the user
        // repairs the original file.
        if let Some(on_recovery) = &self.on_recovery {
            on_recovery(&PersonalProviderConfigRecoveryEvent { error });
        }
        snapshot_from_update(&empty_update())
    }

    fn ensure_polling(this: &Arc<Inner>) {
        let Some(interval) = this.polling_interval_ms else {
            return;
        };
        {
            let mut state = this.lock();
            if state.polling_started || state.disposed {
                return;
            }
            state.polling_started = true;
        }
        let weak = Arc::downgrade(this);
        let cancel = this.cancel.clone();
        let pause = Duration::from_secs_f64(interval / 1_000.0);
        drop(zc_rt::registry::spawn(
            "personal-provider-config-poll",
            move || {
                poll_loop(&weak, &cancel, pause);
            },
        ));
    }

    fn poll_once(&self) {
        let write_generation = self.lock().write_generation;
        match self.read_polling_snapshot() {
            Ok(snapshot) => {
                {
                    let mut state = self.lock();
                    // Without the read lock an old poll can return after this process saved;
                    // it is dropped, so the version never goes back and no duplicate change is
                    // published.
                    if write_generation != state.write_generation {
                        return;
                    }
                    state.polling_error_active = false;
                    if state.disposed
                        || state.observed_revision.as_deref() == Some(snapshot.revision.as_str())
                    {
                        return;
                    }
                    state.observed_revision = Some(snapshot.revision);
                }
                self.emit("poll-changed");
            }
            Err(error) => {
                {
                    let mut state = self.lock();
                    // A successful save also invalidates the failure of an older poll; an old
                    // read's fault must not be published after the new version.
                    if state.disposed || write_generation != state.write_generation {
                        return;
                    }
                    if state.polling_error_active {
                        return;
                    }
                    state.polling_error_active = true;
                }
                if let Some(on_polling_error) = &self.on_polling_error {
                    on_polling_error(&error);
                }
                self.emit("poll-error");
            }
        }
    }

    fn emit(&self, reason: &str) {
        if self.lock().disposed {
            return;
        }
        self.listeners.emit(reason);
    }
}

fn poll_loop(weak: &Weak<Inner>, cancel: &CancelToken, pause: Duration) {
    loop {
        if cancel.wait(pause) {
            return;
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        inner.poll_once();
    }
}

fn read_json_file_if_exists(file_path: &str) -> Result<Option<Value>, ProviderNodeError> {
    match read_if_exists(Path::new(file_path))? {
        None => Ok(None),
        Some(bytes) => Ok(Some(serde_json::from_str(&String::from_utf8_lossy(
            &bytes,
        ))?)),
    }
}

fn empty_update() -> ProviderConfigLayerUpdate {
    ProviderConfigLayerUpdate {
        providers: ProviderConfigMap::empty(),
        provider_templates: None,
        models: ModelConfigRules::empty(),
        provider_order: Some(Vec::new()),
        default_model_selection: None,
    }
}

fn snapshot_from_update(
    update: &ProviderConfigLayerUpdate,
) -> Result<ProviderConfigLayerSnapshot, ProviderNodeError> {
    let content = zc_json::stringify::to_string(&encode_provider_config_file(update)?);
    Ok(ProviderConfigLayerSnapshot {
        revision: sha256_hex(content.as_bytes()),
        providers: update.providers.clone(),
        provider_templates: None,
        models: update.models.clone(),
        // The snapshot must match the disk content its revision stands for; filling in an empty
        // list would make a file without a declared order report a change at compare-and-swap.
        provider_order: update.provider_order.clone(),
        default_model_selection: update.default_model_selection.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_json::Maybe;
    use zc_provider::config::provider_config::{ProviderConfig, ProviderConfigRule, ProviderGroup};

    fn scratch_file(name: &str) -> String {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let base = exe
            .parent()
            .expect("the test executable lives in a directory");
        base.join(format!("q3-personal-{name}-{}", std::process::id()))
            .join("provider_config.json")
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn a_missing_file_reads_as_the_empty_layer_and_updates_are_persisted() {
        let repository = NodePersonalProviderConfigRepository::new(
            NodePersonalProviderConfigRepositoryOptions {
                file_path: scratch_file("update"),
                polling_interval_ms: Some(PollingIntervalMs::Disabled),
                ..NodePersonalProviderConfigRepositoryOptions::default()
            },
        )
        .expect("the repository builds");
        let cancel = CancelToken::new();
        let empty = repository.read(&cancel).expect("a missing file reads");
        assert!(empty.providers.is_empty());
        assert_eq!(empty.provider_order, Some(Vec::new()));
        let saved = repository
            .update(
                &mut |current| {
                    Ok(ProviderConfigLayerUpdate {
                        providers: current.providers.set_rule(ProviderConfigRule {
                            provider_name: Maybe::Value("Mine".to_string()),
                            ..ProviderConfigRule::of(
                                "new-provider",
                                ProviderConfig {
                                    group: Maybe::Value(ProviderGroup::StandardPersonal),
                                    ..ProviderConfig::empty()
                                },
                            )
                        }),
                        models: current.models.clone(),
                        provider_order: Some(vec!["new-provider".to_string()]),
                        ..ProviderConfigLayerUpdate::default()
                    })
                },
                &cancel,
            )
            .expect("the update is written");
        assert_ne!(saved.revision, empty.revision);
        let reread = repository.read(&cancel).expect("the file reads back");
        assert_eq!(reread.revision, saved.revision);
        assert_eq!(reread.providers.keys(), ["new-provider"]);
        repository.dispose();
    }

    #[test]
    fn blank_paths_and_bad_intervals_are_refused() {
        assert!(
            NodePersonalProviderConfigRepository::new(
                NodePersonalProviderConfigRepositoryOptions::default()
            )
            .is_err()
        );
        assert!(
            NodePersonalProviderConfigRepository::new(
                NodePersonalProviderConfigRepositoryOptions {
                    file_path: "x".to_string(),
                    polling_interval_ms: Some(PollingIntervalMs::Every(0.0)),
                    ..NodePersonalProviderConfigRepositoryOptions::default()
                }
            )
            .is_err()
        );
    }
}
