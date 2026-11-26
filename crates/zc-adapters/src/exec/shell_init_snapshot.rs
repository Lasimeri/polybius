//! Port of `apps/zcode-cli/packages/adapters/src/exec/shell-init-snapshot.ts`: a snapshot of the
//! user's interactive shell setup (functions, options, aliases, `PATH` after `~/.zshrc` or
//! `~/.bashrc`), made once per shell by a login shell and sourced by every Bash command, so
//! that commands run in a plain (non-login) shell with the user's setup.
//!
//! Differences from the TypeScript:
//! - `execFile` is `zc_rt::child::run_child` (10 s timeout, output capped at 1 MiB, process
//!   group killed on timeout); a non-zero exit, a timeout or output beyond the cap gives no
//!   snapshot, as `execFile` rejects in those cases. Tests inject the runner
//!   ([`ShellInitSnapshotManager::with_exec_file`]).
//! - The cache holds one creation per root, dialect and shell; concurrent requests for the same
//!   key wait for the first (the original shares one promise).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zc_contracts::interfaces::execution_port::ExecutionShellSelectionDialect;
use zc_contracts::path::git_bash::windows_path_to_git_bash_path;
use zc_rt::child::{ChildSpec, run_child};
use zc_rt::{CancelToken, SystemClock};
use zc_shared::runtime_env::EnvRecord;

use super::bash_startup_script::StartupShellDialect;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const SNAPSHOT_TIMEOUT_MS: u64 = 10_000;
const SNAPSHOT_MAX_BUFFER_BYTES: usize = 1_048_576;

/// Snapshots older than this many days are removed when an adapter starts.
pub const DEFAULT_SHELL_INIT_SNAPSHOT_RETENTION_DAYS: i64 = 30;

/// Runs a program with arguments and an environment; `Ok(stdout)` when it exited with 0.
pub type ShellInitSnapshotExecFile =
    Arc<dyn Fn(&str, &[String], &EnvRecord) -> Result<String, String> + Send + Sync>;

/// `"bash" | "zsh" | "sh"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellInitSnapshotShellKind {
    /// bash.
    Bash,
    /// zsh.
    Zsh,
    /// Any other POSIX shell.
    Sh,
}

impl ShellInitSnapshotShellKind {
    fn as_str(self) -> &'static str {
        match self {
            ShellInitSnapshotShellKind::Bash => "bash",
            ShellInitSnapshotShellKind::Zsh => "zsh",
            ShellInitSnapshotShellKind::Sh => "sh",
        }
    }
}

/// A snapshot file: its host path and the path the shell sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellInitSnapshot {
    /// The host path.
    pub path: String,
    /// The path in the shell's notation.
    pub shell_path: String,
}

/// What a clean-up did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShellInitSnapshotCleanupResult {
    /// Files removed.
    pub deleted: usize,
    /// Files that could not be removed.
    pub errors: usize,
}

/// What a snapshot is made for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellInitSnapshotRequest {
    /// The environment of the shell.
    pub env: EnvRecord,
    /// The output root.
    pub root_dir: String,
    /// The shell dialect.
    pub shell_dialect: StartupShellDialect,
    /// The shell.
    pub shell_path: String,
}

/// `<root>/shell-snapshots`.
pub fn shell_init_snapshots_dir(root_dir: &str) -> String {
    Path::new(root_dir)
        .join("shell-snapshots")
        .to_string_lossy()
        .into_owned()
}

/// The snapshot files made in this process, removed when the adapter closes.
#[derive(Debug, Default)]
pub struct ShellInitSnapshotCleanupRegistry {
    paths: Mutex<Vec<String>>,
}

impl ShellInitSnapshotCleanupRegistry {
    /// Remembers a snapshot file.
    pub fn register(&self, snapshot_path: &str) {
        let mut paths = self.paths.lock().unwrap_or_else(|p| p.into_inner());
        if !paths.iter().any(|path| path == snapshot_path) {
            paths.push(snapshot_path.to_string());
        }
    }

    /// Removes every remembered file (a file already gone is not an error).
    pub fn cleanup_all(&self) -> ShellInitSnapshotCleanupResult {
        let paths = std::mem::take(&mut *self.paths.lock().unwrap_or_else(|p| p.into_inner()));
        let mut result = ShellInitSnapshotCleanupResult::default();
        for path in paths {
            match std::fs::remove_file(&path) {
                Ok(()) => result.deleted += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => result.errors += 1,
            }
        }
        result
    }
}

type CacheSlot = Arc<Mutex<Option<Option<ShellInitSnapshot>>>>;

/// Makes and caches the snapshots of an adapter.
pub struct ShellInitSnapshotManager {
    cache: Mutex<HashMap<String, CacheSlot>>,
    cleanup_registry: ShellInitSnapshotCleanupRegistry,
    exec_file: ShellInitSnapshotExecFile,
}

impl Default for ShellInitSnapshotManager {
    fn default() -> Self {
        ShellInitSnapshotManager::with_exec_file(Arc::new(default_exec_file))
    }
}

fn default_exec_file(file: &str, args: &[String], env: &EnvRecord) -> Result<String, String> {
    let mut spec = ChildSpec::new(file)
        .args(args.iter().cloned())
        .clear_env()
        .max_output(SNAPSHOT_MAX_BUFFER_BYTES);
    for (key, value) in env {
        spec = spec.env(key.clone(), value.clone());
    }
    let output = run_child(
        &spec,
        &CancelToken::new(),
        Some(Duration::from_millis(SNAPSHOT_TIMEOUT_MS)),
        &SystemClock::new(),
    )
    .map_err(|error| error.to_string())?;
    if output.timed_out || output.truncated || output.status != Some(0) {
        return Err(format!(
            "Command failed: {file} (status {:?}, signal {:?}, timed out {}, truncated {})",
            output.status, output.signal, output.timed_out, output.truncated
        ));
    }
    Ok(output.stdout_lossy())
}

impl ShellInitSnapshotManager {
    /// A manager that runs shells with `exec_file`.
    pub fn with_exec_file(exec_file: ShellInitSnapshotExecFile) -> ShellInitSnapshotManager {
        ShellInitSnapshotManager {
            cache: Mutex::new(HashMap::new()),
            cleanup_registry: ShellInitSnapshotCleanupRegistry::default(),
            exec_file,
        }
    }

    /// The snapshot of a shell, made on the first request for its root, dialect and path;
    /// `None` for a dialect without snapshots, an empty shell path, or a creation that failed.
    pub fn get_or_create(&self, request: &ShellInitSnapshotRequest) -> Option<ShellInitSnapshot> {
        if !supports_shell_init_snapshot(Some(request.shell_dialect))
            || request.shell_path.is_empty()
        {
            return None;
        }
        let slot = {
            let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
            cache.entry(cache_key(request)).or_default().clone()
        };
        let mut slot = slot.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(created) = slot.as_ref() {
            return created.clone();
        }
        let created = self.create(request);
        *slot = Some(created.clone());
        created
    }

    /// Removes the snapshot files this manager made.
    pub fn cleanup(&self) -> ShellInitSnapshotCleanupResult {
        self.cleanup_registry.cleanup_all()
    }

    fn create(&self, request: &ShellInitSnapshotRequest) -> Option<ShellInitSnapshot> {
        let shell_kind = detect_shell_kind(&request.shell_path);
        let snapshots_dir = shell_init_snapshots_dir(&request.root_dir);
        std::fs::create_dir_all(&snapshots_dir).ok()?;
        let snapshot_path = Path::new(&snapshots_dir)
            .join(create_snapshot_file_name(shell_kind))
            .to_string_lossy()
            .into_owned();
        let snapshot_shell_path =
            if request.shell_dialect == ExecutionShellSelectionDialect::GitBash {
                windows_path_to_git_bash_path(&snapshot_path)
            } else {
                snapshot_path.clone()
            };
        let config_path = detect_shell_init_config_path(&request.env, &request.shell_path);
        let path_value = self.resolve_snapshot_path_value(request);
        let creation_script =
            build_shell_init_snapshot_creation_script(&ShellInitSnapshotScriptInput {
                config_exists: Path::new(&config_path).exists(),
                config_path: &config_path,
                path_value: Some(&path_value),
                shell_kind,
                snapshot_path: &snapshot_path,
            });
        (self.exec_file)(
            &request.shell_path,
            &["-c".to_string(), "-l".to_string(), creation_script],
            &request.env,
        )
        .ok()?;
        if !std::fs::metadata(&snapshot_path).ok()?.is_file() {
            return None;
        }
        self.cleanup_registry.register(&snapshot_path);
        Some(ShellInitSnapshot {
            path: snapshot_path,
            shell_path: snapshot_shell_path,
        })
    }

    fn resolve_snapshot_path_value(&self, request: &ShellInitSnapshotRequest) -> String {
        let env_path = request.env.get("PATH").cloned().unwrap_or_default();
        if request.shell_dialect != ExecutionShellSelectionDialect::GitBash {
            return env_path;
        }
        match (self.exec_file)(
            &request.shell_path,
            &["-lc".to_string(), "echo \"$PATH\"".to_string()],
            &request.env,
        ) {
            Ok(stdout) => {
                let trimmed = stdout.trim_matches(zc_json::number::is_js_whitespace);
                if trimmed.is_empty() {
                    env_path
                } else {
                    trimmed.to_string()
                }
            }
            Err(_) => env_path,
        }
    }
}

/// Removes the `.sh` files of `<root>/shell-snapshots` older than the retention (30 days
/// unless given), measured from `now_ms`.
pub fn cleanup_stale_shell_init_snapshots(
    root_dir: &str,
    now_ms: i64,
    retention_days: Option<i64>,
) -> ShellInitSnapshotCleanupResult {
    let snapshots_dir = shell_init_snapshots_dir(root_dir);
    let retention_days = retention_days.unwrap_or(DEFAULT_SHELL_INIT_SNAPSHOT_RETENTION_DAYS);
    let cutoff_ms = now_ms - retention_days * DAY_MS;
    let mut result = ShellInitSnapshotCleanupResult::default();
    let entries = match std::fs::read_dir(&snapshots_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return result,
        Err(_) => {
            result.errors = 1;
            return result;
        }
    };
    for entry in entries.flatten() {
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        let name = entry.file_name();
        if !is_file || !name.to_string_lossy().ends_with(".sh") {
            continue;
        }
        let path = entry.path();
        let modified_ms = std::fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .map(|time| {
                time.duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_millis() as i64)
            });
        match modified_ms {
            Ok(mtime) if mtime >= cutoff_ms => continue,
            Ok(_) => match std::fs::remove_file(&path) {
                Ok(()) => result.deleted += 1,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => result.errors += 1,
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => result.errors += 1,
        }
    }
    result
}

/// Snapshots exist for the POSIX and Git Bash dialects.
pub fn supports_shell_init_snapshot(shell_dialect: Option<StartupShellDialect>) -> bool {
    matches!(
        shell_dialect,
        Some(ExecutionShellSelectionDialect::Posix | ExecutionShellSelectionDialect::GitBash)
    )
}

/// The kind of a shell from its file name.
pub fn detect_shell_kind(shell_path: &str) -> ShellInitSnapshotShellKind {
    let name = Path::new(shell_path)
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.contains("zsh") {
        ShellInitSnapshotShellKind::Zsh
    } else if name.contains("bash") {
        ShellInitSnapshotShellKind::Bash
    } else {
        ShellInitSnapshotShellKind::Sh
    }
}

/// The interactive configuration file of a shell: `~/.zshrc`, `~/.bashrc` or `~/.profile`.
pub fn detect_shell_init_config_path(env: &EnvRecord, shell_path: &str) -> String {
    let home = env
        .get("HOME")
        .filter(|home| !home.is_empty())
        .or_else(|| env.get("USERPROFILE").filter(|home| !home.is_empty()))
        .cloned()
        .unwrap_or_default();
    let name = match detect_shell_kind(shell_path) {
        ShellInitSnapshotShellKind::Zsh => ".zshrc",
        ShellInitSnapshotShellKind::Bash => ".bashrc",
        ShellInitSnapshotShellKind::Sh => ".profile",
    };
    if home.is_empty() {
        return name.to_string();
    }
    Path::new(&home).join(name).to_string_lossy().into_owned()
}

/// The inputs of [`build_shell_init_snapshot_creation_script`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellInitSnapshotScriptInput<'a> {
    /// The configuration file exists.
    pub config_exists: bool,
    /// The configuration file.
    pub config_path: &'a str,
    /// The `PATH` written into the snapshot.
    pub path_value: Option<&'a str>,
    /// The kind of shell.
    pub shell_kind: ShellInitSnapshotShellKind,
    /// Where the snapshot goes.
    pub snapshot_path: &'a str,
}

/// The script a login shell runs to write the snapshot.
pub fn build_shell_init_snapshot_creation_script(
    input: &ShellInitSnapshotScriptInput<'_>,
) -> String {
    let config_source_line = if input.config_exists {
        format!(
            "source {} < /dev/null",
            shell_double_quote(input.config_path)
        )
    } else {
        "# No user config file to source".to_string()
    };
    let export_lines: Vec<String> = if input.config_exists {
        snapshot_export_lines(input.shell_kind)
    } else if input.shell_kind == ShellInitSnapshotShellKind::Zsh {
        Vec::new()
    } else {
        vec!["echo \"shopt -s expand_aliases\" >> \"$SNAPSHOT_FILE\"".to_string()]
    };
    let mut lines = vec![
        format!("SNAPSHOT_FILE={}", shell_quote_always(input.snapshot_path)),
        config_source_line,
        String::new(),
        "# First, create/clear the snapshot file".to_string(),
        "echo \"# Snapshot file\" >| \"$SNAPSHOT_FILE\"".to_string(),
        String::new(),
        "# When this file is sourced, we first unalias to avoid conflicts".to_string(),
        "# This is necessary because aliases get \"frozen\" inside function definitions at definition time,".to_string(),
        "# which can cause unexpected behavior when functions use commands that conflict with aliases".to_string(),
        "echo \"# Unset all aliases to avoid conflicts with functions\" >> \"$SNAPSHOT_FILE\"".to_string(),
        "echo \"unalias -a 2>/dev/null || true\" >> \"$SNAPSHOT_FILE\"".to_string(),
        String::new(),
    ];
    lines.extend(export_lines);
    lines.extend(path_export_lines(input.path_value.unwrap_or("")));
    lines.extend(
        [
            "",
            "# Exit silently on success, only report errors",
            "if [ ! -f \"$SNAPSHOT_FILE\" ]; then",
            "  echo \"Error: Snapshot file was not created at $SNAPSHOT_FILE\" >&2",
            "  exit 1",
            "fi",
        ]
        .iter()
        .map(|line| line.to_string()),
    );
    lines.join("\n")
}

/// The snapshot when its file still exists.
pub fn revalidate_shell_init_snapshot_for_execution(
    result: Option<ShellInitSnapshot>,
) -> Option<ShellInitSnapshot> {
    let snapshot = result?;
    Path::new(&snapshot.path).exists().then_some(snapshot)
}

fn snapshot_export_lines(shell_kind: ShellInitSnapshotShellKind) -> Vec<String> {
    let alias_lines = [
        "echo \"# Aliases\" >> \"$SNAPSHOT_FILE\"",
        "# Filter out winpty aliases on Windows to avoid \"stdin is not a tty\" errors",
        "# Git Bash automatically creates aliases like \"alias node='winpty node.exe'\" for",
        "# programs that need Win32 Console in mintty, but winpty fails when there's no TTY",
        "if [[ \"$OSTYPE\" == \"msys\" ]] || [[ \"$OSTYPE\" == \"cygwin\" ]]; then",
        "  alias | grep -v \"='winpty \" | sed 's/^alias //g' | sed 's/^/alias -- /' | head -n 1000 >> \"$SNAPSHOT_FILE\"",
        "else",
        "  alias | sed 's/^alias //g' | sed 's/^/alias -- /' | head -n 1000 >> \"$SNAPSHOT_FILE\"",
        "fi",
    ];
    let lines: Vec<&str> = if shell_kind == ShellInitSnapshotShellKind::Zsh {
        let mut lines = vec![
            "echo \"# Functions\" >> \"$SNAPSHOT_FILE\"",
            "",
            "# Force autoload all functions first",
            "typeset -f > /dev/null 2>&1",
            "",
            "# Now get user function names - filter completion functions (single underscore prefix)",
            "# but keep double-underscore helpers (e.g. __zsh_like_cd from mise, __pyenv_init)",
            "typeset +f | grep -vE '^_[^_]' | while read func; do",
            "  typeset -f \"$func\" >> \"$SNAPSHOT_FILE\"",
            "done",
            "",
            "echo \"# Shell Options\" >> \"$SNAPSHOT_FILE\"",
            "setopt | sed 's/^/setopt /' | head -n 1000 >> \"$SNAPSHOT_FILE\"",
        ];
        lines.extend(alias_lines);
        lines
    } else {
        let mut lines = vec![
            "echo \"# Functions\" >> \"$SNAPSHOT_FILE\"",
            "",
            "# Force autoload all functions first",
            "declare -f > /dev/null 2>&1",
            "",
            "# Now get user function names - filter completion functions (single underscore prefix)",
            "# but keep double-underscore helpers (e.g. __zsh_like_cd from mise, __pyenv_init)",
            "declare -F | cut -d' ' -f3 | grep -vE '^_[^_]' | while read func; do",
            "  # Encode the function to base64, preserving all special characters",
            "  encoded_func=$(declare -f \"$func\" | base64 )",
            "  # Write the function definition to the snapshot",
            "  echo \"eval \\\"\\$(echo '$encoded_func' | base64 -d)\\\" > /dev/null 2>&1\" >> \"$SNAPSHOT_FILE\"",
            "done",
            "",
            "echo \"# Shell Options\" >> \"$SNAPSHOT_FILE\"",
            "shopt -p | head -n 1000 >> \"$SNAPSHOT_FILE\"",
            "set -o | grep \"on\" | awk '{print \"set -o \" $1}' | head -n 1000 >> \"$SNAPSHOT_FILE\"",
            "echo \"shopt -s expand_aliases\" >> \"$SNAPSHOT_FILE\"",
        ];
        lines.extend(alias_lines);
        lines
    };
    lines.into_iter().map(str::to_string).collect()
}

fn path_export_lines(path_value: &str) -> Vec<String> {
    vec![
        String::new(),
        "# Add PATH to the file".to_string(),
        "cat >> \"$SNAPSHOT_FILE\" << 'PATH_END_ZCODE_SHELL_INIT_SNAPSHOT'".to_string(),
        format!("export PATH={}", shell_quote_always(path_value)),
        "PATH_END_ZCODE_SHELL_INIT_SNAPSHOT".to_string(),
    ]
}

/// `snapshot-<kind>-<epoch ms>-<6 base-36 characters>.sh`.
fn create_snapshot_file_name(shell_kind: ShellInitSnapshotShellKind) -> String {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let random: String = zc_libs::ids::random_bytes(6)
        .into_iter()
        .map(|byte| char::from_digit(u32::from(byte) % 36, 36).unwrap_or('0'))
        .collect();
    format!("snapshot-{}-{timestamp}-{random}.sh", shell_kind.as_str())
}

fn cache_key(request: &ShellInitSnapshotRequest) -> String {
    format!(
        "{}:{:?}:{}",
        request.root_dir, request.shell_dialect, request.shell_path
    )
}

fn shell_quote_always(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn shell_double_quote(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts
    // (`# shell init snapshot`) and lanes/t2/startup_probe.ts (length and SHA-256 per script).

    #[test]
    fn kinds_and_config_paths_equal_the_original() {
        let cases = [
            ("/bin/zsh", ShellInitSnapshotShellKind::Zsh),
            ("/usr/bin/bash", ShellInitSnapshotShellKind::Bash),
            ("/bin/sh", ShellInitSnapshotShellKind::Sh),
            ("/opt/ZSH5", ShellInitSnapshotShellKind::Zsh),
            ("/bin/dash", ShellInitSnapshotShellKind::Sh),
        ];
        for (path, kind) in cases {
            assert_eq!(detect_shell_kind(path), kind, "{path}");
        }
        let env = |pairs: &[(&str, &str)]| -> EnvRecord {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(
            detect_shell_init_config_path(&env(&[("HOME", "/h")]), "/bin/zsh"),
            "/h/.zshrc"
        );
        assert_eq!(
            detect_shell_init_config_path(&env(&[("USERPROFILE", "/u")]), "/bin/bash"),
            "/u/.bashrc"
        );
        assert_eq!(
            detect_shell_init_config_path(&EnvRecord::new(), "/bin/sh"),
            ".profile"
        );
        assert!(supports_shell_init_snapshot(Some(
            ExecutionShellSelectionDialect::Posix
        )));
        assert!(supports_shell_init_snapshot(Some(
            ExecutionShellSelectionDialect::GitBash
        )));
        assert!(!supports_shell_init_snapshot(Some(
            ExecutionShellSelectionDialect::Cmd
        )));
        assert!(!supports_shell_init_snapshot(Some(
            ExecutionShellSelectionDialect::LegacyShell
        )));
        assert!(!supports_shell_init_snapshot(None));
    }

    #[test]
    fn creation_scripts_equal_the_original() {
        let cases = [
            (
                ShellInitSnapshotShellKind::Zsh,
                true,
                1899,
                "a07a332bdee4cdf2251376c0adfa284bbabb8bbcf363a61a898aea1cb95bafe3",
            ),
            (
                ShellInitSnapshotShellKind::Zsh,
                false,
                867,
                "b3e4be4dd51f152e879a7c78c0411bd65eedd492f44a5a4b6a45fd65636c1122",
            ),
            (
                ShellInitSnapshotShellKind::Bash,
                true,
                2247,
                "d48d3df11e3229a8f3c54e0dfd519f1da911b908cd5a9d8e1a8e20d9cd029cbf",
            ),
            (
                ShellInitSnapshotShellKind::Bash,
                false,
                918,
                "1858259da633a9e0f36090cdb1f11cdc24f894b410c2b5da5bcf12e935ec602a",
            ),
            (
                ShellInitSnapshotShellKind::Sh,
                true,
                2247,
                "d48d3df11e3229a8f3c54e0dfd519f1da911b908cd5a9d8e1a8e20d9cd029cbf",
            ),
            (
                ShellInitSnapshotShellKind::Sh,
                false,
                918,
                "1858259da633a9e0f36090cdb1f11cdc24f894b410c2b5da5bcf12e935ec602a",
            ),
        ];
        for (kind, exists, length, sha) in cases {
            let script = build_shell_init_snapshot_creation_script(&ShellInitSnapshotScriptInput {
                config_exists: exists,
                config_path: "/h/.rc \"$x`",
                path_value: Some("/a:/b c:it's"),
                shell_kind: kind,
                snapshot_path: "/r/shell-snapshots/s.sh",
            });
            assert_eq!(
                (
                    zc_json::utf16::len(&script),
                    crate::exec::bash_startup_script::sha256_hex(&script)
                ),
                (length, sha.to_string()),
                "{kind:?} {exists}"
            );
        }
    }

    #[test]
    fn a_snapshot_is_made_once_and_cleaned_up() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("shell-snapshot-{}", std::process::id()))
            .to_string_lossy()
            .into_owned();
        let calls = Arc::new(Mutex::new(0usize));
        let counter = calls.clone();
        let manager =
            ShellInitSnapshotManager::with_exec_file(Arc::new(move |_file, args, _env| {
                *counter.lock().unwrap() += 1;
                let script = args.last().unwrap();
                let path = script
                    .lines()
                    .next()
                    .unwrap()
                    .trim_start_matches("SNAPSHOT_FILE='")
                    .trim_end_matches('\'')
                    .to_string();
                std::fs::write(&path, "# Snapshot file\n").map_err(|e| e.to_string())?;
                Ok(String::new())
            }));
        let request = ShellInitSnapshotRequest {
            env: EnvRecord::new(),
            root_dir: root.clone(),
            shell_dialect: ExecutionShellSelectionDialect::Posix,
            shell_path: "/bin/zsh".to_string(),
        };
        let first = manager.get_or_create(&request).unwrap();
        assert_eq!(manager.get_or_create(&request), Some(first.clone()));
        assert_eq!(*calls.lock().unwrap(), 1);
        assert!(first.path.contains("/shell-snapshots/snapshot-zsh-"));
        assert_eq!(
            revalidate_shell_init_snapshot_for_execution(Some(first.clone())),
            Some(first.clone())
        );
        assert_eq!(
            manager.cleanup(),
            ShellInitSnapshotCleanupResult {
                deleted: 1,
                errors: 0
            }
        );
        assert_eq!(
            revalidate_shell_init_snapshot_for_execution(Some(first)),
            None
        );
        assert_eq!(
            cleanup_stale_shell_init_snapshots(&root, 0, None),
            ShellInitSnapshotCleanupResult::default()
        );
    }
}
