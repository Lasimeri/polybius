//! Port of `packages/shared/src/git.ts`: the git panel and checkpoint wire shapes.
//!
//! Interfaces that extend `GitRepositoryRequest` (or another request) carry the inherited
//! fields inline, in declaration order (base first). Required `T | null` fields are `Option<T>`
//! serialized as `null`; optional `?: T | null` fields are `zc_json::Maybe<T>`.

use serde::{Deserialize, Serialize};
use zc_json::Maybe;

use crate::protocol::Locale;

/// Whether HEAD is on a branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitHeadRefType {
    /// `"branch"`
    Branch,
    /// `"detached"`
    Detached,
}

/// The kind of a file change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitChangeKind {
    /// `"modified"`
    Modified,
    /// `"added"`
    Added,
    /// `"deleted"`
    Deleted,
    /// `"renamed"`
    Renamed,
}

/// Where a change list comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitChangeSourceId {
    /// `"unstaged"`
    Unstaged,
    /// `"staged"`
    Staged,
    /// `"branch"`
    Branch,
    /// `"last-turn"`
    LastTurn,
}

/// The change sources of the repository itself (`unstaged | staged | branch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitRepositoryChangeSourceId {
    /// `"unstaged"`
    Unstaged,
    /// `"staged"`
    Staged,
    /// `"branch"`
    Branch,
}

/// The change sources a [`GitChangesRequest`] accepts (`unstaged | staged`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitWorkingTreeChangeSourceId {
    /// `"unstaged"`
    Unstaged,
    /// `"staged"`
    Staged,
}

/// The section a change is listed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitChangeSectionId {
    /// `"staged"`
    Staged,
    /// `"unstaged"`
    Unstaged,
    /// `"untracked"`
    Untracked,
    /// `"conflicted"`
    Conflicted,
    /// `"branch"`
    Branch,
    /// `"last-turn"`
    LastTurn,
}

/// What a diff result carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitDiffAvailability {
    /// `"patch"`
    Patch,
    /// `"binary"`
    Binary,
    /// `"truncated"`
    Truncated,
    /// `"unavailable"`
    Unavailable,
}

/// A branch mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitBranchMutationAction {
    /// `"switch"`
    Switch,
    /// `"create-and-switch"`
    CreateAndSwitch,
}

/// Why a branch mutation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitBranchMutationIssueCode {
    /// `"invalid-branch-name"`
    InvalidBranchName,
    /// `"branch-already-exists"`
    BranchAlreadyExists,
    /// `"target-branch-not-found"`
    TargetBranchNotFound,
    /// `"tracked-changes-would-be-overwritten"`
    TrackedChangesWouldBeOverwritten,
    /// `"untracked-changes-would-be-overwritten"`
    UntrackedChangesWouldBeOverwritten,
    /// `"conflicts-present"`
    ConflictsPresent,
    /// `"operation-in-progress"`
    OperationInProgress,
    /// `"branch-in-other-worktree"`
    BranchInOtherWorktree,
    /// `"unknown"`
    Unknown,
}

/// The summary of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepositorySummary {
    /// The workspace.
    pub workspace_path: String,
    /// The repository root.
    pub repo_root: String,
    /// The workspace's path inside the repository.
    pub workspace_in_repo_path: String,
    /// The git metadata watcher boundary; the workspace content watcher is chosen by the UI
    /// from the workspace host's platform.
    pub auto_refresh_watch_paths: Vec<GitRepositoryAutoRefreshWatchPath>,
    /// The branch.
    pub branch_name: Option<String>,
    /// The tracking branch.
    pub tracking_branch_name: Option<String>,
    /// Whether HEAD is on a branch.
    pub head_ref_type: GitHeadRefType,
    /// Commits ahead of the tracking branch.
    pub ahead: u64,
    /// Commits behind the tracking branch.
    pub behind: u64,
    /// Whether the tree is dirty.
    pub is_dirty: bool,
    /// Whether git is available.
    pub is_git_available: bool,
    /// Whether the workspace is in a repository.
    pub is_repository: bool,
}

/// A path the git metadata watcher observes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepositoryAutoRefreshWatchPath {
    /// The path.
    pub path: String,
    /// Whether to watch recursively.
    pub recursive: bool,
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileChange {
    /// The path.
    pub path: String,
    /// The path relative to the repository.
    pub repo_relative_path: String,
    /// The path relative to the workspace.
    pub workspace_relative_path: String,
    /// The index status letter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    /// The work tree status letter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<String>,
    /// The kind.
    pub kind: GitChangeKind,
    /// The section.
    pub section: GitChangeSectionId,
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
    /// Whether it is staged.
    pub is_staged: bool,
    /// Whether it is untracked.
    pub is_untracked: bool,
    /// Whether it is conflicted.
    pub is_conflicted: bool,
}

/// A diff request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffRequest {
    /// The path.
    pub path: String,
    /// Whether to diff the staged side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<bool>,
    /// The change source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<GitChangeSourceId>,
}

/// A diff result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffResult {
    /// The path.
    pub path: String,
    /// What the result carries.
    pub availability: GitDiffAvailability,
    /// The patch.
    pub patch: Option<String>,
    /// The content before.
    pub before_content: Option<String>,
    /// The content after.
    pub after_content: Option<String>,
    /// A summary.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub summary: Maybe<String>,
}

/// The committer identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitIdentity {
    /// `user.name`
    pub user_name: Option<String>,
    /// `user.email`
    pub user_email: Option<String>,
    /// Where the name comes from.
    pub name_source: Option<String>,
    /// Where the email comes from.
    pub email_source: Option<String>,
    /// The label of the configuration scope.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub scope_label: Maybe<String>,
}

/// A request about the repository of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepositoryRequest {
    /// The workspace.
    pub workspace_path: String,
}

/// The kind of a commit graph ref.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitCommitGraphRefKind {
    /// `"branch"`
    Branch,
    /// `"remote"`
    Remote,
    /// `"tag"`
    Tag,
    /// `"head"`
    Head,
}

/// A ref decorating a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitGraphRef {
    /// The name.
    pub name: String,
    /// The kind.
    pub kind: GitCommitGraphRefKind,
}

/// A commit of the graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitGraphCommit {
    /// The hash.
    pub hash: String,
    /// The parent hashes.
    pub parents: Vec<String>,
    /// The refs.
    pub refs: Vec<GitCommitGraphRef>,
    /// The subject.
    pub subject: String,
    /// The author name.
    pub author_name: Option<String>,
    /// When it was authored (milliseconds).
    pub authored_at_ms: Option<i64>,
}

/// A commit graph request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitGraphRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The most commits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_count: Option<u64>,
    /// Commits to skip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip: Option<u64>,
}

/// A commit graph page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitGraphResult {
    /// The commits.
    pub commits: Vec<GitCommitGraphCommit>,
    /// Whether more exist.
    pub has_more: bool,
}

/// A refresh request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRefreshRequest {
    /// The workspace.
    pub workspace_path: String,
    /// Whether to include the identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_identity: Option<bool>,
    /// Whether to include the branch comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_branch_comparison: Option<bool>,
}

/// What kind of tree a workspace is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitWorkspaceRepositoryKind {
    /// `"not-repository"`
    NotRepository,
    /// `"main-tree"`
    MainTree,
    /// `"linked-worktree"`
    LinkedWorktree,
}

/// The repository kind of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorkspaceRepositoryInfo {
    /// The workspace.
    pub workspace_path: String,
    /// The kind.
    pub kind: GitWorkspaceRepositoryKind,
    /// Whether git is available.
    pub is_git_available: bool,
}

/// A branch switch request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSwitchBranchRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The branch to switch to.
    pub target_branch_name: String,
}

/// A branch creation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCreateBranchRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The new branch.
    pub branch_name: String,
    /// The start point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_point: Option<String>,
}

/// A change list request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitChangesRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The source.
    pub source_id: GitWorkingTreeChangeSourceId,
}

/// An ignored-paths request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitIgnoredPathsRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The paths.
    pub paths: Vec<String>,
}

/// A diff query (`GitRepositoryRequest` and `GitDiffRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffQuery {
    /// The workspace.
    pub workspace_path: String,
    /// The path.
    pub path: String,
    /// Whether to diff the staged side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<bool>,
    /// The change source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<GitChangeSourceId>,
}

/// The comparison of the branch with its base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchComparison {
    /// The base ref.
    pub base_ref: Option<String>,
    /// The head ref.
    pub head_ref: Option<String>,
    /// The label.
    pub comparison_label: Option<String>,
    /// The changes.
    pub changes: Vec<GitFileChange>,
}

/// A local branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLocalBranch {
    /// The name.
    pub name: String,
    /// Whether it is checked out.
    pub is_current: bool,
    /// The upstream.
    pub upstream_name: Option<String>,
    /// The tip commit.
    pub commit_hash: Option<String>,
    /// The tip commit time (milliseconds).
    pub commit_timestamp_ms: Option<i64>,
}

/// The local branches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLocalBranchListResult {
    /// Whether HEAD is on a branch.
    pub head_ref_type: GitHeadRefType,
    /// The current branch.
    pub current_branch_name: Option<String>,
    /// The branches.
    pub branches: Vec<GitLocalBranch>,
}

/// An issue of a branch mutation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchMutationIssue {
    /// The code.
    pub code: GitBranchMutationIssueCode,
    /// The message.
    pub message: String,
    /// The paths involved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    /// Detail.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub detail: Maybe<String>,
}

/// The result of a branch mutation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchMutationResult {
    /// Whether it succeeded.
    pub ok: bool,
    /// The action.
    pub action: GitBranchMutationAction,
    /// The branch.
    pub branch_name: Option<String>,
    /// Whether anything changed.
    pub did_change: bool,
    /// Whether a branch was created.
    pub created: bool,
    /// The repository afterwards.
    pub summary: GitRepositorySummary,
    /// The issues.
    pub issues: Vec<GitBranchMutationIssue>,
}

/// A request about paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPathMutationRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The paths.
    pub paths: Vec<String>,
}

/// A discard request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiscardPathsRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The paths.
    pub paths: Vec<String>,
    /// Whether to discard the staged side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<bool>,
}

/// A commit request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The message.
    pub message: String,
    /// The paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    /// Whether to commit only what is staged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged_only: Option<bool>,
}

/// A commit result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitResult {
    /// The new commit.
    pub commit_hash: String,
    /// The repository afterwards.
    pub summary: GitRepositorySummary,
}

/// A commit message generation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitGenerateCommitMessageRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<Locale>,
    /// Whether to include unstaged changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_unstaged: Option<bool>,
    /// The files the current session touched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_session_file_paths: Option<Vec<String>>,
    /// The conversation context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_context: Option<GitCommitMessageConversationContext>,
}

/// The conversation given to commit message generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitMessageConversationContext {
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// How many messages were left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted_message_count: Option<u64>,
    /// The messages.
    pub messages: Vec<GitCommitMessageConversationMessage>,
}

/// The role of a conversation message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitCommitMessageConversationRole {
    /// `"user"`
    User,
    /// `"assistant"`
    Assistant,
}

/// One conversation message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitMessageConversationMessage {
    /// The role.
    pub role: GitCommitMessageConversationRole,
    /// The content.
    pub content: String,
}

/// A generated commit message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitGenerateCommitMessageResult {
    /// The message.
    pub message: String,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model: String,
}

/// A push request.
pub type GitPushRequest = GitRepositoryRequest;

/// A push result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPushResult {
    /// The branch.
    pub branch_name: Option<String>,
    /// The tracking branch.
    pub tracking_branch_name: Option<String>,
    /// The remote.
    pub remote_name: Option<String>,
    /// Whether the upstream was set.
    pub set_upstream: bool,
    /// The repository afterwards.
    pub summary: GitRepositorySummary,
}

/// A refresh result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRefreshResult {
    /// The summary.
    pub summary: GitRepositorySummary,
    /// The identity.
    pub identity: Option<GitIdentity>,
    /// The unstaged changes.
    pub unstaged_changes: Vec<GitFileChange>,
    /// The staged changes.
    pub staged_changes: Vec<GitFileChange>,
    /// The branch comparison.
    pub branch_comparison: Option<GitBranchComparison>,
}

/// The scope of a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitCheckpointScope {
    /// `"workspace"`
    Workspace,
}

/// Why a checkpoint restore conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GitCheckpointConflictReason {
    /// `"content-mismatch"`
    ContentMismatch,
    /// `"missing-in-worktree"`
    MissingInWorktree,
    /// `"unexpected-file-in-worktree"`
    UnexpectedFileInWorktree,
    /// `"type-mismatch"`
    TypeMismatch,
}

/// A checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointMeta {
    /// The id.
    pub checkpoint_id: String,
    /// The workspace.
    pub workspace_path: String,
    /// The repository root.
    pub repo_root: String,
    /// The workspace's path inside the repository.
    pub workspace_in_repo_path: String,
    /// When it was created.
    pub created_at: i64,
    /// The ref.
    pub ref_name: String,
    /// The commit.
    pub commit_oid: String,
    /// The scope.
    pub scope: GitCheckpointScope,
}

/// A checkpoint request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointRequest {
    /// The workspace.
    pub workspace_path: String,
    /// The checkpoint.
    pub checkpoint_id: String,
}

/// A checkpoint diff query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointDiffQuery {
    /// The workspace.
    pub workspace_path: String,
    /// From.
    pub from_checkpoint_id: String,
    /// To.
    pub to_checkpoint_id: String,
}

/// One file of a checkpoint diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointFileDiff {
    /// The path.
    pub path: String,
    /// The path relative to the repository.
    pub repo_relative_path: String,
    /// The path relative to the workspace.
    pub workspace_relative_path: String,
    /// The original path of a rename.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub original_path: Maybe<String>,
    /// The kind.
    pub kind: GitChangeKind,
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
}

/// A checkpoint diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointDiff {
    /// From.
    pub from_checkpoint_id: String,
    /// To.
    pub to_checkpoint_id: String,
    /// The files.
    pub files: Vec<GitCheckpointFileDiff>,
}

/// A checkpoint restore query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointRestoreQuery {
    /// The workspace.
    pub workspace_path: String,
    /// From.
    pub from_checkpoint_id: String,
    /// To.
    pub to_checkpoint_id: String,
    /// Whether to restore despite conflicts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
}

/// A restore conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointConflict {
    /// The path.
    pub path: String,
    /// The path relative to the repository.
    pub repo_relative_path: String,
    /// The path relative to the workspace.
    pub workspace_relative_path: String,
    /// Why.
    pub reason: GitCheckpointConflictReason,
}

/// A restore result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointRestoreResult {
    /// Whether it succeeded.
    pub success: bool,
    /// The conflicts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<Vec<GitCheckpointConflict>>,
    /// The restored paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_paths: Option<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn shapes_round_trip() {
        let summary = json!({"workspacePath": "/w", "repoRoot": "/w", "workspaceInRepoPath": "",
            "autoRefreshWatchPaths": [{"path": "/w/.git", "recursive": false}],
            "branchName": null, "trackingBranchName": null, "headRefType": "detached",
            "ahead": 0, "behind": 2, "isDirty": true, "isGitAvailable": true,
            "isRepository": true});
        let refresh = json!({"summary": summary, "identity": null, "unstagedChanges": [{
            "path": "/w/a", "repoRelativePath": "a", "workspaceRelativePath": "a", "x": " ",
            "kind": "modified", "section": "last-turn", "added": 1, "removed": 0,
            "isStaged": false, "isUntracked": false, "isConflicted": false}],
            "stagedChanges": [], "branchComparison": null});
        let typed: GitRefreshResult = serde_json::from_value(refresh.clone()).expect("typed");
        assert_eq!(
            typed.unstaged_changes[0].section,
            GitChangeSectionId::LastTurn
        );
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), refresh);
        let restore = json!({"success": false, "conflicts": [{"path": "p",
            "repoRelativePath": "p", "workspaceRelativePath": "p",
            "reason": "unexpected-file-in-worktree"}]});
        let typed: GitCheckpointRestoreResult =
            serde_json::from_value(restore.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), restore);
        let diff: GitDiffResult = serde_json::from_value(json!({"path": "p",
            "availability": "binary", "patch": null, "beforeContent": null,
            "afterContent": null, "summary": null}))
        .expect("typed");
        assert_eq!(diff.summary, Maybe::Null);
    }
}
