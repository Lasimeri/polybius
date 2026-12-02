//! Port of `apps/zcode-cli/packages/core/src/hooks/types.ts` (103 lines): the types of hook
//! callbacks, registrations, runs and runners.
//!
//! Mapping: `signal?: AbortSignal` is `Option<CancelToken>`; a callback that may return a
//! promise is a blocking closure whose rejection is `Err(RuntimeError)`; the callback's union
//! result (`HookJSONOutput | HookCallbackResult | void`) is [`HookCallbackReturn`]; the
//! descriptor that is a value or a function of the input is [`HookRegistrationDescriptor`];
//! the field `async` is `async_`; the inline function types of `admission` and `emitEvent` are
//! named [`HookAdmission`] and [`HookEmitEvent`].
//!
//! Not ported yet, kept below in its place inside `#[cfg(any())]`:
//! `ConfiguredHookRunnerOptions` needs `WorkspaceHookRuntimeAdmissionPort`
//! (`hooks/workspace_hook_runtime_admission.rs`, lane t7, a skeleton) and
//! `WorkspaceHookBundleSnapshot` (`zc-contracts` `hooks/workspace_hook_trust.rs`, not ported).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::hooks::index::{
    HookEventName, HookExecutionDescriptor, HookInput, HookJsonOutput, HookPermissionDecision,
    HookSourceKind, PermissionRequestHookDecision,
};
use zc_contracts::logging::logger::Logger;
use zc_rt::CancelToken;

use crate::runtime::types::RuntimeError;

/// `HookCallbackContext`.
#[derive(Debug, Clone)]
pub struct HookCallbackContext {
    /// The index of the hook among the matching registrations.
    pub hook_index: usize,
    /// Cancels the callback.
    pub signal: Option<CancelToken>,
}

/// `HookCallbackDiagnostics`: diagnostics such as stderr that the executor of a configured
/// hook may attach; they reach only the lifecycle events, take no part in the hook's
/// decision and are never shown to the model as the hook's JSON output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookCallbackDiagnostics {
    /// The error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// The start of stderr.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_preview: Option<String>,
    /// The start of stdout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_preview: Option<String>,
}

/// `HookCallbackResult.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HookCallbackResultKind {
    /// `"hookCallbackResult"`
    #[serde(rename = "hookCallbackResult")]
    HookCallbackResult,
}

/// `HookCallbackResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookCallbackResult {
    /// Always `hookCallbackResult`.
    pub kind: HookCallbackResultKind,
    /// The diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<HookCallbackDiagnostics>,
    /// The hook's JSON output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<HookJsonOutput>,
}

/// What a [`HookCallback`] returns: `HookJSONOutput | HookCallbackResult | void`.
#[derive(Debug, Clone, PartialEq)]
pub enum HookCallbackReturn {
    /// A `HookJSONOutput`.
    Output(HookJsonOutput),
    /// A `HookCallbackResult`.
    Result(HookCallbackResult),
    /// Nothing.
    Void,
}

/// `HookCallback`.
pub type HookCallback = Arc<
    dyn Fn(&HookInput, &HookCallbackContext) -> Result<HookCallbackReturn, RuntimeError>
        + Send
        + Sync,
>;

/// `HookRunAdmissionDecision`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookRunAdmissionDecision {
    /// Whether the hook may run.
    pub allowed: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// Whether the run emits no lifecycle events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_lifecycle: Option<bool>,
}

/// `HookRegistration.descriptor`: a descriptor or a function of the input.
#[derive(Clone)]
pub enum HookRegistrationDescriptor {
    /// A fixed descriptor.
    Value(HookExecutionDescriptor),
    /// A descriptor computed from the input.
    Function(Arc<dyn Fn(&HookInput) -> HookExecutionDescriptor + Send + Sync>),
}

/// The type of `HookRegistration.admission` (named in Rust only).
pub type HookAdmission = Arc<dyn Fn(&HookInput) -> HookRunAdmissionDecision + Send + Sync>;

/// The type of the `emitEvent` options (named in Rust only).
pub type HookEmitEvent = Arc<dyn Fn(SessionEvent) -> Result<(), RuntimeError> + Send + Sync>;

/// `HookRegistration`.
#[derive(Clone)]
pub struct HookRegistration {
    /// Decides whether one input may run the hook.
    pub admission: Option<HookAdmission>,
    /// `async`: whether the run does not wait for the hook.
    pub async_: Option<bool>,
    /// The callback.
    pub callback: HookCallback,
    /// The execution descriptor.
    pub descriptor: Option<HookRegistrationDescriptor>,
    /// The event.
    pub event: HookEventName,
    /// The matcher.
    pub matcher: Option<String>,
    /// The source.
    pub source: Option<String>,
    /// The kind of source.
    pub source_kind: Option<HookSourceKind>,
    /// The timeout.
    pub timeout_ms: Option<i64>,
}

/// `HookRunOptions`.
#[derive(Debug, Clone, Default)]
pub struct HookRunOptions {
    /// The value the matchers are tested against.
    pub match_value: Option<String>,
    /// The values the matchers are tested against.
    pub match_values: Option<Vec<String>>,
    /// Cancels the run.
    pub signal: Option<CancelToken>,
}

/// `HookRunResult`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HookRunResult {
    /// The additional contexts.
    pub additional_contexts: Vec<String>,
    /// Whether a hook asked to block.
    pub block_requested: Option<bool>,
    /// The reason of a hook's permission decision.
    pub hook_permission_decision_reason: Option<String>,
    /// The permission behaviour.
    pub permission_behavior: Option<HookPermissionDecision>,
    /// The result of a PermissionRequest hook.
    pub permission_request_result: Option<PermissionRequestHookDecision>,
    /// Whether a hook prevents the continuation.
    pub prevent_continuation: Option<bool>,
    /// Whether a Stop hook asks to continue.
    pub stop_should_continue: Option<bool>,
    /// The stop reason.
    pub stop_reason: Option<String>,
    /// The updated input.
    pub updated_input: Option<Value>,
}

/// `HookRunner`.
pub trait HookRunner: Send + Sync {
    /// `run(input, options?)`.
    fn run(
        &self,
        input: &HookInput,
        options: Option<HookRunOptions>,
    ) -> Result<HookRunResult, RuntimeError>;
}

/// `HookRunnerOptions`.
#[derive(Clone, Default)]
pub struct HookRunnerOptions {
    /// The default timeout.
    pub default_timeout_ms: Option<i64>,
    /// Emits a lifecycle event.
    pub emit_event: Option<HookEmitEvent>,
    /// The registrations.
    pub hooks: Option<Vec<HookRegistration>>,
    /// The logger.
    pub logger: Option<Arc<dyn Logger>>,
}

#[cfg(any())]
mod unverified {
    use super::*;
    use crate::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
    use zc_contracts::hooks::index::HooksRuntimeConfig;
    use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
    use zc_contracts::interfaces::execution_port::ExecutionPort;

    /// `ConfiguredHookRunnerOptions`.
    #[derive(Clone)]
    pub struct ConfiguredHookRunnerOptions {
        /// The hooks configuration.
        pub config: HooksRuntimeConfig,
        /// Emits a lifecycle event.
        pub emit_event: Option<HookEmitEvent>,
        /// Runs the command hooks.
        pub execution_port: Arc<dyn ExecutionPort>,
        /// The working directory of a run.
        pub get_working_directory: Arc<dyn Fn() -> String + Send + Sync>,
        /// The logger.
        pub logger: Option<Arc<dyn Logger>>,
        /// Admits workspace hooks.
        pub workspace_hook_admission: Option<Arc<dyn WorkspaceHookRuntimeAdmissionPort>>,
        /// The workspace hook bundle.
        pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshot>,
    }
}
