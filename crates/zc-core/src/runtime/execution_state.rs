//! Port of `apps/zcode-cli/packages/core/src/runtime/execution-state.ts` (82 lines): the
//! runtime's permission mode and plan flag, their persistence and their change.
//!
//! WAITS ON: `AgentRuntime` and its lock (runtime/agent_runtime.rs, lane t5) with the methods
//! `append_event`, `create_event`, `read_session_target_for_context`
//! (runtime/internal_methods.rs, lane t5), all of which wait on the items listed in
//! runtime/internal.rs. Written, not compiled.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this.x` is `runtime.lock().x`, one lock per stretch
//! between two awaits; every await (`saveSessionEntry`, the goal read, `appendEvent`) runs with
//! the lock released. The inline input and cause objects are [`ExecutionStateChangeInput`] and
//! [`ExecutionStateChangeCause`]. `Date.now()` is the runtime's `now`.

#[cfg(any())]
mod unverified {
    use serde_json::{Map, Value, json};
    use zc_contracts::events::session_events::SessionEventType;
    use zc_contracts::interfaces::session_store_port::{
        SESSION_ENTRY_EXECUTION_STATE, SessionEntryInfo, SessionEntryTime,
        SessionStoreOptionalMethod,
    };
    use zc_contracts::interfaces::shared::SessionId;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_shared::execution_state::{
        ExecutionState, ExecutionStateInput, resolve_execution_state,
    };

    use super::agent_runtime::AgentRuntime;
    use super::internal_methods::AgentRuntimeCoreMethods;
    use super::permission_grant_recovery::{
        recover_pending_permission_grant, unpublished_permission_grants_has,
    };
    use super::types::RuntimeError;

    /// The `input` of `applyRuntimeExecutionState`.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct ExecutionStateChangeInput {
        /// The requested mode.
        pub mode: Option<String>,
        /// The requested plan flag.
        pub plan_enabled: Option<bool>,
    }

    /// `cause.source`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ExecutionStateChangeSource {
        /// `"command"`
        Command,
        /// `"tool"`
        Tool,
    }

    impl ExecutionStateChangeSource {
        fn as_str(self) -> &'static str {
            match self {
                ExecutionStateChangeSource::Command => "command",
                ExecutionStateChangeSource::Tool => "tool",
            }
        }
    }

    /// The `cause` of `applyRuntimeExecutionState`.
    #[derive(Debug, Clone)]
    pub struct ExecutionStateChangeCause {
        /// What asked for the change.
        pub source: ExecutionStateChangeSource,
        /// The tool call that asked.
        pub tool_call_id: Option<String>,
        /// The trace.
        pub trace_context: Option<TraceContext>,
    }

    /// `readRuntimeExecutionState(runtime)`.
    pub fn read_runtime_execution_state(runtime: &AgentRuntime) -> ExecutionState {
        let internal = runtime.lock();
        resolve_execution_state(
            &ExecutionStateInput {
                mode: internal.config.mode.clone(),
                plan_enabled: internal.config.plan_enabled,
            },
            None,
        )
    }

    /// `persistExecutionState(runtime, state = readRuntimeExecutionState(runtime))`.
    pub fn persist_execution_state(
        runtime: &AgentRuntime,
        state: Option<ExecutionState>,
    ) -> Result<(), RuntimeError> {
        let state = state.unwrap_or_else(|| read_runtime_execution_state(runtime));
        let (persisted, session_store, session_id, now) = {
            let internal = runtime.lock();
            (
                internal.session_persisted,
                internal.session_store.clone(),
                internal.session_id.clone(),
                internal.now.clone(),
            )
        };
        let Some(session_store) = session_store.filter(|store| {
            persisted && store.implements(SessionStoreOptionalMethod::SaveSessionEntry)
        }) else {
            return Ok(());
        };
        session_store.save_session_entry(&build_execution_state_entry(
            &session_id,
            &state,
            now(),
        ))?;
        Ok(())
    }

    /// `buildExecutionStateEntry(sessionId, state)`; `timestamp` is `Date.now()` of the caller.
    pub fn build_execution_state_entry(
        session_id: &SessionId,
        state: &ExecutionState,
        timestamp: i64,
    ) -> SessionEntryInfo {
        SessionEntryInfo {
            id: format!("{session_id}:runtime-execution-state"),
            session_id: session_id.clone(),
            type_: SESSION_ENTRY_EXECUTION_STATE.to_string(),
            touch_session: Some(false),
            time: SessionEntryTime {
                created: timestamp,
                updated: timestamp,
            },
            data: serde_json::to_value(state).unwrap_or(Value::Null),
        }
    }

    /// `applyRuntimeExecutionState(runtime, input, cause)`: permission and plan are one
    /// consumed state; a failed save publishes no success snapshot and changes no memory early.
    pub fn apply_runtime_execution_state(
        runtime: &AgentRuntime,
        input: ExecutionStateChangeInput,
        cause: ExecutionStateChangeCause,
    ) -> Result<ExecutionState, RuntimeError> {
        if runtime.lock().permission_full_access_pending == Some(true) {
            return Err(RuntimeError::new(
                "Permission update is busy; retry mode change",
            ));
        }
        if unpublished_permission_grants_has(runtime) {
            recover_pending_permission_grant(runtime)?;
        }
        let previous = read_runtime_execution_state(runtime);
        let next = resolve_execution_state(
            &ExecutionStateInput {
                mode: input.mode,
                plan_enabled: input.plan_enabled,
            },
            Some(previous.clone()),
        );
        if next.mode == previous.mode && next.plan_enabled == previous.plan_enabled {
            return Ok(next);
        }
        if next.plan_enabled && !previous.plan_enabled {
            let trace = cause
                .trace_context
                .clone()
                .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
            let goal = runtime.read_session_target_for_context(&trace)?;
            if goal.as_ref().is_some_and(|goal| goal.status == "active") {
                return Err(RuntimeError::new(
                    "Plan and Goal cannot be active at the same time.",
                ));
            }
        }
        persist_execution_state(runtime, Some(next.clone()))?;
        let trace = {
            let mut internal = runtime.lock();
            internal.config.mode = Some(next.mode.as_str().to_string());
            internal.config.plan_enabled = Some(next.plan_enabled);
            if previous.plan_enabled != next.plan_enabled {
                internal.needs_plan_mode_exit_reminder = !next.plan_enabled;
            }
            cause
                .trace_context
                .clone()
                .unwrap_or_else(|| internal.root_trace_context.clone())
        };
        let mut payload: Map<String, Value> = match serde_json::to_value(&next) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        };
        payload.insert("previousMode".to_string(), json!(previous.mode));
        payload.insert(
            "previousPlanEnabled".to_string(),
            json!(previous.plan_enabled),
        );
        payload.insert("source".to_string(), json!(cause.source.as_str()));
        if let Some(tool_call_id) = cause.tool_call_id.as_ref().filter(|id| !id.is_empty()) {
            payload.insert("toolCallId".to_string(), json!(tool_call_id));
        }
        let event = runtime.create_event(
            SessionEventType::SessionModeChanged,
            Value::Object(payload),
            &trace,
        )?;
        runtime.append_event(event, &trace)?;
        Ok(next)
    }
}
