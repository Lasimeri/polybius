//! Port of
//! `apps/zcode-cli/packages/core/src/runtime/helpers/persisted-remote-session-path-repair.ts`:
//! old remote sessions stored the workspace identity as the working directory, or appended it to
//! the real workspace path; the two known polluted forms are repaired, everything else that
//! holds the identity is reported as corruption.
//!
//! `RemoteSessionPathRepairStore` (the original's `Pick<SessionStorePort, "getSession"> & {
//! repairRemoteSessionPaths? }`) is a trait with a blanket implementation for every
//! `SessionStorePort`; the optional method's presence is
//! [`RemoteSessionPathRepairStore::has_repair_remote_session_paths`]. The original's
//! `try`/`catch` is spelled out: every store failure goes to `onPersistenceFailure` and the
//! in-memory repair is returned, every corruption error is returned as `Err`. The failures
//! the original creates itself are `PortError::failed` with the original's message.

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    RepairRemoteSessionPathsInput, SessionInfo, SessionStoreOptionalMethod, SessionStorePort,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_json::number::is_js_whitespace;
use zc_shared::remote_workspace_identity::parse_remote_workspace_identity;

/// `REMOTE_SESSION_PATH_CORRUPTION_REASON`.
pub const REMOTE_SESSION_PATH_CORRUPTION_REASON: &str = "remote_session_workspace_path_corrupted";

/// `PathFieldResolution`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathFieldResolution {
    Clean,
    Repair,
    Unrelated,
    Unsafe,
}

/// `RemoteSessionPathRepairStore`: what the repair reads and writes.
pub trait RemoteSessionPathRepairStore {
    /// `getSession`.
    fn get_session(&self, session_id: &SessionId) -> Result<Option<SessionInfo>, PortError>;
    /// Whether `repairRemoteSessionPaths` exists.
    fn has_repair_remote_session_paths(&self) -> bool;
    /// `repairRemoteSessionPaths`: a compare-and-set of the two path fields.
    fn repair_remote_session_paths(
        &self,
        input: &RepairRemoteSessionPathsInput,
    ) -> Result<bool, PortError>;
}

impl<T: SessionStorePort + ?Sized> RemoteSessionPathRepairStore for T {
    fn get_session(&self, session_id: &SessionId) -> Result<Option<SessionInfo>, PortError> {
        SessionStorePort::get_session(self, session_id)
    }

    fn has_repair_remote_session_paths(&self) -> bool {
        self.implements(SessionStoreOptionalMethod::RepairRemoteSessionPaths)
    }

    fn repair_remote_session_paths(
        &self,
        input: &RepairRemoteSessionPathsInput,
    ) -> Result<bool, PortError> {
        SessionStorePort::repair_remote_session_paths(self, input)
    }
}

/// The `options` of [`repair_persisted_remote_session_paths`].
#[derive(Clone, Copy, Default)]
pub struct RepairPersistedRemoteSessionPathsOptions<'a> {
    /// Told about a repair that could not be persisted.
    pub on_persistence_failure: Option<&'a dyn Fn(&PortError)>,
}

/// `buildKnownPollutedPath`: the workspace path with the identity appended.
fn build_known_polluted_path(workspace_path: &str, workspace_identity: &str) -> String {
    if workspace_path == "/" {
        format!("/{workspace_identity}")
    } else {
        format!("{workspace_path}/{workspace_identity}")
    }
}

/// `resolvePathField`.
fn resolve_path_field(
    value: &str,
    workspace_path: &str,
    workspace_identity: &str,
) -> PathFieldResolution {
    if value == workspace_path {
        return PathFieldResolution::Clean;
    }
    if value == workspace_identity
        || value == build_known_polluted_path(workspace_path, workspace_identity)
    {
        return PathFieldResolution::Repair;
    }
    if value.contains(workspace_identity) {
        PathFieldResolution::Unsafe
    } else {
        PathFieldResolution::Unrelated
    }
}

/// The context of a corruption error: directory, path, reason, session id, identity (absent
/// values are left out, as `undefined` is by `JSON.stringify`).
fn corruption_context(
    directory: Option<&str>,
    path: Option<&str>,
    session_id: &str,
    workspace_identity: Option<&str>,
) -> Map<String, Value> {
    let mut context = Map::new();
    if let Some(directory) = directory {
        context.insert("directory".to_string(), json!(directory));
    }
    if let Some(path) = path {
        context.insert("path".to_string(), json!(path));
    }
    context.insert(
        "reason".to_string(),
        json!(REMOTE_SESSION_PATH_CORRUPTION_REASON),
    );
    context.insert("sessionId".to_string(), json!(session_id));
    if let Some(workspace_identity) = workspace_identity {
        context.insert("workspaceIdentity".to_string(), json!(workspace_identity));
    }
    context
}

/// A recoverable `session_corrupted` error.
fn session_corrupted(message: &str, context: Map<String, Value>) -> Box<CoreError> {
    Box::new(create_core_error(
        CoreErrorType::SessionCorrupted,
        message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// `repairPersistedRemoteSessionPaths`: the session with its known polluted paths repaired
/// (persisted when the store can), the session itself when nothing needs repair, or a
/// `session_corrupted` error when the paths cannot be repaired safely.
pub fn repair_persisted_remote_session_paths<S: RemoteSessionPathRepairStore + ?Sized>(
    session_store: &S,
    session: SessionInfo,
    options: RepairPersistedRemoteSessionPathsOptions<'_>,
) -> Result<SessionInfo, Box<CoreError>> {
    let notify = |error: &PortError| {
        if let Some(on_persistence_failure) = options.on_persistence_failure {
            on_persistence_failure(error);
        }
    };
    let workspace_identity = session
        .workspace_id
        .as_deref()
        .map(|identity| identity.trim_matches(is_js_whitespace).to_string())
        .unwrap_or_default();
    if workspace_identity.is_empty() {
        return Ok(session);
    }
    let Some(remote_workspace) = parse_remote_workspace_identity(&workspace_identity) else {
        if !workspace_identity.starts_with("remote:") {
            return Ok(session);
        }
        return Err(session_corrupted(
            "Persisted remote session workspace identity is invalid",
            corruption_context(
                Some(&session.directory),
                session.path.as_deref(),
                &session.id,
                Some(&workspace_identity),
            ),
        ));
    };
    let workspace_path = remote_workspace.workspace_path.as_str();

    let directory_resolution =
        resolve_path_field(&session.directory, workspace_path, &workspace_identity);
    let path_resolution = match &session.path {
        None => PathFieldResolution::Clean,
        Some(path) => resolve_path_field(path, workspace_path, &workspace_identity),
    };

    if directory_resolution == PathFieldResolution::Unsafe
        || path_resolution == PathFieldResolution::Unsafe
    {
        return Err(session_corrupted(
            "Remote session workspace path is corrupted and cannot be repaired safely",
            corruption_context(
                Some(&session.directory),
                session.path.as_deref(),
                &session.id,
                Some(&workspace_identity),
            ),
        ));
    }
    if directory_resolution != PathFieldResolution::Repair
        && path_resolution != PathFieldResolution::Repair
    {
        return Ok(session);
    }

    let mut repaired_session = session.clone();
    if directory_resolution == PathFieldResolution::Repair {
        repaired_session.directory = workspace_path.to_string();
    }
    if path_resolution == PathFieldResolution::Repair {
        repaired_session.path = Some(workspace_path.to_string());
    }
    let repair_input = RepairRemoteSessionPathsInput {
        session_id: session.id.clone(),
        workspace_id: workspace_identity.clone(),
        expected_directory: session.directory.clone(),
        expected_path: session.path.clone(),
        directory: repaired_session.directory.clone(),
        path: repaired_session.path.clone(),
        time_updated: session.time.updated,
    };
    if !session_store.has_repair_remote_session_paths() {
        let error = PortError::failed("Session store does not support narrow remote path repair");
        notify(&error);
        return Ok(repaired_session);
    }

    let persisted = match session_store.repair_remote_session_paths(&repair_input) {
        Ok(persisted) => persisted,
        Err(error) => {
            // Once the paths are known, a passing write failure must not block this resume;
            // the next read tries again.
            notify(&error);
            return Ok(repaired_session);
        }
    };
    let refreshed = match session_store.get_session(&session.id) {
        Ok(refreshed) => refreshed,
        Err(error) => {
            notify(&error);
            return Ok(repaired_session);
        }
    };
    if persisted {
        return Ok(refreshed.unwrap_or(repaired_session));
    }
    let Some(refreshed) = refreshed else {
        return Err(session_corrupted(
            "Remote session disappeared during path repair",
            corruption_context(None, None, &session.id, Some(&workspace_identity)),
        ));
    };

    // A missed compare-and-set means a concurrent write changed the paths or the identity: the
    // new facts are judged again, the old snapshot is never returned.
    let refreshed_identity = refreshed
        .workspace_id
        .as_deref()
        .map(|identity| identity.trim_matches(is_js_whitespace).to_string());
    if refreshed_identity.as_deref() != Some(workspace_identity.as_str()) {
        return Err(session_corrupted(
            "Remote session workspace identity changed during path repair",
            corruption_context(
                Some(&refreshed.directory),
                refreshed.path.as_deref(),
                &refreshed.id,
                refreshed_identity.as_deref(),
            ),
        ));
    }
    let refreshed_directory =
        resolve_path_field(&refreshed.directory, workspace_path, &workspace_identity);
    let refreshed_path = match &refreshed.path {
        None => PathFieldResolution::Clean,
        Some(path) => resolve_path_field(path, workspace_path, &workspace_identity),
    };
    if refreshed_directory == PathFieldResolution::Unsafe
        || refreshed_path == PathFieldResolution::Unsafe
    {
        return Err(session_corrupted(
            "Remote session workspace path changed to an unsafe value during repair",
            corruption_context(
                Some(&refreshed.directory),
                refreshed.path.as_deref(),
                &refreshed.id,
                Some(&workspace_identity),
            ),
        ));
    }
    if refreshed_directory != PathFieldResolution::Repair
        && refreshed_path != PathFieldResolution::Repair
    {
        return Ok(refreshed);
    }

    // The adapter refused the compare-and-set and the stored value is still the same known
    // polluted form: only a deterministic in-memory repair of the newest metadata is used; the
    // next cold read retries and no concurrent session fact is overwritten.
    notify(&PortError::failed(
        "Remote session path repair CAS did not match",
    ));
    let mut repaired_refreshed = refreshed;
    if refreshed_directory == PathFieldResolution::Repair {
        repaired_refreshed.directory = workspace_path.to_string();
    }
    if refreshed_path == PathFieldResolution::Repair {
        repaired_refreshed.path = Some(workspace_path.to_string());
    }
    Ok(repaired_refreshed)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const WSL: &str = "remote:wsl:Debian:dev:/home/dev/project";

    fn session(overrides: Value) -> SessionInfo {
        let mut base = json!({
            "id": "ses_remote-path-repair",
            "projectID": "proj_remote-path-repair",
            "workspaceID": WSL,
            "taskType": "interactive",
            "slug": "remote-path-repair",
            "directory": "/home/dev/project",
            "path": "/home/dev/project",
            "title": "Remote path repair",
            "version": "0.1.0",
            "time": {"created": 1, "updated": 1},
        });
        if let (Value::Object(base), Value::Object(overrides)) = (&mut base, overrides) {
            for (key, value) in overrides {
                if value.is_null() {
                    base.remove(&key);
                } else {
                    base.insert(key, value);
                }
            }
        }
        serde_json::from_value(base).expect("a session")
    }

    /// The original's `createUpdater`: the repair persists, `getSession` reads it back.
    struct Updater {
        persisted: RefCell<SessionInfo>,
        repairs: RefCell<Vec<RepairRemoteSessionPathsInput>>,
        repair_result: Option<Result<bool, PortError>>,
        read: Option<SessionInfo>,
        reads: RefCell<Vec<SessionId>>,
    }

    impl Updater {
        fn new(session: &SessionInfo) -> Updater {
            Updater {
                persisted: RefCell::new(session.clone()),
                repairs: RefCell::new(Vec::new()),
                repair_result: None,
                read: None,
                reads: RefCell::new(Vec::new()),
            }
        }
    }

    impl RemoteSessionPathRepairStore for Updater {
        fn get_session(&self, session_id: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            self.reads.borrow_mut().push(session_id.clone());
            Ok(Some(
                self.read
                    .clone()
                    .unwrap_or_else(|| self.persisted.borrow().clone()),
            ))
        }
        fn has_repair_remote_session_paths(&self) -> bool {
            true
        }
        fn repair_remote_session_paths(
            &self,
            input: &RepairRemoteSessionPathsInput,
        ) -> Result<bool, PortError> {
            self.repairs.borrow_mut().push(input.clone());
            if let Some(result) = &self.repair_result {
                return result.clone();
            }
            let mut persisted = self.persisted.borrow_mut();
            persisted.directory = input.directory.clone();
            persisted.path = input.path.clone();
            Ok(true)
        }
    }

    fn repair(store: &Updater, session: &SessionInfo) -> Result<SessionInfo, Box<CoreError>> {
        repair_persisted_remote_session_paths(
            store,
            session.clone(),
            RepairPersistedRemoteSessionPathsOptions::default(),
        )
    }

    // Ported from tests/persisted-remote-session-path-repair.test.ts.

    #[test]
    fn repairs_and_persists_the_wsl_identity_appended_paths() {
        let polluted = format!("/home/dev/project/{WSL}");
        let session = session(json!({"directory": polluted, "path": polluted}));
        let store = Updater::new(&session);
        let repaired = repair(&store, &session).unwrap();
        assert_eq!(
            store.repairs.borrow().as_slice(),
            [RepairRemoteSessionPathsInput {
                session_id: session.id.clone(),
                workspace_id: WSL.to_string(),
                expected_directory: polluted.clone(),
                expected_path: Some(polluted.clone()),
                directory: "/home/dev/project".to_string(),
                path: Some("/home/dev/project".to_string()),
                time_updated: 1,
            }]
        );
        assert_eq!(repaired.directory, "/home/dev/project");
        assert_eq!(repaired.path.as_deref(), Some("/home/dev/project"));
    }

    #[test]
    fn repairs_the_identity_only_cwd_of_ssh_sessions() {
        let identity = "remote:ssh:dev.example.com:22:dev:/srv/project";
        let session = session(
            json!({"workspaceID": identity, "directory": identity, "path": "/srv/project"}),
        );
        let store = Updater::new(&session);
        repair(&store, &session).unwrap();
        assert_eq!(
            store.repairs.borrow().as_slice(),
            [RepairRemoteSessionPathsInput {
                session_id: session.id.clone(),
                workspace_id: identity.to_string(),
                expected_directory: identity.to_string(),
                expected_path: Some("/srv/project".to_string()),
                directory: "/srv/project".to_string(),
                path: Some("/srv/project".to_string()),
                time_updated: 1,
            }]
        );
    }

    #[test]
    fn continues_with_the_in_memory_repair_when_persistence_fails() {
        let polluted = format!("/home/dev/project/{WSL}");
        let session = session(json!({"directory": polluted, "path": polluted}));
        let mut store = Updater::new(&session);
        store.repair_result = Some(Err(PortError::failed("database is locked")));
        let failures = RefCell::new(Vec::new());
        let on_failure = |error: &PortError| failures.borrow_mut().push(error.clone());
        let repaired = repair_persisted_remote_session_paths(
            &store,
            session.clone(),
            RepairPersistedRemoteSessionPathsOptions {
                on_persistence_failure: Some(&on_failure),
            },
        )
        .unwrap();
        assert_eq!(repaired.directory, "/home/dev/project");
        assert_eq!(repaired.path.as_deref(), Some("/home/dev/project"));
        assert_eq!(
            failures.borrow().as_slice(),
            [PortError::failed("database is locked")]
        );
    }

    #[test]
    fn a_cas_miss_rereads_and_keeps_a_concurrent_repair() {
        let session = session(json!({"directory": WSL, "path": WSL}));
        let concurrent = super::tests::session(json!({
            "directory": "/home/dev/project",
            "path": "/home/dev/project",
            "title": "\u{5e76}\u{53d1}\u{66f4}\u{65b0}\u{540e}\u{7684}\u{6807}\u{9898}",
            "time": {"created": 1, "updated": 99},
        }));
        let mut store = Updater::new(&session);
        store.repair_result = Some(Ok(false));
        store.read = Some(concurrent.clone());
        let repaired = repair(&store, &session).unwrap();
        assert_eq!(repaired, concurrent);
        assert_eq!(
            repaired.title,
            "\u{5e76}\u{53d1}\u{66f4}\u{65b0}\u{540e}\u{7684}\u{6807}\u{9898}"
        );
        assert_eq!(
            store.reads.borrow().as_slice(),
            std::slice::from_ref(&session.id)
        );
    }

    #[test]
    fn clean_local_and_unrelated_paths_are_unchanged() {
        let sessions = [
            session(json!({})),
            session(json!({"workspaceID": null, "directory": "C:\\project"})),
            session(json!({
                "directory": "/home/dev/project/packages/core",
                "path": "/home/dev/project/packages/core",
            })),
        ];
        for session in sessions {
            let store = Updater::new(&session);
            assert_eq!(repair(&store, &session).unwrap(), session);
            assert!(store.repairs.borrow().is_empty());
        }
    }

    #[test]
    fn ambiguous_identity_contamination_is_session_corruption() {
        let session = session(json!({"directory": format!("/unexpected/prefix/{WSL}")}));
        let store = Updater::new(&session);
        let error = repair(&store, &session).expect_err("corrupted");
        assert_eq!(error.type_, CoreErrorType::SessionCorrupted);
        let context = error.context.clone().expect("a context");
        assert_eq!(
            context.get("reason"),
            Some(&json!(REMOTE_SESSION_PATH_CORRUPTION_REASON))
        );
        assert_eq!(context.get("sessionId"), Some(&json!(session.id)));
        assert!(error.recoverable);
    }

    #[test]
    fn malformed_remote_identity_is_session_corruption() {
        let session =
            session(json!({"workspaceID": "remote:wsl:Debian", "directory": "/home/dev/project"}));
        let store = Updater::new(&session);
        let error = repair(&store, &session).expect_err("corrupted");
        assert_eq!(error.type_, CoreErrorType::SessionCorrupted);
        let context = error.context.clone().expect("a context");
        assert_eq!(
            context.get("reason"),
            Some(&json!(REMOTE_SESSION_PATH_CORRUPTION_REASON))
        );
        assert_eq!(context.get("sessionId"), Some(&json!(session.id)));
        assert!(error.recoverable);
    }
}
