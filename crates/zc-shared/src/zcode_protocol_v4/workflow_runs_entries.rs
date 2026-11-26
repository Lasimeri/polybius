//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-entries.ts`: how birth facts
//! are read: how the strings a script author writes land in an actor entry under the wire
//! bounds.
//!
//! Split out of workflow-runs-reducer.ts (the main file's max-lines gate), the same precedent as
//! -caps.ts / -eviction.ts / -started.ts and the same discipline: pure functions, no clock, no
//! I/O.
//!
//! These bounds are not display budgets but **safety bounds**. Names and phase names are built
//! arbitrarily by script authors (`agent("reader-" + paths.join("+"))`, `phase("check " +
//! file)`), the CLI does not validate outgoing frames, and the renderer validates every frame
//! strictly: on 2026-09-04 a subagent name of 131 characters made every frame of the parent
//! session after that actor appeared (online / recovery / initial snapshot) be rejected, and
//! the subscription died permanently with `fault.subscription.recoveryFailed`. So the producer
//! clips to the schema bounds and the wire is always valid; the full value stays in the journal.
//!
//! Difference from the TypeScript: an ordinal is a `u64`, so a ref whose `ordinal` is not a
//! non-negative integer number cannot be located (the TypeScript accepts any number).

use serde_json::Value;
use zc_json::utf16;

use super::workflow_runs::{WORKFLOW_RUNS_LIMITS, WorkflowRunActor, WorkflowRunActorStatus};

/// The engine's `InstanceRef` / `ActorRef` shape: site id times ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorkflowInstanceRef {
    /// The site id.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: u64,
}

/// Mints one actor entry. The two call sites must be **word for word the same shape**:
/// `actor-created`, and `node-dispatched` carrying birth facts (the activation of
/// workflow-runs-eviction.ts); one subagent growing two kinds of entries by its arrival path
/// would be two records that do not match in a cold replay.
///
/// `status` gets a placeholder: the following `with_derived_workflow_actor_statuses`
/// recomputes it from the nodes and the run's terminal state.
pub fn workflow_actor_entry(
    reference: &WorkflowInstanceRef,
    name: Option<&Value>,
    phase_name: Option<String>,
    session_id: Option<String>,
    model: Option<&Value>,
) -> WorkflowRunActor {
    WorkflowRunActor {
        site_id: reference.site_id.clone(),
        ordinal: reference.ordinal,
        name: bounded_actor_name(non_empty_string(name).as_deref()),
        session_id: session_id.filter(|id| !id.is_empty()),
        status: WorkflowRunActorStatus::Waiting,
        phase_name,
        model: bounded_actor_model(non_empty_string(model)),
    }
}

/// The wire bound of the subagent model: beyond it the **whole value is dropped** rather than
/// truncated: a truncated canonical string is another (nonexistent) model, a lie when drawn;
/// absence merely falls back to the "runs on the run's subagent model" cell.
fn bounded_actor_model(model: Option<String>) -> Option<String> {
    model.filter(|model| utf16::len(model) <= WORKFLOW_RUNS_LIMITS.max_subagent_model_length)
}

/// The wire bound of a subagent display name (see the subscription failure in the header).
pub fn bounded_actor_name(name: Option<&str>) -> Option<String> {
    name.map(|name| utf16::slice(name, 0, WORKFLOW_RUNS_LIMITS.max_actor_name_length as i64))
}

/// The wire bound of an instance's birth phase name (docs/dynamic-workflow/presentation.md).
/// The same family and reason as [`bounded_actor_name`], but **truncated directly, without an
/// ellipsis**: this field is not text for people but a join key, and the UI's
/// `phaseNameMatches` joins a truncated name back to the display phase by prefix.
pub fn bounded_phase_name(name: Option<&str>) -> Option<String> {
    name.map(|name| utf16::slice(name, 0, WORKFLOW_RUNS_LIMITS.max_phase_name_length as i64))
}

/// How a session id is read off the wire: a non-empty string within the bound is taken as is,
/// anything else counts as absent. **Not truncated**, for the same reason as the subagent model
/// string: a shortened id points at another session; better not to recognize it.
pub fn bounded_session_id(value: Option<&Value>) -> Option<String> {
    non_empty_string(value)
        .filter(|text| utf16::len(text) <= WORKFLOW_RUNS_LIMITS.max_session_id_length)
}

/// An empty string counts as absent: the wire knows only "key present" and "key absent".
pub fn non_empty_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// The site id times ordinal of a ref; `None` when either is missing.
pub fn workflow_instance_ref(value: Option<&Value>) -> Option<WorkflowInstanceRef> {
    let Some(Value::Object(record)) = value else {
        return None;
    };
    let site_id = non_empty_string(record.get("siteId"))?;
    let ordinal = record.get("ordinal")?.as_u64()?;
    Some(WorkflowInstanceRef { site_id, ordinal })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn entries_are_bounded() {
        let reference =
            workflow_instance_ref(Some(&json!({"siteId": "s", "ordinal": 2}))).expect("ref");
        let actor = workflow_actor_entry(
            &reference,
            Some(&json!("n".repeat(200))),
            Some("phase".to_string()),
            Some(String::new()),
            Some(&json!("m".repeat(257))),
        );
        assert_eq!(actor.name.as_deref().map(utf16::len), Some(128));
        assert_eq!(actor.session_id, None);
        assert_eq!(actor.model, None);
        assert_eq!(actor.status, WorkflowRunActorStatus::Waiting);
        assert_eq!(
            bounded_phase_name(Some(&"p".repeat(300))).map(|name| name.len()),
            Some(128)
        );
        assert_eq!(bounded_session_id(Some(&json!("x".repeat(257)))), None);
        assert_eq!(
            bounded_session_id(Some(&json!("abc"))),
            Some("abc".to_string())
        );
        assert_eq!(
            workflow_instance_ref(Some(&json!({"siteId": "", "ordinal": 1}))),
            None
        );
        assert_eq!(workflow_instance_ref(Some(&json!(["s", 1]))), None);
        assert_eq!(non_empty_string(Some(&json!(""))), None);
    }
}
