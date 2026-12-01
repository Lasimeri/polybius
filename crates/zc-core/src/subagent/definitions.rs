//! Port of `apps/zcode-cli/packages/core/src/subagent/definitions.ts`: the published snapshot of
//! the active agent profiles, and the per-turn holder that a new parent context may replace.
//!
//! Differences: the asynchronous loader is a blocking closure with the turn's cancel token; a
//! token that fired after the load is `PortError::Cancelled` (the original's
//! `signal.throwIfAborted()`), and a failed load is returned to the turn, which ends it (the
//! original lets the error end the turn instead of swallowing a disconnect and asking the
//! model).

use std::sync::{Arc, Mutex};

use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelReason, CancelToken};

use crate::subagent::profile::{
    AgentProfile, BuiltInSubagentModelSelectionOverrides, normalize_agent_profiles,
};

/// `AgentDefinitionsSnapshot`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentDefinitionsSnapshot {
    /// The active profiles, built-ins first.
    pub active_agents: Vec<AgentProfile>,
}

/// `GetAgentDefinitions`: reads the published snapshot; loading, overriding and removing are the
/// provider's business.
pub type GetAgentDefinitions = Arc<dyn Fn() -> AgentDefinitionsSnapshot + Send + Sync>;

/// `LoadAgentDefinitions`.
pub type LoadAgentDefinitions = Arc<
    dyn Fn(&CancelToken, &TraceContext) -> Result<AgentDefinitionsSnapshot, PortError>
        + Send
        + Sync,
>;

/// The object `createTurnAgentDefinitions` returns.
pub struct TurnAgentDefinitions {
    get_initial: GetAgentDefinitions,
    load: Option<LoadAgentDefinitions>,
    snapshot: Mutex<Option<AgentDefinitionsSnapshot>>,
}

impl TurnAgentDefinitions {
    /// The prepared snapshot, else the initial one.
    pub fn get(&self) -> AgentDefinitionsSnapshot {
        let prepared = self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        prepared.unwrap_or_else(|| (self.get_initial)())
    }

    /// Loads a new snapshot for the turn (nothing without a loader).
    pub fn prepare(&self, cancel: &CancelToken, trace: &TraceContext) -> Result<(), PortError> {
        let Some(load) = &self.load else {
            return Ok(());
        };
        let next = load(cancel, trace)?;
        if cancel.is_cancelled() {
            return Err(PortError::Cancelled(
                cancel.reason().unwrap_or(CancelReason::User),
            ));
        }
        *self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(next);
        Ok(())
    }
}

/// `createTurnAgentDefinitions`.
pub fn create_turn_agent_definitions(
    get_initial: GetAgentDefinitions,
    load: Option<LoadAgentDefinitions>,
) -> TurnAgentDefinitions {
    TurnAgentDefinitions {
        get_initial,
        load,
        snapshot: Mutex::new(None),
    }
}

/// `createAgentDefinitionsReader`: one snapshot of `normalizeAgentProfiles(profiles)`.
pub fn create_agent_definitions_reader(
    profiles: &[AgentProfile],
    built_in_model_selection_overrides: Option<&BuiltInSubagentModelSelectionOverrides>,
) -> GetAgentDefinitions {
    let snapshot = AgentDefinitionsSnapshot {
        active_agents: normalize_agent_profiles(profiles, built_in_model_selection_overrides),
    };
    Arc::new(move || snapshot.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prepared_snapshot_replaces_the_initial_one() {
        let reader = create_agent_definitions_reader(&[], None);
        let names = |snapshot: AgentDefinitionsSnapshot| -> Vec<String> {
            snapshot
                .active_agents
                .into_iter()
                .map(|profile| profile.name)
                .collect()
        };
        let plain = create_turn_agent_definitions(reader.clone(), None);
        let trace = TraceContext {
            trace_id: "trace".to_string(),
            query_id: None,
            span_id: None,
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: None,
            attributes: None,
        };
        assert!(plain.prepare(&CancelToken::new(), &trace).is_ok());
        assert_eq!(names(plain.get()), ["general-purpose", "Explore"]);
        let load: LoadAgentDefinitions =
            Arc::new(|_cancel: &CancelToken, _trace: &TraceContext| {
                Ok(AgentDefinitionsSnapshot::default())
            });
        let loaded = create_turn_agent_definitions(reader, Some(load));
        assert_eq!(names(loaded.get()).len(), 2);
        assert!(loaded.prepare(&CancelToken::new(), &trace).is_ok());
        assert!(names(loaded.get()).is_empty());
        let cancelled = CancelToken::new();
        cancelled.cancel(CancelReason::User);
        assert!(matches!(
            loaded.prepare(&cancelled, &trace),
            Err(PortError::Cancelled(_))
        ));
    }
}
