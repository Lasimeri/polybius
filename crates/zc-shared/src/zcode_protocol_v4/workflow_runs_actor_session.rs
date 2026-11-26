//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-actor-session.ts`: an actor's
//! `sessionId`, the session holding this subagent's transcript (one rule of the `workflowRuns`
//! reduction).
//!
//! It lives outside the main reduction file for the same reason as
//! workflow-runs-actor-status.ts (the main file's max-lines gate) and with the same discipline:
//! pure functions, no clock, no I/O.
//!
//! Why sessionId moves (docs/dynamic-workflow/presentation.md "Subagent transcripts"):
//! `actor-created` gives the session the run service minted for this run, but in a revised run a
//! subagent whose answers all came from import hits never created that session: a hit creates no
//! session, and those exchanges live only in the predecessor's session. The transcript panel
//! subscribes by `sessionId`, and pointing at a session that does not exist leaves only error +
//! retry; so this field must follow "where the transcript is right now" instead of staying on the
//! minted id.
//!
//! Difference from the TypeScript: the actor table is taken and returned by value (an unchanged
//! table is returned as it came).

use serde_json::{Map, Value};

use super::workflow_runs::WorkflowRunActor;
use super::workflow_runs_entries::{WorkflowInstanceRef, bounded_session_id};

/// The actor table after a node event, for the subagent it names (unchanged when nothing moved).
///
/// Only two kinds of ask events say "which session this subagent's transcript is in":
///   - **a cache-hit settlement**: a payload with `sourceSessionId` means the answer was read
///     from the predecessor's session (an import hit, or the replay of an imported row when a
///     revised run resumes); without it the answer was produced in this run, and the envelope's
///     `actorSessionId` (this run's session) is it;
///   - **a dispatch**: the subagent starts running live, and this run's session exists by now;
///     a subagent with an imported prefix has been seeded.
///
/// The last one wins. A subagent's asks settle in order, and the import divergence is monotonic:
/// import hits come first and point at the predecessor's session; from the first live dispatch on,
/// this run's session holds everything, the copied prefix included. Other events, events without
/// an actor ref (world-read), old payloads where neither id can be read, and subagents not in the
/// table: nothing changes.
pub fn actors_with_transcript_session(
    mut actors: Vec<WorkflowRunActor>,
    event_type: &str,
    payload: &Map<String, Value>,
    actor_ref: Option<&WorkflowInstanceRef>,
    envelope_session_id: Option<&str>,
) -> Vec<WorkflowRunActor> {
    let Some(actor_ref) = actor_ref else {
        return actors;
    };
    let envelope = envelope_session_id.map(|id| Value::String(id.to_string()));
    let session_id =
        if event_type == "node-settled" && payload.get("cached") == Some(&Value::Bool(true)) {
            bounded_session_id(payload.get("sourceSessionId"))
                .or_else(|| bounded_session_id(envelope.as_ref()))
        } else if event_type == "node-dispatched" {
            bounded_session_id(envelope.as_ref())
        } else {
            None
        };
    let Some(session_id) = session_id else {
        return actors;
    };
    // Unchanged entries stay as they are: the key-level delta first checks "did this one change"
    // (workflow-runs-delta.ts).
    if let Some(actor) = actors
        .iter_mut()
        .find(|actor| actor.site_id == actor_ref.site_id && actor.ordinal == actor_ref.ordinal)
        && actor.session_id.as_deref() != Some(session_id.as_str())
    {
        actor.session_id = Some(session_id);
    }
    actors
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn follows_the_transcript() {
        let actors: Vec<WorkflowRunActor> = serde_json::from_value(json!([
            {"siteId": "s", "ordinal": 0, "status": "waiting", "sessionId": "minted"}
        ]))
        .expect("actors");
        let reference = WorkflowInstanceRef {
            site_id: "s".to_string(),
            ordinal: 0,
        };
        let cached = json!({"cached": true, "sourceSessionId": "predecessor"});
        let moved = actors_with_transcript_session(
            actors.clone(),
            "node-settled",
            cached.as_object().expect("map"),
            Some(&reference),
            Some("own"),
        );
        assert_eq!(moved[0].session_id.as_deref(), Some("predecessor"));
        let dispatched = actors_with_transcript_session(
            moved,
            "node-dispatched",
            &Map::new(),
            Some(&reference),
            Some("own"),
        );
        assert_eq!(dispatched[0].session_id.as_deref(), Some("own"));
        let untouched = actors_with_transcript_session(
            actors.clone(),
            "node-executing",
            &Map::new(),
            Some(&reference),
            Some("own"),
        );
        assert_eq!(untouched, actors);
    }
}
