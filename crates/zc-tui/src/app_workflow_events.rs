//! Port of `apps/zcode-cli/packages/tui/src/app-workflow-events.ts`: the bridge from session
//! events to the workflow runs mirror (the dynamic workflow case of the reducer calls only this
//! function).
//!
//! The original assigns the bounded contracts payload to the shared envelope type as a compile
//! time check; here the payload is read into [`WorkflowRunProgressEnvelope`] with serde (a
//! payload that is not an envelope is the empty envelope, which the shared reducer ignores).

use serde_json::Value;
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;

use crate::app_events::SessionEventHandlers;
use crate::app_workflow_mirror::apply_workflow_progress_to_mirror;

/// `WorkflowMirrorSetter`: the mirror's setter takes an updater of the current mirror.
pub type WorkflowMirrorUpdater = Box<
    dyn FnOnce(
        crate::app_workflow_mirror::TuiWorkflowMirror,
    ) -> crate::app_workflow_mirror::TuiWorkflowMirror,
>;

/// One `dynamic_workflow_run_progress` event reduced into the mirror. The projection side
/// (bootstrap's `onDynamicWorkflowRunProgress`) calls the **same** shared reducer, so the TUI and
/// the desktop cannot compute different states from the same events.
pub fn apply_workflow_progress_event(payload: &Value, handlers: &mut dyn SessionEventHandlers) {
    if !handlers.has_workflow_mirror() {
        return;
    }
    let envelope: WorkflowRunProgressEnvelope =
        serde_json::from_value(payload.clone()).unwrap_or_default();
    handlers.set_workflow_mirror(Box::new(move |current| {
        apply_workflow_progress_to_mirror(current, &envelope)
    }));
}
