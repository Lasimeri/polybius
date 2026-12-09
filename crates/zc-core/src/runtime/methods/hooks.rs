//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/hooks.ts` (160 lines): the
//! runtime's lifecycle hooks (SessionStart, UserPromptSubmit, Stop) and the injection of a
//! hook's additional context into the message history.
//!
//! Differences from the TypeScript:
//! - `this` is `runtime: &AgentRuntime`; the state is read under one lock per stretch and the
//!   lock is released before the hook runner runs (THE PROMISE RULE, lanes/t5/STATUS.md 2).
//! - `truncateForHook` slices by UTF-16 code units, as `String.prototype.slice` does; the cut
//!   never splits a surrogate pair into invalid UTF-8 (a pair cut in half drops the half).

pub use unverified::*;

mod unverified {
    use std::sync::Arc;

    use zc_contracts::hooks::index::{BaseHookInput, HookEventName, HookInput, SessionStartSource};
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::{CancelToken, Clock, SystemClock};

    use crate::agent::message_history::{
        MessageModelIdentity, RuntimeMessageEntry, system_reminder_attachment_entry,
    };
    use crate::agent::turn_state::TurnAttachment;
    use crate::hooks::types::{HookRunOptions, HookRunResult, HookRunner};
    use crate::hooks::workspace_hook_runtime_admission::WorkspaceHookActivationSource;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::internal_hook_methods::SessionStartHookSource;
    use crate::runtime::methods::config::on_runtime::{get_mode, get_session_model_selection};
    use crate::runtime::types::RuntimeError;
    use crate::system_reminder::source::SystemReminderSource;

    /// `MAX_STOP_HOOK_CONTINUATIONS`.
    const MAX_STOP_HOOK_CONTINUATIONS: i64 = 3;
    /// `HOOK_CONTEXT_MAX_CHARS`.
    const HOOK_CONTEXT_MAX_CHARS: usize = 24_000;
    /// `HOOK_PREVIEW_MAX_CHARS`.
    const HOOK_PREVIEW_MAX_CHARS: usize = 4_000;

    /// `EMPTY_HOOK_RESULT`.
    fn empty_hook_result() -> HookRunResult {
        HookRunResult::default()
    }

    /// `new Date().toISOString()`.
    fn now_iso() -> String {
        zc_json::date::to_iso(SystemClock::new().wall_ms())
    }

    /// The state every hook input reads, taken under one lock.
    struct HookBase {
        runner: Option<Arc<dyn HookRunner>>,
        agent_name: Option<String>,
        cwd: String,
        session_id: zc_contracts::interfaces::shared::SessionId,
    }

    fn hook_base(runtime: &AgentRuntime) -> HookBase {
        let internal = runtime.lock();
        HookBase {
            runner: internal.hook_runner.clone(),
            agent_name: internal.config.agent_name.clone(),
            cwd: internal.working_directory.clone(),
            session_id: internal.session_id.clone(),
        }
    }

    fn base_input(
        runtime: &AgentRuntime,
        base: &HookBase,
        trace_context: &TraceContext,
    ) -> BaseHookInput {
        BaseHookInput {
            agent_name: base.agent_name.clone(),
            cwd: base.cwd.clone(),
            mode: get_mode(runtime),
            session_id: base.session_id.clone(),
            timestamp: now_iso(),
            trace_id: trace_context.trace_id.clone(),
            turn_id: trace_context.turn_id.clone(),
        }
    }

    fn session_start_source(source: SessionStartHookSource) -> SessionStartSource {
        match source {
            SessionStartHookSource::Startup => SessionStartSource::Startup,
            SessionStartHookSource::Resume => SessionStartSource::Resume,
            SessionStartHookSource::Clear => SessionStartSource::Clear,
            SessionStartHookSource::Compact => SessionStartSource::Compact,
        }
    }

    fn activation_source(source: SessionStartHookSource) -> WorkspaceHookActivationSource {
        match source {
            SessionStartHookSource::Startup => WorkspaceHookActivationSource::Startup,
            SessionStartHookSource::Resume => WorkspaceHookActivationSource::Resume,
            SessionStartHookSource::Clear => WorkspaceHookActivationSource::Clear,
            SessionStartHookSource::Compact => WorkspaceHookActivationSource::Compact,
        }
    }

    fn source_str(source: SessionStartHookSource) -> &'static str {
        activation_source(source).as_str()
    }

    /// `runSessionStartHooks(source, traceContext, signal?, model?)`.
    pub fn run_session_start_hooks(
        runtime: &AgentRuntime,
        source: SessionStartHookSource,
        trace_context: &TraceContext,
        signal: Option<&CancelToken>,
        model: Option<&MessageModelIdentity>,
    ) -> Result<HookRunResult, RuntimeError> {
        let admission = {
            let internal = runtime.lock();
            if internal.session_start_hook_ran {
                return Ok(empty_hook_result());
            }
            internal.workspace_hook_admission.clone()
        };
        if let Some(admission) = admission {
            admission
                .activate(activation_source(source), signal)
                .map_err(RuntimeError::Cancelled)?;
        }
        runtime.lock().session_start_hook_ran = true;
        let base = hook_base(runtime);
        let Some(runner) = base.runner.clone() else {
            return Ok(empty_hook_result());
        };

        let model_label = match model {
            Some(model) => Some(format!("{}/{}", model.provider_id, model.model_id)),
            None => get_session_model_selection(runtime)
                .map(|selected| format!("{}/{}", selected.provider_id, selected.model_id)),
        };
        let input = HookInput::SessionStart {
            base: base_input(runtime, &base, trace_context),
            model: model_label,
            source: session_start_source(source),
        };
        runner.run(
            &input,
            Some(HookRunOptions {
                match_value: Some(source_str(source).to_string()),
                match_values: None,
                signal: signal.cloned(),
            }),
        )
    }

    /// `runUserPromptSubmitHooks(prompt, attachments, traceContext, signal?)`.
    pub fn run_user_prompt_submit_hooks(
        runtime: &AgentRuntime,
        prompt: &str,
        attachments: Option<&[TurnAttachment]>,
        trace_context: &TraceContext,
        signal: Option<&CancelToken>,
    ) -> Result<HookRunResult, RuntimeError> {
        let base = hook_base(runtime);
        let Some(runner) = base.runner.clone() else {
            return Ok(empty_hook_result());
        };
        let input = HookInput::UserPromptSubmit {
            base: base_input(runtime, &base, trace_context),
            attachments_summary: summarize_turn_attachments(attachments),
            prompt: prompt.to_string(),
        };
        runner.run(
            &input,
            Some(HookRunOptions {
                match_value: None,
                match_values: None,
                signal: signal.cloned(),
            }),
        )
    }

    /// `runStopHooks(response, toolCallCount, traceContext, signal?, stopHookActive = false)`.
    pub fn run_stop_hooks(
        runtime: &AgentRuntime,
        response: &str,
        tool_call_count: i64,
        trace_context: &TraceContext,
        signal: Option<&CancelToken>,
        stop_hook_active: Option<bool>,
    ) -> Result<HookRunResult, RuntimeError> {
        let base = hook_base(runtime);
        let Some(runner) = base.runner.clone() else {
            return Ok(empty_hook_result());
        };
        let response_preview = truncate_for_hook(response, HOOK_PREVIEW_MAX_CHARS);
        let input = HookInput::Stop {
            base: base_input(runtime, &base, trace_context),
            response_preview,
            response_text: Some(response.to_string()),
            stop_hook_active: stop_hook_active.unwrap_or(false),
            tool_call_count,
        };
        runner.run(
            &input,
            Some(HookRunOptions {
                match_value: None,
                match_values: None,
                signal: signal.cloned(),
            }),
        )
    }

    /// `injectHookAdditionalContextIntoMessageHistory(eventName, additionalContexts)`.
    pub fn inject_hook_additional_context_into_message_history(
        runtime: &AgentRuntime,
        event_name: HookEventName,
        additional_contexts: &[String],
    ) -> Option<RuntimeMessageEntry> {
        if additional_contexts.is_empty() {
            return None;
        }
        let entry = RuntimeMessageEntry::Attachment(system_reminder_attachment_entry(
            SystemReminderSource::HookContext,
            format_lifecycle_hook_additional_context_body(event_name, additional_contexts),
        ));
        runtime
            .lock()
            .message_history
            .add_entries(std::slice::from_ref(&entry));
        Some(entry)
    }

    /// `shouldContinueAfterStopHooks(result, continuationCount)`.
    pub fn should_continue_after_stop_hooks(
        result: &HookRunResult,
        continuation_count: i64,
    ) -> bool {
        result.stop_should_continue == Some(true)
            && !result.additional_contexts.is_empty()
            && continuation_count < MAX_STOP_HOOK_CONTINUATIONS
    }

    /// `formatLifecycleHookAdditionalContextBody(eventName, additionalContexts)`.
    pub(crate) fn format_lifecycle_hook_additional_context_body(
        event_name: HookEventName,
        additional_contexts: &[String],
    ) -> String {
        let body = additional_contexts
            .iter()
            .enumerate()
            .map(|(index, context)| format!("#{}\n{}", index + 1, context))
            .collect::<Vec<_>>()
            .join("\n\n");
        truncate_for_hook(
            &[
                format!("{} hook additional context: ", event_name.as_str()),
                body,
            ]
            .join("\n"),
            HOOK_CONTEXT_MAX_CHARS,
        )
    }

    /// `summarizeTurnAttachments(attachments)`.
    pub(crate) fn summarize_turn_attachments(
        attachments: Option<&[TurnAttachment]>,
    ) -> Option<String> {
        let attachments = attachments?;
        if attachments.is_empty() {
            return None;
        }
        Some(
            attachments
                .iter()
                .enumerate()
                .map(|(index, attachment)| {
                    let kind = serde_json::to_value(attachment.type_)
                        .ok()
                        .and_then(|value| value.as_str().map(str::to_string))
                        .unwrap_or_default();
                    if let Some(path) = attachment.path.as_deref().filter(|p| !p.is_empty()) {
                        return format!("{}:{}:{}", index + 1, kind, path);
                    }
                    if let Some(content) = attachment.content.as_deref().filter(|c| !c.is_empty()) {
                        return format!(
                            "{}:{}:inline:{} chars",
                            index + 1,
                            kind,
                            content.encode_utf16().count()
                        );
                    }
                    format!("{}:{}", index + 1, kind)
                })
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// `truncateForHook(value, maxChars)`: lengths in UTF-16 code units.
    pub(crate) fn truncate_for_hook(value: &str, max_chars: usize) -> String {
        let units: Vec<u16> = value.encode_utf16().collect();
        if units.len() <= max_chars {
            return value.to_string();
        }
        format!(
            "{}...",
            String::from_utf16_lossy(&units[..max_chars]).trim_end_matches('\u{fffd}')
        )
    }

    // Tests of the runtime functions (run_*_hooks, inject_*): WAITS ON: AgentRuntime::new.
    #[cfg(test)]
    mod tests {
        use super::*;
        use zc_json::value::json;

        /// Pinned by `lanes/t11/continuation_probe.ts` (run 2026-12-08):
        /// `truncate ["abc...","abc","a\ud83d..."]`. The third case cuts a surrogate pair; a
        /// Rust `String` cannot hold the lone half, the port drops it (header).
        #[test]
        fn truncate_counts_utf16_units() {
            assert_eq!(truncate_for_hook("abcdef", 3), "abc...");
            assert_eq!(truncate_for_hook("abc", 3), "abc");
            assert_eq!(truncate_for_hook("a\u{1F600}b", 2), "a...");
        }

        /// Pinned by the probe: `summarize [null,null,"1:file:src/a.rs\n2:image:inline:4
        /// chars\n3:file"]`.
        #[test]
        fn attachments_summary_matches_the_original() {
            assert_eq!(summarize_turn_attachments(None), None);
            assert_eq!(summarize_turn_attachments(Some(&[])), None);
            let attachments: Vec<TurnAttachment> = serde_json::from_value(json!([
                { "type": "file", "path": "src/a.rs" },
                { "type": "image", "content": "x\u{1F600}y" },
                { "type": "file", "path": "", "content": "" },
            ]))
            .expect("attachments");
            assert_eq!(
                summarize_turn_attachments(Some(&attachments)).as_deref(),
                Some("1:file:src/a.rs\n2:image:inline:4 chars\n3:file")
            );
        }

        /// Pinned by the probe: `format "Stop hook additional context: \n#1\none\n\n#2\ntwo"`,
        /// `formatLong 24003`.
        #[test]
        fn hook_context_body_matches_the_original() {
            assert_eq!(
                format_lifecycle_hook_additional_context_body(
                    HookEventName::Stop,
                    &["one".to_string(), "two".to_string()]
                ),
                "Stop hook additional context: \n#1\none\n\n#2\ntwo"
            );
            let long = format_lifecycle_hook_additional_context_body(
                HookEventName::Stop,
                &["z".repeat(24_100)],
            );
            assert_eq!(long.encode_utf16().count(), 24_003);
        }

        /// Pinned by the probe: `continue [true,false,false,false]`.
        #[test]
        fn stop_hooks_continue_at_most_three_times() {
            let result = |stop: Option<bool>, n: usize| HookRunResult {
                additional_contexts: vec!["c".to_string(); n],
                stop_should_continue: stop,
                ..HookRunResult::default()
            };
            assert!(should_continue_after_stop_hooks(&result(Some(true), 1), 2));
            assert!(!should_continue_after_stop_hooks(&result(Some(true), 1), 3));
            assert!(!should_continue_after_stop_hooks(&result(Some(true), 0), 0));
            assert!(!should_continue_after_stop_hooks(&result(None, 1), 0));
        }
    }
}
