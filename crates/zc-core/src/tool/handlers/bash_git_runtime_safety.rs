//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-git-runtime-safety.ts`: whether a
//! read-only git command may run without a question in the working directory (git loads hooks
//! and configuration from the repository it finds, so an untrusted `.git` makes it unsafe).
//!
//! Differences from the original:
//! - `accessSync(path, X_OK)` is the execute bit of the mode (no `access(2)` in this crate).
//! - Canonical paths are lowercased but not NFC-normalised (no normalisation tables here); paths
//!   that differ only in Unicode normalisation compare as different.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::bash_readonly_policy_callbacks::js_test;

/// `BashReadonlyRuntimeContext`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BashReadonlyRuntimeContext {
    pub working_directory: Option<String>,
    pub workspace_root: Option<String>,
}

/// A simple command as this module reads it.
pub trait GitRuntimeCommandPart {
    fn argv(&self) -> &[String];
    fn name(&self) -> &str;
}

impl GitRuntimeCommandPart for super::bash_command_parser::BashCommandInvocation {
    fn argv(&self) -> &[String] {
        &self.argv
    }

    fn name(&self) -> &str {
        &self.name
    }
}

fn command_name<C: GitRuntimeCommandPart>(command_part: &C) -> String {
    normalized_simple_command_name(command_part.argv())
        .unwrap_or_else(|| command_part.name().to_string())
}

/// One of the commands is `git`.
pub fn analysis_contains_git_command<C: GitRuntimeCommandPart>(commands: &[C]) -> bool {
    commands
        .iter()
        .any(|command| command_name(command) == "git")
}

/// `git` together with a directory change: git could load hooks or configuration in the target
/// directory (a plain `cd && grep` stays read-only).
pub fn analysis_contains_git_and_directory_change<C: GitRuntimeCommandPart>(
    commands: &[C],
) -> bool {
    let mut has_git = false;
    let mut has_directory_change = false;
    for command in commands {
        let name = command_name(command);
        has_git |= name == "git";
        has_directory_change |= name == "cd" || name == "pushd" || name == "popd";
    }
    has_git && has_directory_change
}

fn normalized_simple_command_name(argv: &[String]) -> Option<String> {
    let mut words: &[String] = argv;
    loop {
        match words.first().map(String::as_str) {
            Some("command") => {
                let mut index = 1;
                while words.get(index).is_some_and(|word| js_test("^-p+$", word)) {
                    index += 1;
                }
                if words.get(index).is_some_and(|word| word == "--") {
                    index += 1;
                }
                if index >= words.len() || words[index].starts_with('-') {
                    return words.first().cloned();
                }
                words = &words[index..];
            }
            Some("builtin") => {
                let index = if words.get(1).is_some_and(|word| word == "--") {
                    2
                } else {
                    1
                };
                if index >= words.len() {
                    return words.first().cloned();
                }
                words = &words[index..];
            }
            Some("noglob") => {
                if words.len() <= 1 {
                    return words.first().cloned();
                }
                words = &words[1..];
            }
            _ => return words.first().cloned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GitDirectoryState {
    None,
    Trusted,
    Unsafe,
}

const MAX_GITDIR_FILE_BYTES: u64 = 32 * 1024;

/// The working directory belongs to a repository git should not be trusted in (a `.git` file
/// or link that points into the directory itself or to something that is not a git directory, a
/// bare repository on the way up, an unresolvable working directory).
pub fn is_git_runtime_context_unsafe(context: Option<&BashReadonlyRuntimeContext>) -> bool {
    let Some(cwd) = context.and_then(|context| context.working_directory.as_deref()) else {
        return false;
    };
    if cwd.is_empty() {
        return false;
    }
    let Some(cwd_canonical) = canonical_path(Path::new(cwd)) else {
        return true;
    };
    match classify_dot_git_directory(Path::new(cwd), &cwd_canonical) {
        GitDirectoryState::Trusted => return false,
        GitDirectoryState::Unsafe => return true,
        GitDirectoryState::None => {}
    }
    let mut current = PathBuf::from(cwd);
    loop {
        if has_bare_git_indicators(&current) {
            return true;
        }
        let parent = dirname(&current);
        if parent == current {
            return false;
        }
        match classify_dot_git_directory(&parent, &cwd_canonical) {
            GitDirectoryState::Trusted => return false,
            GitDirectoryState::Unsafe => return true,
            GitDirectoryState::None => {}
        }
        current = parent;
    }
}

/// `path.dirname` (the parent, or the path itself at a root).
fn dirname(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        Some(_) => PathBuf::from("."),
        None => path.to_path_buf(),
    }
}

fn classify_dot_git_directory(directory: &Path, cwd_canonical: &str) -> GitDirectoryState {
    let dot_git = directory.join(".git");
    let Ok(meta) = fs::symlink_metadata(&dot_git) else {
        return GitDirectoryState::None;
    };
    if meta.file_type().is_symlink() {
        return match fs::read_link(&dot_git) {
            Ok(target) => {
                let target = if target.is_absolute() {
                    target
                } else {
                    directory.join(target)
                };
                classify_git_dir_target(&target, cwd_canonical)
            }
            Err(_) => GitDirectoryState::Unsafe,
        };
    }
    if meta.is_file() {
        if meta.len() > MAX_GITDIR_FILE_BYTES {
            return GitDirectoryState::Unsafe;
        }
        let Ok(bytes) = fs::read(&dot_git) else {
            return GitDirectoryState::None;
        };
        let content = String::from_utf8_lossy(&bytes);
        if content.contains('\0') {
            return GitDirectoryState::Unsafe;
        }
        let Some(rest) = content.strip_prefix("gitdir: ") else {
            return GitDirectoryState::None;
        };
        let target_text = rest.trim_end_matches(['\r', '\n']);
        let target = Path::new(target_text);
        let target = if target.is_absolute() {
            target.to_path_buf()
        } else {
            directory.join(target)
        };
        return classify_git_dir_target(&target, cwd_canonical);
    }
    if meta.is_dir() {
        return if has_trusted_git_directory(&dot_git) {
            GitDirectoryState::Trusted
        } else {
            GitDirectoryState::None
        };
    }
    GitDirectoryState::None
}

fn classify_git_dir_target(target: &Path, cwd_canonical: &str) -> GitDirectoryState {
    let Some(target_canonical) = canonical_path(target) else {
        return GitDirectoryState::Unsafe;
    };
    if path_is_same_or_inside(&target_canonical, cwd_canonical) {
        return GitDirectoryState::Unsafe;
    }
    if !path_has_git_segment(&target_canonical) {
        return GitDirectoryState::Unsafe;
    }
    if has_valid_git_head(Path::new(&target_canonical)) {
        GitDirectoryState::Trusted
    } else {
        GitDirectoryState::None
    }
}

fn has_trusted_git_directory(directory: &Path) -> bool {
    if !has_valid_git_head(directory) {
        return false;
    }
    for child in ["objects", "refs"] {
        let Ok(meta) = fs::metadata(directory.join(child)) else {
            return false;
        };
        if !meta.is_dir() || meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    fs::metadata(directory.join("commondir")).is_err()
}

fn has_valid_git_head(directory: &Path) -> bool {
    let head_path = directory.join("HEAD");
    let Ok(meta) = fs::symlink_metadata(&head_path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > 4096 {
        return false;
    }
    let Ok(bytes) = fs::read(&head_path) else {
        return false;
    };
    let units: Vec<u16> = String::from_utf8_lossy(&bytes)
        .encode_utf16()
        .take(255)
        .collect();
    let head = String::from_utf16_lossy(&units);
    js_test(r"^ref:[ \t]*refs\/", &head)
        || js_test(r"^[0-9a-f]{40}([0-9a-f]{24})?[ \t\n\r]*$", &head)
}

fn has_bare_git_indicators(directory: &Path) -> bool {
    if let Ok(head) = fs::symlink_metadata(directory.join("HEAD"))
        && (head.is_file() || head.file_type().is_symlink())
    {
        return true;
    }
    ["objects", "refs"]
        .iter()
        .any(|child| fs::metadata(directory.join(child)).is_ok())
}

/// `realpathSync.native(resolve(path))`, slashes forward, lowercased.
fn canonical_path(path: &Path) -> Option<String> {
    let canonical = fs::canonicalize(path).ok()?;
    Some(
        canonical
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase(),
    )
}

fn path_is_same_or_inside(path: &str, base: &str) -> bool {
    let normalized_base = if base.ends_with('/') {
        base.to_string()
    } else {
        format!("{base}/")
    };
    path == base || path.starts_with(&normalized_base)
}

fn path_has_git_segment(path: &str) -> bool {
    path.split(['\\', '/'])
        .any(|segment| segment.to_lowercase() == ".git")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let mut dir = std::env::current_exe().expect("the test executable");
        dir.set_file_name(format!("git-runtime-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).expect("a scratch directory");
        dir
    }

    fn context(dir: &Path) -> BashReadonlyRuntimeContext {
        BashReadonlyRuntimeContext {
            working_directory: Some(dir.to_string_lossy().into_owned()),
            workspace_root: None,
        }
    }

    #[test]
    fn a_real_git_directory_is_trusted_and_a_gitdir_file_into_the_tree_is_not() {
        assert!(!is_git_runtime_context_unsafe(None));
        let repo = scratch("trusted");
        let git = repo.join(".git");
        fs::create_dir_all(git.join("objects")).expect("objects");
        fs::create_dir_all(git.join("refs")).expect("refs");
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        assert!(!is_git_runtime_context_unsafe(Some(&context(&repo))));

        let evil = scratch("evil");
        fs::create_dir_all(evil.join("inner")).expect("inner");
        fs::write(evil.join(".git"), "gitdir: inner\n").expect("gitdir file");
        assert!(is_git_runtime_context_unsafe(Some(&context(&evil))));

        let bare = scratch("bare");
        fs::create_dir_all(bare.join("refs")).expect("refs");
        assert!(is_git_runtime_context_unsafe(Some(&context(&bare))));
        assert!(is_git_runtime_context_unsafe(Some(&context(
            &bare.join("missing")
        ))));
    }
}
