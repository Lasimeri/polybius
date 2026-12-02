//! Port of `apps/zcode-cli/packages/core/src/runtime/internal-hook-methods.ts` (32 lines): the
//! signatures of the runtime's hook methods (split from internal-methods.ts to keep that file
//! under the 400-line boundary of the runtime-module-boundary test; the hook methods form one
//! group of their own).
//!
//! WAITS ON: `RuntimeMessageEntry` (agent/message_history.rs, lane t5), which waits on
//! `SystemReminderSource`, `SYSTEM_REMINDER_SOURCES` (system_reminder/source.rs, lane t3) and
//! `build_prompt_attachment_reminder_bodies`, `PromptAttachmentReminderInput`
//! (system_reminder/prompt_attachment.rs, lane t3). Written, not compiled.
//!
//! Mapping (lanes/t5/STATUS.md section 2, rule 5): the interface is a trait that
//! `AgentRuntime` implements; every method takes `&self` and locks per stretch. `signal?:
//! AbortSignal` is `Option<&CancelToken>`; the literal union of `source` is
//! [`SessionStartHookSource`]; `Pick<Model, "providerId" | "modelId">` is
//! `MessageModelIdentity`.

#[cfg(any())]
mod unverified {
    use zc_contracts::hooks::index::HookEventName;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::CancelToken;

    use super::types::RuntimeError;
    use crate::agent::message_history::{MessageModelIdentity, RuntimeMessageEntry};
    use crate::agent::turn_state::TurnAttachment;
    use crate::hooks::types::HookRunResult;

    /// The `source` of `runSessionStartHooks`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum SessionStartHookSource {
        /// `"startup"`
        Startup,
        /// `"resume"`
        Resume,
        /// `"clear"`
        Clear,
        /// `"compact"`
        Compact,
    }

    /// `AgentRuntimeHookMethods`.
    pub trait AgentRuntimeHookMethods {
        /// `runSessionStartHooks(source, traceContext, signal?, model?)`.
        fn run_session_start_hooks(
            &self,
            source: SessionStartHookSource,
            trace_context: &TraceContext,
            signal: Option<&CancelToken>,
            model: Option<&MessageModelIdentity>,
        ) -> Result<HookRunResult, RuntimeError>;
        /// `runUserPromptSubmitHooks(prompt, attachments, traceContext, signal?)`.
        fn run_user_prompt_submit_hooks(
            &self,
            prompt: &str,
            attachments: Option<&[TurnAttachment]>,
            trace_context: &TraceContext,
            signal: Option<&CancelToken>,
        ) -> Result<HookRunResult, RuntimeError>;
        /// `runStopHooks(response, toolCallCount, traceContext, signal?, stopHookActive?)`.
        fn run_stop_hooks(
            &self,
            response: &str,
            tool_call_count: i64,
            trace_context: &TraceContext,
            signal: Option<&CancelToken>,
            stop_hook_active: Option<bool>,
        ) -> Result<HookRunResult, RuntimeError>;
        /// `injectHookAdditionalContextIntoMessageHistory(eventName, additionalContexts)`.
        fn inject_hook_additional_context_into_message_history(
            &self,
            event_name: HookEventName,
            additional_contexts: &[String],
        ) -> Option<RuntimeMessageEntry>;
        /// `shouldContinueAfterStopHooks(result, continuationCount)`.
        fn should_continue_after_stop_hooks(
            &self,
            result: &HookRunResult,
            continuation_count: i64,
        ) -> bool;
    }
}
