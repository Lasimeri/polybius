//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-process.ts`: the
//! preparation of a child (environment, shell, shell init snapshot, startup sources, working
//! directory capture) and the termination of a Bash command's process tree.
//!
//! Differences from the TypeScript:
//! - A child is a `zc_rt::child::RunningChild`. `attachPipedOutput`, `writeChildInput` and
//!   `drainChildOutput` are the event loop of `node_execution_adapter_run` (stdin bytes are
//!   written by `zc_rt::child`, whose write errors are not reported, so the original's
//!   "unexpected stdin failure" never occurs); `destroyChildOutputStreams` is dropping the child.
//! - A Bash command's tree gets `SIGTERM` now and, 1.5 s later, `SIGKILL` to its group and its
//!   descendants from a pending-kill thread that the adapter's `close` joins (the original's
//!   `pendingBashProcessTreeKills`). A generic child is stopped by its `zc_rt` supervisor
//!   (`process_tree::terminate_generic_posix_process_group`). Windows `taskkill` is not ported.
//! - `trackBashResources` (resource telemetry) is not ported (docs/PORTING.md section 7).

use std::time::Duration;

use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionRequest, ExecutionShellProfile,
};
use zc_rt::child::RunningChild;

use super::bash_startup_script::{
    ApplyBashSourcesOptions, BashSourceScript, apply_bash_sources_to_execution_request,
    startup_dialect,
};
use super::cwd_capture::create_cwd_capture_plan;
use super::execution_adapter_types::PreparedChildSpawn;
use super::execution_command::{
    BuildExecutionEnvOptions, ResolveExecutionCommandOptions, SpawnShell,
    apply_resolved_shell_command, build_execution_env, resolve_execution_command,
    set_resolved_shell_login_mode,
};
use super::execution_utils::sanitize_path_segment;
use super::node_execution_adapter_base::NodeExecutionAdapterBase;
use super::process_tree::{BASH_SIGTERM_TO_SIGKILL_MS, signal_posix_process_tree};
use super::shell_init_snapshot::{
    ShellInitSnapshotRequest, revalidate_shell_init_snapshot_for_execution,
    supports_shell_init_snapshot,
};

impl NodeExecutionAdapterBase {
    /// The program, arguments, environment and capture file of a request's child.
    pub(crate) fn prepare_child_spawn(&self, request: &ExecutionRequest) -> PreparedChildSpawn {
        let platform = self.platform();
        let env = build_execution_env(
            request.env.as_ref(),
            BuildExecutionEnvOptions {
                network: self.options.network.as_ref(),
                platform: Some(&platform),
                process_env: Some(&self.process_env),
            },
        );
        let resolved_command = resolve_execution_command(
            &request.command,
            ResolveExecutionCommandOptions {
                cwd: request.cwd.as_deref(),
                env: Some(&env),
                exists: None,
                platform: Some(&platform),
                resolved_shell: None,
            },
        );
        let root_dir = self.output_root_dir();
        let session_id = sanitize_path_segment(
            request
                .trace
                .as_ref()
                .and_then(|trace| trace.session_id.as_deref())
                .unwrap_or("unknown-session"),
        );
        let mut snapshot_env = env.clone();
        if let Some(overlay) = &resolved_command.env_overlay {
            snapshot_env.extend(overlay.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        let shell_dialect = startup_dialect(resolved_command.cwd_dialect);
        let is_bash_profile = matches!(
            &request.command,
            ExecutionCommand::Shell {
                shell_profile: Some(ExecutionShellProfile::PosixBash),
                ..
            }
        );
        let shell_init_snapshot = if is_bash_profile
            && resolved_command.shell == SpawnShell::No
            && supports_shell_init_snapshot(Some(shell_dialect))
        {
            revalidate_shell_init_snapshot_for_execution(self.shell_init_snapshots.get_or_create(
                &ShellInitSnapshotRequest {
                    env: snapshot_env,
                    root_dir: root_dir.clone(),
                    shell_dialect,
                    shell_path: resolved_command.file.clone(),
                },
            ))
        } else {
            None
        };
        let use_login_shell = shell_init_snapshot.is_none();
        let resolved_shell = set_resolved_shell_login_mode(&resolved_command, use_login_shell);
        let request_with_sources = apply_bash_sources_to_execution_request(
            request,
            &ApplyBashSourcesOptions {
                leading_sources: shell_init_snapshot
                    .map(|snapshot| BashSourceScript {
                        path: snapshot.path,
                        shell_path: snapshot.shell_path,
                        optional: true,
                    })
                    .into_iter()
                    .collect(),
                root_dir: &root_dir,
                session_id: &session_id,
                shell_dialect,
            },
        );
        let capture_plan = create_cwd_capture_plan(
            &request_with_sources,
            resolved_command.cwd_dialect,
            &self.cwd_capture_dir(),
        );
        let command = match &capture_plan.command {
            None => match &request_with_sources.command {
                ExecutionCommand::Shell { command, .. } => {
                    apply_resolved_shell_command(&resolved_shell, command)
                }
                ExecutionCommand::Argv { .. } => resolved_shell.clone(),
            },
            Some(wrapped) => resolve_execution_command(
                wrapped,
                ResolveExecutionCommandOptions {
                    cwd: request.cwd.as_deref(),
                    env: Some(&env),
                    exists: None,
                    platform: Some(&platform),
                    resolved_shell: Some(&resolved_shell),
                },
            ),
        };
        let mut spawn_env = env;
        if let Some(overlay) = &command.env_overlay {
            spawn_env.extend(overlay.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        PreparedChildSpawn {
            cwd_dialect: command.cwd_dialect,
            command,
            cwd_file_path: capture_plan.cwd_file_path,
            cwd: request.cwd.clone(),
            env: spawn_env,
        }
    }

    /// Stops a Bash command's process tree: `SIGTERM` now, `SIGKILL` to its group and
    /// descendants after 1.5 s. Job control, pipelines, `xargs` and terminals can move workers
    /// into other process groups, so each stage snapshots the descendants it signals.
    pub(crate) fn terminate_bash_process_tree(&self, child: RunningChild) {
        let root_pid = child.pid() as i32;
        signal_posix_process_tree(root_pid, libc::SIGTERM);
        let escalation = zc_rt::registry::spawn("zc-bash-tree-kill", move || {
            std::thread::sleep(Duration::from_millis(BASH_SIGTERM_TO_SIGKILL_MS));
            signal_posix_process_tree(root_pid, libc::SIGKILL);
            drop(child);
        });
        let mut pending = self
            .pending_bash_process_tree_kills
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.retain(|kill| !kill.is_finished());
        pending.push(escalation);
    }
}
