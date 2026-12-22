//! Port of `apps/zcode-cli/packages/bootstrap/src/app/input-facade.ts` (388 lines): the turn
//! driver of the app (submit, send, steer, deferred input and the queue commands) over the
//! runtime.
//!
//! Differences from the TypeScript:
//! - The runtime is reached through [`InputFacadeRuntime`], the 18 runtime methods this file
//!   calls, implemented for [`AgentRuntime`] by delegation to the two method traits
//!   (`AgentRuntimeCoreMethods`, `AgentRuntimeTurnMethods`); tests drive a recording fake.
//! - `createInputFacade(deps)` returns the struct [`InputFacade`] whose methods are the
//!   object's closures; `async` methods block.
//! - `void result.completion.then(unsubscribe, unsubscribe)` is a registered thread that waits
//!   for the completion, unsubscribes and hands the result to the completion returned to the
//!   caller.
//! - `{ ...options, ... }` into the runtime's admission options is a field-by-field copy of the
//!   fields the runtime reads; the callbacks (`onEvent`, `onTurnStartedObserved`) stay here.
//! - `TurnAttachment[]` into the steer input's `PendingTurnAttachment[]` is the structural
//!   assignment of the original, written field by field.

use std::sync::{Arc, Mutex};

use serde_json::Value;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::input_history_port::{
    InputHistoryEntry, InputHistoryKind, InputHistoryStorePort, RecallPreviousInputHistoryInput,
    RecordInputHistoryInput,
};
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_port::{
    AttachmentSourceKind, InputDelivery, PendingTurnAttachment, PendingTurnAttachmentType,
    SessionEventSink, TurnSteerCommandKind, TurnSteerInput, TurnSteerResult,
};
use zc_contracts::interfaces::shared::{ProjectId, SessionId};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::logging::logger::{LogStatus, Logger};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_core::agent::turn_state::{TurnAttachment, TurnAttachmentSourceKind, TurnAttachmentType};
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::internal_methods::{
    AgentRuntimeCoreMethods, EditPendingInputByIdOptions, FollowupMode, PendingInputRemovalReason,
    PendingInputReservationOptions, RemovePendingInputByIdOptions, ReorderPendingInputOptions,
    SetFollowupModeOptions, SetQueueAutoDrainOptions, SteerInputArg, Unsubscribe,
};
use zc_core::runtime::internal_turn_methods::AgentRuntimeTurnMethods;
use zc_core::runtime::types::{
    ActiveTargetLoopTrigger, ContinueActiveTargetLoopOptions, ExecuteTurnOptions,
    ExecuteTurnOptionsBase, PromptAdmissionCommandKind, PromptAdmissionDelivery,
    PromptAdmissionOptions, PromptAdmissionReceipt, RuntimeError, TurnResult,
};
use zc_rt::CancelToken;

use super::cli_default_selection::{CliDefaultSelection, CliPreparableInput};
use super::prompt_input::{
    ExternalizePromptAttachmentsOptions, NormalizedPromptInput, externalize_prompt_attachments,
    materialize_input_history_entry, normalize_prompt_input, project_input_history_attachments,
};
use super::types::{
    PrepareUserExecutionBoundary, PromptBoundaryOptions, PromptInput, SendInputOptions,
    SendInputResult, SessionEventCallback, SteerTurnOptions, SubmitPromptOptions,
};

/// The runtime methods the input facade calls.
pub trait InputFacadeRuntime: Send + Sync {
    /// `getProjectId()`.
    fn get_project_id(&self) -> ProjectId;
    /// `subscribeEvents({ onSessionEvent })`.
    fn subscribe_events(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe;
    /// `executeTurn(input, attachments, options)`.
    fn execute_turn(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<ExecuteTurnOptions>,
    ) -> Result<TurnResult, RuntimeError>;
    /// `admitPrompt(input, attachments, options)`.
    fn admit_prompt(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<PromptAdmissionOptions>,
    ) -> Result<PromptAdmissionReceipt, RuntimeError>;
    /// `enqueueDeferredInput(input)`.
    fn enqueue_deferred_input(&self, input: SteerInputArg)
    -> Result<TurnSteerResult, RuntimeError>;
    /// `steerTurn(input)`.
    fn steer_turn(&self, input: SteerInputArg) -> Result<TurnSteerResult, RuntimeError>;
    /// `continueActiveTargetLoop(options)`.
    fn continue_active_target_loop(
        &self,
        options: ContinueActiveTargetLoopOptions,
    ) -> Result<Option<TurnResult>, RuntimeError>;
    /// `removePendingInputById(options)`.
    fn remove_pending_input_by_id(
        &self,
        options: RemovePendingInputByIdOptions,
    ) -> Result<bool, RuntimeError>;
    /// `reservePendingInputById(options)`.
    fn reserve_pending_input_by_id(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError>;
    /// `markPendingInputPromoting(options)`.
    fn mark_pending_input_promoting(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError>;
    /// `releasePendingInputReservation(options)`.
    fn release_pending_input_reservation(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError>;
    /// `editPendingInputById(options)`.
    fn edit_pending_input_by_id(
        &self,
        options: EditPendingInputByIdOptions,
    ) -> Result<bool, RuntimeError>;
    /// `reorderPendingInput(options)`.
    fn reorder_pending_input(
        &self,
        options: ReorderPendingInputOptions,
    ) -> Result<bool, RuntimeError>;
    /// `clearAllPendingInputs(traceContext)`.
    fn clear_all_pending_inputs(&self, trace_context: &TraceContext)
    -> Result<usize, RuntimeError>;
    /// `setQueueAutoDrain(options)`.
    fn set_queue_auto_drain(&self, options: SetQueueAutoDrainOptions) -> Result<(), RuntimeError>;
    /// `completeExternalQueueDrain()`.
    fn complete_external_queue_drain(&self);
    /// `setFollowupMode(options)`.
    fn set_followup_mode(&self, options: SetFollowupModeOptions) -> Result<(), RuntimeError>;
}

impl InputFacadeRuntime for AgentRuntime {
    fn get_project_id(&self) -> ProjectId {
        AgentRuntimeCoreMethods::get_project_id(self)
    }
    fn subscribe_events(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe {
        AgentRuntimeCoreMethods::subscribe_events(self, sink)
    }
    fn execute_turn(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<ExecuteTurnOptions>,
    ) -> Result<TurnResult, RuntimeError> {
        AgentRuntimeTurnMethods::execute_turn(self, input, attachments, options)
    }
    fn admit_prompt(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<PromptAdmissionOptions>,
    ) -> Result<PromptAdmissionReceipt, RuntimeError> {
        AgentRuntimeTurnMethods::admit_prompt(self, input, attachments, options)
    }
    fn enqueue_deferred_input(
        &self,
        input: SteerInputArg,
    ) -> Result<TurnSteerResult, RuntimeError> {
        AgentRuntimeCoreMethods::enqueue_deferred_input(self, input)
    }
    fn steer_turn(&self, input: SteerInputArg) -> Result<TurnSteerResult, RuntimeError> {
        AgentRuntimeCoreMethods::steer_turn(self, input)
    }
    fn continue_active_target_loop(
        &self,
        options: ContinueActiveTargetLoopOptions,
    ) -> Result<Option<TurnResult>, RuntimeError> {
        AgentRuntimeCoreMethods::continue_active_target_loop(self, options)
    }
    fn remove_pending_input_by_id(
        &self,
        options: RemovePendingInputByIdOptions,
    ) -> Result<bool, RuntimeError> {
        AgentRuntimeCoreMethods::remove_pending_input_by_id(self, options)
    }
    fn reserve_pending_input_by_id(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError> {
        AgentRuntimeCoreMethods::reserve_pending_input_by_id(self, options)
    }
    fn mark_pending_input_promoting(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError> {
        AgentRuntimeCoreMethods::mark_pending_input_promoting(self, options)
    }
    fn release_pending_input_reservation(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError> {
        AgentRuntimeCoreMethods::release_pending_input_reservation(self, options)
    }
    fn edit_pending_input_by_id(
        &self,
        options: EditPendingInputByIdOptions,
    ) -> Result<bool, RuntimeError> {
        AgentRuntimeCoreMethods::edit_pending_input_by_id(self, options)
    }
    fn reorder_pending_input(
        &self,
        options: ReorderPendingInputOptions,
    ) -> Result<bool, RuntimeError> {
        AgentRuntimeCoreMethods::reorder_pending_input(self, options)
    }
    fn clear_all_pending_inputs(
        &self,
        trace_context: &TraceContext,
    ) -> Result<usize, RuntimeError> {
        AgentRuntimeCoreMethods::clear_all_pending_inputs(self, trace_context)
    }
    fn set_queue_auto_drain(&self, options: SetQueueAutoDrainOptions) -> Result<(), RuntimeError> {
        AgentRuntimeCoreMethods::set_queue_auto_drain(self, options)
    }
    fn complete_external_queue_drain(&self) {
        AgentRuntimeCoreMethods::complete_external_queue_drain(self)
    }
    fn set_followup_mode(&self, options: SetFollowupModeOptions) -> Result<(), RuntimeError> {
        AgentRuntimeCoreMethods::set_followup_mode(self, options)
    }
}

/// The custom command prompt resolver (`customCommandPromptResolver`).
pub type CustomCommandPromptResolver = Arc<
    dyn Fn(&str, Option<&PromptBoundaryOptions>) -> Result<Option<String>, RuntimeError>
        + Send
        + Sync,
>;

/// `CreateInputFacadeDeps`.
#[derive(Clone)]
pub struct CreateInputFacadeDeps {
    /// `cliDefaultSelection`.
    pub cli_default_selection: Option<Arc<CliDefaultSelection>>,
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `customCommandPromptResolver`.
    pub custom_command_prompt_resolver: Option<CustomCommandPromptResolver>,
    /// `inputHistoryStore`.
    pub input_history_store: Option<Arc<dyn InputHistoryStorePort>>,
    /// `logger`.
    pub logger: Arc<dyn Logger>,
    /// `prepareUserExecutionBoundary`.
    pub prepare_user_execution_boundary: PrepareUserExecutionBoundary,
    /// `runtime`.
    pub runtime: Arc<dyn InputFacadeRuntime>,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The options of [`InputFacade::remove_queue_item`].
#[derive(Debug, Clone, Default)]
pub struct RemoveQueueItemOptions {
    /// `reason` (default `user_removed`).
    pub reason: Option<PendingInputRemovalReason>,
    /// `reservationId`.
    pub reservation_id: Option<String>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The input methods of the app (`InputFacade`, a `Pick` of `ZCodeApp`).
pub struct InputFacade {
    deps: CreateInputFacadeDeps,
}

/// `createInputFacade(deps)`.
pub fn create_input_facade(deps: CreateInputFacadeDeps) -> InputFacade {
    InputFacade { deps }
}

struct CallbackSink(Arc<dyn Fn(&SessionEvent) + Send + Sync>);

impl SessionEventSink for CallbackSink {
    fn on_session_event(&self, event: &SessionEvent) {
        (self.0)(event);
    }
}

fn boundary_options(
    abort_signal: Option<&CancelToken>,
    trace_context: Option<&TraceContext>,
) -> PromptBoundaryOptions {
    PromptBoundaryOptions {
        abort_signal: abort_signal.cloned(),
        trace_context: trace_context.cloned(),
    }
}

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

fn admission_command_kind(kind: TurnSteerCommandKind) -> PromptAdmissionCommandKind {
    match kind {
        TurnSteerCommandKind::SendText => PromptAdmissionCommandKind::SendText,
        TurnSteerCommandKind::SendGoalCommand => PromptAdmissionCommandKind::SendGoalCommand,
        TurnSteerCommandKind::Compact => PromptAdmissionCommandKind::Compact,
    }
}

fn admission_delivery(delivery: InputDelivery) -> PromptAdmissionDelivery {
    match delivery {
        InputDelivery::Auto => PromptAdmissionDelivery::Auto,
        InputDelivery::StartTurn => PromptAdmissionDelivery::StartTurn,
        InputDelivery::SteerActiveTurn => PromptAdmissionDelivery::SteerActiveTurn,
    }
}

fn run_unsubscribe(unsubscribe: &Mutex<Option<Unsubscribe>>) {
    if let Some(unsubscribe) = unsubscribe.lock().unwrap_or_else(|p| p.into_inner()).take() {
        unsubscribe();
    }
}

struct PreparedRuntimePrompt {
    input: String,
    stored_attachments: Option<Vec<TurnAttachment>>,
}

impl InputFacade {
    fn trace_or_default(&self, trace_context: Option<&TraceContext>) -> TraceContext {
        trace_context
            .cloned()
            .unwrap_or_else(|| self.deps.trace_context.clone())
    }

    fn subscribe(&self, on_event: Option<&SessionEventCallback>) -> Option<Unsubscribe> {
        on_event.map(|on_event| {
            self.deps
                .runtime
                .subscribe_events(Arc::new(CallbackSink(on_event.clone())))
        })
    }

    fn prepare_prompt_boundary(&self, options: &PromptBoundaryOptions) -> Result<(), RuntimeError> {
        (self.deps.prepare_user_execution_boundary)(Some(options))
    }

    fn prepare_input<T: CliPreparableInput>(&self, options: T) -> Result<T, RuntimeError> {
        match &self.deps.cli_default_selection {
            Some(selection) => selection.prepare_input(&options).map_err(RuntimeError::new),
            None => Ok(options),
        }
    }

    fn externalize(
        &self,
        attachments: Option<&[TurnAttachment]>,
        trace_context: TraceContext,
    ) -> Option<Vec<TurnAttachment>> {
        externalize_prompt_attachments(
            attachments,
            &ExternalizePromptAttachmentsOptions {
                artifact_store: self.deps.artifact_store.clone(),
                session_id: self.deps.session_id.clone(),
                trace_context,
            },
        )
    }

    fn record_accepted_input_history(
        &self,
        text: &str,
        kind: InputHistoryKind,
        record_trace_context: &TraceContext,
        attachments: Option<&[TurnAttachment]>,
    ) -> Option<InputHistoryEntry> {
        let store = self.deps.input_history_store.as_ref()?;
        let result = store.record_input_history(RecordInputHistoryInput {
            project_id: self.deps.runtime.get_project_id(),
            session_id: Some(self.deps.session_id.clone()),
            text: text.to_string(),
            attachments: project_input_history_attachments(attachments),
            kind,
            time: None,
        });
        match result {
            Ok(entry) => entry,
            Err(error) => {
                let mut context = trace_context_to_log_context(record_trace_context);
                context
                    .extra
                    .insert("error".to_string(), Value::String(error.to_string()));
                context.event = Some("input_history.record.failed".to_string());
                context.extra.insert(
                    "kind".to_string(),
                    serde_json::to_value(kind).unwrap_or(Value::Null),
                );
                context.module = Some("bootstrap".to_string());
                context.extra.insert(
                    "projectId".to_string(),
                    Value::String(self.deps.runtime.get_project_id()),
                );
                context.status = Some(LogStatus::Failed);
                self.deps
                    .logger
                    .warn("Input history write failed", Some(&context));
                None
            }
        }
    }

    fn resolve_command_prompt(
        &self,
        text: &str,
        abort_signal: Option<&CancelToken>,
        trace_context: TraceContext,
    ) -> Result<Option<String>, RuntimeError> {
        match &self.deps.custom_command_prompt_resolver {
            Some(resolver) => resolver(
                text,
                Some(&boundary_options(abort_signal, Some(&trace_context))),
            ),
            None => Ok(None),
        }
    }

    fn run_prompt_turn(
        &self,
        prompt_input: &NormalizedPromptInput,
        options: &SubmitPromptOptions,
    ) -> Result<TurnResult, RuntimeError> {
        let trace_context = self.trace_or_default(options.trace_context.as_ref());
        let stored_attachments =
            self.externalize(prompt_input.attachments.as_deref(), trace_context.clone());
        self.record_accepted_input_history(
            &prompt_input.text,
            InputHistoryKind::Prompt,
            &trace_context,
            stored_attachments.as_deref(),
        );
        let resolved_command_prompt = self.resolve_command_prompt(
            &prompt_input.text,
            options.abort_signal.as_ref(),
            trace_context.clone(),
        )?;
        let runtime_prompt_text = resolved_command_prompt
            .clone()
            .unwrap_or_else(|| prompt_input.text.clone());
        let (automation_id, off_peak_task_id, off_peak_run_type) = if options
            .automation_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
        {
            (options.automation_id.clone(), None, None)
        } else if options
            .off_peak_task_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
        {
            (
                None,
                options.off_peak_task_id.clone(),
                options.off_peak_run_type,
            )
        } else {
            (None, None, None)
        };
        let execute_options = ExecuteTurnOptions {
            base: ExecuteTurnOptionsBase {
                abort_signal: options.abort_signal.clone(),
                browser_ambient_context: options.browser_ambient_context.clone(),
                continue_active_target_after_turn: Some(true),
                display_input: resolved_command_prompt
                    .is_some()
                    .then(|| prompt_input.text.clone()),
                input_id: options.input_id.clone(),
                intent: options.intent.clone(),
                shared_context_refs: options.shared_context_refs.clone(),
                query_id: options.query_id.clone(),
                tool_disallowlist: options.tool_disallowlist.clone(),
                trace_context: Some(trace_context),
                model_execution: options.model_execution.clone(),
                ..Default::default()
            },
            automation_id,
            off_peak_task_id,
            off_peak_run_type,
        };
        self.deps.runtime.execute_turn(
            &runtime_prompt_text,
            stored_attachments,
            Some(execute_options),
        )
    }

    fn prepare_runtime_prompt(
        &self,
        prompt_input: &NormalizedPromptInput,
        options: &SubmitPromptOptions,
    ) -> Result<PreparedRuntimePrompt, RuntimeError> {
        let trace_context = self.trace_or_default(options.trace_context.as_ref());
        let stored_attachments =
            self.externalize(prompt_input.attachments.as_deref(), trace_context.clone());
        let resolved_command_prompt = self.resolve_command_prompt(
            &prompt_input.text,
            options.abort_signal.as_ref(),
            trace_context,
        )?;
        Ok(PreparedRuntimePrompt {
            input: resolved_command_prompt.unwrap_or_else(|| prompt_input.text.clone()),
            stored_attachments,
        })
    }

    /// `continueActiveTarget(options?)`.
    pub fn continue_active_target(
        &self,
        options: Option<SubmitPromptOptions>,
    ) -> Result<Option<TurnResult>, RuntimeError> {
        let options = options.unwrap_or_default();
        let unsubscribe = self.subscribe(options.on_event.as_ref());
        // A cold resume triggers the SessionStart hook review inside the prepare boundary. The
        // subscription comes first, otherwise ReviewRequested happens before the window and
        // the dual ACK never receives the release authority.
        let result = self
            .prepare_prompt_boundary(&boundary_options(
                options.abort_signal.as_ref(),
                options.trace_context.as_ref(),
            ))
            .and_then(|()| {
                self.deps
                    .runtime
                    .continue_active_target_loop(ContinueActiveTargetLoopOptions {
                        abort_signal: options.abort_signal.clone(),
                        input_id: options.input_id.clone(),
                        intent: options.intent.clone(),
                        trace_context: Some(self.trace_or_default(options.trace_context.as_ref())),
                        trigger: ActiveTargetLoopTrigger::Manual,
                        verify_before_first_continue: Some(false),
                    })
            });
        if let Some(unsubscribe) = unsubscribe {
            unsubscribe();
        }
        result
    }

    /// `recordInputHistory(input, kind = "slash_command")`.
    pub fn record_input_history(
        &self,
        input: &PromptInput,
        kind: Option<InputHistoryKind>,
    ) -> Option<InputHistoryEntry> {
        let prompt_input = normalize_prompt_input(input);
        let attachments = self.externalize(
            prompt_input.attachments.as_deref(),
            self.deps.trace_context.clone(),
        );
        self.record_accepted_input_history(
            &prompt_input.text,
            kind.unwrap_or(InputHistoryKind::SlashCommand),
            &self.deps.trace_context,
            attachments.as_deref(),
        )
    }

    /// `recallPreviousInputHistory(skip?)`.
    pub fn recall_previous_input_history(
        &self,
        skip: Option<i64>,
    ) -> Result<Option<InputHistoryEntry>, RuntimeError> {
        let Some(store) = &self.deps.input_history_store else {
            return Ok(None);
        };
        let entry = store.recall_previous_input_history(RecallPreviousInputHistoryInput {
            project_id: self.deps.runtime.get_project_id(),
            skip,
        })?;
        Ok(materialize_input_history_entry(
            entry,
            self.deps.artifact_store.as_ref(),
        ))
    }

    /// `sendInput(input, options?)`.
    pub fn send_input(
        &self,
        input: &PromptInput,
        options: Option<SendInputOptions>,
    ) -> Result<SendInputResult, RuntimeError> {
        let prompt_input = normalize_prompt_input(input);
        let options = options.unwrap_or_default();
        let delivery = options.delivery.unwrap_or(InputDelivery::Auto);
        let unsubscribe =
            if options.base.on_event.is_some() || options.base.on_turn_started_observed.is_some() {
                let on_event = options.base.on_event.clone();
                let on_turn_started_observed = options.base.on_turn_started_observed.clone();
                let input_id = options.base.input_id.clone();
                let callback: SessionEventCallback = Arc::new(move |event: &SessionEvent| {
                    if let Some(on_event) = &on_event {
                        on_event(event);
                    }
                    let event_input_id = event.payload.get("inputId").and_then(Value::as_str);
                    if event.type_ == SessionEventType::TurnStarted
                        && event_input_id == input_id.as_deref()
                    {
                        // TurnStarted only serves later correlation; the admission ACK does not wait
                        // for the projection commit.
                        if let Some(observed) = &on_turn_started_observed {
                            observed(event);
                        }
                    }
                });
                self.subscribe(Some(&callback))
            } else {
                None
            };
        let unsubscribe = Arc::new(Mutex::new(unsubscribe));
        let result = self.admit_send_input(&prompt_input, options, delivery, &unsubscribe);
        if result.is_err() {
            run_unsubscribe(&unsubscribe);
        }
        result
    }

    fn admit_send_input(
        &self,
        prompt_input: &NormalizedPromptInput,
        options: SendInputOptions,
        delivery: InputDelivery,
        unsubscribe: &Arc<Mutex<Option<Unsubscribe>>>,
    ) -> Result<SendInputResult, RuntimeError> {
        // The resume review belongs to this prompt's lifecycle, so the subscription covers the
        // prepare boundary; core admission does start or queue inside the same session runtime
        // and the facade never reads activeTurn to branch.
        self.prepare_prompt_boundary(&boundary_options(
            options.base.abort_signal.as_ref(),
            options.base.trace_context.as_ref(),
        ))?;
        let options = self.prepare_input(options)?;
        let prepared = self.prepare_runtime_prompt(prompt_input, &options.base)?;
        let trace_context = self.trace_or_default(options.base.trace_context.as_ref());
        let base = &options.base;
        let admission = PromptAdmissionOptions {
            base: ExecuteTurnOptions {
                base: ExecuteTurnOptionsBase {
                    abort_signal: base.abort_signal.clone(),
                    browser_ambient_context: base.browser_ambient_context.clone(),
                    display_input: (prepared.input != prompt_input.text)
                        .then(|| prompt_input.text.clone()),
                    input_id: base.input_id.clone(),
                    intent: base.intent.clone(),
                    shared_context_refs: base.shared_context_refs.clone(),
                    query_id: base.query_id.clone(),
                    input_presentation: options.input_presentation,
                    tool_disallowlist: base.tool_disallowlist.clone(),
                    trace_context: Some(trace_context.clone()),
                    model_execution: base.model_execution.clone(),
                    ..Default::default()
                },
                automation_id: base.automation_id.clone(),
                off_peak_task_id: base.off_peak_task_id.clone(),
                off_peak_run_type: base.off_peak_run_type,
            },
            command_kind: options.command_kind.map(admission_command_kind),
            delivery: Some(admission_delivery(delivery)),
            expected_turn_id: options.expected_turn_id.clone(),
            queue_delivery: options.queue_delivery,
            require_queue: options.require_queue,
            require_idle: options.require_idle,
        };
        let result = self.deps.runtime.admit_prompt(
            &prepared.input,
            prepared.stored_attachments.clone(),
            Some(admission),
        )?;
        match result {
            PromptAdmissionReceipt::Started {
                completion,
                turn_id,
            } => {
                self.record_accepted_input_history(
                    &prompt_input.text,
                    InputHistoryKind::Prompt,
                    &trace_context,
                    prepared.stored_attachments.as_deref(),
                );
                let has_subscription = unsubscribe
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_some();
                let completion = if has_subscription {
                    let (resolver, forwarded) = zc_rt::latch::deferred();
                    let unsubscribe = unsubscribe.clone();
                    zc_rt::registry::spawn("input-facade-completion", move || {
                        let outcome = completion
                            .wait(&CancelToken::new())
                            .map_err(RuntimeError::from)
                            .and_then(|result| result);
                        run_unsubscribe(&unsubscribe);
                        resolver.resolve(outcome);
                    });
                    forwarded
                } else {
                    completion
                };
                Ok(SendInputResult::StartedTurn {
                    completion,
                    turn_id,
                })
            }
            PromptAdmissionReceipt::Steer(steer) => {
                run_unsubscribe(unsubscribe);
                if matches!(steer, TurnSteerResult::Queued { .. }) {
                    self.record_accepted_input_history(
                        &prompt_input.text,
                        InputHistoryKind::SteeredInput,
                        &trace_context,
                        prepared.stored_attachments.as_deref(),
                    );
                }
                Ok(SendInputResult::Steer(steer))
            }
        }
    }

    fn steer_input(&self, input: &str, options: &SteerTurnOptions, spread: bool) -> TurnSteerInput {
        let trace_context = self.trace_or_default(options.trace_context.as_ref());
        let pending_input_id = options
            .intent
            .as_ref()
            .map(|intent| intent.queue_item_id.clone())
            .filter(|id| !spread || !id.is_empty());
        TurnSteerInput {
            model_selection_scope: None,
            highspeed_fallback_selection: None,
            input: input.to_string(),
            input_id: options.input_id.clone(),
            query_id: options.query_id.clone(),
            expected_turn_id: if spread {
                None
            } else {
                options.expected_turn_id.clone()
            },
            command_kind: options.command_kind,
            source: None,
            input_presentation: Some(RuntimeInputPresentation::UserSteer),
            delivery: options.delivery,
            intent: options.intent.clone(),
            attachments: options
                .attachments
                .as_deref()
                .map(to_pending_turn_attachments),
            pending_input_id,
            trace_context: Some(trace_context),
            tool_disallowlist: options.tool_disallowlist.clone(),
        }
    }

    /// `enqueueDeferredInput(input, options?)`.
    pub fn enqueue_deferred_input(
        &self,
        input: &str,
        options: Option<SteerTurnOptions>,
    ) -> Result<TurnSteerResult, RuntimeError> {
        let options = self.prepare_input(options.unwrap_or_default())?;
        let result = self
            .deps
            .runtime
            .enqueue_deferred_input(SteerInputArg::Input(Box::new(
                self.steer_input(input, &options, true),
            )))?;
        if matches!(result, TurnSteerResult::Queued { .. }) {
            self.record_accepted_input_history(
                input,
                InputHistoryKind::SteeredInput,
                &self.trace_or_default(options.trace_context.as_ref()),
                None,
            );
        }
        Ok(result)
    }

    /// `steerTurn(input, options?)`.
    pub fn steer_turn(
        &self,
        input: &str,
        options: Option<SteerTurnOptions>,
    ) -> Result<TurnSteerResult, RuntimeError> {
        let options = self.prepare_input(options.unwrap_or_default())?;
        let unsubscribe = self.subscribe(options.on_event.as_ref());
        let result = self
            .deps
            .runtime
            .steer_turn(SteerInputArg::Input(Box::new(
                self.steer_input(input, &options, false),
            )))
            .inspect(|result| {
                if matches!(result, TurnSteerResult::Queued { .. }) {
                    self.record_accepted_input_history(
                        input,
                        InputHistoryKind::SteeredInput,
                        &self.trace_or_default(options.trace_context.as_ref()),
                        None,
                    );
                }
            });
        if let Some(unsubscribe) = unsubscribe {
            unsubscribe();
        }
        result
    }

    /// `removeQueueItem(pendingInputId, options?)`: the v4 single-item queue removal bridged
    /// to the runtime's single pending-input removal.
    pub fn remove_queue_item(
        &self,
        pending_input_id: &str,
        options: Option<RemoveQueueItemOptions>,
    ) -> Result<bool, RuntimeError> {
        let options = options.unwrap_or_default();
        self.deps
            .runtime
            .remove_pending_input_by_id(RemovePendingInputByIdOptions {
                pending_input_id: pending_input_id.to_string(),
                reason: options
                    .reason
                    .unwrap_or(PendingInputRemovalReason::UserRemoved),
                reservation_id: options.reservation_id,
                trace_context: self.trace_or_default(options.trace_context.as_ref()),
            })
    }

    fn reservation_options(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> PendingInputReservationOptions {
        PendingInputReservationOptions {
            pending_input_id: pending_input_id.to_string(),
            reservation_id: reservation_id.to_string(),
            trace_context: self.trace_or_default(trace_context),
        }
    }

    /// `reserveQueueItem(pendingInputId, reservationId, options?)`.
    pub fn reserve_queue_item(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError> {
        self.deps
            .runtime
            .reserve_pending_input_by_id(self.reservation_options(
                pending_input_id,
                reservation_id,
                trace_context,
            ))
    }

    /// `markQueueItemPromoting(pendingInputId, reservationId, options?)`.
    pub fn mark_queue_item_promoting(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError> {
        self.deps
            .runtime
            .mark_pending_input_promoting(self.reservation_options(
                pending_input_id,
                reservation_id,
                trace_context,
            ))
    }

    /// `releaseQueueItemReservation(pendingInputId, reservationId, options?)`.
    pub fn release_queue_item_reservation(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError> {
        self.deps
            .runtime
            .release_pending_input_reservation(self.reservation_options(
                pending_input_id,
                reservation_id,
                trace_context,
            ))
    }

    /// `editQueueItem(pendingInputId, newText, options?)`: the v4 single-item edit replaces
    /// the queued text (the reducer updates the same id in place, keeping its position).
    pub fn edit_queue_item(
        &self,
        pending_input_id: &str,
        new_text: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError> {
        self.deps
            .runtime
            .edit_pending_input_by_id(EditPendingInputByIdOptions {
                pending_input_id: pending_input_id.to_string(),
                new_text: new_text.to_string(),
                trace_context: self.trace_or_default(trace_context),
            })
    }

    /// `reorderQueueItem(pendingInputId, beforePendingInputId, options?)`: moves the item
    /// before the anchor (`None` = the end of the queue).
    pub fn reorder_queue_item(
        &self,
        pending_input_id: &str,
        before_pending_input_id: Option<&str>,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError> {
        self.deps
            .runtime
            .reorder_pending_input(ReorderPendingInputOptions {
                pending_input_id: pending_input_id.to_string(),
                before_pending_input_id: before_pending_input_id.map(str::to_string),
                trace_context: self.trace_or_default(trace_context),
            })
    }

    /// `clearQueueItems(options?)`: v4 clearQueueAndSend clears the active turn's items and
    /// the held projection remains.
    pub fn clear_queue_items(
        &self,
        trace_context: Option<&TraceContext>,
    ) -> Result<usize, RuntimeError> {
        self.deps
            .runtime
            .clear_all_pending_inputs(&self.trace_or_default(trace_context))
    }

    /// `setQueueAutoDrain(autoDrain, options?)`: flips the session-level autoDrain grant.
    pub fn set_queue_auto_drain(
        &self,
        auto_drain: bool,
        trace_context: Option<&TraceContext>,
    ) -> Result<(), RuntimeError> {
        self.deps
            .runtime
            .set_queue_auto_drain(SetQueueAutoDrainOptions {
                auto_drain,
                trace_context: self.trace_or_default(trace_context),
            })
    }

    /// `completeExternalQueueDrain()`.
    pub fn complete_external_queue_drain(&self) {
        self.deps.runtime.complete_external_queue_drain();
    }

    /// `setFollowupMode(mode, options?)`: flips the followup routing mode (queue or guide).
    pub fn set_followup_mode(
        &self,
        mode: FollowupMode,
        trace_context: Option<&TraceContext>,
    ) -> Result<(), RuntimeError> {
        self.deps.runtime.set_followup_mode(SetFollowupModeOptions {
            mode,
            trace_context: self.trace_or_default(trace_context),
        })
    }

    /// `submitPrompt(prompt, options?)`.
    pub fn submit_prompt(
        &self,
        prompt: &PromptInput,
        options: Option<SubmitPromptOptions>,
    ) -> Result<TurnResult, RuntimeError> {
        let prompt_input = normalize_prompt_input(prompt);
        let options = options.unwrap_or_default();
        let unsubscribe = self.subscribe(options.on_event.as_ref());
        let result = self
            .prepare_prompt_boundary(&boundary_options(
                options.abort_signal.as_ref(),
                options.trace_context.as_ref(),
            ))
            .and_then(|()| self.prepare_input(options))
            .and_then(|options| self.run_prompt_turn(&prompt_input, &options));
        if let Some(unsubscribe) = unsubscribe {
            unsubscribe();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};
    use zc_contracts::logging::logger::LogContext;

    use super::*;
    use crate::app::types::UserPromptInput;

    /// Printed by lanes/t17/input_facade_probe.ts (the original, 2026-12-21). The `send-busy`
    /// line of the original also carries `"onEvent":"fn"` inside the admission options: the
    /// TypeScript spreads every option into them, the Rust options have no callback field.
    const PINNED: [(&str, &str); 4] = [
        (
            "submit",
            r#"[["prepareUserExecutionBoundary"],["executeTurn","hello",null,{"continueActiveTargetAfterTurn":true,"inputId":"in_1","traceContext":"trace_call"}]]"#,
        ),
        (
            "send-busy",
            r#"[["subscribeEvents"],["prepareUserExecutionBoundary"],["admitPrompt","second",null,{"inputId":"in_2","delivery":"auto","traceContext":"trace_default"}],["unsubscribe"]]"#,
        ),
        (
            "steer",
            r#"[["steerTurn",{"inputPresentation":"user_steer","inputId":"in_3","expectedTurnId":"turn_1","delivery":"guide","input":"guide me","traceContext":"trace_default"}]]"#,
        ),
        (
            "cancel",
            r#"[["prepareUserExecutionBoundary"],["executeTurn","stop",null,{"abortSignal":{"aborted":true},"continueActiveTargetAfterTurn":true,"inputId":"in_4","traceContext":"trace_default"}]]"#,
        ),
    ];

    type Calls = Arc<Mutex<Vec<Value>>>;

    struct Recording {
        calls: Calls,
    }

    impl Recording {
        fn push(&self, call: Value) {
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(call);
        }
    }

    fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
        if let Some(value) = value {
            map.insert(key.to_string(), value);
        }
    }

    /// The execute options in the key order of the original's object literal.
    fn execute_json(options: &ExecuteTurnOptions) -> Value {
        let mut map = Map::new();
        put(
            &mut map,
            "abortSignal",
            options
                .abort_signal
                .as_ref()
                .map(|signal| json!({"aborted": signal.is_cancelled()})),
        );
        put(
            &mut map,
            "continueActiveTargetAfterTurn",
            options.continue_active_target_after_turn.map(Value::Bool),
        );
        put(
            &mut map,
            "displayInput",
            options.display_input.clone().map(Value::String),
        );
        put(
            &mut map,
            "inputId",
            options.input_id.clone().map(Value::String),
        );
        put(
            &mut map,
            "traceContext",
            options
                .trace_context
                .as_ref()
                .map(|trace| Value::String(trace.trace_id.clone())),
        );
        Value::Object(map)
    }

    impl InputFacadeRuntime for Recording {
        fn get_project_id(&self) -> ProjectId {
            "proj_p".to_string()
        }
        fn subscribe_events(&self, _sink: Arc<dyn SessionEventSink>) -> Unsubscribe {
            self.push(json!(["subscribeEvents"]));
            let calls = self.calls.clone();
            Box::new(move || {
                calls
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(json!(["unsubscribe"]));
            })
        }
        fn execute_turn(
            &self,
            input: &str,
            attachments: Option<Vec<TurnAttachment>>,
            options: Option<ExecuteTurnOptions>,
        ) -> Result<TurnResult, RuntimeError> {
            let options = options.unwrap_or_default();
            self.push(json!([
                "executeTurn",
                input,
                attachments.map(|list| list.len()),
                execute_json(&options)
            ]));
            Err(RuntimeError::new("recorded"))
        }
        fn admit_prompt(
            &self,
            input: &str,
            attachments: Option<Vec<TurnAttachment>>,
            options: Option<PromptAdmissionOptions>,
        ) -> Result<PromptAdmissionReceipt, RuntimeError> {
            let options = options.unwrap_or_default();
            let mut map = Map::new();
            put(
                &mut map,
                "inputId",
                options.input_id.clone().map(Value::String),
            );
            put(
                &mut map,
                "delivery",
                options.delivery.map(|delivery| {
                    json!(match delivery {
                        PromptAdmissionDelivery::Auto => "auto",
                        PromptAdmissionDelivery::StartTurn => "start_turn",
                        PromptAdmissionDelivery::SteerActiveTurn => "steer_active_turn",
                    })
                }),
            );
            put(
                &mut map,
                "traceContext",
                options
                    .trace_context
                    .as_ref()
                    .map(|trace| Value::String(trace.trace_id.clone())),
            );
            self.push(json!([
                "admitPrompt",
                input,
                attachments.map(|list| list.len()),
                Value::Object(map)
            ]));
            Ok(PromptAdmissionReceipt::Steer(TurnSteerResult::Queued {
                pending_input_id: "pi_1".to_string(),
                queue_length: 1,
                turn_id: "turn_1".to_string(),
            }))
        }
        fn enqueue_deferred_input(
            &self,
            _input: SteerInputArg,
        ) -> Result<TurnSteerResult, RuntimeError> {
            Err(RuntimeError::new("unused"))
        }
        fn steer_turn(&self, input: SteerInputArg) -> Result<TurnSteerResult, RuntimeError> {
            let SteerInputArg::Input(input) = input else {
                return Err(RuntimeError::new("the facade sends a steer object"));
            };
            let mut map = Map::new();
            let text = |value: Option<String>| value.map(Value::String);
            put(
                &mut map,
                "inputPresentation",
                input
                    .input_presentation
                    .map(|_| Value::String("user_steer".to_string())),
            );
            put(&mut map, "inputId", text(input.input_id.clone()));
            put(
                &mut map,
                "expectedTurnId",
                text(input.expected_turn_id.clone()),
            );
            put(
                &mut map,
                "delivery",
                input
                    .delivery
                    .and_then(|delivery| serde_json::to_value(delivery).ok()),
            );
            put(
                &mut map,
                "pendingInputId",
                text(input.pending_input_id.clone()),
            );
            map.insert("input".to_string(), Value::String(input.input.clone()));
            put(
                &mut map,
                "traceContext",
                input
                    .trace_context
                    .as_ref()
                    .map(|trace| Value::String(trace.trace_id.clone())),
            );
            self.push(json!(["steerTurn", Value::Object(map)]));
            Ok(TurnSteerResult::Queued {
                pending_input_id: "pi_2".to_string(),
                queue_length: 2,
                turn_id: "turn_1".to_string(),
            })
        }
        fn continue_active_target_loop(
            &self,
            _options: ContinueActiveTargetLoopOptions,
        ) -> Result<Option<TurnResult>, RuntimeError> {
            Ok(None)
        }
        fn remove_pending_input_by_id(
            &self,
            _options: RemovePendingInputByIdOptions,
        ) -> Result<bool, RuntimeError> {
            Ok(false)
        }
        fn reserve_pending_input_by_id(
            &self,
            _options: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            Ok(false)
        }
        fn mark_pending_input_promoting(
            &self,
            _options: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            Ok(false)
        }
        fn release_pending_input_reservation(
            &self,
            _options: PendingInputReservationOptions,
        ) -> Result<bool, RuntimeError> {
            Ok(false)
        }
        fn edit_pending_input_by_id(
            &self,
            _options: EditPendingInputByIdOptions,
        ) -> Result<bool, RuntimeError> {
            Ok(false)
        }
        fn reorder_pending_input(
            &self,
            _options: ReorderPendingInputOptions,
        ) -> Result<bool, RuntimeError> {
            Ok(false)
        }
        fn clear_all_pending_inputs(
            &self,
            _trace_context: &TraceContext,
        ) -> Result<usize, RuntimeError> {
            Ok(0)
        }
        fn set_queue_auto_drain(
            &self,
            _options: SetQueueAutoDrainOptions,
        ) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn complete_external_queue_drain(&self) {}
        fn set_followup_mode(&self, _options: SetFollowupModeOptions) -> Result<(), RuntimeError> {
            Ok(())
        }
    }

    struct Quiet;

    impl Logger for Quiet {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, _message: &str, _context: Option<&LogContext>) {}
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Quiet)
        }
    }

    fn trace(trace_id: &str) -> TraceContext {
        serde_json::from_value(json!({"traceId": trace_id})).expect("a trace context")
    }

    fn take(calls: &Calls) -> String {
        let taken: Vec<Value> = calls
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .drain(..)
            .collect();
        zc_json::stringify::to_string(&Value::Array(taken))
    }

    #[test]
    fn runtime_calls_equal_the_original() {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let boundary_calls = calls.clone();
        let facade = create_input_facade(CreateInputFacadeDeps {
            cli_default_selection: None,
            artifact_store: None,
            custom_command_prompt_resolver: None,
            input_history_store: None,
            logger: Arc::new(Quiet),
            prepare_user_execution_boundary: Arc::new(move |_options| {
                boundary_calls
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(json!(["prepareUserExecutionBoundary"]));
                Ok(())
            }),
            runtime: Arc::new(Recording {
                calls: calls.clone(),
            }),
            session_id: "ses_s".to_string(),
            trace_context: trace("trace_default"),
        });
        let mut seen = Vec::new();

        let submitted = facade.submit_prompt(
            &PromptInput::Text("hello".into()),
            Some(SubmitPromptOptions {
                input_id: Some("in_1".into()),
                trace_context: Some(trace("trace_call")),
                ..Default::default()
            }),
        );
        assert!(submitted.is_err(), "the fake runtime refuses every turn");
        seen.push(("submit", take(&calls)));

        let on_event: SessionEventCallback = Arc::new(|_event: &SessionEvent| {});
        let sent = facade.send_input(
            &PromptInput::Text("second".into()),
            Some(SendInputOptions {
                base: SubmitPromptOptions {
                    input_id: Some("in_2".into()),
                    on_event: Some(on_event),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        assert!(matches!(
            sent,
            Ok(SendInputResult::Steer(TurnSteerResult::Queued { .. }))
        ));
        seen.push(("send-busy", take(&calls)));

        let steered = facade.steer_turn(
            "guide me",
            Some(SteerTurnOptions {
                input_id: Some("in_3".into()),
                delivery: Some(
                    zc_contracts::interfaces::session_port::TurnSteerDeliveryMode::Guide,
                ),
                expected_turn_id: Some("turn_1".into()),
                ..Default::default()
            }),
        );
        assert!(matches!(steered, Ok(TurnSteerResult::Queued { .. })));
        seen.push(("steer", take(&calls)));

        let cancel = CancelToken::new();
        cancel.cancel(zc_rt::CancelReason::User);
        let cancelled = facade.submit_prompt(
            &PromptInput::User(UserPromptInput {
                text: "stop".into(),
                attachments: None,
            }),
            Some(SubmitPromptOptions {
                input_id: Some("in_4".into()),
                abort_signal: Some(cancel),
                ..Default::default()
            }),
        );
        assert!(cancelled.is_err());
        seen.push(("cancel", take(&calls)));

        for ((name, expected), (seen_name, got)) in PINNED.iter().zip(seen.iter()) {
            assert_eq!(name, seen_name);
            assert_eq!(got, expected, "{name}");
        }
    }
}
