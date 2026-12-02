//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-policy.ts` (63 lines): the
//! workspace hook policy provider and its in-memory implementation.
//!
//! Differences (docs/PORTING.md section 5):
//! - `getPolicy` may throw in the TypeScript (the coordinator catches it), so the trait method
//!   returns `Result`; a schema rejection is the [`ContractsError`] of `parse_as`.
//! - A listener is an `Arc` closure; the `Set` of listeners is a `Vec` in insertion order that
//!   holds one `Arc` once (`Arc::ptr_eq` is JavaScript's identity), and the unsubscribe function
//!   removes it by the same identity.
//! - The provider's state lives behind one mutex; listeners are copied out and called after it
//!   is released, in insertion order.
//! - `DEFAULT_POLICY` (`Object.freeze`) is a `LazyLock`; `samePolicy` compares the
//!   `JSON.stringify` texts like the TypeScript.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use zc_contracts::errors::index::{ContractsError, parse_as};
use zc_contracts::hooks::workspace_hook_trust_store::{
    WorkspaceHookPolicy, workspace_hook_policy_schema,
};

static DEFAULT_POLICY: LazyLock<WorkspaceHookPolicy> =
    LazyLock::new(|| WorkspaceHookPolicy::UserDecides {
        policy_revision: "builtin:user-decides:v1".to_string(),
    });

/// `WorkspaceHookPolicyChange`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceHookPolicyChange {
    /// The workspace whose policy changed; absent when the default changed.
    pub workspace_identity: Option<String>,
    /// The policy that now applies.
    pub policy: WorkspaceHookPolicy,
}

/// The listener of [`WorkspaceHookPolicyProvider::subscribe`].
pub type WorkspaceHookPolicyListener = Arc<dyn Fn(&WorkspaceHookPolicyChange) + Send + Sync>;

/// `WorkspaceHookPolicyProvider`.
pub trait WorkspaceHookPolicyProvider: Send + Sync {
    /// The policy of a workspace.
    fn get_policy(&self, workspace_identity: &str) -> Result<WorkspaceHookPolicy, ContractsError>;
    /// Adds a listener of policy changes; the returned function removes it.
    fn subscribe(&self, listener: WorkspaceHookPolicyListener) -> Box<dyn FnOnce() + Send>;
}

struct PolicyState {
    default_policy: WorkspaceHookPolicy,
    policies: HashMap<String, WorkspaceHookPolicy>,
    listeners: Vec<WorkspaceHookPolicyListener>,
}

/// `InMemoryWorkspaceHookPolicyProvider`.
pub struct InMemoryWorkspaceHookPolicyProvider {
    state: Arc<Mutex<PolicyState>>,
}

fn parse_policy(policy: &WorkspaceHookPolicy) -> Result<WorkspaceHookPolicy, ContractsError> {
    let value =
        serde_json::to_value(policy).map_err(|error| ContractsError::Failed(error.to_string()))?;
    parse_as(&workspace_hook_policy_schema(), &value)
}

fn lock(state: &Mutex<PolicyState>) -> MutexGuard<'_, PolicyState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl InMemoryWorkspaceHookPolicyProvider {
    /// `new InMemoryWorkspaceHookPolicyProvider(defaultPolicy = DEFAULT_POLICY)`.
    pub fn new(default_policy: Option<WorkspaceHookPolicy>) -> Result<Self, ContractsError> {
        let default_policy =
            parse_policy(&default_policy.unwrap_or_else(|| DEFAULT_POLICY.clone()))?;
        Ok(InMemoryWorkspaceHookPolicyProvider {
            state: Arc::new(Mutex::new(PolicyState {
                default_policy,
                policies: HashMap::new(),
                listeners: Vec::new(),
            })),
        })
    }

    /// `setWorkspacePolicy`.
    pub fn set_workspace_policy(
        &self,
        workspace_identity: &str,
        policy: &WorkspaceHookPolicy,
    ) -> Result<(), ContractsError> {
        let next = parse_policy(policy)?;
        let listeners = {
            let mut state = lock(&self.state);
            if same_policy(state.policies.get(workspace_identity), &next) {
                return Ok(());
            }
            state
                .policies
                .insert(workspace_identity.to_string(), next.clone());
            state.listeners.clone()
        };
        emit(
            &listeners,
            &WorkspaceHookPolicyChange {
                workspace_identity: Some(workspace_identity.to_string()),
                policy: next,
            },
        );
        Ok(())
    }

    /// `clearWorkspacePolicy`.
    pub fn clear_workspace_policy(&self, workspace_identity: &str) {
        let (listeners, policy) = {
            let mut state = lock(&self.state);
            if state.policies.remove(workspace_identity).is_none() {
                return;
            }
            (state.listeners.clone(), state.default_policy.clone())
        };
        emit(
            &listeners,
            &WorkspaceHookPolicyChange {
                workspace_identity: Some(workspace_identity.to_string()),
                policy,
            },
        );
    }

    /// `setDefaultPolicy`.
    pub fn set_default_policy(&self, policy: &WorkspaceHookPolicy) -> Result<(), ContractsError> {
        let next = parse_policy(policy)?;
        let listeners = {
            let mut state = lock(&self.state);
            if same_policy(Some(&state.default_policy), &next) {
                return Ok(());
            }
            state.default_policy = next.clone();
            state.listeners.clone()
        };
        emit(
            &listeners,
            &WorkspaceHookPolicyChange {
                workspace_identity: None,
                policy: next,
            },
        );
        Ok(())
    }
}

impl WorkspaceHookPolicyProvider for InMemoryWorkspaceHookPolicyProvider {
    fn get_policy(&self, workspace_identity: &str) -> Result<WorkspaceHookPolicy, ContractsError> {
        let state = lock(&self.state);
        Ok(state
            .policies
            .get(workspace_identity)
            .unwrap_or(&state.default_policy)
            .clone())
    }

    fn subscribe(&self, listener: WorkspaceHookPolicyListener) -> Box<dyn FnOnce() + Send> {
        {
            let mut state = lock(&self.state);
            if !state
                .listeners
                .iter()
                .any(|known| Arc::ptr_eq(known, &listener))
            {
                state.listeners.push(listener.clone());
            }
        }
        let state = Arc::downgrade(&self.state);
        Box::new(move || {
            if let Some(state) = state.upgrade() {
                lock(&state)
                    .listeners
                    .retain(|known| !Arc::ptr_eq(known, &listener));
            }
        })
    }
}

fn emit(listeners: &[WorkspaceHookPolicyListener], change: &WorkspaceHookPolicyChange) {
    for listener in listeners {
        listener(change);
    }
}

fn same_policy(current: Option<&WorkspaceHookPolicy>, next: &WorkspaceHookPolicy) -> bool {
    let Some(current) = current else {
        return false;
    };
    match (serde_json::to_value(current), serde_json::to_value(next)) {
        (Ok(current), Ok(next)) => {
            zc_json::stringify::to_string(&current) == zc_json::stringify::to_string(&next)
        }
        _ => false,
    }
}
