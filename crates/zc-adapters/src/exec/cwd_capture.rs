//! Port of `apps/zcode-cli/packages/adapters/src/exec/cwd-capture.ts`: a Bash command writes the
//! directory it ended in (`pwd -P`, only on success) to a file, so that a `cd` persists to the
//! next call. Every call still starts a new shell; only the directory comes back, never
//! variables, aliases or functions.
//!
//! Difference from the TypeScript: the original puts the file in `os.tmpdir()`; here the
//! directory is a parameter (`NodeExecutionAdapterOptions::cwd_capture_dir`, whose default is
//! `os.tmpdir()` of the adapter's environment). [`CwdCapturePlan::command`] is `None` where the
//! original returns the request's own command object (no capture).

use std::path::Path;

use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionRequest, ExecutionShellDialect,
};
use zc_contracts::path::git_bash::{git_bash_path_to_windows_path, windows_path_to_git_bash_path};

/// The wrapped command and its capture file.
#[derive(Debug, Clone, PartialEq)]
pub struct CwdCapturePlan {
    /// The wrapped command, `None` when the request captures nothing.
    pub command: Option<ExecutionCommand>,
    /// The file the directory is written to.
    pub cwd_file_path: Option<String>,
}

/// Wraps a shell command that asks for it (`captureCwdAfterSuccess`) so that it writes its final
/// directory to a new file in `capture_dir`.
pub fn create_cwd_capture_plan(
    request: &ExecutionRequest,
    dialect: ExecutionShellDialect,
    capture_dir: &str,
) -> CwdCapturePlan {
    let ExecutionCommand::Shell {
        command,
        shell,
        shell_profile,
        shell_override,
    } = &request.command
    else {
        return no_capture();
    };
    if request.capture_cwd_after_success != Some(true) {
        return no_capture();
    }
    // The capture is best effort: when the directory cannot be made the shell's own redirect
    // fails and no directory comes back.
    let _ = std::fs::create_dir_all(capture_dir);
    let cwd_file_path = Path::new(capture_dir)
        .join(format!("zcode-{}-cwd", zc_libs::ids::uuid_v4()))
        .to_string_lossy()
        .into_owned();
    let wrapped_command = if dialect == ExecutionShellDialect::Cmd {
        create_windows_cmd_cwd_capture_command(command, &cwd_file_path)
    } else if dialect == ExecutionShellDialect::GitBash {
        create_posix_cwd_capture_command(command, &windows_path_to_git_bash_path(&cwd_file_path))
    } else {
        create_posix_cwd_capture_command(command, &cwd_file_path)
    };
    CwdCapturePlan {
        command: Some(ExecutionCommand::Shell {
            command: wrapped_command,
            shell: shell.clone(),
            shell_profile: *shell_profile,
            shell_override: shell_override.clone(),
        }),
        cwd_file_path: Some(cwd_file_path),
    }
}

fn no_capture() -> CwdCapturePlan {
    CwdCapturePlan {
        command: None,
        cwd_file_path: None,
    }
}

fn create_posix_cwd_capture_command(command: &str, cwd_file_path: &str) -> String {
    [
        command.to_string(),
        "__zcode_status=$?".to_string(),
        format!(
            "if [ \"$__zcode_status\" -eq 0 ]; then pwd -P > {}; fi",
            shell_quote(cwd_file_path)
        ),
        "exit \"$__zcode_status\"".to_string(),
    ]
    .join("\n")
}

fn create_windows_cmd_cwd_capture_command(command: &str, cwd_file_path: &str) -> String {
    [
        command.to_string(),
        "set \"__zcode_status=%ERRORLEVEL%\"".to_string(),
        format!(
            "if \"%__zcode_status%\"==\"0\" cd > {}",
            cmd_quote(cwd_file_path)
        ),
        "exit /b %__zcode_status%".to_string(),
    ]
    .join("\r\n")
}

/// The captured directory (resolved, and only when it is a directory); the file is removed in
/// every case.
pub fn read_captured_cwd(
    cwd_file_path: Option<&str>,
    dialect: ExecutionShellDialect,
) -> Option<String> {
    let path = cwd_file_path?;
    let value = read_capture(path, dialect);
    // The capture only feeds the session's own state; a failed clean-up never changes the
    // tool result.
    let _ = std::fs::remove_file(path);
    value
}

fn read_capture(path: &str, dialect: ExecutionShellDialect) -> Option<String> {
    let raw = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let value = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(&text);
    if value.is_empty() {
        return None;
    }
    let host_value = normalize_captured_cwd_for_host(value, dialect);
    if !std::fs::metadata(&host_value).ok()?.is_dir() {
        return None;
    }
    Some(
        std::fs::canonicalize(&host_value)
            .ok()?
            .to_string_lossy()
            .into_owned(),
    )
}

/// A Git Bash path (`/c/...`) as a Windows path; other dialects as they are.
pub fn normalize_captured_cwd_for_host(value: &str, dialect: ExecutionShellDialect) -> String {
    if dialect == ExecutionShellDialect::GitBash {
        git_bash_path_to_windows_path(value)
    } else {
        value.to_string()
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn cmd_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::interfaces::execution_port::ExecutionRequest;

    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts
    // (`# createCwdCapturePlan`).

    fn scratch() -> std::path::PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("cwd-capture-{}", std::process::id()))
    }

    #[test]
    fn the_wrapper_and_the_read_back_equal_the_original() {
        let dir = scratch();
        let command: ExecutionCommand = serde_json::from_value(
            json!({ "mode": "shell", "command": "cd sub && ls", "shellProfile": "posix-bash" }),
        )
        .unwrap();
        let mut request = ExecutionRequest::new(command.clone());
        assert_eq!(
            create_cwd_capture_plan(
                &request,
                ExecutionShellDialect::Posix,
                &dir.to_string_lossy()
            ),
            no_capture()
        );
        request.capture_cwd_after_success = Some(true);
        let plan = create_cwd_capture_plan(
            &request,
            ExecutionShellDialect::Posix,
            &dir.to_string_lossy(),
        );
        let path = plan.cwd_file_path.clone().unwrap();
        let name = Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            name.starts_with("zcode-") && name.ends_with("-cwd") && name.len() == 46,
            "{name}"
        );
        let Some(ExecutionCommand::Shell {
            command: wrapped, ..
        }) = plan.command
        else {
            panic!("a shell command");
        };
        assert_eq!(
            wrapped.replace(&path, "<PATH>"),
            "cd sub && ls\n__zcode_status=$?\nif [ \"$__zcode_status\" -eq 0 ]; then pwd -P > '<PATH>'; fi\nexit \"$__zcode_status\""
        );
        std::fs::write(&path, format!("{}\n", dir.to_string_lossy())).unwrap();
        assert_eq!(
            read_captured_cwd(Some(&path), ExecutionShellDialect::Posix),
            Some(
                std::fs::canonicalize(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            )
        );
        assert!(!Path::new(&path).exists());
        assert_eq!(
            read_captured_cwd(Some(&path), ExecutionShellDialect::Posix),
            None
        );
        assert_eq!(
            normalize_captured_cwd_for_host("/c/x", ExecutionShellDialect::Posix),
            "/c/x"
        );
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
