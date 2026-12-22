//! Port of `apps/zcode-cli/packages/adapters/src/context/index.ts` (347 lines): the context
//! source of a session. [`NodeContextSourceAdapter`] answers with the environment facts (working
//! directory, platform, shell, system version, git snapshot), the project context (type,
//! package manager, scripts, build files of the project root), the local date and the user's
//! instruction files: `$HOME/.polybius/AGENTS.md` (scope user), then the nearest `AGENTS.md`
//! from the working directory up to the project root (the nearest directory with a `.git`
//! entry; without one, up to the file system root; scope workspace), the same file once, each
//! read up to `maxBytes` (100 KiB) and merged (the workspace file is the primary one). A fact
//! the request states is taken over and not detected.
//!
//! Differences: the original is asynchronous, this is blocking (`std::fs`); `resolve` is the
//! lexical absolute path (`std::env::current_dir` for a relative one), as node's `path.resolve`;
//! the bytes read are decoded as node's `Buffer.toString("utf8")` does with
//! `String::from_utf8_lossy` (an invalid or cut sequence becomes U+FFFD); a read failure's
//! diagnostic message is the operating system's text, not node's (`EACCES: ...`);
//! `nodeVersion` is "unknown" (no Node.js runs this program; no prompt section shows it);
//! `os.release()` is `/proc/sys/kernel/osrelease`; an array in `scripts` of a package.json
//! becomes an object with its indexes as keys.
//!
//! The chat screen calls [`resolve_user_instructions`] itself, once per session, and injects its
//! own port.

use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};
use zc_contracts::interfaces::context_source_port::{
    ContextSourceDiagnostic, ContextSourcePort, ContextSourceRequest, ContextSourceResolveOptions,
    ContextSourceSnapshot, EnvInfo, PackageManager, ProjectContext, ProjectType,
    ResolvedUserInstructionSource, ResolvedUserInstructions, UserInstructionSourceScope,
    UserInstructionsOptions,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::time::local_date::format_local_iso_date;
use zc_libs::tz::Tz;
use zc_rt::{CancelToken, Clock, SystemClock};
use zc_shared::runtime_env::EnvRecord;

use super::git_snapshot::resolve_git_snapshot;

/// `NodeContextSourceAdapterOptions`.
#[derive(Debug, Clone, Default)]
pub struct NodeContextSourceAdapterOptions {
    /// The environment; the process's when absent.
    pub env: Option<EnvRecord>,
}

/// `NodeContextSourceAdapter`.
#[derive(Debug, Clone)]
pub struct NodeContextSourceAdapter {
    env: EnvRecord,
}

/// `createNodeContextSourceAdapter`.
pub fn create_node_context_source_adapter(
    options: NodeContextSourceAdapterOptions,
) -> NodeContextSourceAdapter {
    NodeContextSourceAdapter {
        env: options
            .env
            .unwrap_or_else(zc_shared::port_env::process_env::<EnvRecord>),
    }
}

impl ContextSourcePort for NodeContextSourceAdapter {
    fn resolve_context_sources(
        &self,
        request: &ContextSourceRequest,
        _options: &ContextSourceResolveOptions,
        _cancel: &CancelToken,
    ) -> Result<ContextSourceSnapshot, PortError> {
        let working_directory = resolve(&request.working_directory).display().to_string();
        let mut diagnostics = Vec::new();
        let project_root = find_project_root(&working_directory);
        let env_info = request.env_info.clone().unwrap_or_else(|| {
            self.detect_env_info(
                &working_directory,
                request.effective_shell_display_name.as_deref(),
            )
        });
        // The working directory of the options is a required field here: the original's fallback
        // to the request's cannot apply.
        let user_instructions = request.user_instructions.as_ref().and_then(|options| {
            let options = UserInstructionsOptions {
                project_root: options
                    .project_root
                    .clone()
                    .or_else(|| project_root.clone()),
                ..options.clone()
            };
            resolve_user_instructions(&options, &mut diagnostics, &self.env)
        });
        let project_context = request
            .project_context
            .clone()
            .or_else(|| project_root.as_deref().map(detect_project_context));
        Ok(ContextSourceSnapshot {
            working_directory,
            env_info,
            current_date: Some(request.current_date.clone().unwrap_or_else(|| {
                format_local_iso_date(SystemClock::new().wall_ms(), &|utc_ms| {
                    i64::from(Tz::local().offset_at(utc_ms)) * 1000
                })
            })),
            user_instructions,
            project_context,
            diagnostics,
        })
    }
}

impl NodeContextSourceAdapter {
    /// `detectEnvInfo`.
    fn detect_env_info(&self, working_directory: &str, shell_name: Option<&str>) -> EnvInfo {
        let shell_path = ["SHELL", "ComSpec", "COMSPEC"]
            .iter()
            .find_map(|name| self.env.get(*name))
            .map_or("", String::as_str);
        let shell = match shell_name {
            Some(name) => name.to_string(),
            None if shell_path.is_empty() => "unknown".to_string(),
            None => Path::new(shell_path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let git = resolve_git_snapshot(working_directory, &SystemClock::new());
        EnvInfo {
            cwd: working_directory.to_string(),
            platform: node_platform().to_string(),
            shell,
            os_version: format!("{} {} {}", node_platform(), os_release(), node_arch()),
            node_version: "unknown".to_string(),
            is_git_repository: Some(git.is_git_repository),
            git_branch: git.git_branch,
            git_main_branch: git.git_main_branch,
            git_user: git.git_user,
            git_status: Some(git.git_status),
            git_status_lines: git.git_status_lines,
            recent_commits: git.recent_commits,
        }
    }
}

/// `process.platform`.
fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// `os.arch()`.
fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    }
}

/// `os.release()`.
fn os_release() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|text| text.trim_end().to_string())
        .unwrap_or_default()
}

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

/// `findDefaultUserInstructionFile`: `<home>/.polybius/AGENTS.md` when AGENTS.md is a priority
/// file and that file exists.
fn find_default_user_instruction_file(
    priority_files: &[String],
    env: &EnvRecord,
) -> Option<(String, String)> {
    if !priority_files.iter().any(|name| name == "AGENTS.md") {
        return None;
    }
    let file_path = resolve_user_home_dir(env)
        .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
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

/// `detectProjectContext`: the project type by its marker files (a package.json first, also one
/// that is no JSON), the package manager by its lock file, the scripts of the package.json and
/// the build files present.
fn detect_project_context(project_root: &str) -> ProjectContext {
    let root = Path::new(project_root);
    let has = |names: &[&str]| names.iter().any(|name| is_file(&root.join(name)));
    let mut scripts = None;
    let type_ = if has(&["package.json"]) {
        scripts = std::fs::read(root.join("package.json"))
            .ok()
            .and_then(|bytes| serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes)).ok())
            .and_then(|package| match package.get("scripts") {
                Some(Value::Object(scripts)) => Some(scripts.clone()),
                Some(Value::Array(items)) => Some(
                    items
                        .iter()
                        .enumerate()
                        .map(|(index, item)| (index.to_string(), item.clone()))
                        .collect::<Map<String, Value>>(),
                ),
                _ => None,
            });
        ProjectType::Node
    } else if has(&["requirements.txt", "pyproject.toml", "setup.py", "Pipfile"]) {
        ProjectType::Python
    } else if has(&["Cargo.toml"]) {
        ProjectType::Rust
    } else if has(&["go.mod"]) {
        ProjectType::Go
    } else if has(&["pom.xml", "build.gradle", "build.gradle.kts"]) {
        ProjectType::Java
    } else {
        ProjectType::Unknown
    };
    let package_manager = [
        ("pnpm-lock.yaml", PackageManager::Pnpm),
        ("yarn.lock", PackageManager::Yarn),
        ("bun.lockb", PackageManager::Bun),
        ("package-lock.json", PackageManager::Npm),
    ]
    .into_iter()
    .find_map(|(lock_file, manager)| has(&[lock_file]).then_some(manager));
    let build_files: Vec<String> = [
        "Makefile",
        "docker-compose.yml",
        "docker-compose.yaml",
        "Dockerfile",
    ]
    .into_iter()
    .filter(|name| has(&[name]))
    .map(str::to_string)
    .collect();
    ProjectContext {
        type_,
        package_manager,
        scripts,
        build_files: (!build_files.is_empty()).then_some(build_files),
    }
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

    /// Every row of lanes/t23/context_source_probe.out: the recorded tree is written into a
    /// scratch directory of the build and the adapter's answer is compared as text.
    #[test]
    fn context_sources_are_the_recorded_ones() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let base = std::env::current_exe()
            .expect("the test executable has a path")
            .with_file_name(format!("context-{}-{nanos}", std::process::id()));
        let record = zc_shared::data_root::port_names(include_str!(
            "../../../../lanes/t23/context_source_probe.out"
        ));
        let mut rows = 0;
        for line in record.lines() {
            let root = base.join(rows.to_string()).display().to_string();
            rows += 1;
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let spec: Value =
                serde_json::from_str(&row[1].to_string().replace("<root>", &root)).expect("a spec");
            std::fs::create_dir_all(format!("{root}/p")).expect("a scratch directory");
            for (path, text) in spec["tree"].as_object().expect("a tree") {
                let path = Path::new(&root).join(path);
                std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
                std::fs::write(path, text.as_str().expect("a text")).expect("a file");
            }
            let request: ContextSourceRequest =
                serde_json::from_value(spec["request"].clone()).expect("a request");
            let adapter = create_node_context_source_adapter(NodeContextSourceAdapterOptions {
                env: serde_json::from_value(spec["env"].clone()).expect("an environment"),
            });
            let snapshot = adapter
                .resolve_context_sources(
                    &request,
                    &ContextSourceResolveOptions::default(),
                    &CancelToken::new(),
                )
                .expect("a snapshot");
            let mut answer = serde_json::to_value(&snapshot).expect("json");
            let info = answer["envInfo"].as_object_mut().expect("facts");
            info.retain(|key, _| {
                !["isGit", "git", "recent"]
                    .iter()
                    .any(|prefix| key.starts_with(prefix))
            });
            if request.env_info.is_none() {
                assert_eq!(
                    info["osVersion"],
                    format!("{} {} {}", node_platform(), os_release(), node_arch())
                );
                info.insert("osVersion".into(), "<host>".into());
                info.insert("nodeVersion".into(), "<host>".into());
            }
            if request.current_date.is_none() {
                assert_eq!(answer["currentDate"].as_str().map(str::len), Some(10));
                answer["currentDate"] = "<host>".into();
            }
            assert_eq!(
                answer.to_string().replace(&root, "<root>"),
                row[2].to_string(),
                "case {}",
                row[0]
            );
        }
        assert_eq!(rows, 36);
    }

    #[test]
    fn resolve_is_lexical_and_absolute() {
        assert_eq!(resolve("/a/./b/../c/"), PathBuf::from("/a/c"));
        assert_eq!(resolve("/../.."), PathBuf::from("/"));
        assert_eq!(dirname(Path::new("/")), PathBuf::from("/"));
        assert_eq!(dirname(Path::new("/a")), PathBuf::from("/"));
    }
}
