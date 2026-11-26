//! Port of `packages/provider-node/src/zcode-builtin-provider-config-source.ts`: the source of the
//! ZCode Built-in configuration layer over the bundled release and the active/LKG cache.
//!
//! Differences from the TypeScript:
//! - `fs.watch` on the cache directory is a polling thread (`zc_rt::registry`, named
//!   `zcode-builtin-watch`) that compares the active file's size, modification time and inode
//!   every [`WATCH_POLL_INTERVAL_MS`] milliseconds; a change runs the same locked re-read and
//!   emits `file-changed` (or `watch-error`) exactly as the watcher callback does. The crate has
//!   no file notification primitive, and polling observes the same committed states.
//! - `withFileLock` and `atomicWritePrivateTextFile` are `zc_libs::fsx`; `createHash("sha256")`
//!   is `ring` (`zcode_builtin_cache_paths::sha256_hex`); `path.resolve` resolves against the
//!   process working directory and normalizes.
//! - Methods block and take a cancel token; `dispose` also stops the polling thread.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_libs::fsx::{FileLockOptions, atomic_write_private, read_if_exists, with_file_lock};
use zc_provider::config::schema_validation::ProviderConfigError;
use zc_provider::config_service::ProviderConfigLayerSnapshot;
use zc_provider::sources::{ChangeListener, Listeners, ProviderSource, Subscription};
use zc_rt::{CancelReason, CancelToken};

use crate::provider_config_file_codec::ProviderNodeError;
use crate::zcode_builtin_cache_paths::{normalize_path, sha256_hex};
use crate::zcode_builtin_release::{
    ZCodeBuiltinRelease, decode_zcode_builtin_release, encode_zcode_builtin_release,
    serialize_zcode_builtin_release,
};

/// How often the polling watcher looks at the active file.
pub const WATCH_POLL_INTERVAL_MS: u64 = 1_000;

/// The options of [`NodeZCodeBuiltinProviderConfigSource`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeZCodeBuiltinProviderConfigSourceOptions {
    /// The bundled release.
    pub bundled_file_path: String,
    /// The active/LKG cache (the bundled file when absent).
    pub active_file_path: Option<String>,
    /// Watch the cache for changes (default on).
    pub watch: Option<bool>,
}

/// The outcome of applying a remote release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApplyZCodeBuiltinReleaseResult {
    /// `"updated"`
    #[serde(rename = "updated")]
    Updated,
    /// `"unchanged"`
    #[serde(rename = "unchanged")]
    Unchanged,
    /// `"stale"`
    #[serde(rename = "stale")]
    Stale,
}

#[derive(Default)]
struct State {
    watcher_started: bool,
    observed_signature: Option<String>,
    disposed: bool,
}

struct Inner {
    bundled_file_path: String,
    active_file_path: String,
    source_key: String,
    watch_enabled: bool,
    listeners: Listeners<str>,
    cancel: CancelToken,
    watch_refresh: Mutex<()>,
    state: Mutex<State>,
}

/// Bundled, Active/LKG and Remote share one release and finally publish the existing
/// configuration snapshot.
pub struct NodeZCodeBuiltinProviderConfigSource {
    inner: Arc<Inner>,
}

fn disposed_error() -> ProviderNodeError {
    ProviderNodeError::failed("NodeZCodeBuiltinProviderConfigSource 已 dispose")
}

/// `path.resolve(path)`: an absolute, normalized path.
fn resolve_path(path: &str) -> String {
    if path.starts_with('/') {
        return normalize_path(path);
    }
    let cwd = std::env::current_dir()
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "/".to_string());
    normalize_path(&format!("{cwd}/{path}"))
}

impl NodeZCodeBuiltinProviderConfigSource {
    /// A source; fails when the bundled path is blank.
    pub fn new(
        options: NodeZCodeBuiltinProviderConfigSourceOptions,
    ) -> Result<Self, ProviderNodeError> {
        let bundled_file_path = options.bundled_file_path.trim().to_string();
        if bundled_file_path.is_empty() {
            return Err(ProviderNodeError::failed(
                "ZCode Built-in bundledFilePath 不能为空",
            ));
        }
        let active_file_path = options
            .active_file_path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map_or_else(|| bundled_file_path.clone(), str::to_string);
        // The old identity only had the publication number, so different endpoints with the
        // same number made the registry reuse the previous source. The active path already
        // holds the normalized endpoint scope; workers receive the same path and add no account
        // facts.
        let source_key = sha256_hex(resolve_path(&active_file_path).as_bytes());
        Ok(NodeZCodeBuiltinProviderConfigSource {
            inner: Arc::new(Inner {
                bundled_file_path,
                active_file_path,
                source_key,
                watch_enabled: options.watch != Some(false),
                listeners: Listeners::new(),
                cancel: CancelToken::new(),
                watch_refresh: Mutex::new(()),
                state: Mutex::new(State::default()),
            }),
        })
    }

    /// The active/LKG cache path.
    pub fn active_file_path(&self) -> &str {
        &self.inner.active_file_path
    }

    /// Applies a downloaded release under the cache lock.
    pub fn apply_remote_release(
        &self,
        release: &ZCodeBuiltinRelease,
        cancel: &CancelToken,
    ) -> Result<ApplyZCodeBuiltinReleaseResult, ProviderNodeError> {
        let inner = &self.inner;
        inner.assert_not_disposed()?;
        Inner::ensure_watcher(inner)?;
        let path = Path::new(&inner.active_file_path);
        let result = with_file_lock(path, cancel, &FileLockOptions::default(), || {
            inner.assert_not_disposed()?;
            let current = inner.read_and_materialize_locked(cancel)?;
            inner.assert_not_disposed()?;
            if release.revision < current.revision {
                return Ok(ApplyZCodeBuiltinReleaseResult::Stale);
            }
            if release.revision == current.revision {
                if serialize_zcode_builtin_release(release)?
                    == serialize_zcode_builtin_release(&current)?
                {
                    return Ok(ApplyZCodeBuiltinReleaseResult::Unchanged);
                }
                return Err(ProviderNodeError::failed(format!(
                    "ZCode Built-in 相同 revision {} 对应不同内容",
                    release.revision
                )));
            }
            inner.write_active_locked(release, cancel)?;
            inner.lock().observed_signature = Some(signature_of(release)?);
            Ok::<_, ProviderNodeError>(ApplyZCodeBuiltinReleaseResult::Updated)
        })??;
        if result == ApplyZCodeBuiltinReleaseResult::Updated && !inner.lock().disposed {
            inner.emit("remote-updated");
        }
        Ok(result)
    }

    /// Stops watching and drops the listeners.
    pub fn dispose(&self) {
        {
            let mut state = self.inner.lock();
            if state.disposed {
                return;
            }
            state.disposed = true;
        }
        self.inner.cancel.cancel(CancelReason::Other(
            "NodeZCodeBuiltinProviderConfigSource 已 dispose".to_string(),
        ));
        self.inner.listeners.clear();
    }
}

/// `createNodeZCodeBuiltinProviderConfigSource(options)`.
pub fn create_node_zcode_builtin_provider_config_source(
    options: NodeZCodeBuiltinProviderConfigSourceOptions,
) -> Result<NodeZCodeBuiltinProviderConfigSource, ProviderNodeError> {
    NodeZCodeBuiltinProviderConfigSource::new(options)
}

impl ProviderSource<Arc<ProviderConfigLayerSnapshot>> for NodeZCodeBuiltinProviderConfigSource {
    fn read(
        &self,
        cancel: &CancelToken,
    ) -> Result<Arc<ProviderConfigLayerSnapshot>, ProviderConfigError> {
        let inner = &self.inner;
        inner.assert_not_disposed()?;
        let locked = Inner::ensure_watcher(inner).and_then(|()| {
            with_file_lock(
                Path::new(&inner.active_file_path),
                cancel,
                &FileLockOptions::default(),
                || inner.read_and_materialize_locked(cancel),
            )?
        });
        let release = match locked {
            Ok(release) => release,
            Err(ProviderNodeError::Config(ProviderConfigError::Cancelled(reason))) => {
                return Err(ProviderConfigError::Cancelled(reason));
            }
            // The active file is only a disposable cache: a failing directory lock, watcher or
            // atomic materialization must not block the bundled baseline. When the cache
            // boundary is unusable the active file is bypassed; an invalid bundled file still
            // fails here.
            Err(_) => {
                select_release_candidate(read_release_candidate(&inner.bundled_file_path), None)?
            }
        };
        let signature = signature_of(&release)?;
        {
            let mut state = inner.lock();
            if state.observed_signature.is_none() {
                state.observed_signature = Some(signature);
            }
        }
        Ok(Arc::new(snapshot_from_release(&release, &inner.source_key)))
    }

    fn on_did_change(&self, listener: ChangeListener) -> Subscription {
        if self.inner.lock().disposed {
            return Subscription::noop();
        }
        self.inner.listeners.add(listener)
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

    fn read_and_materialize_locked(
        &self,
        cancel: &CancelToken,
    ) -> Result<ZCodeBuiltinRelease, ProviderNodeError> {
        let same_file = self.active_file_path == self.bundled_file_path;
        let bundled = read_release_candidate(&self.bundled_file_path);
        let active = if same_file {
            None
        } else {
            read_release_candidate(&self.active_file_path)
        };
        let active_signature = match active
            .as_ref()
            .and_then(|candidate| candidate.release.as_ref())
        {
            Some(release) => Some(signature_of(release)?),
            None => None,
        };
        let selected = select_release_candidate(bundled, active)?;
        if !same_file && active_signature != Some(signature_of(&selected)?) {
            self.write_active_locked(&selected, cancel)?;
        }
        Ok(selected)
    }

    fn write_active_locked(
        &self,
        release: &ZCodeBuiltinRelease,
        cancel: &CancelToken,
    ) -> Result<(), ProviderNodeError> {
        self.assert_not_disposed()?;
        let text = zc_json::stringify::to_string_pretty(&encode_zcode_builtin_release(release)?, 2);
        atomic_write_private(Path::new(&self.active_file_path), text.as_bytes(), cancel)?;
        Ok(())
    }

    fn ensure_watcher(this: &Arc<Inner>) -> Result<(), ProviderNodeError> {
        if let Some(parent) = Path::new(&this.active_file_path)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        {
            let mut state = this.lock();
            if !this.watch_enabled || state.watcher_started || state.disposed {
                return Ok(());
            }
            state.watcher_started = true;
        }
        let weak = Arc::downgrade(this);
        let cancel = this.cancel.clone();
        let initial = file_fingerprint(&this.active_file_path);
        drop(zc_rt::registry::spawn("zcode-builtin-watch", move || {
            watch_loop(&weak, &cancel, initial);
        }));
        Ok(())
    }

    fn watch_refresh(&self) {
        let _serialized = self
            .watch_refresh
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.lock().disposed {
            return;
        }
        let refreshed = with_file_lock(
            Path::new(&self.active_file_path),
            &self.cancel,
            &FileLockOptions::default(),
            || self.read_and_materialize_locked(&self.cancel),
        )
        .map_err(ProviderNodeError::from)
        .and_then(|result| result)
        .and_then(|release| signature_of(&release));
        match refreshed {
            Ok(signature) => {
                {
                    let mut state = self.lock();
                    if state.disposed
                        || state.observed_signature.as_deref() == Some(signature.as_str())
                    {
                        return;
                    }
                    state.observed_signature = Some(signature);
                }
                self.emit("file-changed");
            }
            Err(_) => self.emit("watch-error"),
        }
    }

    fn emit(&self, reason: &str) {
        if self.lock().disposed {
            return;
        }
        self.listeners.emit(reason);
    }
}

/// What tells two states of the active file apart without reading it.
type Fingerprint = Option<(u64, i64, i64, u64)>;

fn file_fingerprint(path: &str) -> Fingerprint {
    fs::metadata(path)
        .ok()
        .map(|meta| (meta.len(), meta.mtime(), meta.mtime_nsec(), meta.ino()))
}

fn watch_loop(weak: &Weak<Inner>, cancel: &CancelToken, mut last: Fingerprint) {
    loop {
        if cancel.wait(Duration::from_millis(WATCH_POLL_INTERVAL_MS)) {
            return;
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let current = file_fingerprint(&inner.active_file_path);
        if current != last {
            last = current;
            inner.watch_refresh();
        }
    }
}

/// A file that exists: its release, or `None` when it cannot be read or decoded (the
/// TypeScript keeps the error only for the `AggregateError` causes).
struct ReleaseCandidate {
    release: Option<ZCodeBuiltinRelease>,
}

fn read_release_candidate(file_path: &str) -> Option<ReleaseCandidate> {
    let bytes = match read_if_exists(Path::new(file_path)) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return None,
        Err(_) => return Some(ReleaseCandidate { release: None }),
    };
    let decoded = serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes))
        .map_err(ProviderNodeError::from)
        .and_then(|value| decode_zcode_builtin_release(&value));
    Some(ReleaseCandidate {
        release: decoded.ok(),
    })
}

fn select_release_candidate(
    bundled: Option<ReleaseCandidate>,
    active: Option<ReleaseCandidate>,
) -> Result<ZCodeBuiltinRelease, ProviderNodeError> {
    let bundled_release = bundled
        .as_ref()
        .and_then(|candidate| candidate.release.as_ref());
    let active_release = active
        .as_ref()
        .and_then(|candidate| candidate.release.as_ref());
    if let (Some(bundled_release), Some(active_release)) = (bundled_release, active_release)
        && bundled_release.revision == active_release.revision
        && serialize_zcode_builtin_release(bundled_release)?
            != serialize_zcode_builtin_release(active_release)?
    {
        // A conflict at the same revision means the active cache is stale; it must not keep the
        // trusted bundled release from starting. The caller replaces the active file atomically
        // once it can write.
        return Ok(bundled_release.clone());
    }
    let mut newest: Option<&ZCodeBuiltinRelease> = None;
    for candidate in [bundled_release, active_release].into_iter().flatten() {
        if newest.is_none_or(|current| candidate.revision > current.revision) {
            newest = Some(candidate);
        }
    }
    match newest {
        Some(release) => Ok(release.clone()),
        // `AggregateError(errors, message)`: the message is the error's text, the causes ride
        // along in `errors`, which no caller reads.
        None => Err(ProviderNodeError::failed(
            "Bundled 与 Active ZCode Built-in Release 均不可用",
        )),
    }
}

fn snapshot_from_release(
    release: &ZCodeBuiltinRelease,
    source_key: &str,
) -> ProviderConfigLayerSnapshot {
    ProviderConfigLayerSnapshot {
        revision: format!("zcode-builtin:{}:{source_key}", release.revision),
        providers: release.config.providers.clone(),
        provider_templates: Some(release.config.provider_templates.clone()),
        models: release.config.model_config_rules.clone(),
        provider_order: None,
        default_model_selection: None,
    }
}

fn signature_of(release: &ZCodeBuiltinRelease) -> Result<String, ProviderNodeError> {
    Ok(format!(
        "{}:{}",
        release.revision,
        serialize_zcode_builtin_release(release)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let base = exe
            .parent()
            .expect("the test executable lives in a directory");
        base.join(format!("q3-builtin-source-{name}-{}", std::process::id()))
    }

    fn release_text(revision: i64) -> String {
        zc_json::stringify::to_string(&json!({
            "schemaVersion": 1,
            "revision": revision,
            "config": {
                "providerConfigRules": {"templateRules": [], "providerRules": []},
                "modelConfigRules": {
                    "modelRules": [], "modelApiRules": [], "providerSiteRules": [],
                    "templateModelRules": [], "builtinProviderModelRules": []
                }
            }
        }))
    }

    #[test]
    fn the_newer_candidate_wins_and_is_materialized_into_the_active_cache() {
        let dir = scratch_dir("select");
        fs::create_dir_all(&dir).expect("the scratch directory is created");
        let bundled = dir.join("bundled.json");
        let active = dir.join("cache").join("active.json");
        fs::write(&bundled, release_text(5)).expect("the bundled file is written");
        let source = NodeZCodeBuiltinProviderConfigSource::new(
            NodeZCodeBuiltinProviderConfigSourceOptions {
                bundled_file_path: bundled.to_string_lossy().into_owned(),
                active_file_path: Some(active.to_string_lossy().into_owned()),
                watch: Some(false),
            },
        )
        .expect("the source builds");
        let cancel = CancelToken::new();
        let snapshot = source.read(&cancel).expect("the bundled release is read");
        assert!(snapshot.revision.starts_with("zcode-builtin:5:"));
        assert!(active.exists(), "the active cache is materialized");
        let newer = decode_zcode_builtin_release(
            &serde_json::from_str(&release_text(6)).expect("the release text is JSON"),
        )
        .expect("the release decodes");
        assert_eq!(
            source
                .apply_remote_release(&newer, &cancel)
                .expect("the release applies"),
            ApplyZCodeBuiltinReleaseResult::Updated
        );
        assert_eq!(
            source
                .apply_remote_release(&newer, &cancel)
                .expect("the release applies"),
            ApplyZCodeBuiltinReleaseResult::Unchanged
        );
        assert!(
            source
                .read(&cancel)
                .expect("the cache is read")
                .revision
                .starts_with("zcode-builtin:6:")
        );
        source.dispose();
    }

    #[test]
    fn a_missing_bundled_and_active_release_fails() {
        let error = select_release_candidate(None, None).expect_err("nothing to select");
        assert_eq!(
            error.to_string(),
            "Bundled 与 Active ZCode Built-in Release 均不可用"
        );
    }
}
