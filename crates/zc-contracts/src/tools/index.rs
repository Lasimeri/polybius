//! Port of `apps/zcode-cli/packages/contracts/src/tools/index.ts`: the barrel of the core tool
//! definitions.
//!
//! Differences from the TypeScript: `export type { DiffHunk, GitDiff } from "./write.js"` (the
//! explicit choice between the `DiffHunk` / `GitDiff` of write.ts and edit.ts) is an explicit
//! `pub use`, which takes precedence over the two glob re-exports; `GitDiffStatus`, the type of
//! `GitDiff.status` that both files declare, is chosen the same way.

// Re-export all tool types
pub use super::agent::*;
pub use super::apply_patch::*;
pub use super::ask_user_question::*;
pub use super::automation::*;
pub use super::bash::*;
pub use super::contract::*;
pub use super::create_workflow::*;
pub use super::edit::*;
pub use super::glob::*;
pub use super::grep::*;
pub use super::json_schema::*;
pub use super::node_repl::*;
pub use super::off_peak::*;
pub use super::plan_mode::*;
pub use super::read::*;
pub use super::read_session_context::*;
pub use super::respond_to_coordinator::*;
pub use super::send_message::*;
pub use super::skill::*;
pub use super::submit_result::*;
pub use super::target::*;
pub use super::task_output::*;
pub use super::task_stop::*;
pub use super::todo::*;
pub use super::webfetch::*;
pub use super::websearch::*;
pub use super::workflow::*;
pub use super::write::*;
// The revision entry: its name constant is read by core's dispatch, the owner rules of the
// permission service, bootstrap's actor deny list and the TUI/headless bypass.
pub use super::amend_workflow::*;
pub use super::list_saved_workflows::*;
pub use super::save_workflow::*;
pub use super::saved_workflow::*;
pub use super::workflow_settings::*;
// The discovery surface of dwf model selection: its name constant is read by core's tool
// registration and bootstrap's actor deny list; without this line consumers get neither the
// schema nor LIST_MODELS_TOOL_NAME.
pub use super::eval_workflow_snippet::*;
pub use super::get_workflow_run::*;
pub use super::list_models::*;
pub use super::list_workflow_runs::*;
// The resume entry belongs with the two introspection tools (run_id key, the same port probe
// failure); without this line consumers get neither the schema nor the
// RESUME_WORKFLOW_RUN_TOOL_NAME constant, and core's extended-name dispatch silently fails.
pub use super::resume_workflow_run::*;
// The two tool surfaces of escalation Q&A: escalate on the actor side and
// ResolveWorkflowQuestion on the main agent side. Their name constants are read by core's
// allowlist restore logic and bootstrap's actor deny list; without these two lines both
// silently fail (the same note as resume-workflow-run).
pub use super::escalate::*;
pub use super::resolve_workflow_question::*;
// Hole filling (docs/dynamic-workflow/launch.md, "The `FillWorkflowHole` tool"): its name
// constant is read by core's registration, the owner rules of the permission service, the deny
// list of workflow children and the display dispatch.
pub use super::fill_workflow_hole::*;
pub use super::performance::*;
pub use super::tool_result_metadata::*;
pub use super::workflow_observation_display::*;

// Shared types (only once to avoid duplicates)
pub use super::deferred_tool_call::*;
pub use super::tool_search::*;
pub use super::write::{DiffHunk, GitDiff, GitDiffStatus};
