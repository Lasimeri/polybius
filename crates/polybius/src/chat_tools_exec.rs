//! The command tools of the chat screen (Bash, TaskOutput, TaskStop): which of them the model
//! is offered and which ports run their commands. This file is the whole contact surface
//! between the screen and the command lane: `chat_tools` and `chat_session` call these two
//! functions and nothing else of it.
//!
//! State (lane t2, stage 1): Bash runs in the foreground through the ported execution adapter
//! (`zc_adapters::exec`). TaskOutput and TaskStop and the background lifecycle come with
//! stage 2, so `bash_background` stays empty (the Bash tool then reports `run_in_background` as
//! unsupported, as ZCodium does for a foreground-only port).
//!
//! As ZCodium's `create-app.ts` does, the adapter gets the output root `<storage>/cli/exec`
//! and a temporary directory for Bash output files; the working-directory capture files go
//! there too. Difference: ZCodium uses `os.tmpdir()` for both, which is `/tmp` when `TMPDIR` is
//! unset; this screen never writes to `/tmp` (the user's rule): it uses `TMPDIR` when that is
//! set and not under `/tmp`, else `<storage>/cli/tmp`.
//! The Bash description is the one with embedded search on, equal to ZCodium's request
//! (ref/golden/req-001.json); the screen injects no embedded-search shell functions, so `find`
//! and `grep` run the system's programs.
//! The adapter is made on the first command, so that a session that never runs one starts no
//! thread and touches no file.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use zc_adapters::exec::execution_utils::{node_tmpdir, resolve_default_output_root_dir};
use zc_adapters::exec::{NodeExecutionAdapter, NodeExecutionAdapterOptions};
use zc_contracts::interfaces::execution_port::{
    ExecutionOptionalMethod, ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_core::tool::bash_timeout_policy::resolve_bash_timeout_policy;
use zc_core::tool::handlers::bash::{CreateBashToolEntryOptions, create_bash_tool_entry};
use zc_core::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort;
use zc_core::tool::types::ToolEntry;
use zc_rt::CancelToken;
use zc_shared::runtime_env::EnvRecord;

/// The ports that run commands for a session.
#[derive(Clone, Default)]
pub struct ExecPorts {
    /// Runs a command in the foreground.
    pub execution: Option<Arc<dyn ExecutionPort>>,
    /// The same port, when it can hand a Bash command to the background.
    pub bash_background: Option<Arc<dyn BashBackgroundLifecycleExecutionPort>>,
}

/// The command tools offered to the model, in registration order.
pub fn entries() -> Vec<ToolEntry> {
    let policy = resolve_bash_timeout_policy(|key| std::env::var(key).ok());
    vec![create_bash_tool_entry(CreateBashToolEntryOptions {
        bash_timeout_policy: Some(policy),
        embedded_search_enabled: Some(true),
    })]
}

/// The ports of a new session.
pub fn ports() -> ExecPorts {
    ExecPorts {
        execution: Some(Arc::new(LazyExecutionAdapter::new(screen_adapter_options))),
        bash_background: None,
    }
}

/// The adapter options of the screen (see the module text).
pub fn screen_adapter_options() -> NodeExecutionAdapterOptions {
    let process_env: EnvRecord = std::env::vars().collect();
    let output_root = resolve_default_output_root_dir(&process_env);
    let temp_dir = screen_temp_dir(&process_env, &output_root);
    NodeExecutionAdapterOptions {
        output_root_dir: Some(output_root),
        bash_output_temp_dir: Some(temp_dir.clone()),
        cwd_capture_dir: Some(temp_dir),
        process_env: Some(process_env),
        ..NodeExecutionAdapterOptions::default()
    }
}

/// `TMPDIR` (or `TMP`, `TEMP`) when it is set and not under `/tmp`, else `<storage>/cli/tmp`
/// beside the output root.
fn screen_temp_dir(env: &EnvRecord, output_root: &str) -> String {
    let node = node_tmpdir(env);
    if node != "/tmp" && !node.starts_with("/tmp/") {
        return node;
    }
    Path::new(output_root)
        .parent()
        .unwrap_or_else(|| Path::new(output_root))
        .join("tmp")
        .to_string_lossy()
        .into_owned()
}

/// An execution port that makes its adapter on first use.
pub struct LazyExecutionAdapter {
    options: fn() -> NodeExecutionAdapterOptions,
    adapter: OnceLock<NodeExecutionAdapter>,
}

impl LazyExecutionAdapter {
    /// A port whose adapter is made from `options()` on the first call.
    pub fn new(options: fn() -> NodeExecutionAdapterOptions) -> LazyExecutionAdapter {
        LazyExecutionAdapter {
            options,
            adapter: OnceLock::new(),
        }
    }

    fn adapter(&self) -> &NodeExecutionAdapter {
        self.adapter.get_or_init(|| {
            let options = (self.options)();
            // The temporary directory must exist for the adapter's `mkdtemp`; when it cannot be
            // made the adapter falls back to the output root.
            if let Some(dir) = &options.bash_output_temp_dir {
                let _ = std::fs::create_dir_all(dir);
            }
            NodeExecutionAdapter::new(options)
        })
    }
}

impl ExecutionPort for LazyExecutionAdapter {
    fn implements(&self, method: ExecutionOptionalMethod) -> bool {
        method == ExecutionOptionalMethod::Close
    }

    fn run(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<ExecutionResult, PortError> {
        ExecutionPort::run(self.adapter(), request, options, cancel)
    }

    fn close(&self) -> Result<(), PortError> {
        match self.adapter.get() {
            Some(adapter) => ExecutionPort::close(adapter),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_keeps_temporary_files_off_tmp() {
        let env = |pairs: &[(&str, &str)]| -> EnvRecord {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(
            screen_temp_dir(&env(&[]), "/h/.zcodium/cli/exec"),
            "/h/.zcodium/cli/tmp"
        );
        assert_eq!(
            screen_temp_dir(&env(&[("TMPDIR", "/tmp/x")]), "/h/.zcodium/cli/exec"),
            "/h/.zcodium/cli/tmp"
        );
        assert_eq!(
            screen_temp_dir(&env(&[("TMPDIR", "/n/t/")]), "/s/cli/exec"),
            "/n/t"
        );
        let names: Vec<String> = entries()
            .iter()
            .map(|entry| entry.metadata.name.clone())
            .collect();
        assert_eq!(names, ["Bash"]);
        let port = LazyExecutionAdapter::new(screen_adapter_options);
        assert!(port.adapter.get().is_none());
        assert!(port.close().is_ok());
    }
}
