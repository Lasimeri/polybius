//! Port of `apps/zcode-cli/packages/adapters/src/exec/execution-command.ts`: the environment of
//! a child and the program and arguments an execution command becomes.
//!
//! Differences from the TypeScript:
//! - Node's `shell: boolean | string` spawn option is [`SpawnShell`]; [`spawn_program`] turns a
//!   resolved command into what `zc_rt::child` starts (Node runs `/bin/sh -c "<file> <args>"`
//!   for `shell: true`, `<shell> -c ...` for a shell path).
//! - Windows, NOT PORTED (Windows is out of scope for the port's child processes, see
//!   `zc_rt::child`): the executable lookup of an argv command and the `.cmd`/`.bat` shim route
//!   through `cmd.exe` (`resolveWindowsExecutable`, `isWindowsCommandShim`, `createCmdShimArgs`,
//!   `quoteCmdArgument`). A `win32` argv command keeps its file as given.

use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionEnvBase, ExecutionEnvOverlay, ExecutionShell, ExecutionShellDialect,
    ExecutionShellProfile,
};
use zc_shared::runtime_env::{EnvRecord, sanitize_zcode_runtime_env_in_place};

use super::bash_shell_provider::{
    BashShellProvider, EffectiveBashShellResolveOptions, ExecutableCheck,
    resolve_effective_bash_shell_selection,
};
use super::output_encoding::apply_execution_text_env;
use crate::network::subprocess_env::{
    NetworkEgressEnvOptions, NetworkEgressEnvPolicy, apply_network_egress_env, node_platform,
};

/// Node's `shell` spawn option: `false`, `true` or a shell path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpawnShell {
    /// `false`: the file is executed directly.
    No,
    /// `true`: the system shell runs the command line.
    Default,
    /// The given shell runs the command line.
    Path(String),
}

/// A command ready to spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSpawnCommand {
    /// The arguments.
    pub args: Vec<String>,
    /// The dialect the working directory is captured in.
    pub cwd_dialect: ExecutionShellDialect,
    /// Variables set on top of the environment.
    pub env_overlay: Option<EnvRecord>,
    /// The program (or the command line, with a shell).
    pub file: String,
    /// The shell option.
    pub shell: SpawnShell,
    /// The provider's shell runs as a login shell (`-l`) unless a snapshot replaces that.
    pub uses_login_shell: Option<bool>,
}

/// The options of [`build_execution_env`].
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildExecutionEnvOptions<'a> {
    /// The network egress policy.
    pub network: Option<&'a NetworkEgressEnvPolicy>,
    /// The Node platform name (default this machine's).
    pub platform: Option<&'a str>,
    /// The environment to inherit (default this process's).
    pub process_env: Option<&'a EnvRecord>,
}

/// This process's environment as a record (variables that are not UTF-8 are skipped, as they
/// cannot be represented in the record).
pub fn current_process_env() -> EnvRecord {
    zc_shared::port_env::process_env()
}

/// The environment of a child: the inherited variables without the runtime's own (unless the
/// overlay starts empty), a UTF-8 locale, the network egress variables, then the overlay's
/// removals and settings.
pub fn build_execution_env(
    overlay: Option<&ExecutionEnvOverlay>,
    options: BuildExecutionEnvOptions<'_>,
) -> EnvRecord {
    let platform = options.platform.unwrap_or_else(|| node_platform());
    let process_env;
    let source_env = match options.process_env {
        Some(env) => env,
        None => {
            process_env = current_process_env();
            &process_env
        }
    };
    let inherit = overlay.and_then(|overlay| overlay.base) != Some(ExecutionEnvBase::Empty);
    let mut env = EnvRecord::new();
    if inherit {
        env.extend(source_env.iter().map(|(k, v)| (k.clone(), v.clone())));
        // Bash and tool children must not inherit the runtime's NODE_ENV, proxy or certificate
        // variables; the network variables are restored from the sealed copies below.
        sanitize_zcode_runtime_env_in_place(&mut env);
    }

    apply_execution_text_env(&mut env, platform);

    apply_network_egress_env(
        &mut env,
        &NetworkEgressEnvOptions {
            network: options.network.cloned(),
            platform: Some(platform.to_string()),
            source_env: Some(source_env.clone()),
            tool_env_passthrough: Some(inherit),
        },
    );

    if let Some(overlay) = overlay {
        for key in overlay.unset.iter().flatten() {
            delete_env_key(&mut env, key, platform);
        }
        for (key, value) in overlay.set.iter().flatten() {
            let value = match value {
                serde_json::Value::String(text) => text.clone(),
                other => zc_json::stringify::to_string(other),
            };
            set_env_key(&mut env, key, &value, platform);
        }
    }
    env
}

/// The options of [`resolve_execution_command`].
#[derive(Clone, Copy, Default)]
pub struct ResolveExecutionCommandOptions<'a> {
    /// The working directory.
    pub cwd: Option<&'a str>,
    /// The child's environment (default this process's).
    pub env: Option<&'a EnvRecord>,
    /// The executable check.
    pub exists: Option<ExecutableCheck<'a>>,
    /// The Node platform name.
    pub platform: Option<&'a str>,
    /// A shell already resolved for this execution.
    pub resolved_shell: Option<&'a ResolvedSpawnCommand>,
}

/// What an execution command runs.
pub fn resolve_execution_command(
    command: &ExecutionCommand,
    options: ResolveExecutionCommandOptions<'_>,
) -> ResolvedSpawnCommand {
    let platform = options.platform.unwrap_or_else(|| node_platform());
    let process_env;
    let env = match options.env {
        Some(env) => env,
        None => {
            process_env = current_process_env();
            &process_env
        }
    };
    match command {
        ExecutionCommand::Shell {
            command,
            shell,
            shell_profile,
            shell_override,
        } => {
            if let Some(resolved) = options.resolved_shell {
                return apply_resolved_shell_command(resolved, command);
            }
            if *shell_profile == Some(ExecutionShellProfile::PosixBash) {
                let resolution =
                    resolve_effective_bash_shell_selection(&EffectiveBashShellResolveOptions {
                        env,
                        platform,
                        exists: options.exists,
                        override_: shell_override.as_ref(),
                    });
                if let Some(provider) = resolution.provider {
                    return create_shell_provider_command(&provider, command);
                }
            }
            ResolvedSpawnCommand {
                args: Vec::new(),
                cwd_dialect: default_cwd_dialect(platform),
                env_overlay: None,
                file: command.clone(),
                shell: resolve_shell(shell.as_ref(), env, platform),
                uses_login_shell: None,
            }
        }
        ExecutionCommand::Argv { file, args } => ResolvedSpawnCommand {
            args: args.clone().unwrap_or_default(),
            cwd_dialect: if platform == "win32" {
                ExecutionShellDialect::Cmd
            } else {
                ExecutionShellDialect::Posix
            },
            env_overlay: None,
            file: file.clone(),
            shell: SpawnShell::No,
            uses_login_shell: None,
        },
    }
}

fn create_shell_provider_command(
    provider: &BashShellProvider,
    command: &str,
) -> ResolvedSpawnCommand {
    if provider.dialect == ExecutionShellDialect::Cmd {
        return ResolvedSpawnCommand {
            args: Vec::new(),
            cwd_dialect: provider.dialect,
            env_overlay: provider.env_overlay.clone(),
            file: command.to_string(),
            shell: provider.shell.clone(),
            uses_login_shell: None,
        };
    }
    ResolvedSpawnCommand {
        args: vec!["-c".to_string(), "-l".to_string(), command.to_string()],
        cwd_dialect: provider.dialect,
        env_overlay: provider.env_overlay.clone(),
        file: provider.file.clone(),
        shell: provider.shell.clone(),
        uses_login_shell: Some(true),
    }
}

/// Switches a provider shell between login (`-c -l <command>`) and plain (`-c <command>`).
pub fn set_resolved_shell_login_mode(
    resolved: &ResolvedSpawnCommand,
    use_login_shell: bool,
) -> ResolvedSpawnCommand {
    if resolved.shell != SpawnShell::No || resolved.args.first().map(String::as_str) != Some("-c") {
        return resolved.clone();
    }
    if resolved.uses_login_shell != Some(true) {
        return resolved.clone();
    }
    let command = resolved.args.last().cloned().unwrap_or_default();
    ResolvedSpawnCommand {
        args: login_args(use_login_shell, command),
        ..resolved.clone()
    }
}

fn login_args(use_login_shell: bool, command: String) -> Vec<String> {
    if use_login_shell {
        vec!["-c".to_string(), "-l".to_string(), command]
    } else {
        vec!["-c".to_string(), command]
    }
}

/// The resolved shell running another command line.
pub fn apply_resolved_shell_command(
    resolved: &ResolvedSpawnCommand,
    command: &str,
) -> ResolvedSpawnCommand {
    if resolved.cwd_dialect == ExecutionShellDialect::Cmd {
        return ResolvedSpawnCommand {
            args: Vec::new(),
            file: command.to_string(),
            ..resolved.clone()
        };
    }
    if resolved.shell == SpawnShell::No
        && resolved.args.first().map(String::as_str) == Some("-c")
        && resolved.uses_login_shell == Some(true)
    {
        let use_login_shell = resolved.args.get(1).map(String::as_str) == Some("-l");
        return ResolvedSpawnCommand {
            args: login_args(use_login_shell, command.to_string()),
            ..resolved.clone()
        };
    }
    ResolvedSpawnCommand {
        args: Vec::new(),
        file: command.to_string(),
        ..resolved.clone()
    }
}

/// The working-directory dialect of a platform's default shell.
pub fn default_cwd_dialect(platform: &str) -> ExecutionShellDialect {
    if platform == "win32" {
        ExecutionShellDialect::Cmd
    } else {
        ExecutionShellDialect::Posix
    }
}

fn resolve_shell(shell: Option<&ExecutionShell>, env: &EnvRecord, platform: &str) -> SpawnShell {
    match shell {
        Some(ExecutionShell::Path(path)) => SpawnShell::Path(path.clone()),
        _ if platform == "win32" => SpawnShell::Path(
            get_env_value(env, "ComSpec", platform).unwrap_or_else(|| "cmd.exe".to_string()),
        ),
        _ => SpawnShell::Default,
    }
}

/// What `child_process.spawn(file, args, { shell })` executes on a POSIX system: the file with
/// its arguments, or a shell (`/bin/sh` for `true`) with `-c` and the arguments joined to the
/// file by spaces.
pub fn spawn_program(command: &ResolvedSpawnCommand) -> (String, Vec<String>) {
    let command_line = || {
        std::iter::once(command.file.clone())
            .chain(command.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    match &command.shell {
        SpawnShell::No => (command.file.clone(), command.args.clone()),
        SpawnShell::Default => (
            "/bin/sh".to_string(),
            vec!["-c".to_string(), command_line()],
        ),
        SpawnShell::Path(shell) => (shell.clone(), vec!["-c".to_string(), command_line()]),
    }
}

fn set_env_key(env: &mut EnvRecord, key: &str, value: &str, platform: &str) {
    delete_env_key(env, key, platform);
    env.insert(key.to_string(), value.to_string());
}

fn delete_env_key(env: &mut EnvRecord, key: &str, platform: &str) {
    if platform != "win32" {
        env.remove(key);
        return;
    }
    let lower = key.to_lowercase();
    env.retain(|existing, _| existing.to_lowercase() != lower);
}

fn get_env_value(env: &EnvRecord, key: &str, platform: &str) -> Option<String> {
    if platform != "win32" {
        return env.get(key).cloned();
    }
    let lower = key.to_lowercase();
    env.iter()
        .find(|(candidate, _)| candidate.to_lowercase() == lower)
        .map(|(_, value)| value.clone())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts
    // (`# resolveExecutionCommand ...`, `# buildExecutionEnv`).

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn shell_command(command: &str, extra: serde_json::Value) -> ExecutionCommand {
        let mut value = json!({ "mode": "shell", "command": command });
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn render(resolved: &ResolvedSpawnCommand) -> String {
        format!(
            "{:?} {:?} {:?} {} {:?} {:?}",
            resolved.args,
            resolved.cwd_dialect,
            resolved.env_overlay,
            resolved.file,
            resolved.shell,
            resolved.uses_login_shell
        )
    }

    #[test]
    fn commands_resolve_as_in_the_original() {
        let environment = env(&[("SHELL", "/bin/zsh"), ("PATH", "/usr/bin")]);
        let zsh_only = |path: &str| path == "/bin/zsh";
        let options = ResolveExecutionCommandOptions {
            env: Some(&environment),
            exists: Some(&zsh_only),
            platform: Some("linux"),
            ..ResolveExecutionCommandOptions::default()
        };
        let overlay = r#"Some({"GIT_EDITOR": "true", "SHELL": "/bin/zsh"})"#;
        let r1 = resolve_execution_command(
            &shell_command("echo hi", json!({ "shellProfile": "posix-bash" })),
            options,
        );
        assert_eq!(
            render(&r1),
            format!(r#"["-c", "-l", "echo hi"] Posix {overlay} /bin/zsh No Some(true)"#)
        );
        let none = |_: &str| false;
        let empty = env(&[("PATH", "/q")]);
        let no_shell = resolve_execution_command(
            &shell_command("echo hi", json!({ "shellProfile": "posix-bash" })),
            ResolveExecutionCommandOptions {
                env: Some(&empty),
                exists: Some(&none),
                platform: Some("linux"),
                ..ResolveExecutionCommandOptions::default()
            },
        );
        assert_eq!(render(&no_shell), "[] Posix None echo hi Default None");
        assert_eq!(
            render(&resolve_execution_command(
                &shell_command("echo hi", json!({})),
                options
            )),
            "[] Posix None echo hi Default None"
        );
        assert_eq!(
            render(&resolve_execution_command(
                &shell_command("echo hi", json!({ "shell": "/bin/dash" })),
                options
            )),
            r#"[] Posix None echo hi Path("/bin/dash") None"#
        );
        let argv: ExecutionCommand =
            serde_json::from_value(json!({ "mode": "argv", "file": "git", "args": ["status"] }))
                .unwrap();
        assert_eq!(
            render(&resolve_execution_command(&argv, options)),
            r#"["status"] Posix None git No None"#
        );
        let off = set_resolved_shell_login_mode(&r1, false);
        assert_eq!(off.args, ["-c", "echo hi"]);
        assert_eq!(
            set_resolved_shell_login_mode(&off, true).args,
            ["-c", "-l", "echo hi"]
        );
        assert_eq!(
            apply_resolved_shell_command(&r1, "pwd").args,
            ["-c", "-l", "pwd"]
        );
        assert_eq!(
            apply_resolved_shell_command(&off, "pwd").args,
            ["-c", "pwd"]
        );
        let plain = ResolvedSpawnCommand {
            args: vec!["-x".to_string()],
            cwd_dialect: ExecutionShellDialect::Posix,
            env_overlay: None,
            file: "x".to_string(),
            shell: SpawnShell::Default,
            uses_login_shell: None,
        };
        assert_eq!(set_resolved_shell_login_mode(&plain, false), plain);
        let applied = apply_resolved_shell_command(&plain, "pwd");
        assert_eq!((applied.args.len(), applied.file.as_str()), (0, "pwd"));
        let with_resolved = resolve_execution_command(
            &shell_command("pwd -P", json!({})),
            ResolveExecutionCommandOptions {
                resolved_shell: Some(&off),
                ..options
            },
        );
        assert_eq!(with_resolved.args, ["-c", "pwd -P"]);
        assert_eq!(
            spawn_program(&off),
            (
                "/bin/zsh".to_string(),
                vec!["-c".to_string(), "echo hi".to_string()]
            )
        );
        assert_eq!(
            spawn_program(&plain),
            (
                "/bin/sh".to_string(),
                vec!["-c".to_string(), "x -x".to_string()]
            )
        );
    }

    #[test]
    fn environments_equal_the_original() {
        let source = env(&[
            ("PATH", "/usr/bin"),
            ("HOME", "/h"),
            ("LANG", "C"),
            ("NODE_ENV", "production"),
            ("FOO", "1"),
            ("LC_ALL", "POSIX"),
            ("http_proxy", "http://p:1"),
        ]);
        let options = BuildExecutionEnvOptions {
            network: None,
            platform: Some("linux"),
            process_env: Some(&source),
        };
        let overlay: ExecutionEnvOverlay = serde_json::from_value(
            json!({ "set": { "ZCODE_SESSION_ID": "s", "FOO": "2" }, "unset": ["HOME"] }),
        )
        .unwrap();
        assert_eq!(
            build_execution_env(Some(&overlay), options),
            env(&[
                ("FOO", "2"),
                ("LANG", "C.UTF-8"),
                ("LC_ALL", "C.UTF-8"),
                ("LC_CTYPE", "C.UTF-8"),
                ("PATH", "/usr/bin"),
                ("PYTHONIOENCODING", "utf-8"),
                ("PYTHONUTF8", "1"),
                ("ZCODE_SESSION_ID", "s"),
            ])
        );
        let empty: ExecutionEnvOverlay =
            serde_json::from_value(json!({ "base": "empty", "set": { "A": "b" } })).unwrap();
        assert_eq!(
            build_execution_env(Some(&empty), options),
            env(&[
                ("A", "b"),
                ("LANG", "C.UTF-8"),
                ("LC_CTYPE", "C.UTF-8"),
                ("PYTHONIOENCODING", "utf-8"),
                ("PYTHONUTF8", "1"),
            ])
        );
    }
}
