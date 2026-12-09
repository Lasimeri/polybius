//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/gen-ui-output.ts`: the Gen UI output
//! directory of a desktop session, and its creation before it is announced to the model.
//!
//! The runtime's state is read under its lock; the directory is created after the lock is
//! released (no lock is held across I/O). A thrown error of `getGenUiOutputDirectory`
//! (`SharedError`) or of the file system is a `RuntimeError` with the same message, so its JS
//! error name is not kept.

use zc_contracts::interfaces::file_system_port::{
    FileSystemCreateDirectoryRequest, FileSystemOperationOptions,
};
use zc_rt::CancelToken;
use zc_shared::gen_ui::contract::GenUiScope;
use zc_shared::node::gen_ui_paths::get_gen_ui_output_directory;

use crate::context::types::PresentationSurface;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal::AgentRuntimeInternal;
use crate::runtime::types::RuntimeError;

/// `resolveGenUiOutputDirectory`: `None` outside the desktop surface or without an output root.
pub fn resolve_gen_ui_output_directory(
    runtime: &AgentRuntime,
) -> Result<Option<String>, RuntimeError> {
    resolve_from_state(&runtime.lock())
}

/// The body of `resolveGenUiOutputDirectory` over the locked state.
fn resolve_from_state(runtime: &AgentRuntimeInternal) -> Result<Option<String>, RuntimeError> {
    let Some(gen_ui_output_root) = runtime
        .config
        .gen_ui_output_root
        .as_deref()
        .filter(|root| !root.is_empty())
        .filter(|_| runtime.config.presentation_surface == Some(PresentationSurface::ZcodeDesktop))
    else {
        return Ok(None);
    };
    get_gen_ui_output_directory(
        gen_ui_output_root,
        &GenUiScope {
            workspace_path: runtime
                .config
                .workspace_path
                .clone()
                .unwrap_or_else(|| runtime.workspace_root.clone()),
            workspace_identity: runtime.config.workspace_identity.clone(),
            session_id: runtime.session_id.clone(),
        },
    )
    .map(Some)
    .map_err(|error| RuntimeError::new(error.to_string()))
}

/// `ensureGenUiOutputDirectory`.
pub fn ensure_gen_ui_output_directory(runtime: &AgentRuntime) -> Result<(), RuntimeError> {
    let (path, file_system_port, root_trace_context) = {
        let state = runtime.lock();
        (
            resolve_from_state(&state)?,
            state.file_system_port.clone(),
            state.root_trace_context.clone(),
        )
    };
    let Some(path) = path else {
        return Ok(());
    };
    let Some(file_system_port) = file_system_port else {
        return Err(RuntimeError::new("Gen UI output requires FileSystemPort"));
    };
    // The writable directory is announced to the model only after it was created; a failure must
    // not fall back silently to the Git working tree.
    file_system_port
        .create_directory(
            &FileSystemCreateDirectoryRequest {
                path,
                trace: Some(root_trace_context),
            },
            &FileSystemOperationOptions::default(),
            &CancelToken::new(),
        )
        .map(|_| ())
        .map_err(|error| RuntimeError::new(error.message))
}
