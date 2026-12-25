//! Port of `packages/services/src/git/repo/gitCliTypes.ts` (119 lines).
//!
//! What the repository over the git command line answers, and the trait it is used through.
//!
//! Differences:
//! - The methods of [`GitCliRepo`] block and answer a `Result`, where the original's answer a
//!   promise that can be rejected.
//! - `GitLineStat.originalPath` is absent or null in the original; both are `None`.
//!
//! [`create_empty_summary`] is read, not probed. The rest is types only, proven by the files that use
//! them.

use std::collections::HashMap;

use zc_shared::errors::SharedError;
use zc_shared::git::{
    GitBranchMutationResult, GitChangeKind, GitCommitGraphCommit, GitDiffQuery, GitDiffResult,
    GitHeadRefType, GitIdentity, GitLocalBranchListResult, GitPushResult,
    GitRepositoryAutoRefreshWatchPath, GitRepositorySummary, GitWorkspaceRepositoryInfo,
};

/// The lines a file gained and lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLineStat {
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
    /// The kind of the change.
    pub kind: Option<GitChangeKind>,
    /// The path before a rename.
    pub original_path: Option<String>,
}

/// One entry of the status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatusEntry {
    /// The path.
    pub path: String,
    /// The path before a rename.
    pub original_path: Option<String>,
    /// The kind of the change.
    pub kind: GitChangeKind,
    /// The letter of the index.
    pub x: Option<String>,
    /// The letter of the work tree.
    pub y: Option<String>,
    /// Whether git does not track the file.
    pub is_untracked: bool,
    /// Whether the file is in conflict.
    pub is_conflicted: bool,
}

/// One file that differs between two branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchComparisonChange {
    /// The path.
    pub path: String,
    /// The path before a rename.
    pub original_path: Option<String>,
    /// The kind of the change.
    pub kind: GitChangeKind,
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
}

/// The repository that a workspace lies in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitResolvedRepository {
    /// The workspace.
    pub workspace_path: String,
    /// The root of the repository.
    pub repo_root: String,
    /// The workspace's path inside the repository.
    pub workspace_in_repo_path: String,
    /// The paths whose change asks for a refresh.
    pub auto_refresh_watch_paths: Vec<GitRepositoryAutoRefreshWatchPath>,
    /// Whether git is available.
    pub is_git_available: bool,
    /// Whether the workspace is in a repository.
    pub is_repository: bool,
}

/// The status at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatusSnapshot {
    /// The repository.
    pub resolution: GitResolvedRepository,
    /// Its summary.
    pub summary: GitRepositorySummary,
    /// The files that changed.
    pub entries: Vec<GitStatusEntry>,
    /// The line counts of the staged changes, by path.
    pub staged_stats: HashMap<String, GitLineStat>,
    /// The line counts of the changes that are not staged, by path.
    pub unstaged_stats: HashMap<String, GitLineStat>,
    /// The line counts of the files that git does not track, by path.
    pub untracked_stats: HashMap<String, GitLineStat>,
}

/// The comparison of a branch with its base at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchComparisonSnapshot {
    /// The repository.
    pub resolution: GitResolvedRepository,
    /// The base.
    pub base_ref: Option<String>,
    /// The head.
    pub head_ref: Option<String>,
    /// How the comparison is named.
    pub comparison_label: Option<String>,
    /// The files that differ.
    pub changes: Vec<GitBranchComparisonChange>,
}

/// A page of the commit graph at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct GitCommitGraphSnapshot {
    /// The repository.
    pub resolution: GitResolvedRepository,
    /// The commits.
    pub commits: Vec<GitCommitGraphCommit>,
    /// Whether more commits follow.
    pub has_more: bool,
}

/// How a commit is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GitCommitOptions {
    /// Whether only what is staged is committed.
    pub staged_only: Option<bool>,
}

/// The commit that was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitOutcome {
    /// Its hash.
    pub commit_hash: String,
}

/// The repository over the git command line, by workspace.
pub trait GitCliRepo: Send + Sync {
    /// Forgets what is kept of a workspace.
    fn invalidate(&self, workspace_path: &str);

    /// The repository that a workspace lies in.
    fn resolve_repository(
        &self,
        workspace_path: &str,
    ) -> Result<GitResolvedRepository, SharedError>;

    /// What is told of a workspace's repository.
    fn get_workspace_repository_info(
        &self,
        workspace_path: &str,
    ) -> Result<GitWorkspaceRepositoryInfo, SharedError>;

    /// The status.
    fn get_status(&self, workspace_path: &str) -> Result<GitStatusSnapshot, SharedError>;

    /// A page of the commit graph.
    fn get_commit_graph(
        &self,
        workspace_path: &str,
        max_count: Option<u64>,
        skip: Option<u64>,
    ) -> Result<GitCommitGraphSnapshot, SharedError>;

    /// Those of the paths that git ignores.
    fn get_ignored_paths(
        &self,
        workspace_path: &str,
        paths: &[String],
    ) -> Result<Vec<String>, SharedError>;

    /// The local branches.
    fn list_local_branches(
        &self,
        workspace_path: &str,
    ) -> Result<GitLocalBranchListResult, SharedError>;

    /// Switches to a branch.
    fn switch_branch(
        &self,
        workspace_path: &str,
        target_branch_name: &str,
    ) -> Result<GitBranchMutationResult, SharedError>;

    /// Creates a branch and switches to it.
    fn create_branch_and_switch(
        &self,
        workspace_path: &str,
        branch_name: &str,
        start_point: Option<&str>,
    ) -> Result<GitBranchMutationResult, SharedError>;

    /// The diff of one file.
    fn get_diff(&self, params: &GitDiffQuery) -> Result<GitDiffResult, SharedError>;

    /// The comparison of the branch with its base.
    fn get_branch_comparison(
        &self,
        workspace_path: &str,
    ) -> Result<GitBranchComparisonSnapshot, SharedError>;

    /// Stages paths.
    fn stage(&self, workspace_path: &str, paths: &[String]) -> Result<(), SharedError>;

    /// Takes paths out of the index.
    fn unstage(&self, workspace_path: &str, paths: &[String]) -> Result<(), SharedError>;

    /// Throws the changes of paths away.
    fn discard(
        &self,
        workspace_path: &str,
        paths: &[String],
        staged: bool,
    ) -> Result<(), SharedError>;

    /// Commits.
    fn commit(
        &self,
        workspace_path: &str,
        message: &str,
        paths: Option<&[String]>,
        options: Option<GitCommitOptions>,
    ) -> Result<GitCommitOutcome, SharedError>;

    /// Pushes the branch.
    fn push(&self, workspace_path: &str) -> Result<GitPushResult, SharedError>;

    /// The name and the address that commits carry.
    fn get_identity(&self, workspace_path: &str) -> Result<GitIdentity, SharedError>;
}

/// The summary of a repository of which nothing is known but where it lies.
pub fn create_empty_summary(resolution: &GitResolvedRepository) -> GitRepositorySummary {
    GitRepositorySummary {
        workspace_path: resolution.workspace_path.clone(),
        repo_root: resolution.repo_root.clone(),
        workspace_in_repo_path: resolution.workspace_in_repo_path.clone(),
        auto_refresh_watch_paths: resolution.auto_refresh_watch_paths.clone(),
        branch_name: None,
        tracking_branch_name: None,
        head_ref_type: GitHeadRefType::Branch,
        ahead: 0,
        behind: 0,
        is_dirty: false,
        is_git_available: resolution.is_git_available,
        is_repository: resolution.is_repository,
    }
}
