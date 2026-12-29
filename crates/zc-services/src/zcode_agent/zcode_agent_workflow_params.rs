//! Port of `packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts` (68 lines).
//!
//! The parameters of the agent service's calls about saved workflows. The calls belong to a
//! workspace and to no session: the files lie in the workspace, so for a remote workspace the
//! agent's process over there reads its own directory.
//!
//! A global workflow lies in the workflows directory of the data root on the agent's machine. Its
//! caller can leave the workspace out, and the service then chooses the runtime that carries the
//! call. An action inside a project names its workspace, which is both the target of the run and
//! the carrier.
//!
//! Types only, proven by the files that use them. In the original they cross the RPC channel
//! between the interface and the host; here a caller hands them over in the same process, so they
//! have no JSON form.
//!
//! An interface that extends another holds it as a field: `target` for
//! [`ZCodeAgentSavedWorkflowTarget`], `workspace` for [`ZCodeAgentWorkspaceTarget`].
//!
//! NO DEBUG: [`ZCodeAgentUpdateSavedWorkflowMetaParams`] and
//! [`ZCodeAgentSaveSavedWorkflowFromRunParams`], whose `meta` holds a user's text and the
//! arguments of a workflow.

use zc_shared::zcode_protocol::index::{
    ZCodeSavedWorkflowMeta, ZCodeSavedWorkflowScope, ZCodeWorkflowsForRunCandidate,
};

use super::zcode_agent_plugin_params::ZCodeAgentWorkspaceTarget;

/// Which saved workflows a call is about: with a workspace, or the global ones without a whole one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZCodeAgentSavedWorkflowTarget {
    /// The call names its workspace.
    Workspace {
        /// The workspace.
        workspace: ZCodeAgentWorkspaceTarget,
        /// The scope; the project when it is absent.
        scope: Option<ZCodeSavedWorkflowScope>,
    },
    /// `scope: "global"`; each member of the workspace can be absent on its own.
    Global {
        /// The workspace path.
        workspace_path: Option<String>,
        /// The identity of a remote workspace.
        workspace_identity: Option<String>,
        /// The runtime session of a remote workspace.
        remote_session_id: Option<String>,
    },
}

/// Lists the saved workflows.
pub type ZCodeAgentListSavedWorkflowsParams = ZCodeAgentSavedWorkflowTarget;

/// Reads one saved workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentGetSavedWorkflowParams {
    /// Where it lies.
    pub target: ZCodeAgentSavedWorkflowTarget,
    /// Its name.
    pub name: String,
}

/// Changes the description of a saved workflow.
#[derive(Clone, PartialEq)]
pub struct ZCodeAgentUpdateSavedWorkflowMetaParams {
    /// Where it lies.
    pub target: ZCodeAgentSavedWorkflowTarget,
    /// Its name.
    pub name: String,
    /// The new description.
    pub meta: ZCodeSavedWorkflowMeta,
}

/// Deletes a saved workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentDeleteSavedWorkflowParams {
    /// Where it lies.
    pub target: ZCodeAgentSavedWorkflowTarget,
    /// Its name.
    pub name: String,
}

/// Lists the runs of saved workflows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentListSavedWorkflowRunsParams {
    /// Where they lie.
    pub target: ZCodeAgentSavedWorkflowTarget,
    /// Only the runs of this workflow; all of the scope when it is absent.
    pub name: Option<String>,
    /// From 1 to 50; the server brings another number into that range.
    pub limit: i64,
}

/// Moves a global workflow into a project, and only in that direction.
///
/// The workspace is the carrier and the project it moves to: the same machine and the same user. A
/// target that exists is not overwritten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentMoveSavedWorkflowParams {
    /// The project.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The workflow's name.
    pub name: String,
}

/// Saves the script of a run as a workflow.
///
/// The workspace is named for the global scope too: the script lies in the journal of that agent,
/// so no other runtime can carry the call.
#[derive(Clone, PartialEq)]
pub struct ZCodeAgentSaveSavedWorkflowFromRunParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The run; the script is the one it executed.
    pub run_id: String,
    /// The workflow's name.
    pub name: String,
    /// Its description.
    pub meta: ZCodeSavedWorkflowMeta,
    /// The scope; the project when it is absent.
    pub scope: Option<ZCodeSavedWorkflowScope>,
    /// True only after the user has seen the warning about overwriting.
    pub overwrite: Option<bool>,
}

/// Asks whether a run is saved already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeAgentFindSavedWorkflowForRunParams {
    /// The workspace.
    pub workspace: ZCodeAgentWorkspaceTarget,
    /// The run.
    pub run_id: String,
    /// Candidates written down from the conversation, at most 8; the agent resolves them again.
    pub candidates: Option<Vec<ZCodeWorkflowsForRunCandidate>>,
}
