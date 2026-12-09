//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/prompt-admission.ts` (167 lines):
//! each runtime admits its own prompts (the busy check, the turn reservation and the enqueue
//! into its FIFO are one step, so that no second turn of one session starts in the window
//! before the reservation).
//!
//! Differences from the TypeScript:
//! - `completion` is the `Deferred` of the prompt command; `void completion.catch(() =>
//!   undefined)` has no counterpart (an unawaited `Deferred` raises nothing).
//! - `selectionAccepted` (a promise assigned inside `onCommandAccepted` and awaited after the
//!   enqueue) is the result of `acceptSubmissionModelSelection` kept in a shared slot and
//!   returned after the enqueue.
//! - The runtime's `TurnAttachment` is handed to `TurnSteerInput.attachments`
//!   (`PendingTurnAttachment[]`): the original relies on TypeScript's structural typing (the
//!   two interfaces have the same eight fields); the port copies field by field in
//!   `to_pending_turn_attachments`.
//! - Everything is kept in place inside `#[cfg(any())]`: `admit_prompt` WAITS ON
//!   `crate::runtime::methods::runtime_command_submit::enqueue_cancellable_runtime_command`
//!   (gated on `runtime_command_queue::enqueue_runtime_command`); `admission_intent` waits on
//!   its only caller. (Checked 2026-12-08, fourth run: the steering functions and lane t10's
//!   `accept_submission_model_selection` / `capture_highspeed_fallback_selection` compile.)

#[cfg(any())]
mod waiting {
    use std::sync::{Arc, Mutex};

    use zc_contracts::interfaces::session_port::{
        AdmittedDelivery, AttachmentSourceKind, PendingTurnAttachment, PendingTurnAttachmentType,
        TurnInputIntentMetadata, TurnSteerDeliveryMode, TurnSteerInput,
    };

    use crate::agent::turn_state::{TurnAttachment, TurnAttachmentSourceKind, TurnAttachmentType};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::command_queue::{
        PromptRuntimeCommand, RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority,
        create_runtime_command_id,
    };
    use crate::runtime::deps::{
        CreateChildTraceContextOptions, create_child_trace_context, create_query_id, create_turn_id,
    };
    use crate::runtime::internal_methods::SteerInputArg;
    use crate::runtime::methods::runtime_command_submit::{
        EnqueueCancellableRuntimeCommandInput, enqueue_cancellable_runtime_command,
    };
    use crate::runtime::methods::steering::{
        enqueue_deferred_input, release_turn_start, reserve_turn_start, steer_turn,
    };
    use crate::runtime::methods::turn_model::{
        accept_submission_model_selection, capture_highspeed_fallback_selection,
    };
    use crate::runtime::types::{
        ActiveTurnKind, ActiveTurnStartReservation, PromptAdmissionDelivery,
        PromptAdmissionOptions, PromptAdmissionQueueDelivery, PromptAdmissionReceipt, RuntimeError,
    };

    /// The structural assignment `TurnAttachment[]` to `PendingTurnAttachment[]` of the
    /// original (same eight fields), field by field.
    fn to_pending_turn_attachments(attachments: &[TurnAttachment]) -> Vec<PendingTurnAttachment> {
        attachments
            .iter()
            .map(|attachment| PendingTurnAttachment {
                type_: match attachment.type_ {
                    TurnAttachmentType::File => PendingTurnAttachmentType::File,
                    TurnAttachmentType::Image => PendingTurnAttachmentType::Image,
                    TurnAttachmentType::Video => PendingTurnAttachmentType::Video,
                    TurnAttachmentType::Pdf => PendingTurnAttachmentType::Pdf,
                    TurnAttachmentType::Url => PendingTurnAttachmentType::Url,
                },
                path: attachment.path.clone(),
                content: attachment.content.clone(),
                source_kind: attachment.source_kind.map(|kind| match kind {
                    TurnAttachmentSourceKind::ClipboardText => AttachmentSourceKind::ClipboardText,
                    TurnAttachmentSourceKind::TopicHistory => AttachmentSourceKind::TopicHistory,
                }),
                message_count: attachment.message_count,
                filename: attachment.filename.clone(),
                mime_type: attachment.mime_type.clone(),
                size_bytes: attachment.size_bytes,
            })
            .collect()
    }

    /// `admitPrompt(input, attachments?, options?)`.
    pub fn admit_prompt(
        runtime: &AgentRuntime,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<PromptAdmissionOptions>,
    ) -> Result<PromptAdmissionReceipt, RuntimeError> {
        let mut options = options;
        if let Some(admission) = options.as_ref()
            && admission.require_queue == Some(true)
        {
            // Root cause: the temporary Highspeed provider can be installed only at the
            // promotion boundary of its own turn. Queueing only by the busy snapshot of
            // Bootstrap would start with the plain model when the state turns idle during the
            // await across layers.
            let model_execution = admission.base.base.model_execution.as_ref();
            return enqueue_deferred_input(
                runtime,
                SteerInputArg::Input(Box::new(TurnSteerInput {
                    command_kind: admission.command_kind.map(Into::into),
                    delivery: Some(TurnSteerDeliveryMode::Queue),
                    input: input.to_owned(),
                    input_id: admission.base.base.input_id.clone(),
                    intent: admission_intent(
                        admission.base.base.intent.as_ref(),
                        AdmittedDelivery::Queue,
                    ),
                    model_selection_scope: model_execution
                        .and_then(|execution| execution.selection_scope),
                    highspeed_fallback_selection: model_execution
                        .and_then(|execution| execution.selection_fallback.as_ref())
                        .map(|fallback| fallback.target.clone()),
                    query_id: admission.base.base.query_id.clone(),
                    trace_context: admission.base.base.trace_context.clone(),
                    attachments: attachments.as_deref().map(to_pending_turn_attachments),
                    tool_disallowlist: admission.base.base.tool_disallowlist.clone(),
                    ..TurnSteerInput::new(input)
                })),
            )
            .map(PromptAdmissionReceipt::Steer);
        }
        let busy = {
            let internal = runtime.lock();
            let promotion_lease_only = options
                .as_ref()
                .is_some_and(|options| options.require_idle == Some(true))
                && internal.foreground_promotion_lease.is_some()
                && internal.active_foreground_execution.is_none()
                && !internal.runtime_command_drain_active
                && !internal.runtime_command_queue.has_pending()
                && internal.active_turn.is_none()
                && internal.active_turn_start_reservation.is_none();
            let has_work = internal.foreground_promotion_lease.is_some()
                || internal.active_foreground_execution.is_some()
                || internal.runtime_command_drain_active
                || internal.runtime_command_queue.has_pending()
                || internal.active_turn.is_some()
                || internal.active_turn_start_reservation.is_some();
            has_work && !promotion_lease_only
        };
        if busy {
            let admission = options.clone().unwrap_or_default();
            let (active_turn_id, active_turn_steerable) = {
                let internal = runtime.lock();
                (
                    internal
                        .active_turn
                        .as_ref()
                        .map(|turn| turn.turn_id.clone()),
                    internal.active_turn.as_ref().map(|turn| turn.steerable),
                )
            };
            if admission.require_idle == Some(true) || admission.base.base.model_execution.is_some()
            {
                return Ok(PromptAdmissionReceipt::Steer(
                    crate::runtime::types::TurnSteerResult::rejected(
                        active_turn_id.clone(),
                        if active_turn_id.is_some() {
                            "turn_not_steerable"
                        } else {
                            "no_active_turn"
                        },
                    ),
                ));
            }

            let can_steer = attachments.is_none()
                && active_turn_steerable == Some(true)
                && (admission.queue_delivery == Some(PromptAdmissionQueueDelivery::Guide)
                    || admission.delivery == Some(PromptAdmissionDelivery::Auto)
                    || admission.delivery == Some(PromptAdmissionDelivery::SteerActiveTurn))
                && admission.queue_delivery != Some(PromptAdmissionQueueDelivery::Queue);
            let input_presentation = admission.base.base.input_presentation.clone().or_else(|| {
                admission
                    .base
                    .base
                    .input_source
                    .is_none()
                    .then_some(crate::runtime::types::RuntimeInputPresentation::UserSteer)
            });
            if can_steer {
                let guide = admission.queue_delivery == Some(PromptAdmissionQueueDelivery::Guide);
                return steer_turn(
                    runtime,
                    SteerInputArg::Input(Box::new(TurnSteerInput {
                        command_kind: admission.command_kind.map(Into::into),
                        delivery: guide.then_some(TurnSteerDeliveryMode::Guide),
                        expected_turn_id: admission.expected_turn_id.clone(),
                        input: input.to_owned(),
                        input_presentation,
                        input_id: admission.base.base.input_id.clone(),
                        intent: admission_intent(
                            admission.base.base.intent.as_ref(),
                            if guide {
                                AdmittedDelivery::Guide
                            } else {
                                AdmittedDelivery::Queue
                            },
                        ),
                        query_id: admission.base.base.query_id.clone(),
                        tool_disallowlist: admission.base.base.tool_disallowlist.clone(),
                        trace_context: admission.base.base.trace_context.clone(),
                        ..TurnSteerInput::new(input)
                    })),
                )
                .map(PromptAdmissionReceipt::Steer);
            }

            let guide = admission.queue_delivery == Some(PromptAdmissionQueueDelivery::Guide)
                && attachments.is_none();
            return enqueue_deferred_input(
                runtime,
                SteerInputArg::Input(Box::new(TurnSteerInput {
                    attachments: attachments.as_deref().map(to_pending_turn_attachments),
                    tool_disallowlist: admission.base.base.tool_disallowlist.clone(),
                    command_kind: admission.command_kind.map(Into::into),
                    delivery: Some(if guide {
                        TurnSteerDeliveryMode::Guide
                    } else {
                        TurnSteerDeliveryMode::Queue
                    }),
                    input: input.to_owned(),
                    input_presentation,
                    input_id: admission.base.base.input_id.clone(),
                    intent: admission_intent(
                        admission.base.base.intent.as_ref(),
                        if guide {
                            AdmittedDelivery::Guide
                        } else {
                            AdmittedDelivery::Queue
                        },
                    ),
                    query_id: admission.base.base.query_id.clone(),
                    trace_context: admission.base.base.trace_context.clone(),
                    ..TurnSteerInput::new(input)
                })),
            )
            .map(PromptAdmissionReceipt::Steer);
        }

        let (root_trace_context, session_id, turn_number) = {
            let internal = runtime.lock();
            (
                internal.root_trace_context.clone(),
                internal.session_id.clone(),
                internal.turn_number,
            )
        };
        let query_id = options
            .as_ref()
            .and_then(|options| {
                options
                    .base
                    .base
                    .query_id
                    .clone()
                    .or_else(|| options.base.base.input_id.clone())
            })
            .unwrap_or_else(create_query_id);
        let turn_id = create_turn_id();
        let parent_trace_context = options
            .as_ref()
            .and_then(|options| options.base.base.trace_context.clone())
            .unwrap_or_else(|| root_trace_context.clone());
        let turn_trace_context = create_child_trace_context(
            &parent_trace_context,
            CreateChildTraceContextOptions {
                query_id: Some(query_id.clone()),
                session_id: Some(session_id),
                turn_id: Some(turn_id.clone()),
                attributes: Some(serde_json::json!({ "turnNumber": turn_number })),
                ..CreateChildTraceContextOptions::default()
            },
        );
        let reservation = ActiveTurnStartReservation {
            kind: ActiveTurnKind::Regular,
            trace_context: turn_trace_context.clone(),
            turn_id: turn_id.clone(),
        };
        reserve_turn_start(
            runtime,
            &turn_id,
            &turn_trace_context,
            ActiveTurnKind::Regular,
        );
        let selection_accepted: Arc<Mutex<Result<(), RuntimeError>>> = Arc::new(Mutex::new(Ok(())));

        if let Some(admission) = options.as_mut()
            && let Some(model_execution) = admission.base.base.model_execution.take()
        {
            admission.base.base.model_execution = Some(capture_highspeed_fallback_selection(
                runtime,
                model_execution,
            ));
        }
        let execute_options = options.as_ref().map(|options| options.base.clone());
        let abort_signal = options
            .as_ref()
            .and_then(|options| options.base.base.abort_signal.clone());
        let weak = runtime.weak();
        let cancelled_turn_id = turn_id.clone();
        let accepted_slot = selection_accepted.clone();
        let accept_weak = runtime.weak();
        let accept_intent = options
            .as_ref()
            .and_then(|options| options.base.base.intent.clone());
        let accept_trace = turn_trace_context.clone();
        let accept_execution = options
            .as_ref()
            .and_then(|options| options.base.base.model_execution.clone());
        let input_text = input.to_owned();
        let created_at = runtime.lock().clock.wall_ms();
        let completion = enqueue_cancellable_runtime_command(
            runtime,
            EnqueueCancellableRuntimeCommandInput {
                abort_signal,
                on_command_cancelled: Some(Arc::new(move || {
                    if let Some(runtime) = weak.upgrade() {
                        release_turn_start(&runtime, &cancelled_turn_id);
                    }
                })),
                on_command_accepted: Some(Box::new(move || {
                    if let Some(runtime) = accept_weak.upgrade() {
                        let accepted = accept_submission_model_selection(
                            &runtime,
                            accept_intent.as_ref(),
                            &accept_trace,
                            accept_execution.as_ref(),
                        );
                        *accepted_slot.lock().unwrap_or_else(|p| p.into_inner()) = accepted;
                    }
                    Ok(())
                })),
                create_command: Box::new(move |resolver| {
                    let mut command_options = execute_options.unwrap_or_default();
                    command_options.base.query_id = Some(query_id);
                    command_options.base.trace_context = Some(
                        command_options
                            .base
                            .trace_context
                            .clone()
                            .unwrap_or(root_trace_context),
                    );
                    RuntimeCommand::Prompt(Box::new(PromptRuntimeCommand {
                        base: RuntimeCommandBase {
                            off_peak_execution_id: None,
                            created_at,
                            id: create_runtime_command_id(),
                            priority: RuntimeCommandPriority::Next,
                            trace_context: reservation.trace_context.clone(),
                        },
                        attachments,
                        input: input_text,
                        options: Some(command_options),
                        start_reservation: Some(reservation),
                        reject: resolver.clone(),
                        resolve: resolver,
                    }))
                }),
            },
        );
        // The admission is done; a failure of the execution is consumed by the turn's events
        // and the caller.
        std::mem::replace(
            &mut *selection_accepted.lock().unwrap_or_else(|p| p.into_inner()),
            Ok(()),
        )?;
        Ok(PromptAdmissionReceipt::Started {
            completion,
            turn_id,
        })
    }

    /// `admissionIntent(intent, admittedDelivery)`.
    pub(super) fn admission_intent(
        intent: Option<&TurnInputIntentMetadata>,
        admitted_delivery: AdmittedDelivery,
    ) -> Option<TurnInputIntentMetadata> {
        intent.map(|intent| TurnInputIntentMetadata {
            admitted_delivery,
            ..intent.clone()
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Values printed by the original (`lanes/t11/queue_probe.ts`):
        /// `{"requestedDelivery":"auto","admittedDelivery":"guide","queuePosition":2}`, the
        /// same with `"queue"`, and `undefined` for no intent.
        #[test]
        fn admission_intent_overrides_only_the_admitted_delivery() {
            let intent: TurnInputIntentMetadata = serde_json::from_str(
                r#"{"requestedDelivery":"auto","admittedDelivery":"startNow","queuePosition":2}"#,
            )
            .expect("a valid intent");
            let guide = admission_intent(Some(&intent), AdmittedDelivery::Guide);
            assert_eq!(
                serde_json::to_string(&guide).expect("serializable"),
                r#"{"requestedDelivery":"auto","admittedDelivery":"guide","queuePosition":2}"#
            );
            let queue = admission_intent(Some(&intent), AdmittedDelivery::Queue);
            assert_eq!(
                serde_json::to_string(&queue).expect("serializable"),
                r#"{"requestedDelivery":"auto","admittedDelivery":"queue","queuePosition":2}"#
            );
            assert_eq!(admission_intent(None, AdmittedDelivery::Queue), None);
        }
    }
}
#[cfg(any())]
pub use waiting::admit_prompt;
