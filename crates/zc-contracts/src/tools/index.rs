//! Port of `apps/zcode-cli/packages/contracts/src/tools/index.ts`: the barrel of the core tool
//! definitions.
//!
//! Differences from the TypeScript:
//! - The re-exports of tool files that no lane of wave 1 ports are still empty modules; each
//!   carries `#[allow(unused_imports)]` with that note until its file is ported.
//! - `export type { DiffHunk, GitDiff } from "./write.js"` (the explicit choice between the
//!   `DiffHunk` / `GitDiff` of write.ts and edit.ts) needs write.rs, which is not ported yet;
//!   until then the glob re-export of edit.rs provides the two names.

// Re-export all tool types
pub use super::agent::*;
#[allow(unused_imports)] // apply_patch.rs: not ported in wave 1
pub use super::apply_patch::*;
#[allow(unused_imports)] // ask_user_question.rs: not ported in wave 1
pub use super::ask_user_question::*;
pub use super::automation::*;
#[allow(unused_imports)] // bash.rs: not ported in wave 1
pub use super::bash::*;
pub use super::contract::*;
pub use super::create_workflow::*;
pub use super::edit::*;
#[allow(unused_imports)] // glob.rs: not ported in wave 1
pub use super::glob::*;
#[allow(unused_imports)] // grep.rs: not ported in wave 1
pub use super::grep::*;
pub use super::json_schema::*;
#[allow(unused_imports)] // node_repl.rs: not ported in wave 1
pub use super::node_repl::*;
pub use super::off_peak::*;
#[allow(unused_imports)] // plan_mode.rs: not ported in wave 1
pub use super::plan_mode::*;
#[allow(unused_imports)] // read.rs: not ported in wave 1
pub use super::read::*;
#[allow(unused_imports)] // read_session_context.rs: not ported in wave 1
pub use super::read_session_context::*;
#[allow(unused_imports)] // respond_to_coordinator.rs: not ported in wave 1
pub use super::respond_to_coordinator::*;
#[allow(unused_imports)] // send_message.rs: not ported in wave 1
pub use super::send_message::*;
#[allow(unused_imports)] // skill.rs: not ported in wave 1
pub use super::skill::*;
#[allow(unused_imports)] // submit_result.rs: not ported in wave 1
pub use super::submit_result::*;
pub use super::target::*;
#[allow(unused_imports)] // task_output.rs: not ported in wave 1
pub use super::task_output::*;
#[allow(unused_imports)] // task_stop.rs: not ported in wave 1
pub use super::task_stop::*;
pub use super::todo::*;
#[allow(unused_imports)] // webfetch.rs: not ported in wave 1
pub use super::webfetch::*;
pub use super::websearch::*;
#[allow(unused_imports)] // workflow.rs: not ported in wave 1
pub use super::workflow::*;
#[allow(unused_imports)] // write.rs: not ported in wave 1
pub use super::write::*;
// The revision entry: its name constant is read by core's dispatch, the owner rules of the
// permission service, bootstrap's actor deny list and the TUI/headless bypass.
#[allow(unused_imports)] // amend_workflow.rs: not ported in wave 1
pub use super::amend_workflow::*;
#[allow(unused_imports)] // list_saved_workflows.rs: not ported in wave 1
pub use super::list_saved_workflows::*;
#[allow(unused_imports)] // save_workflow.rs: not ported in wave 1
pub use super::save_workflow::*;
pub use super::saved_workflow::*;
pub use super::workflow_settings::*;
// The discovery surface of dwf model selection: its name constant is read by core's tool
// registration and bootstrap's actor deny list; without this line consumers get neither the
// schema nor LIST_MODELS_TOOL_NAME.
#[allow(unused_imports)] // eval_workflow_snippet.rs: not ported in wave 1
pub use super::eval_workflow_snippet::*;
pub use super::get_workflow_run::*;
#[allow(unused_imports)] // list_models.rs: not ported in wave 1
pub use super::list_models::*;
pub use super::list_workflow_runs::*;
// The resume entry belongs with the two introspection tools (run_id key, the same port probe
// failure); without this line consumers get neither the schema nor the
// RESUME_WORKFLOW_RUN_TOOL_NAME constant, and core's extended-name dispatch silently fails.
#[allow(unused_imports)] // resume_workflow_run.rs: not ported in wave 1
pub use super::resume_workflow_run::*;
// The two tool surfaces of escalation Q&A: escalate on the actor side and
// ResolveWorkflowQuestion on the main agent side. Their name constants are read by core's
// allowlist restore logic and bootstrap's actor deny list; without these two lines both
// silently fail (the same note as resume-workflow-run).
#[allow(unused_imports)] // escalate.rs: not ported in wave 1
pub use super::escalate::*;
#[allow(unused_imports)] // resolve_workflow_question.rs: not ported in wave 1
pub use super::resolve_workflow_question::*;
// Hole filling (docs/dynamic-workflow/launch.md, "The `FillWorkflowHole` tool"): its name
// constant is read by core's registration, the owner rules of the permission service, the deny
// list of workflow children and the display dispatch.
#[allow(unused_imports)] // deferred_tool_call.rs: not ported in wave 1
pub use super::deferred_tool_call::*;
#[allow(unused_imports)] // fill_workflow_hole.rs: not ported in wave 1
pub use super::fill_workflow_hole::*;
pub use super::performance::*;
pub use super::tool_result_metadata::*;
pub use super::tool_search::*;
pub use super::workflow_observation_display::*;
