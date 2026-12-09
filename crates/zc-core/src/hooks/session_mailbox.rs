//! Port of `apps/zcode-cli/packages/core/src/hooks/session-mailbox.ts` (79 lines): the built-in
//! hook registrations that drain a session's mailbox into the conversation (UserPromptSubmit,
//! PostToolUse, Stop).
//!
//! Differences: the options object is [`SessionMailboxHookRegistrationsOptions`];
//! `enqueuePendingInput` is a blocking closure; the callback's `undefined` is
//! `HookCallbackReturn::Void`; a failed drain (`PortError`) becomes the callback's
//! `RuntimeError` (a cancel stays a cancel). `hookSpecificOutput.hookEventName: input's event`
//! is the variant of that event.

use std::sync::Arc;

use zc_contracts::hooks::{
    HookEventName, HookExecutionDescriptor, HookExecutionMode, HookExecutionType, HookInput,
    HookJsonOutput, HookSourceKind, HookSpecificOutput,
};
use zc_contracts::interfaces::session_mailbox_port::{
    DrainUnreadInput, SessionMailboxEnvelope, SessionMailboxPort,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::tracing::tracer::TraceContext;

use super::types::{
    HookCallback, HookCallbackReturn, HookRegistration, HookRegistrationDescriptor,
};
use crate::runtime::types::RuntimeError;

const MAILBOX_DRAIN_LIMIT: i64 = 20;

/// `enqueuePendingInput(input, traceContext)`.
pub type EnqueuePendingInput =
    Arc<dyn Fn(&str, TraceContext) -> Result<(), RuntimeError> + Send + Sync>;

/// The options of [`create_session_mailbox_hook_registrations`].
#[derive(Clone)]
pub struct SessionMailboxHookRegistrationsOptions {
    /// Queues a mailbox message as pending input of the running turn.
    pub enqueue_pending_input: Option<EnqueuePendingInput>,
    /// The mailbox.
    pub mailbox: Arc<dyn SessionMailboxPort>,
    /// The session whose mailbox is drained.
    pub session_id: SessionId,
}

/// `createSessionMailboxHookRegistrations(options)`.
pub fn create_session_mailbox_hook_registrations(
    options: SessionMailboxHookRegistrationsOptions,
) -> Vec<HookRegistration> {
    let callback: HookCallback = Arc::new(move |input, context| {
        let signal = context.signal.clone().unwrap_or_default();
        let messages = options
            .mailbox
            .drain_unread(
                DrainUnreadInput {
                    session_id: options.session_id.clone(),
                    limit: Some(MAILBOX_DRAIN_LIMIT),
                },
                &signal,
            )
            .map_err(port_error)?;
        if messages.is_empty() {
            return Ok(HookCallbackReturn::Void);
        }

        if let (HookInput::PostToolUse { base, .. }, Some(enqueue_pending_input)) =
            (input, &options.enqueue_pending_input)
        {
            for message in &messages {
                let mut trace_context = TraceContext::new(base.trace_id.clone());
                trace_context.session_id = Some(options.session_id.clone());
                trace_context.turn_id = base.turn_id.clone();
                enqueue_pending_input(
                    &format_mailbox_messages(std::slice::from_ref(message)),
                    trace_context,
                )?;
            }
            return Ok(HookCallbackReturn::Void);
        }

        let additional_context = Some(format_mailbox_messages(&messages));
        let hook_specific_output = match input.hook_event_name() {
            HookEventName::Stop => HookSpecificOutput::Stop { additional_context },
            HookEventName::PostToolUse => HookSpecificOutput::PostToolUse { additional_context },
            HookEventName::PostToolUseFailure => {
                HookSpecificOutput::PostToolUseFailure { additional_context }
            }
            HookEventName::SessionStart => HookSpecificOutput::SessionStart { additional_context },
            HookEventName::PreToolUse => HookSpecificOutput::PreToolUse {
                additional_context,
                permission_decision: None,
                permission_decision_reason: None,
                updated_input: None,
            },
            HookEventName::UserPromptSubmit => {
                HookSpecificOutput::UserPromptSubmit { additional_context }
            }
            // Never registered for this event; the contracts variant has no additionalContext.
            HookEventName::PermissionRequest => {
                HookSpecificOutput::PermissionRequest { decision: None }
            }
        };
        Ok(HookCallbackReturn::Output(HookJsonOutput {
            continue_: (input.hook_event_name() == HookEventName::Stop).then_some(true),
            hook_specific_output: Some(hook_specific_output),
            ..HookJsonOutput::default()
        }))
    });

    [
        HookEventName::UserPromptSubmit,
        HookEventName::PostToolUse,
        HookEventName::Stop,
    ]
    .into_iter()
    .map(|event| HookRegistration {
        admission: None,
        async_: None,
        callback: Arc::clone(&callback),
        descriptor: Some(HookRegistrationDescriptor::Value(HookExecutionDescriptor {
            client_visible: false,
            command_display: "Session mailbox".into(),
            execution_mode: HookExecutionMode::Foreground,
            execution_type: HookExecutionType::Process,
            source_kind: HookSourceKind::Internal,
            source_path: None,
            plugin_id: None,
            plugin_name: None,
            status_message: None,
            timeout_ms: 60_000,
        })),
        event,
        matcher: None,
        source: Some("builtin.sessionMailbox.drain".into()),
        source_kind: None,
        timeout_ms: None,
    })
    .collect()
}

fn port_error(error: PortError) -> RuntimeError {
    match error {
        PortError::Cancelled(reason) => RuntimeError::Cancelled(reason),
        PortError::Failed { name, message } => RuntimeError::named(name, message),
        other => RuntimeError::new(other.to_string()),
    }
}

fn format_mailbox_messages(messages: &[SessionMailboxEnvelope]) -> String {
    messages
        .iter()
        .map(|message| {
            [
                format!(
                    "<session-message source=\"mailbox\" message_id=\"{}\" from_session=\"{}\" created_at=\"{}\">",
                    escape_attr(&message.message_id),
                    escape_attr(&message.from_session_id),
                    escape_attr(&message.created_at)
                ),
                "For reference only. Verify against raw source before acting.".to_string(),
                String::new(),
                message.content.clone(),
                "</session-message>".to_string(),
            ]
            .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::types::HookCallbackContext;
    use serde_json::{Value, json};
    use std::sync::Mutex;
    use zc_rt::CancelToken;

    struct Mailbox {
        messages: Vec<SessionMailboxEnvelope>,
        drains: Mutex<Vec<Value>>,
    }

    impl SessionMailboxPort for Mailbox {
        fn drain_unread(
            &self,
            input: DrainUnreadInput,
            _cancel: &CancelToken,
        ) -> Result<Vec<SessionMailboxEnvelope>, PortError> {
            self.drains
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(json!(input));
            Ok(self.messages.clone())
        }
    }

    fn input(extra: Value) -> HookInput {
        let mut object = json!({ "cwd": "/w", "mode": "build", "sessionId": "s1",
            "timestamp": "2026-01-01T00:00:00.000Z", "traceId": "t1", "turnId": "u1" });
        if let (Some(object), Value::Object(extra)) = (object.as_object_mut(), extra) {
            object.extend(extra);
        }
        serde_json::from_value(object).expect("the probe input is a HookInput")
    }

    fn output(result: Result<HookCallbackReturn, RuntimeError>) -> Value {
        match result.expect("the callback succeeds") {
            HookCallbackReturn::Output(output) => json!(output),
            HookCallbackReturn::Result(result) => json!(result),
            HookCallbackReturn::Void => Value::Null,
        }
    }

    const FIRST: &str = "<session-message source=\"mailbox\" message_id=\"m&quot;1\" \
        from_session=\"s&lt;2\" created_at=\"2026-01-01T00:00:00.000Z\">\nFor reference only. \
        Verify against raw source before acting.\n\nhello & bye\n</session-message>";
    const SECOND: &str = "<session-message source=\"mailbox\" message_id=\"m2\" \
        from_session=\"s3\" created_at=\"t&amp;2\">\nFor reference only. Verify against raw \
        source before acting.\n\nsecond\n</session-message>";

    #[test]
    fn registrations_and_callbacks_match_the_original() {
        // Pinned by lanes/t7/batch3_probe.ts ("# session mailbox").
        let mailbox = Arc::new(Mailbox {
            messages: serde_json::from_value(json!([
                { "version": 1, "messageId": "m\"1", "fromSessionId": "s<2", "toSessionId": "s1",
                  "content": "hello & bye", "createdAt": "2026-01-01T00:00:00.000Z" },
                { "version": 1, "messageId": "m2", "fromSessionId": "s3", "toSessionId": "s1",
                  "content": "second", "createdAt": "t&2" }
            ]))
            .expect("the probe envelopes parse"),
            drains: Mutex::new(Vec::new()),
        });
        let enqueued: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&enqueued);
        let registrations =
            create_session_mailbox_hook_registrations(SessionMailboxHookRegistrationsOptions {
                enqueue_pending_input: Some(Arc::new(move |text, trace| {
                    sink.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(json!([text, trace]));
                    Ok(())
                })),
                mailbox: mailbox.clone(),
                session_id: "s1".into(),
            });
        let descriptor = json!({"clientVisible":false,"commandDisplay":"Session mailbox",
            "executionMode":"foreground","executionType":"process","sourceKind":"internal",
            "timeoutMs":60000});
        let shown: Vec<Value> = registrations
            .iter()
            .map(|registration| {
                let descriptor = match &registration.descriptor {
                    Some(HookRegistrationDescriptor::Value(descriptor)) => json!(descriptor),
                    _ => Value::Null,
                };
                json!([registration.event, descriptor, registration.source])
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                json!([
                    "UserPromptSubmit",
                    descriptor,
                    "builtin.sessionMailbox.drain"
                ]),
                json!(["PostToolUse", descriptor, "builtin.sessionMailbox.drain"]),
                json!(["Stop", descriptor, "builtin.sessionMailbox.drain"]),
            ]
        );

        let context = HookCallbackContext {
            hook_index: 0,
            signal: None,
        };
        let both = format!("{FIRST}\n\n{SECOND}");
        assert_eq!(
            output((registrations[0].callback)(
                &input(json!({ "hookEventName": "UserPromptSubmit", "prompt": "p" })),
                &context
            )),
            json!({"hookSpecificOutput":{"additionalContext":both,
                "hookEventName":"UserPromptSubmit"}})
        );
        assert_eq!(
            output((registrations[2].callback)(
                &input(json!({ "hookEventName": "Stop", "responsePreview": "x",
                    "stopHookActive": false, "toolCallCount": 0 })),
                &context
            )),
            json!({"continue":true,"hookSpecificOutput":{"additionalContext":both,
                "hookEventName":"Stop"}})
        );
        assert_eq!(
            output((registrations[1].callback)(
                &input(json!({ "hookEventName": "PostToolUse", "toolCallId": "c",
                    "toolInput": {}, "toolName": "Read", "toolResponse": {},
                    "toolResultPreview": "" })),
                &context
            )),
            Value::Null
        );
        let drains = mailbox
            .drains
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(drains, vec![json!({"sessionId":"s1","limit":20}); 3]);
        let trace = json!({"sessionId":"s1","traceId":"t1","turnId":"u1"});
        assert_eq!(
            enqueued
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            vec![json!([FIRST, trace]), json!([SECOND, trace])]
        );

        let empty =
            create_session_mailbox_hook_registrations(SessionMailboxHookRegistrationsOptions {
                enqueue_pending_input: None,
                mailbox: Arc::new(Mailbox {
                    messages: Vec::new(),
                    drains: Mutex::new(Vec::new()),
                }),
                session_id: "s1".into(),
            });
        assert_eq!(
            output((empty[0].callback)(
                &input(json!({ "hookEventName": "UserPromptSubmit", "prompt": "p" })),
                &context
            )),
            Value::Null
        );
    }
}
