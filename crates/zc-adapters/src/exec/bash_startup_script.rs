//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-startup-script.ts`: the scripts a
//! Bash command sources first (the shell init snapshot, the embedded-search prelude written to a
//! session file) as `. '<path>'` lines before the command.

use std::path::Path;

use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionRequest, ExecutionShellDialect, ExecutionShellProfile,
    ExecutionShellSelectionDialect,
};
use zc_contracts::path::git_bash::windows_path_to_git_bash_path;

use super::embedded_search_prelude::build_embedded_search_prelude_content;

/// `ExecutionShellDialect | "legacy-shell"`: the selection dialects.
pub type StartupShellDialect = ExecutionShellSelectionDialect;

/// The startup dialect of an execution dialect.
pub fn startup_dialect(dialect: ExecutionShellDialect) -> StartupShellDialect {
    match dialect {
        ExecutionShellDialect::Cmd => ExecutionShellSelectionDialect::Cmd,
        ExecutionShellDialect::Posix => ExecutionShellSelectionDialect::Posix,
        ExecutionShellDialect::GitBash => ExecutionShellSelectionDialect::GitBash,
    }
}

/// An internal script to write for a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashInternalScriptContent {
    /// Its name.
    pub id: String,
    /// Its text.
    pub content: String,
}

/// A written script: its host path and the path the shell sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterializedBashSourceScript {
    /// The host path.
    pub path: String,
    /// The path in the shell's notation.
    pub shell_path: String,
}

/// A script to source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BashSourceScript {
    /// The host path.
    pub path: String,
    /// The path in the shell's notation.
    pub shell_path: String,
    /// A missing script is not an error (`2>/dev/null || true`).
    pub optional: bool,
}

/// What [`apply_bash_sources_to_execution_request`] adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyBashSourcesOptions<'a> {
    /// Scripts sourced first (the shell init snapshot).
    pub leading_sources: Vec<BashSourceScript>,
    /// The output root.
    pub root_dir: &'a str,
    /// The session.
    pub session_id: &'a str,
    /// The shell dialect.
    pub shell_dialect: StartupShellDialect,
}

/// The request with its sources written before the command (Bash-profile shell commands only).
pub fn apply_bash_sources_to_execution_request(
    request: &ExecutionRequest,
    options: &ApplyBashSourcesOptions<'_>,
) -> ExecutionRequest {
    let ExecutionCommand::Shell {
        command,
        shell,
        shell_profile: Some(ExecutionShellProfile::PosixBash),
        shell_override,
    } = &request.command
    else {
        return request.clone();
    };
    let internal_script = build_embedded_search_prelude_content(
        request.bash_prelude.as_ref(),
        Some(options.shell_dialect),
    )
    .map(|content| BashInternalScriptContent {
        id: "embedded-search-startup".to_string(),
        content,
    });
    let materialized = materialize_bash_internal_source_script(
        internal_script.as_ref(),
        options.root_dir,
        options.session_id,
        Some(options.shell_dialect),
    );
    let mut sources = options.leading_sources.clone();
    if let Some(script) = materialized {
        sources.push(BashSourceScript {
            path: script.path,
            shell_path: script.shell_path,
            optional: false,
        });
    }
    let next = apply_bash_source_scripts(command, &sources);
    if &next == command {
        return request.clone();
    }
    ExecutionRequest {
        command: ExecutionCommand::Shell {
            command: next,
            shell: shell.clone(),
            shell_profile: Some(ExecutionShellProfile::PosixBash),
            shell_override: shell_override.clone(),
        },
        ..request.clone()
    }
}

/// Writes an internal script to `<root>/bash-startup/<session>/<id>-<hash>.sh` (mode 0600,
/// rewritten only when its content changed); `None` for no script, an empty one, or a shell
/// without POSIX sourcing. A write failure leaves the script out.
pub fn materialize_bash_internal_source_script(
    script: Option<&BashInternalScriptContent>,
    root_dir: &str,
    session_id: &str,
    shell_dialect: Option<StartupShellDialect>,
) -> Option<MaterializedBashSourceScript> {
    let script = script?;
    if !supports_bash_source_scripts(shell_dialect) || script.content.is_empty() {
        return None;
    }
    let session_dir = Path::new(root_dir)
        .join("bash-startup")
        .join(sanitize_path_segment(session_id));
    std::fs::create_dir_all(&session_dir).ok()?;
    let hash = &sha256_hex(&script.content)[..16];
    let path = session_dir.join(format!("{}-{hash}.sh", sanitize_path_segment(&script.id)));
    let current = std::fs::read(&path).ok();
    if current.as_deref() != Some(script.content.as_bytes()) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&path, &script.content).ok()?;
        // The file lives under ZCode's own storage; a mode that cannot be set is tolerated.
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    let path = path.to_string_lossy().into_owned();
    let shell_path = if shell_dialect == Some(ExecutionShellSelectionDialect::GitBash) {
        windows_path_to_git_bash_path(&path)
    } else {
        path.clone()
    };
    Some(MaterializedBashSourceScript { path, shell_path })
}

/// The command with one written script sourced first.
pub fn apply_bash_source_script(
    command: &str,
    materialized: Option<&MaterializedBashSourceScript>,
) -> String {
    let sources: Vec<BashSourceScript> = materialized
        .map(|script| BashSourceScript {
            path: script.path.clone(),
            shell_path: script.shell_path.clone(),
            optional: false,
        })
        .into_iter()
        .collect();
    apply_bash_source_scripts(command, &sources)
}

/// The command with `. '<path>'` lines before it (an optional source ignores its failure).
pub fn apply_bash_source_scripts(command: &str, sources: &[BashSourceScript]) -> String {
    if sources.is_empty() {
        return command.to_string();
    }
    let mut lines: Vec<String> = sources
        .iter()
        .map(|source| {
            let source_command = format!(". {}", quote_source_path(source));
            if source.optional {
                format!("{source_command} 2>/dev/null || true")
            } else {
                source_command
            }
        })
        .collect();
    lines.push(command.to_string());
    lines.join("\n")
}

fn supports_bash_source_scripts(dialect: Option<StartupShellDialect>) -> bool {
    matches!(
        dialect,
        Some(ExecutionShellSelectionDialect::Posix | ExecutionShellSelectionDialect::GitBash)
    )
}

/// The lowercase hex SHA-256 of a text.
pub(crate) fn sha256_hex(content: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, content.as_bytes());
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Runs of characters outside `[A-Za-z0-9._-]` become one `-`; leading and trailing `-` go;
/// `unknown` when nothing is left.
fn sanitize_path_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_run = false;
    for character in value.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            out.push(character);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed.to_string()
    }
}

fn shell_quote(value: &str) -> String {
    let safe = !value.is_empty()
        && value.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '/' | ':' | '=' | '.' | ',' | '@' | '%' | '+' | '-')
        });
    if safe {
        value.to_string()
    } else {
        shell_quote_always(value)
    }
}

fn shell_quote_always(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn quote_source_path(source: &BashSourceScript) -> String {
    if source.path == source.shell_path {
        shell_quote_always(&source.shell_path)
    } else {
        shell_quote(&source.shell_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts
    // (`# applyBashSourceScripts`) and lanes/t2/startup_probe.ts.

    fn source(path: &str, shell_path: &str, optional: bool) -> BashSourceScript {
        BashSourceScript {
            path: path.to_string(),
            shell_path: shell_path.to_string(),
            optional,
        }
    }

    #[test]
    fn source_lines_equal_the_original() {
        assert_eq!(apply_bash_source_scripts("ls", &[]), "ls");
        assert_eq!(
            apply_bash_source_scripts(
                "ls -la",
                &[
                    source(
                        "/r/shell-snapshots/snapshot-zsh-1-abc.sh",
                        "/r/shell-snapshots/snapshot-zsh-1-abc.sh",
                        true
                    ),
                    source("/r/it's.sh", "/r/it's.sh", false),
                    source("C:\\r\\a.sh", "/c/r/a.sh", false),
                    source("C:\\r\\b c.sh", "/c/r/b c.sh", true),
                ]
            ),
            ". '/r/shell-snapshots/snapshot-zsh-1-abc.sh' 2>/dev/null || true\n. '/r/it'\\''s.sh'\n. /c/r/a.sh\n. '/c/r/b c.sh' 2>/dev/null || true\nls -la"
        );
    }

    #[test]
    fn segments_and_hashes() {
        assert_eq!(sanitize_path_segment("sess_a b//c"), "sess_a-b-c");
        assert_eq!(sanitize_path_segment("--x--"), "x");
        assert_eq!(sanitize_path_segment("\u{e9}\u{e9}"), "unknown");
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            materialize_bash_internal_source_script(
                None,
                "/r",
                "s",
                Some(ExecutionShellSelectionDialect::Posix)
            ),
            None
        );
    }

    #[test]
    fn a_session_script_is_written_once() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("startup-script-{}", std::process::id()));
        let script = BashInternalScriptContent {
            id: "embedded-search-startup".to_string(),
            content: "f() { :; }".to_string(),
        };
        let written = materialize_bash_internal_source_script(
            Some(&script),
            &root.to_string_lossy(),
            "sess 1",
            Some(ExecutionShellSelectionDialect::Posix),
        )
        .unwrap();
        assert!(written.path.ends_with(&format!(
            "/bash-startup/sess-1/embedded-search-startup-{}.sh",
            &sha256_hex("f() { :; }")[..16]
        )));
        assert_eq!(
            std::fs::read_to_string(&written.path).unwrap(),
            "f() { :; }"
        );
        assert_eq!(written.shell_path, written.path);
    }
}
