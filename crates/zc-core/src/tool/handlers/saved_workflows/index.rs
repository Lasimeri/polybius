//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/index.ts` (33
//! lines): the module barrel of saved workflows.
//!
//! Differences: the option objects of the store functions are named structs, exported beside
//! the functions (`ResolveSavedWorkflowOptions`, `ListSavedWorkflowsOptions`,
//! `SaveSavedWorkflowOptions`, `SavedWorkflowSaveResult`, `SavedWorkflowLookupOptions`,
//! `FindSavedWorkflowShadowingOptions`, `MoveSavedWorkflowOptions`).

pub use super::frontmatter::{
    SAVED_WORKFLOW_SENTINEL, SavedWorkflowParseErrorReason, SavedWorkflowParseResult,
    parse_saved_workflow, serialize_saved_workflow,
};

pub use super::store::{
    FindSavedWorkflowShadowingOptions, ListSavedWorkflowsOptions, MoveSavedWorkflowOptions,
    ResolveSavedWorkflowOptions, ResolvedSavedWorkflow, SaveSavedWorkflowOptions,
    SavedWorkflowListResult, SavedWorkflowLookupOptions, SavedWorkflowMoveResult,
    SavedWorkflowResolveFailure, SavedWorkflowResolveResult, SavedWorkflowRoot,
    SavedWorkflowRootsOptions, SavedWorkflowSaveResult, find_saved_workflow_shadowing,
    list_saved_workflows, move_saved_workflow, resolve_saved_workflow, save_saved_workflow,
    saved_workflow_exists, saved_workflow_file_name, saved_workflow_path, saved_workflow_root,
    saved_workflow_roots,
};

pub use super::args::{WorkflowArgsValidation, validate_workflow_args};
