//! Port of `apps/zcode-cli/packages/core/src/hooks/index.ts` (21 lines): the public surface of
//! the hooks module, re-exported by `hooks/mod.rs`.

pub use super::configured_runner::create_configured_hook_runner;
pub use super::display_metadata::{create_hook_execution_descriptor, sanitize_hook_display_text};
pub use super::runner::{InMemoryHookRunner, create_in_memory_hook_runner};
pub use super::session_mailbox::create_session_mailbox_hook_registrations;
pub use super::types::{
    ConfiguredHookRunnerOptions, HookCallback, HookCallbackContext, HookCallbackDiagnostics,
    HookCallbackResult, HookRegistration, HookRunOptions, HookRunResult, HookRunner,
    HookRunnerOptions,
};
pub use super::workspace_hook_trust_domain::*;

pub use super::workspace_hook_review_flow::*;
pub use super::workspace_hook_runtime_admission::*;
pub use super::workspace_hook_telemetry::*;
