//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-shell-provider.ts`: which shell runs
//! the Bash commands of a session (a session snapshot of the selection, else zsh or bash found
//! through `SHELL`, `PATH` and the usual directories, else the legacy system shell).
//!
//! Differences from the TypeScript:
//! - `accessSync(path, X_OK)` is a metadata check (a file or directory with an execute bit);
//!   the unsafe-code rule keeps `access(2)` out of this crate.
//! - Windows, NOT PORTED (Windows is out of scope for the port's child processes, see
//!   `zc_rt::child`): the user-config Git Bash and CMD choices and the Git Bash detection
//!   (`resolveWindowsGitBashShell`, `resolveWindowsBashShellProvider`,
//!   `inferWindowsGitBashPathsFromGitExe`, `resolveWindowsCmdOverridePath`). On `win32` without a
//!   snapshot selection the result is the legacy selection, the original's last fallback.

use zc_contracts::interfaces::execution_port::{
    ExecutionShellDialect, ExecutionShellDisplay, ExecutionShellSelection,
    ExecutionShellSelectionDialect, ExecutionShellSource,
};
use zc_shared::runtime_env::EnvRecord;

use super::execution_command::SpawnShell;

/// `"bash" | "zsh"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PosixShellKind {
    Bash,
    Zsh,
}

impl PosixShellKind {
    fn as_str(self) -> &'static str {
        match self {
            PosixShellKind::Bash => "bash",
            PosixShellKind::Zsh => "zsh",
        }
    }
}

/// Checks that a path can be executed (tests inject one).
pub type ExecutableCheck<'a> = &'a dyn Fn(&str) -> bool;

/// What [`resolve_effective_bash_shell_selection`] looks at.
pub struct EffectiveBashShellResolveOptions<'a> {
    /// The environment.
    pub env: &'a EnvRecord,
    /// The Node platform name.
    pub platform: &'a str,
    /// The executable check (default: the file system).
    pub exists: Option<ExecutableCheck<'a>>,
    /// The session's shell selection.
    pub override_: Option<&'a ExecutionShellSelection>,
}

const FIXED_POSIX_SHELL_DIRS: [&str; 4] =
    ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"];

/// How a shell is started for Bash commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashShellProvider {
    /// Its dialect.
    pub dialect: ExecutionShellDialect,
    /// Variables set for the child (`GIT_EDITOR`, `SHELL`).
    pub env_overlay: Option<EnvRecord>,
    /// The shell's path.
    pub file: String,
    /// How Node's `shell` option is set.
    pub shell: SpawnShell,
}

/// The selection and, when one was found, the shell that runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveBashShellResolution {
    /// The selection.
    pub selection: ExecutionShellSelection,
    /// The shell.
    pub provider: Option<BashShellProvider>,
}

/// The shell of the Bash commands: the session's snapshot selection when there is one, else
/// the platform's detection.
pub fn resolve_effective_bash_shell_selection(
    options: &EffectiveBashShellResolveOptions<'_>,
) -> EffectiveBashShellResolution {
    if let Some(snapshot) = resolve_shell_snapshot_selection(options.override_) {
        return snapshot;
    }
    if options.platform == "win32" {
        return legacy_shell_selection();
    }
    resolve_effective_posix_bash_shell_selection(options)
}

/// The first executable bash or zsh among `SHELL` (when it is one of them), `PATH` and the
/// usual directories, preferring the kind `SHELL` names.
pub fn resolve_posix_bash_shell(
    env: &EnvRecord,
    exists: Option<ExecutableCheck<'_>>,
) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(shell) = env.get("SHELL").filter(|shell| !shell.is_empty())
        && posix_shell_kind(shell).is_some()
    {
        candidates.push(shell.clone());
    }
    for kind in preferred_posix_shell_kinds(env) {
        candidates.extend(path_candidates(kind, env));
        candidates.extend(fixed_posix_shell_candidates(kind));
    }
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter(|candidate| seen.insert(candidate.clone()))
        .find(|candidate| is_executable_candidate(candidate, exists))
}

fn create_git_bash_provider(shell_path: &str) -> BashShellProvider {
    BashShellProvider {
        dialect: ExecutionShellDialect::GitBash,
        env_overlay: Some(shell_overlay(shell_path)),
        file: shell_path.to_string(),
        shell: SpawnShell::No,
    }
}

fn create_posix_shell_provider(shell_path: &str) -> BashShellProvider {
    BashShellProvider {
        dialect: ExecutionShellDialect::Posix,
        env_overlay: Some(shell_overlay(shell_path)),
        file: shell_path.to_string(),
        shell: SpawnShell::No,
    }
}

fn shell_overlay(shell_path: &str) -> EnvRecord {
    let mut overlay = EnvRecord::new();
    overlay.insert("GIT_EDITOR".to_string(), "true".to_string());
    overlay.insert("SHELL".to_string(), shell_path.to_string());
    overlay
}

fn resolve_shell_snapshot_selection(
    selection: Option<&ExecutionShellSelection>,
) -> Option<EffectiveBashShellResolution> {
    let selection = selection?;
    if selection.source == ExecutionShellSource::UserConfig {
        return None;
    }
    Some(EffectiveBashShellResolution {
        provider: create_shell_provider_from_selection(selection),
        selection: selection.clone(),
    })
}

fn create_shell_provider_from_selection(
    selection: &ExecutionShellSelection,
) -> Option<BashShellProvider> {
    let path = selection.path.as_deref()?;
    match selection.dialect {
        ExecutionShellSelectionDialect::GitBash => Some(create_git_bash_provider(path)),
        ExecutionShellSelectionDialect::Cmd => Some(create_windows_cmd_provider(path)),
        ExecutionShellSelectionDialect::Posix => Some(create_posix_shell_provider(path)),
        ExecutionShellSelectionDialect::LegacyShell => None,
    }
}

fn resolve_effective_posix_bash_shell_selection(
    options: &EffectiveBashShellResolveOptions<'_>,
) -> EffectiveBashShellResolution {
    let Some(bash_shell) = resolve_posix_bash_shell(options.env, options.exists) else {
        return legacy_shell_selection();
    };
    let kind = posix_shell_kind(&bash_shell)
        .unwrap_or(PosixShellKind::Bash)
        .as_str();
    EffectiveBashShellResolution {
        provider: Some(create_posix_shell_provider(&bash_shell)),
        selection: ExecutionShellSelection {
            id: Some(format!("auto:{kind}")),
            label: Some(kind.to_string()),
            path: Some(bash_shell.clone()),
            dialect: ExecutionShellSelectionDialect::Posix,
            source: ExecutionShellSource::AutoDetected,
            display: ExecutionShellDisplay {
                name: kind.to_string(),
            },
        },
    }
}

fn legacy_shell_selection() -> EffectiveBashShellResolution {
    EffectiveBashShellResolution {
        selection: ExecutionShellSelection {
            id: None,
            label: None,
            path: None,
            dialect: ExecutionShellSelectionDialect::LegacyShell,
            source: ExecutionShellSource::LegacyFallback,
            display: ExecutionShellDisplay {
                name: "system shell".to_string(),
            },
        },
        provider: None,
    }
}

fn create_windows_cmd_provider(shell_path: &str) -> BashShellProvider {
    BashShellProvider {
        dialect: ExecutionShellDialect::Cmd,
        env_overlay: None,
        file: shell_path.to_string(),
        shell: SpawnShell::Path(shell_path.to_string()),
    }
}

fn preferred_posix_shell_kinds(env: &EnvRecord) -> [PosixShellKind; 2] {
    match env.get("SHELL") {
        Some(shell) if posix_shell_kind(shell) == Some(PosixShellKind::Bash) => {
            [PosixShellKind::Bash, PosixShellKind::Zsh]
        }
        _ => [PosixShellKind::Zsh, PosixShellKind::Bash],
    }
}

fn path_candidates(kind: PosixShellKind, env: &EnvRecord) -> Vec<String> {
    let Some(path_value) = env.get("PATH").filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    path_value
        .split(':')
        .filter(|entry| !entry.is_empty())
        .map(|entry| join_path(entry, kind.as_str()))
        .collect()
}

fn fixed_posix_shell_candidates(kind: PosixShellKind) -> Vec<String> {
    FIXED_POSIX_SHELL_DIRS
        .iter()
        .map(|dir| join_path(dir, kind.as_str()))
        .collect()
}

/// `path.join(dir, name)` for POSIX paths: an empty part is skipped, `.` and `..` are folded, a
/// trailing separator stays, `.` when nothing is left.
fn join_path(dir: &str, name: &str) -> String {
    let joined = match (dir, name) {
        ("", only) | (only, "") => only.to_string(),
        _ => format!("{dir}/{name}"),
    };
    let absolute = joined.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            ".." if absolute => {}
            other => kept.push(other),
        }
    }
    let folded = kept.join("/");
    let trailing = if joined.ends_with('/') { "/" } else { "" };
    match (absolute, folded.is_empty()) {
        (true, true) => "/".to_string(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

fn posix_shell_kind(path: &str) -> Option<PosixShellKind> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.contains("bash") {
        Some(PosixShellKind::Bash)
    } else if name.contains("zsh") {
        Some(PosixShellKind::Zsh)
    } else {
        None
    }
}

/// The path can be executed: the injected check, else a file-system entry with an execute bit.
pub fn is_executable_candidate(path: &str, exists: Option<ExecutableCheck<'_>>) -> bool {
    if let Some(exists) = exists {
        return exists(path);
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Node's answers for `join` of two parts (lanes/t23/path_join_probe.out).
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in include_str!("../../../../lanes/t23/path_join_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.len() != 2 {
                continue;
            }
            rows += 1;
            let part = |index: usize| args[index].as_str().expect("a text");
            let answer = join_path(part(0), part(1));
            if row["out"] != answer.as_str() {
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!(rows, 1225);
        assert!(wrong.is_empty(), "{} wrong: {}", wrong.len(), wrong[0]);
    }

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts
    // (`# resolveEffectiveBashShellSelection`).

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn resolve(
        environment: &[(&str, &str)],
        executables: &[&str],
        override_: Option<ExecutionShellSelection>,
    ) -> String {
        let env = env(environment);
        let exists = |path: &str| executables.contains(&path);
        let resolution =
            resolve_effective_bash_shell_selection(&EffectiveBashShellResolveOptions {
                env: &env,
                platform: "linux",
                exists: Some(&exists),
                override_: override_.as_ref(),
            });
        let provider = resolution.provider.map(|provider| {
            format!(
                "{:?}|{}|{:?}",
                provider.dialect, provider.file, provider.env_overlay
            )
        });
        format!(
            "{} {:?}",
            serde_json::to_string(&resolution.selection).unwrap(),
            provider
        )
    }

    fn selection(
        dialect: &str,
        path: Option<&str>,
        source: &str,
        name: &str,
    ) -> ExecutionShellSelection {
        let mut value = serde_json::json!({ "dialect": dialect, "source": source, "display": { "name": name } });
        if let Some(path) = path {
            value["path"] = serde_json::Value::from(path);
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn selections_equal_the_original() {
        let auto = |kind: &str, path: &str| {
            format!(
                r#"{{"id":"auto:{kind}","label":"{kind}","path":"{path}","dialect":"posix","source":"auto-detected","display":{{"name":"{kind}"}}}} Some("Posix|{path}|Some({{\"GIT_EDITOR\": \"true\", \"SHELL\": \"{path}\"}})")"#
            )
        };
        assert_eq!(
            resolve(
                &[
                    ("SHELL", "/usr/bin/fish"),
                    ("PATH", "/usr/local/bin:/usr/bin")
                ],
                &["/usr/bin/zsh", "/usr/bin/bash"],
                None
            ),
            auto("zsh", "/usr/bin/zsh")
        );
        assert_eq!(
            resolve(
                &[("SHELL", "/bin/bash"), ("PATH", "/usr/bin")],
                &["/bin/bash", "/usr/bin/zsh"],
                None
            ),
            auto("bash", "/bin/bash")
        );
        assert_eq!(
            resolve(
                &[("SHELL", "/opt/bash"), ("PATH", "/usr/bin")],
                &["/usr/bin/zsh", "/usr/bin/bash"],
                None
            ),
            auto("bash", "/usr/bin/bash")
        );
        assert_eq!(
            resolve(&[("SHELL", "/bin/zsh"), ("PATH", "")], &["/bin/zsh"], None),
            auto("zsh", "/bin/zsh")
        );
        let legacy = r#"{"dialect":"legacy-shell","source":"legacy-fallback","display":{"name":"system shell"}} None"#;
        assert_eq!(resolve(&[("PATH", "/x")], &[], None), legacy);
        assert_eq!(
            resolve(&[("SHELL", "/bin/sh")], &["/opt/homebrew/bin/bash"], None),
            auto("bash", "/opt/homebrew/bin/bash")
        );
        assert_eq!(
            resolve(&[("PATH", "::/q:")], &["/q/bash"], None),
            auto("bash", "/q/bash")
        );
        assert_eq!(
            resolve(
                &[("PATH", "/usr/bin")],
                &[],
                Some(selection(
                    "posix",
                    Some("/snap/zsh"),
                    "auto-detected",
                    "zsh"
                ))
            ),
            r#"{"path":"/snap/zsh","dialect":"posix","source":"auto-detected","display":{"name":"zsh"}} Some("Posix|/snap/zsh|Some({\"GIT_EDITOR\": \"true\", \"SHELL\": \"/snap/zsh\"})")"#
        );
        assert_eq!(
            resolve(
                &[("PATH", "/usr/bin")],
                &["/usr/bin/zsh"],
                Some(selection("posix", None, "legacy-fallback", "system shell"))
            ),
            r#"{"dialect":"posix","source":"legacy-fallback","display":{"name":"system shell"}} None"#
        );
        assert_eq!(
            resolve(
                &[("PATH", "/usr/bin")],
                &["/usr/bin/zsh"],
                Some(selection("posix", Some("/x/bash"), "user-config", "bash"))
            ),
            auto("zsh", "/usr/bin/zsh")
        );
        assert_eq!(
            resolve(
                &[("PATH", "/usr/bin")],
                &["/usr/bin/zsh"],
                Some(selection(
                    "legacy-shell",
                    Some("/x/sh"),
                    "auto-detected",
                    "system shell"
                ))
            ),
            r#"{"path":"/x/sh","dialect":"legacy-shell","source":"auto-detected","display":{"name":"system shell"}} None"#
        );
    }
}
