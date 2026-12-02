//! Port of `apps/zcode-cli/packages/core/src/runtime/permission-grant-recovery.ts` (14 lines):
//! the recovery action of a permission grant whose transaction is committed but whose event is
//! not yet published. No second copy of the permissions or the queue is kept.
//!
//! WAITS ON: `AgentRuntime` (runtime/agent_runtime.rs, lane t5), which waits on the items listed
//! in runtime/internal.rs. Written, not compiled.
//!
//! Mapping: the module-level `WeakMap<AgentRuntimeInternal, ...>` is a process-wide map keyed by
//! the runtime's address, behind a mutex locked only for lookup, insert and removal (PORTING.md
//! section 9); `AgentRuntime`'s `Drop` removes its entry, which is what the `WeakMap` does when
//! the runtime is collected. The map is reached through the functions below (`get`, `set`,
//! `has`, `delete` of the original); `recover` is a blocking closure.

#[cfg(any())]
mod unverified {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};

    use super::agent_runtime::AgentRuntime;
    use super::types::RuntimeError;

    /// One entry of `unpublishedPermissionGrants`.
    #[derive(Clone)]
    pub struct UnpublishedPermissionGrant {
        /// The interaction of the grant.
        pub interaction_id: String,
        /// Publishes the committed grant; resolves with the interaction id.
        pub recover: Arc<dyn Fn() -> Result<String, RuntimeError> + Send + Sync>,
    }

    /// `unpublishedPermissionGrants`.
    fn unpublished_permission_grants() -> &'static Mutex<HashMap<usize, UnpublishedPermissionGrant>>
    {
        static GRANTS: OnceLock<Mutex<HashMap<usize, UnpublishedPermissionGrant>>> =
            OnceLock::new();
        GRANTS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn key(runtime: &AgentRuntime) -> usize {
        runtime as *const AgentRuntime as usize
    }

    /// `unpublishedPermissionGrants.get(runtime)`.
    pub fn unpublished_permission_grants_get(
        runtime: &AgentRuntime,
    ) -> Option<UnpublishedPermissionGrant> {
        unpublished_permission_grants()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&key(runtime))
            .cloned()
    }

    /// `unpublishedPermissionGrants.set(runtime, grant)`.
    pub fn unpublished_permission_grants_set(
        runtime: &AgentRuntime,
        grant: UnpublishedPermissionGrant,
    ) {
        unpublished_permission_grants()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key(runtime), grant);
    }

    /// `unpublishedPermissionGrants.has(runtime)`.
    pub fn unpublished_permission_grants_has(runtime: &AgentRuntime) -> bool {
        unpublished_permission_grants()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&key(runtime))
    }

    /// `unpublishedPermissionGrants.delete(runtime)`.
    pub fn unpublished_permission_grants_delete(runtime: &AgentRuntime) -> bool {
        unpublished_permission_grants()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&key(runtime))
            .is_some()
    }

    /// `recoverPendingPermissionGrant(runtime)`: runs the recovery action, if any, with the map
    /// unlocked.
    pub fn recover_pending_permission_grant(runtime: &AgentRuntime) -> Result<(), RuntimeError> {
        if let Some(grant) = unpublished_permission_grants_get(runtime) {
            (grant.recover)()?;
        }
        Ok(())
    }
}
