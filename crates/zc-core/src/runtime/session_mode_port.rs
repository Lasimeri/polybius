//! Port of `apps/zcode-cli/packages/core/src/runtime/session-mode-port.ts` (36 lines): the
//! session mode port the runtime hands to its tools (EnterPlanMode / ExitPlanMode).
//!
//! Unwrapped in the eighth run (its callee `apply_runtime_execution_state` compiles).
//!
//! Mapping: the object literal of closures is [`RuntimeSessionModePort`], which holds a `Weak`
//! reference to the runtime (the executor that keeps the port is owned by the runtime; a strong
//! reference would be a cycle). A runtime that is gone answers like the original's absent
//! fields. A thrown `Error` crosses the port as `PortError::failed` with the same message.

use std::sync::{Arc, Weak};

use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::SessionStoreOptionalMethod;
use zc_contracts::tools::plan_mode::{
    EnterPlanModeTransitionResult, ExitPlanModeTransitionResult, SessionModePort,
    SessionModeTransitionInput,
};

use super::agent_runtime::AgentRuntime;
use super::execution_state::{
    ExecutionStateChangeCause, ExecutionStateChangeInput, ExecutionStateChangeSource,
    apply_runtime_execution_state, read_runtime_execution_state,
};

/// The port `createRuntimeSessionModePort` returns.
pub struct RuntimeSessionModePort {
    runtime: Weak<AgentRuntime>,
}

/// `createRuntimeSessionModePort(runtime)`.
pub fn create_runtime_session_mode_port(runtime: &Arc<AgentRuntime>) -> Arc<dyn SessionModePort> {
    Arc::new(RuntimeSessionModePort {
        runtime: Arc::downgrade(runtime),
    })
}

fn cause(input: Option<&SessionModeTransitionInput>) -> ExecutionStateChangeCause {
    ExecutionStateChangeCause {
        source: ExecutionStateChangeSource::Tool,
        tool_call_id: input.and_then(|input| input.tool_call_id.clone()),
        trace_context: input.and_then(|input| input.trace_context.clone()),
    }
}

/// An execution permission mode as the collaboration mode of the same string (the original
/// assigns one to the other; every permission mode is a collaboration mode).
fn collaboration_mode(
    mode: zc_shared::execution_state::ExecutionPermissionMode,
) -> CollaborationMode {
    serde_json::from_value(serde_json::Value::String(mode.as_str().to_string()))
        .expect("every execution permission mode is a collaboration mode")
}

fn gone() -> PortError {
    PortError::failed("The runtime of this session is gone")
}

impl SessionModePort for RuntimeSessionModePort {
    fn supports_permission_full_access(&self) -> Option<bool> {
        let runtime = self.runtime.upgrade()?;
        let store = runtime.lock().session_store.clone();
        Some(store.is_some_and(|store| {
            store.implements(SessionStoreOptionalMethod::CommitPermissionFullAccess)
        }))
    }

    fn get_mode(&self) -> CollaborationMode {
        self.runtime
            .upgrade()
            .and_then(|runtime| runtime.lock().config.mode)
            .unwrap_or(CollaborationMode::Build)
    }

    fn get_pre_plan_mode(&self) -> Option<CollaborationMode> {
        None
    }

    fn is_plan_enabled(&self) -> Option<bool> {
        let runtime = self.runtime.upgrade()?;
        Some(read_runtime_execution_state(&runtime).plan_enabled)
    }

    fn enter_plan_mode(
        &self,
        input: Option<&SessionModeTransitionInput>,
    ) -> Result<EnterPlanModeTransitionResult, PortError> {
        let runtime = self.runtime.upgrade().ok_or_else(gone)?;
        let previous = read_runtime_execution_state(&runtime);
        let next = apply_runtime_execution_state(
            &runtime,
            ExecutionStateChangeInput {
                mode: None,
                plan_enabled: Some(true),
            },
            cause(input),
        )
        .map_err(|error| PortError::failed(error.message()))?;
        Ok(EnterPlanModeTransitionResult {
            mode: collaboration_mode(next.mode),
            previous_mode: collaboration_mode(previous.mode),
            plan_enabled: Some(next.plan_enabled),
            previous_plan_enabled: Some(previous.plan_enabled),
        })
    }

    fn exit_plan_mode(
        &self,
        input: Option<&SessionModeTransitionInput>,
    ) -> Result<ExitPlanModeTransitionResult, PortError> {
        let runtime = self.runtime.upgrade().ok_or_else(gone)?;
        let previous = read_runtime_execution_state(&runtime);
        if !previous.plan_enabled {
            return Err(PortError::failed(
                "You are not in plan mode. This tool is only for exiting plan mode after writing a plan. If your plan was already approved, continue with implementation.",
            ));
        }

        let next = apply_runtime_execution_state(
            &runtime,
            ExecutionStateChangeInput {
                mode: None,
                plan_enabled: Some(false),
            },
            cause(input),
        )
        .map_err(|error| PortError::failed(error.message()))?;
        Ok(ExitPlanModeTransitionResult {
            mode: collaboration_mode(next.mode),
            previous_mode: collaboration_mode(previous.mode),
            plan_enabled: Some(next.plan_enabled),
            previous_plan_enabled: Some(true),
        })
    }
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `session_mode_port.*` and `execution_state.read.*`).
#[cfg(test)]
mod runtime_tests {
    use serde_json::json;

    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::execution_state::read_runtime_execution_state;
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn the_port_reads_the_runtime_execution_state() {
        for (config, plan_enabled) in [
            (AgentRuntimeConfig::default(), false),
            (
                AgentRuntimeConfig {
                    mode: Some(CollaborationMode::Plan),
                    ..AgentRuntimeConfig::default()
                },
                true,
            ),
            (
                AgentRuntimeConfig {
                    plan_enabled: Some(true),
                    ..AgentRuntimeConfig::default()
                },
                true,
            ),
        ] {
            let runtime = test_runtime(config);
            assert_eq!(
                serde_json::to_value(read_runtime_execution_state(&runtime)).unwrap(),
                json!({ "mode": "build", "planEnabled": plan_enabled })
            );
            let port = create_runtime_session_mode_port(&runtime);
            assert_eq!(port.get_mode(), CollaborationMode::Build);
            assert_eq!(port.is_plan_enabled(), Some(plan_enabled));
            assert_eq!(port.supports_permission_full_access(), Some(false));
        }
    }
}
