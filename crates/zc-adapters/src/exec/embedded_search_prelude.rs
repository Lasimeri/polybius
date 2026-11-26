//! Port of `apps/zcode-cli/packages/adapters/src/exec/embedded-search-prelude.ts`: the shell
//! functions that route `find`, `grep` and (as a fallback) `rg` of a Bash command to the
//! embedded search backend (bfs and ugrep behaviour), written before the command.

use std::sync::OnceLock;

use zc_contracts::interfaces::execution_port::{
    EmbeddedSearchBackend, ExecutionEmbeddedSearchPrelude, ExecutionEmbeddedSearchPreludeKind,
    ExecutionShellSelectionDialect,
};
use zc_contracts::path::git_bash::windows_path_to_git_bash_path;
use zc_regex::JsRegex;

// ugrep's -z/-Z differ from GNU grep's null-data meaning; these arguments go to the system grep.
const GREP_BYPASS_CASE_PATTERN: &str = "-*-filter*|-*-pager*|-*-view*|-*-format-open*|-*-config*|---*|-@*|-*-save-config*|-[Zz]*|-[!-]*[Zz]*|--null|--null-data";

const BFS_DEFAULT_ARGS: [&str; 4] = ["-S", "dfs", "-regextype", "findutils-default"];

const UGREP_DEFAULT_ARGS: [&str; 10] = [
    "-G",
    "--ignore-files",
    "--hidden",
    "-I",
    "--exclude-dir=.git",
    "--exclude-dir=.svn",
    "--exclude-dir=.hg",
    "--exclude-dir=.bzr",
    "--exclude-dir=.jj",
    "--exclude-dir=.sl",
];

/// The command with the prelude written before it (the command alone without a prelude).
pub fn apply_embedded_search_prelude(
    command: &str,
    prelude: Option<&ExecutionEmbeddedSearchPrelude>,
    shell_dialect: Option<ExecutionShellSelectionDialect>,
) -> String {
    match build_embedded_search_prelude_content(prelude, shell_dialect) {
        Some(content) => format!("{content}\n{command}"),
        None => command.to_string(),
    }
}

/// The prelude text, or `None` without an embedded-search prelude or for a shell without POSIX
/// functions (CMD, the legacy shell).
pub fn build_embedded_search_prelude_content(
    prelude: Option<&ExecutionEmbeddedSearchPrelude>,
    shell_dialect: Option<ExecutionShellSelectionDialect>,
) -> Option<String> {
    let prelude = prelude?;
    if prelude.kind != ExecutionEmbeddedSearchPreludeKind::EmbeddedSearch {
        return None;
    }
    if !supports_posix_shell_function_prelude(shell_dialect) {
        return None;
    }
    let backend = normalize_backend_for_shell(&prelude.backend, shell_dialect);
    // Windows ships no bfs; Git Bash keeps the system find.
    let should_wrap_find = shell_dialect != Some(ExecutionShellSelectionDialect::GitBash);
    let mut content: Vec<String> = Vec::new();
    if prelude.find_and_grep_enabled != Some(false) {
        if should_wrap_find {
            content.push("unalias find 2>/dev/null || true".to_string());
        }
        content.push("unalias grep 2>/dev/null || true".to_string());
        if should_wrap_find {
            content.push(create_find_function(&backend));
        }
        content.push(create_grep_function(&backend));
    }
    if let Some(fallback) = create_ripgrep_fallback(&backend) {
        content.push(fallback);
    }
    Some(content.join("\n"))
}

fn supports_posix_shell_function_prelude(dialect: Option<ExecutionShellSelectionDialect>) -> bool {
    !matches!(
        dialect,
        Some(ExecutionShellSelectionDialect::Cmd | ExecutionShellSelectionDialect::LegacyShell)
    )
}

fn normalize_backend_for_shell(
    backend: &EmbeddedSearchBackend,
    dialect: Option<ExecutionShellSelectionDialect>,
) -> EmbeddedSearchBackend {
    if dialect != Some(ExecutionShellSelectionDialect::GitBash) {
        return backend.clone();
    }
    match backend {
        EmbeddedSearchBackend::NativeBinaries {
            find_command,
            grep_command,
            rg_command,
        } => EmbeddedSearchBackend::NativeBinaries {
            find_command: normalize_git_bash_path_arg(find_command),
            grep_command: normalize_git_bash_path_arg(grep_command),
            rg_command: normalize_git_bash_path_arg(rg_command),
        },
        EmbeddedSearchBackend::InternalCli { command, args, env } => {
            EmbeddedSearchBackend::InternalCli {
                command: normalize_git_bash_path_arg(command),
                args: args.as_ref().map(|args| {
                    args.iter()
                        .map(|arg| normalize_git_bash_path_arg(arg))
                        .collect()
                }),
                env: env.clone(),
            }
        }
        EmbeddedSearchBackend::Argv0Dispatch { command, args, env } => {
            EmbeddedSearchBackend::Argv0Dispatch {
                command: normalize_git_bash_path_arg(command),
                args: args.as_ref().map(|args| {
                    args.iter()
                        .map(|arg| normalize_git_bash_path_arg(arg))
                        .collect()
                }),
                env: env.clone(),
            }
        }
    }
}

fn normalize_git_bash_path_arg(value: &str) -> String {
    if is_windows_absolute_path(value) {
        windows_path_to_git_bash_path(value)
    } else {
        value.to_string()
    }
}

fn is_windows_absolute_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\'))
        || value.starts_with("\\\\")
}

fn create_find_function(backend: &EmbeddedSearchBackend) -> String {
    match backend {
        EmbeddedSearchBackend::InternalCli { command, args, env } => create_function(
            "find",
            command,
            &format!(
                "{} find \"$@\"",
                create_command_invocation(command, args, env)
            ),
        ),
        EmbeddedSearchBackend::Argv0Dispatch { command, args, env } => create_function(
            "find",
            command,
            &format!(
                "ARGV0=bfs {} {} \"$@\"",
                create_command_invocation(command, args, env),
                BFS_DEFAULT_ARGS.join(" ")
            ),
        ),
        EmbeddedSearchBackend::NativeBinaries { find_command, .. } => create_function(
            "find",
            find_command,
            &format!(
                "command {} {} \"$@\"",
                shell_quote(find_command),
                BFS_DEFAULT_ARGS.join(" ")
            ),
        ),
    }
}

fn create_grep_function(backend: &EmbeddedSearchBackend) -> String {
    match backend {
        EmbeddedSearchBackend::InternalCli { command, args, env } => create_function(
            "grep",
            command,
            &format!(
                "{} grep \"$@\"",
                create_command_invocation(command, args, env)
            ),
        ),
        EmbeddedSearchBackend::Argv0Dispatch { command, args, env } => create_function(
            "grep",
            command,
            &format!(
                "ARGV0=ugrep {} {} \"$@\"",
                create_command_invocation(command, args, env),
                UGREP_DEFAULT_ARGS.join(" ")
            ),
        ),
        EmbeddedSearchBackend::NativeBinaries { grep_command, .. } => create_function(
            "grep",
            grep_command,
            &format!(
                "command {} {} \"$@\"",
                shell_quote(grep_command),
                UGREP_DEFAULT_ARGS.join(" ")
            ),
        ),
    }
}

fn create_ripgrep_fallback(backend: &EmbeddedSearchBackend) -> Option<String> {
    let (backend_command, invocation) = match backend {
        // A backend without a native rg; the Node/WASM forwarding that loses stdin is not
        // brought back.
        EmbeddedSearchBackend::InternalCli { .. } => return None,
        EmbeddedSearchBackend::Argv0Dispatch { command, args, env } => (
            command.clone(),
            format!(
                "ARGV0=rg {} \"$@\"",
                create_command_invocation(command, args, env)
            ),
        ),
        // An rg of the same name is no fallback: the outer check already proved the shell has
        // no executable rg, and a function would make `command -v` lie.
        EmbeddedSearchBackend::NativeBinaries { rg_command, .. } => {
            if rg_command == "rg" {
                return None;
            }
            (
                rg_command.clone(),
                format!("command {} \"$@\"", shell_quote(rg_command)),
            )
        }
    };
    Some(
        [
            "if ! (unalias rg 2>/dev/null; command -v rg) >/dev/null 2>&1; then".to_string(),
            "  unalias rg 2>/dev/null || true".to_string(),
            indent_shell_content(&create_function("rg", &backend_command, &invocation)),
            "fi".to_string(),
        ]
        .join("\n"),
    )
}

fn create_function(name: &str, backend_command: &str, invocation: &str) -> String {
    let mut lines = vec![format!("{name}() {{")];
    if name == "grep" {
        lines.extend(create_grep_bypass_lines());
    }
    lines.push(format!(
        "  command -v {} >/dev/null 2>&1 || {{ command {name} \"$@\"; return; }}",
        shell_quote(backend_command)
    ));
    lines.push(format!("  {invocation}"));
    lines.push("}".to_string());
    lines.join("\n")
}

fn indent_shell_content(content: &str) -> String {
    content
        .split('\n')
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn create_grep_bypass_lines() -> Vec<String> {
    vec![
        "  local _zcode_grep_arg".to_string(),
        "  for _zcode_grep_arg in \"$@\"; do".to_string(),
        format!(
            "    case \"$_zcode_grep_arg\" in {GREP_BYPASS_CASE_PATTERN}) command grep \"$@\"; return ;; esac"
        ),
        "  done".to_string(),
    ]
}

/// `createCommandInvocation` of a command backend (internal CLI or argv0 dispatch).
fn create_command_invocation(
    command: &str,
    args: &Option<Vec<String>>,
    env: &Option<serde_json::Map<String, serde_json::Value>>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (name, value) in env.iter().flatten() {
        let value = value
            .as_str()
            .map_or_else(|| zc_json::stringify::to_string(value), str::to_string);
        parts.push(format!("{name}={}", shell_quote(&value)));
    }
    parts.push("command".to_string());
    parts.push(shell_quote(command));
    parts.extend(args.iter().flatten().map(|arg| shell_quote(arg)));
    parts.join(" ")
}

fn shell_quote(value: &str) -> String {
    static SAFE: OnceLock<JsRegex> = OnceLock::new();
    let safe = SAFE.get_or_init(|| {
        JsRegex::new(r"^[A-Za-z0-9_/:=.,@%+-]+$", "u").expect("the safe-word regex is valid")
    });
    if safe.is_match(value) {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/startup_probe.ts.

    fn prelude(value: serde_json::Value) -> ExecutionEmbeddedSearchPrelude {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn preludes_equal_the_original() {
        let argv0 = prelude(json!({ "kind": "embedded-search", "backend": {
            "kind": "argv0-dispatch", "command": "/opt/zcode bin", "args": ["--x"], "env": { "A": "b c" } } }));
        let text = build_embedded_search_prelude_content(
            Some(&argv0),
            Some(ExecutionShellSelectionDialect::Posix),
        )
        .unwrap();
        assert_eq!(
            (
                zc_json::utf16::len(&text),
                crate::exec::bash_startup_script::sha256_hex(&text)
            ),
            (ARGV0_LEN, ARGV0_SHA.to_string())
        );
        let native = prelude(json!({ "kind": "embedded-search", "backend": {
            "kind": "native-binaries", "findCommand": "bfs", "grepCommand": "/u/ugrep", "rgCommand": "/u/rg" } }));
        let text = build_embedded_search_prelude_content(Some(&native), None).unwrap();
        assert_eq!(
            (
                zc_json::utf16::len(&text),
                crate::exec::bash_startup_script::sha256_hex(&text)
            ),
            (NATIVE_LEN, NATIVE_SHA.to_string())
        );
        let internal = prelude(
            json!({ "kind": "embedded-search", "findAndGrepEnabled": false,
            "backend": { "kind": "internal-cli", "command": "zc" } }),
        );
        assert_eq!(
            build_embedded_search_prelude_content(Some(&internal), None).as_deref(),
            Some("")
        );
        let git_bash = prelude(json!({ "kind": "embedded-search", "backend": {
            "kind": "native-binaries", "findCommand": "C:\\b\\bfs.exe", "grepCommand": "C:\\b\\ugrep.exe", "rgCommand": "rg" } }));
        let text = build_embedded_search_prelude_content(
            Some(&git_bash),
            Some(ExecutionShellSelectionDialect::GitBash),
        )
        .unwrap();
        assert_eq!(
            (
                zc_json::utf16::len(&text),
                crate::exec::bash_startup_script::sha256_hex(&text)
            ),
            (GIT_BASH_LEN, GIT_BASH_SHA.to_string())
        );
        assert_eq!(
            build_embedded_search_prelude_content(
                Some(&native),
                Some(ExecutionShellSelectionDialect::Cmd)
            ),
            None
        );
        assert_eq!(apply_embedded_search_prelude("ls", None, None), "ls");
    }

    const ARGV0_LEN: usize = 1036;
    const ARGV0_SHA: &str = "c815523d28daf24505ca5471f89d39f86875b02d67818087f6d2f21c9ba748b9";
    const NATIVE_LEN: usize = 905;
    const NATIVE_SHA: &str = "d9f13a3c763b33f485ff39e8665b3b3cc29de083f3bd482bf24f77174c6c9c57";
    const GIT_BASH_LEN: usize = 543;
    const GIT_BASH_SHA: &str = "388cc6bb0e34a983636f6b0a1c347da658e66a1fdfc04156354b7b9de47454fd";
}
