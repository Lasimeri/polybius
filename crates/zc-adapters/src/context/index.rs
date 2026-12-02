//! Port of `apps/zcode-cli/packages/adapters/src/context/index.ts` (347 lines), the part that
//! finds and reads the user's instruction files (`resolveUserInstructions` and its helpers):
//! `$HOME/.zcodium/AGENTS.md` (scope user), then the nearest `AGENTS.md` from the working
//! directory up to the project root (the nearest directory with a `.git` entry; without one, up
//! to the file system root; scope workspace), the same file once, each read up to `maxBytes`
//! (100 KiB) and merged (the workspace file is the primary one).
//!
//! Differences: the original is asynchronous, this is blocking (`std::fs`); `resolve` is the
//! lexical absolute path (`std::env::current_dir` for a relative one), as node's `path.resolve`;
//! the bytes read are decoded as node's `Buffer.toString("utf8")` does with
//! `String::from_utf8_lossy` (an invalid or cut sequence becomes U+FFFD); a read failure's
//! diagnostic message is the operating system's text, not node's (`EACCES: ...`).
//!
//! Not ported (the screen has its own): `NodeContextSourceAdapter::resolveContextSources`'s
//! environment facts (`detectEnvInfo`, `resolveGitSnapshot`), the project context detection
//! (`detectProjectContext`) and the current date. The chat screen calls
//! [`resolve_user_instructions`] once per session, as the original's `ensureContextInitialized`
//! reads the instruction files once per runtime.

use std::path::{Component, Path, PathBuf};

use zc_contracts::interfaces::context_source_port::{
    ContextSourceDiagnostic, ResolvedUserInstructionSource, ResolvedUserInstructions,
    UserInstructionSourceScope, UserInstructionsOptions,
};
use zc_shared::runtime_env::EnvRecord;

/// `DEFAULT_PRIORITY_FILES`.
pub const DEFAULT_PRIORITY_FILES: [&str; 1] = ["AGENTS.md"];
/// `DEFAULT_MAX_BYTES`: 100 KiB.
pub const DEFAULT_MAX_BYTES: i64 = 100 * 1024;

/// One instruction file found (`InstructionFileCandidate`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    file_path: String,
    file_name: String,
    scope: UserInstructionSourceScope,
}

/// `resolveUserInstructions`: the user's instruction files for `options`, merged; `None` when
/// none could be read. Read failures are pushed to `diagnostics`
/// (`user_instructions_read_failed`). `env` gives the home directory (`HOME`, `USERPROFILE`,
/// else the account's).
pub fn resolve_user_instructions(
    options: &UserInstructionsOptions,
    diagnostics: &mut Vec<ContextSourceDiagnostic>,
    env: &EnvRecord,
) -> Option<ResolvedUserInstructions> {
    let priority_files: Vec<String> = options.priority_files.clone().unwrap_or_else(|| {
        DEFAULT_PRIORITY_FILES
            .iter()
            .map(|name| name.to_string())
            .collect()
    });
    let max_bytes = options.max_bytes.unwrap_or(DEFAULT_MAX_BYTES);
    let project_root = options
        .project_root
        .clone()
        .or_else(|| find_project_root(&options.working_directory));
    let user = find_default_user_instruction_file(&priority_files, env);
    let workspace = find_instruction_file(
        &options.working_directory,
        project_root.as_deref(),
        &priority_files,
    );
    let candidates = dedupe_candidates(
        [
            user.map(|(file_path, file_name)| Candidate {
                file_path,
                file_name,
                scope: UserInstructionSourceScope::User,
            }),
            workspace.map(|(file_path, file_name)| Candidate {
                file_path,
                file_name,
                scope: UserInstructionSourceScope::Workspace,
            }),
        ]
        .into_iter()
        .flatten(),
    );
    let sources: Vec<ResolvedUserInstructionSource> = candidates
        .iter()
        .filter_map(|candidate| read_instruction_source(candidate, max_bytes, diagnostics))
        .collect();
    merge_instruction_sources(sources)
}

/// `dedupeInstructionFileCandidates`: the first candidate of each resolved path.
fn dedupe_candidates(candidates: impl Iterator<Item = Candidate>) -> Vec<Candidate> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut deduped = Vec::new();
    for candidate in candidates {
        let key = resolve(&candidate.file_path);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        deduped.push(candidate);
    }
    deduped
}

/// `readInstructionSource`: the file's first `max_bytes` bytes, decoded; a failure is a
/// diagnostic and `None`.
fn read_instruction_source(
    candidate: &Candidate,
    max_bytes: i64,
    diagnostics: &mut Vec<ContextSourceDiagnostic>,
) -> Option<ResolvedUserInstructionSource> {
    let read = std::fs::metadata(&candidate.file_path).and_then(|info| {
        let size = info.len();
        let limit = u64::try_from(max_bytes.max(0)).unwrap_or(0);
        let bytes = std::fs::read(&candidate.file_path)?;
        let take = usize::try_from(size.min(limit))
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        Ok((
            size,
            limit,
            String::from_utf8_lossy(&bytes[..take]).into_owned(),
        ))
    });
    match read {
        Ok((size, limit, content)) => Some(ResolvedUserInstructionSource {
            scope: candidate.scope,
            file_path: candidate.file_path.clone(),
            file_name: candidate.file_name.clone(),
            bytes_read: i64::try_from(content.len()).unwrap_or(i64::MAX),
            size_bytes: i64::try_from(size).unwrap_or(i64::MAX),
            truncated: size > limit,
            content,
        }),
        Err(error) => {
            diagnostics.push(ContextSourceDiagnostic {
                code: "user_instructions_read_failed".to_string(),
                message: error.to_string(),
                path: Some(candidate.file_path.clone()),
            });
            None
        }
    }
}

/// `mergeInstructionSources`: the sources' contents joined by a blank line; the primary file is
/// the first workspace source, else the first one. `None` for no source.
pub fn merge_instruction_sources(
    sources: Vec<ResolvedUserInstructionSource>,
) -> Option<ResolvedUserInstructions> {
    let primary = sources
        .iter()
        .find(|source| source.scope == UserInstructionSourceScope::Workspace)
        .or_else(|| sources.first())?
        .clone();
    let content = sources
        .iter()
        .map(|source| source.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    Some(ResolvedUserInstructions {
        file_path: primary.file_path,
        file_name: primary.file_name,
        content,
        bytes_read: sources.iter().map(|source| source.bytes_read).sum(),
        size_bytes: sources.iter().map(|source| source.size_bytes).sum(),
        truncated: sources.iter().any(|source| source.truncated),
        sources: Some(sources),
    })
}

/// `findInstructionFile`: the first priority file in `start_dir` or one of its parents, up to
/// `project_root` (or the file system root).
fn find_instruction_file(
    start_dir: &str,
    project_root: Option<&str>,
    priority_files: &[String],
) -> Option<(String, String)> {
    let root = project_root.map(resolve);
    let mut current = resolve(start_dir);
    loop {
        for file_name in priority_files {
            let file_path = current.join(file_name);
            if is_file(&file_path) {
                return Some((file_path.display().to_string(), file_name.clone()));
            }
        }
        let parent = dirname(&current);
        if Some(&current) == root.as_ref() || parent == current {
            return None;
        }
        current = parent;
    }
}

/// `findDefaultUserInstructionFile`: `<home>/.zcodium/AGENTS.md` when AGENTS.md is a priority
/// file and that file exists.
fn find_default_user_instruction_file(
    priority_files: &[String],
    env: &EnvRecord,
) -> Option<(String, String)> {
    if !priority_files.iter().any(|name| name == "AGENTS.md") {
        return None;
    }
    let file_path = resolve_user_home_dir(env)
        .join(".zcodium")
        .join("AGENTS.md");
    is_file(&file_path).then(|| (file_path.display().to_string(), "AGENTS.md".to_string()))
}

/// `resolveUserHomeDir`: `HOME`, else `USERPROFILE` (trimmed, not empty), else the account's.
fn resolve_user_home_dir(env: &EnvRecord) -> PathBuf {
    ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(|key| env.get(*key))
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(zc_libs::fsx::home_dir)
        .unwrap_or_default()
}

/// `findProjectRoot`: the nearest of `start_dir` and its parents (the file system root
/// excepted) with a `.git` entry of any kind.
pub fn find_project_root(start_dir: &str) -> Option<String> {
    let mut current = resolve(start_dir);
    loop {
        let parent = dirname(&current);
        if parent == current {
            return None;
        }
        if std::fs::metadata(current.join(".git")).is_ok() {
            return Some(current.display().to_string());
        }
        current = parent;
    }
}

/// `isFile`: the path names a file (symbolic links followed).
fn is_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|info| info.is_file())
}

/// node's `path.dirname` of an absolute, normalized path: the parent, the root for the root.
fn dirname(path: &Path) -> PathBuf {
    path.parent()
        .map_or_else(|| path.to_path_buf(), Path::to_path_buf)
}

/// node's `path.resolve` of one path: absolute (against the current directory) and normalized
/// lexically (`.` dropped, `..` removes the previous component, never above the root).
pub fn resolve(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push("/");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_is_lexical_and_absolute() {
        assert_eq!(resolve("/a/./b/../c/"), PathBuf::from("/a/c"));
        assert_eq!(resolve("/../.."), PathBuf::from("/"));
        assert_eq!(dirname(Path::new("/")), PathBuf::from("/"));
        assert_eq!(dirname(Path::new("/a")), PathBuf::from("/"));
    }
}
