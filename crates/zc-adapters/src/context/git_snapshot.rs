//! Port of `apps/zcode-cli/packages/adapters/src/context/git-snapshot.ts` (185 lines): the git
//! facts of the environment (`resolveGitSnapshot`), read by running `git` in the working
//! directory.
//!
//! Differences: the original is asynchronous, this is blocking; `git` runs through
//! `zc_rt::child::run_child` with the original's limits (3 s, 1 MiB per stream). A command that
//! fails, times out or exceeds the buffer gives empty output, as `execGitNoThrow` does; a child
//! that cannot be started at all counts as exit code 1 (node's `ENOENT` is a string code, which
//! the original maps to 1). `Partial<EnvInfo>` is [`GitSnapshot`]: the seven git fields of
//! `EnvInfo`, emitted in the original's key order. [`resolve_git_snapshot_with_env`] adds
//! environment variables to every `git` call (tests pass `GIT_CEILING_DIRECTORIES`); the
//! original inherits its process environment unchanged, as [`resolve_git_snapshot`] does.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use zc_contracts::interfaces::context_source_port::GitStatus;
use zc_rt::child::{ChildSpec, run_child};
use zc_rt::{CancelToken, Clock};

const DEFAULT_GIT_COMMAND_TIMEOUT_MS: u64 = 3000;
const DEFAULT_COMMAND_MAX_BUFFER_BYTES: usize = 1024 * 1024;
const GIT_COMMAND: &str = "git";
const MAX_RECENT_COMMITS: usize = 5;
const DEFAULT_MAIN_BRANCH_CANDIDATES: [&str; 2] = ["main", "master"];
const MAX_GIT_STATUS_CONTEXT_CHARS: usize = 2000;

/// The git part of `EnvInfo` that `resolveGitSnapshot` returns (`Partial<EnvInfo>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSnapshot {
    pub is_git_repository: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_main_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_user: Option<String>,
    pub git_status: GitStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_status_lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_commits: Option<Vec<String>>,
}

/// `GitCommandResult`.
struct GitCommandResult {
    code: i32,
    stdout: String,
}

/// The runner: the working directory, extra environment and the clock for the timeout.
struct Git<'a> {
    working_directory: &'a str,
    env: &'a [(String, String)],
    clock: &'a dyn Clock,
}

/// `resolveGitSnapshot`.
pub fn resolve_git_snapshot(working_directory: &str, clock: &dyn Clock) -> GitSnapshot {
    resolve_git_snapshot_with_env(working_directory, &[], clock)
}

/// [`resolve_git_snapshot`] with `env` set on every `git` call.
pub fn resolve_git_snapshot_with_env(
    working_directory: &str,
    env: &[(String, String)],
    clock: &dyn Clock,
) -> GitSnapshot {
    let git = Git {
        working_directory,
        env,
        clock,
    };
    let inside_work_tree = git.read_trimmed_git_output(&["rev-parse", "--is-inside-work-tree"]);
    if inside_work_tree.as_deref() != Some("true") {
        return GitSnapshot {
            is_git_repository: false,
            git_branch: None,
            git_main_branch: None,
            git_user: None,
            git_status: GitStatus::NotRepo,
            git_status_lines: None,
            recent_commits: None,
        };
    }

    let git_branch = git.resolve_git_branch();
    let git_main_branch = git.resolve_main_branch();
    let git_user = git.resolve_git_user();
    let status_output = git.read_git_output(&["--no-optional-locks", "status", "--short"]);
    let git_status_lines = split_git_status_for_context(status_output.trim());
    let max = MAX_RECENT_COMMITS.to_string();
    let recent_commit_output =
        git.read_git_output(&["--no-optional-locks", "log", "--oneline", "-n", &max]);
    let mut recent_commits = split_non_empty_lines(&recent_commit_output);
    recent_commits.truncate(MAX_RECENT_COMMITS);

    GitSnapshot {
        is_git_repository: true,
        git_branch: Some(git_branch),
        git_main_branch: Some(git_main_branch),
        git_user,
        git_status: if git_status_lines.is_empty() {
            GitStatus::Clean
        } else {
            GitStatus::Dirty
        },
        git_status_lines: Some(git_status_lines),
        recent_commits: Some(recent_commits),
    }
}

impl Git<'_> {
    /// `resolveGitBranch`.
    fn resolve_git_branch(&self) -> String {
        self.read_trimmed_git_output(&["rev-parse", "--abbrev-ref", "HEAD"])
            .unwrap_or_else(|| "HEAD".to_string())
    }

    /// `resolveMainBranch`.
    fn resolve_main_branch(&self) -> String {
        let remote_head =
            self.read_trimmed_git_output(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]);
        let origin_head_branch = remote_head.map(|head| {
            head.strip_prefix("origin/")
                .map_or(head.clone(), str::to_string)
        });
        let mut candidates: Vec<String> = Vec::new();
        if let Some(branch) = origin_head_branch.filter(|branch| !branch.is_empty()) {
            candidates.push(branch);
        }
        candidates.extend(DEFAULT_MAIN_BRANCH_CANDIDATES.iter().map(|c| c.to_string()));

        for candidate in candidates {
            let reference = format!("refs/remotes/origin/{candidate}");
            if self.git_command_succeeds(&["show-ref", "--verify", "--quiet", &reference]) {
                return candidate;
            }
        }
        "main".to_string()
    }

    /// `resolveGitUser`.
    fn resolve_git_user(&self) -> Option<String> {
        self.read_trimmed_git_output(&["config", "user.name"])
    }

    /// `gitCommandSucceeds`.
    fn git_command_succeeds(&self, args: &[&str]) -> bool {
        self.exec_git_no_throw(args).code == 0
    }

    /// `readTrimmedGitOutput`: the trimmed output, `None` when empty.
    fn read_trimmed_git_output(&self, args: &[&str]) -> Option<String> {
        let output = self.read_git_output(args);
        let trimmed = output.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    /// `readGitOutput`.
    fn read_git_output(&self, args: &[&str]) -> String {
        self.exec_git_no_throw(args).stdout
    }

    /// `execGitNoThrow`: a failure's output is dropped, so that unreliable error output never
    /// reaches the provider-visible git context.
    fn exec_git_no_throw(&self, args: &[&str]) -> GitCommandResult {
        let mut spec = ChildSpec::new(GIT_COMMAND)
            .args(args.iter().copied())
            .cwd(self.working_directory)
            .max_output(DEFAULT_COMMAND_MAX_BUFFER_BYTES);
        for (key, value) in self.env {
            spec = spec.env(key.clone(), value.clone());
        }
        let failed = GitCommandResult {
            code: 1,
            stdout: String::new(),
        };
        let output = match run_child(
            &spec,
            &CancelToken::new(),
            Some(Duration::from_millis(DEFAULT_GIT_COMMAND_TIMEOUT_MS)),
            self.clock,
        ) {
            Ok(output) => output,
            Err(_) => return failed,
        };
        if output.timed_out || output.truncated {
            return failed;
        }
        match output.status {
            Some(0) => GitCommandResult {
                code: 0,
                stdout: output.stdout_lossy(),
            },
            Some(code) => GitCommandResult {
                code,
                stdout: String::new(),
            },
            None => failed,
        }
    }
}

/// `splitGitStatusForContext`: cut at 2000 UTF-16 units (never by entry count, as the upstream
/// CLI does), then split into non-empty lines.
fn split_git_status_for_context(status: &str) -> Vec<String> {
    if status.is_empty() {
        return Vec::new();
    }
    let bounded_status = if zc_json::utf16::len(status) > MAX_GIT_STATUS_CONTEXT_CHARS {
        format!(
            "{}\n... (truncated because it exceeds 2k characters. If you need more information, \
             run \"git status\" using {})",
            zc_json::utf16::slice(status, 0, MAX_GIT_STATUS_CONTEXT_CHARS as i64),
            git_status_tool_name()
        )
    } else {
        status.to_string()
    };
    split_crlf(&bounded_status)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// `gitStatusToolName`.
fn git_status_tool_name() -> &'static str {
    if cfg!(windows) { "PowerShell" } else { "Bash" }
}

/// `splitNonEmptyLines`.
fn split_non_empty_lines(value: &str) -> Vec<String> {
    split_crlf(value)
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// `value.split(/\r?\n/u)`.
fn split_crlf(value: &str) -> impl Iterator<Item = &str> {
    value
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use zc_rt::SystemClock;

    const PROBE: &str = include_str!("../../../../lanes/t20/git_snapshot_probe.out");

    fn scratch() -> PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("git-snapshot-{}", std::process::id()))
    }

    /// Runs git with a fixed identity and fixed dates, so that commit hashes equal the probe's.
    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "Probe Author")
            .env("GIT_AUTHOR_EMAIL", "probe@example.invalid")
            .env("GIT_COMMITTER_NAME", "Probe Author")
            .env("GIT_COMMITTER_EMAIL", "probe@example.invalid")
            .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05Z")
            .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05Z")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .expect("git runs");
        assert!(status.success(), "git {args:?}");
    }

    fn write(path: PathBuf, content: &str) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
        std::fs::write(path, content).expect("write");
    }

    /// Builds the cases of `lanes/t20/git_snapshot_probe.ts`, in the same order.
    /// `row` is called at each probe point, with the repository in that point's state.
    fn build(root: &Path, row: &mut dyn FnMut(&str, PathBuf)) {
        let plain = root.join("plain");
        std::fs::create_dir_all(&plain).expect("mkdir");
        row("not a repository", plain);

        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).expect("mkdir");
        git(&empty, &["init", "-q"]);
        row("empty repository", empty);

        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        git(&repo, &["init", "-q"]);
        git(&repo, &["config", "user.name", "Probe User"]);
        for n in 1..=7 {
            write(repo.join("a.txt"), &format!("line {n}\n"));
            git(&repo, &["add", "a.txt"]);
            git(&repo, &["commit", "-q", "-m", &format!("commit {n}")]);
        }
        row("clean, 7 commits", repo.clone());

        write(repo.join("a.txt"), "changed\n");
        write(repo.join("new file.txt"), "x\n");
        row("dirty", repo.clone());

        git(&repo, &["update-ref", "refs/remotes/origin/master", "HEAD"]);
        row("origin/master only", repo.clone());

        git(&repo, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
        git(
            &repo,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/trunk",
            ],
        );
        git(&repo, &["checkout", "-q", "-b", "feature/x"]);
        row("origin HEAD trunk, branch feature/x", repo.clone());

        let wide = root.join("wide");
        std::fs::create_dir_all(&wide).expect("mkdir");
        git(&wide, &["init", "-q"]);
        for n in 0..80 {
            write(
                wide.join(format!("untracked-file-with-a-long-name-{n:03}.txt")),
                "y\n",
            );
        }
        row("status over 2000 chars", wide);
        row("subdirectory", repo.join("sub-missing-is-cwd-error"));
    }

    #[test]
    fn snapshots_equal_the_original() {
        let root = scratch();
        let clock = SystemClock::new();
        let ceiling = vec![(
            "GIT_CEILING_DIRECTORIES".to_string(),
            root.display().to_string(),
        )];
        let rows: Vec<&str> = PROBE.lines().collect();
        let mut lines = Vec::new();
        build(&root, &mut |name, dir| {
            assert!(dir.starts_with(&root), "{name} lies in the scratch root");
            let snapshot =
                resolve_git_snapshot_with_env(&dir.display().to_string(), &ceiling, &clock);
            lines.push(format!(
                "{name}\t{}",
                zc_json::stringify::to_string(&serde_json::to_value(&snapshot).unwrap())
            ));
        });
        assert_eq!(lines, rows);
    }

    #[test]
    fn status_is_cut_at_2000_units() {
        let long = "x".repeat(2100);
        let lines = split_git_status_for_context(&long);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 2000);
        assert!(lines[1].starts_with("... (truncated"));
        assert_eq!(split_non_empty_lines("a  \r\n\r\nb"), vec!["a", "b"]);
    }
}
