//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn.ts` (1155 lines):
//! `executeTurn` (the prompt command's admission into the runtime FIFO) and
//! `executeTurnCommand` (one regular turn, from model creation through the regular loop to
//! its terminal event), plus the two reminder injections.
//!
//! Differences from the TypeScript (promise rule, `lanes/t5/STATUS.md` section 2):
//! - `execute` (a `runWithContextAsync` closure with `.then(onOk, onErr)`) is the private
//!   function `execute_turn_body` over a `TurnCommandFrame` that holds the closure's captured
//!   `let` variables; the `.then` handlers and the `turnTelemetry.run(execute).finally(...)`
//!   cleanup run after it in `execute_turn_command`, in the original's order.
//! - `void acceptSubmissionModelSelection(...).catch(warn)` inside `onCommandAccepted` runs on
//!   a named `zc_rt::registry` thread holding a `Weak` of the runtime.
//! - `setInterval(heartbeat, 15 s)` with `unref()` is a `zc_rt::registry` thread waiting on a
//!   `CancelToken` with a 15 s timeout; `clearInterval` cancels the token (the thread never
//!   keeps the process alive: it holds only a `Weak`).
//! - `turnPhase`, `turnFailureHandled`, `finishPreparation` (closure-captured mutable `let`s)
//!   are fields of the frame; `startTurnPhase` / `completeTurnPhase` are its methods.
//! - An `unknown` thrown value is a `RuntimeError`; `throw new Error(text)` is
//!   `RuntimeError::new(text)`.
//! - Not ported (project decisions): `prepareOffPeakTurn` / `offPeakTurn.release`, the
//!   `agentTelemetry` turn wrapper, `runWithContextAsync` (the body runs directly).
//! - `parseCompactCommand`'s `null` / `undefined` distinction is kept as `Maybe<String>`.
//! - One statement gate remains (the plugin reference reminder in `execute_turn_main`).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use zc_contracts::errors::index::{CoreError, CoreErrorType};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::session_store_port::MessageVisibility;
use zc_contracts::time::local_date::format_local_iso_date;
use zc_contracts::tools::target::GoalStatus;
use zc_contracts::tracing::local_turn_preparation::{
    LocalTurnPreparationEnd, LocalTurnPreparationTrace, PreparationStage,
    begin_local_turn_preparation,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::{MessageId, ModelSelection, QueryId, SessionGoal, TurnId};
use zc_rt::CancelToken;
use zc_rt::clock::{Clock, SystemClock};

use zc_contracts::Model;
use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::interfaces::session_port::SharedContextRefKind;
use zc_contracts::model::invocation_context::ModelRequestDependencies;

use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, SyntheticUserMessageSource,
};
use zc_contracts::model::index::ModelMessageContent;

use crate::agent::message_history::{
    RuntimeMessageEntry, RuntimeMessageSource, RuntimeOwnMessageSource,
};
use zc_contracts::interfaces::subagent_port::SubagentBackgroundPolicy;

use crate::agent::turn_machine::TurnMachine;
use crate::agent::turn_state::TurnResultType;
use crate::context::types::OutputStylePromptConfig;
use crate::runtime::methods::turn_loop_state::TurnModelSelectionScope;
use crate::runtime::types::{
    ModelExecutionMemoryExtraction, ModelExecutionSelectionScope, ModelExecutionSubagentBackground,
};
use serde_json::Map;
use zc_contracts::hooks::index::HookEventName;
use zc_contracts::interfaces::subagent_port::SubagentModelOverride;

use crate::agent::runtime_input_presentation::runtime_input_metadata;
use crate::agent::turn_state::TurnAttachment;
use crate::hooks::types::HookRunResult;
use crate::memory::project_memory_retrieval_branch::ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH;
use crate::runtime::deps::{
    TurnMachineImpl, create_model_usage_summary_from_events, trace_log_context,
};
use crate::runtime::helpers::conversation::BrowserAmbientContext as ConversationBrowserAmbientContext;
use crate::runtime::helpers::conversation::BuildRuntimeUserEntriesFromTurnOptions as BuildRuntimeUserEntriesOptions;
use crate::runtime::helpers::conversation_quotes::with_conversation_quotes;
use crate::runtime::helpers::index::{
    ResolveAttachmentOptions, append_turn_outcome_event, build_runtime_user_entries_from_turn,
    build_user_content_from_turn, create_turn_failure_error, is_turn_cancellation_error,
    log_resolved_turn_attachments, resolve_turn_attachments,
    runtime_metadata_for_synthetic_user_message_source, throw_if_turn_aborted,
};
use crate::runtime::helpers::project_memory_extraction::{
    ScheduleProjectMemoryExtractionInput, schedule_project_memory_extraction,
};
use crate::runtime::helpers::project_memory_recall::{
    StartProjectMemoryRecallPrefetchInput, start_project_memory_recall_prefetch,
};
use crate::runtime::helpers::turn_errors::AppendTurnOutcomeEventParams as AppendTurnOutcomeEventInput;
use crate::runtime::internal::PrepareAgentDefinitionsInput;
use crate::runtime::internal_methods::{
    FallbackPendingGuidesToQueueOptions, GuideFallbackReasonCode,
};
use crate::runtime::internal_turn_methods::PersistSyntheticUserNoticeForSessionOptions as PersistSyntheticUserNoticeInput;
use crate::runtime::internal_turn_methods::PersistUserPromptOptions;
use crate::runtime::methods::browser_turn_screenshot::append_browser_turn_screenshot;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::goal_state_reminder::{
    close_goal_state_change_reminder_deferral, open_goal_state_change_reminder_deferral,
};
use crate::runtime::methods::hooks::{
    inject_hook_additional_context_into_message_history, run_user_prompt_submit_hooks,
};
use crate::runtime::methods::message_persistence::rebuild_projection;
use crate::runtime::methods::message_persistence::{
    persist_synthetic_user_notice_for_session, persist_user_prompt,
};
use crate::runtime::methods::residency::track_residency_blocking_work;
use crate::runtime::methods::session_title::{
    MaybeStartSessionTitleGenerationOptions, maybe_start_deferred_session_title_generation,
    maybe_start_session_title_generation,
};
use crate::runtime::methods::stable_fork_boundary::{
    PersistStableForkCompletionBoundaryInput, persist_stable_fork_completion_boundary,
};
use crate::runtime::methods::steering::fallback_pending_guides_to_queue;
use crate::runtime::methods::target::{
    AccountTargetTurnCompletionInput, account_target_turn_completion,
};
use crate::runtime::methods::target::{
    FinishTargetTurnAccountingInput, HeartbeatTargetTurnAccountingInput,
    finish_target_turn_accounting, heartbeat_target_turn_accounting,
    pause_active_target_for_cancellation,
};
use crate::runtime::methods::timeline_persistence::persist_pending_model_change_timeline;
use crate::runtime::methods::turn_loop::run_regular_turn_loop;
use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
use crate::runtime::methods::turn_loop_state::TurnRequestState;
use crate::runtime::methods::turn_output_token_continuation::on_runtime::finish_output_token_recovery;
use crate::runtime::methods::usage_observability::{
    RecordTurnUsageFactInput, TurnUsageFactStatus, record_turn_usage_fact,
};
use crate::runtime::types::TurnResult;
use crate::runtime::types::{ActiveTurnSteeringState, ParsedRewindCommand, RuntimeError};
use zc_libs::tz::Tz;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::runtime_reminders::build_date_change_reminder_body;
use crate::runtime::types::ExecuteTurnOptions;
use crate::session_context::references::build_referenced_session_context_reminder_body;
use crate::system_reminder::source::SystemReminderSource;

use crate::agent::message_history::MessageModelIdentity;
use crate::repl::browser_turn_state::clear_browser_turn_state;
use crate::runtime::command_queue::{
    PromptRuntimeCommand, RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority,
    create_runtime_command_id,
};
use crate::runtime::deps::{create_child_trace_context, create_query_id};
use crate::runtime::helpers::commands::{parse_compact_command, parse_rewind_command};
use crate::runtime::helpers::index::summarize_turn_attachments_for_event;
use crate::runtime::helpers::project_memory_recall::dispose_project_memory_recall_prefetch;
use crate::runtime::helpers::turn_errors::create_turn_abort_scope;
use crate::runtime::internal_hook_methods::SessionStartHookSource;
use crate::runtime::internal_methods::BeginActiveTurnOptions;
use crate::runtime::internal_turn_methods::ManualCompactTail;
use crate::runtime::methods::compact::execute_manual_compact;
use crate::runtime::methods::config::on_runtime::get_session_model_selection;
use crate::runtime::methods::context::ensure_context_initialized;
use crate::runtime::methods::context_refresh::{
    RebuildContextPrefixOptions, rebuild_context_prefix,
};
use crate::runtime::methods::events::ensure_session_persisted;
use crate::runtime::methods::hooks::run_session_start_hooks;
use crate::runtime::methods::input_intent_persistence::ensure_group_task_permission_scope;
use crate::runtime::methods::resume::read_session_target_for_context;
use crate::runtime::methods::rewind::execute_rewind_command;
use crate::runtime::methods::runtime_command_submit::{
    EnqueueCancellableRuntimeCommandInput, enqueue_cancellable_runtime_command,
};
use crate::runtime::methods::steering::begin_active_turn;
use crate::runtime::methods::steering::{
    finish_active_turn, release_turn_start, reserve_turn_start,
};
use crate::runtime::methods::target::{
    StartTargetTurnAccountingInput, start_target_turn_accounting,
};
use crate::runtime::methods::turn_execution_fallback::{
    MatchExecutionSelectionCreationFallbackInput, ResolveExecutionFallbackCandidatesInput,
    match_execution_selection_creation_fallback, resolve_execution_fallback_candidates,
};
use crate::runtime::methods::turn_model::{
    AcceptSubmissionModelExecution, accept_submission_model_selection,
    capture_highspeed_fallback_selection,
};
use crate::runtime::methods::turn_model::{
    CreateTurnModelOptions, ResolveExecutionModelRetryBudgetInput,
    apply_submission_execution_state, create_turn_model, resolve_execution_model_retry_budget,
};
use crate::runtime::types::ActiveTurnKind;
use crate::runtime::types::ActiveTurnStartReservation;
use zc_contracts::interfaces::browser_control_port::BrowserControlListInput;
use zc_contracts::interfaces::session_store_port::SessionStoreOptionalMethod;
use zc_contracts::interfaces::shared::create_message_id;
use zc_contracts::interfaces::shared::create_turn_id;
use zc_contracts::logging::logger::LogContext;
use zc_contracts::tracing::tracer::CreateChildTraceContextOptions;

/// `injectDateChangeReminderIntoMessageHistory()`. `formatLocalIsoDate(this.now())` reads the
/// process time zone, here `zc_libs::tz::Tz::local()`.
pub fn inject_date_change_reminder_into_message_history(runtime: &AgentRuntime) {
    let mut internal = runtime.lock();
    let now = (internal.now)();
    let current_date = format_local_iso_date(now, &|utc_ms| {
        i64::from(Tz::local().offset_at(utc_ms)) * 1000
    });
    let previous_date = internal
        .last_emitted_local_date
        .replace(current_date.clone());

    let Some(previous_date) = previous_date.filter(|previous| previous != &current_date) else {
        return;
    };

    internal.message_history.add_attachment(
        SystemReminderSource::DateChange,
        build_date_change_reminder_body(&previous_date, &current_date),
    );
}

/// `injectReferencedSessionContextReminderIntoMessageHistory(input, options?)`.
pub fn inject_referenced_session_context_reminder_into_message_history(
    runtime: &AgentRuntime,
    input: &str,
    options: Option<&ExecuteTurnOptions>,
) {
    if options.and_then(|options| options.input_visibility.as_ref())
        == Some(&MessageVisibility::ModelOnly)
    {
        return;
    }
    let Some(reminder_body) = build_referenced_session_context_reminder_body(input) else {
        return;
    };
    runtime.lock().message_history.add_attachment(
        SystemReminderSource::ReferencedSessionContext,
        reminder_body,
    );
}

const TARGET_RUN_HEARTBEAT_MS: u64 = 15_000;
const MODEL_CREATION_FAILED_MESSAGE: &str = "Model creation failed";
const MODEL_CREATION_TURN_PHASE: &str = "model_creation";
const TURN_EXECUTION_FAILED_MESSAGE: &str = "Turn execution failed";

/// `preparationStages[phase]`. The original's filter on `"attempt"`, `"retry_wait"` and
/// `"user_confirmation"` names stages this table never yields; `PreparationStage` has no such
/// variants, so the filter has nothing to remove here.
fn preparation_stage(phase: &str) -> Option<PreparationStage> {
    match phase {
        "context_initialization" => Some(PreparationStage::Context),
        "session_start_hooks" | "user_prompt_hooks" => Some(PreparationStage::Hooks),
        "session_persistence" | "turn_started_event" | "target_accounting" => {
            Some(PreparationStage::Persistence)
        }
        _ => None,
    }
}

/// `beginLocalTurnPreparation(turnTraceContext, stage)` over the turn's trace ids.
fn begin_preparation(trace: &TraceContext, stage: PreparationStage) -> LocalTurnPreparationEnd {
    begin_local_turn_preparation(
        &LocalTurnPreparationTrace {
            query_id: trace.query_id.clone(),
            session_id: trace.session_id.clone(),
            turn_id: trace.turn_id.clone(),
        },
        stage,
        Arc::new(SystemClock::new()),
    )
}

fn log_info(runtime: &AgentRuntime, message: &str, trace_context: &TraceContext, fields: Value) {
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.info(message, Some(&trace_log_context(trace_context, fields)));
    }
}

fn log_warn(runtime: &AgentRuntime, message: &str, trace_context: &TraceContext, fields: Value) {
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.warn(message, Some(&trace_log_context(trace_context, fields)));
    }
}

/// An event payload as `JSON.stringify` writes the original's object literal: a key whose value
/// is `undefined` (here: `None`, a null) is left out.
fn without_absent_keys(payload: Value) -> Value {
    match payload {
        Value::Object(mut payload) => {
            payload.retain(|_, value| !value.is_null());
            Value::Object(payload)
        }
        other => other,
    }
}

/// The facts of a `turn_started` payload that do not come from the turn's options.
struct TurnStartedFacts {
    execution_started_at: Value,
    turn_number: Value,
    input: Value,
    message_id: Value,
    foreground_execution_id: Value,
    query_id: Value,
    attachments: Value,
}

/// The `turn_started` payload, keys in the original's order (every key recorded in
/// lanes/t23/turn_payload_probe.out).
fn turn_started_payload(facts: TurnStartedFacts, options: Option<&ExecuteTurnOptions>) -> Value {
    let automation_id = options.and_then(|options| options.automation_id.as_ref());
    let off_peak = options
        .filter(|options| options.automation_id.is_none() && options.off_peak_task_id.is_some());
    without_absent_keys(json!({
        "executionStartedAt": facts.execution_started_at,
        "turnNumber": facts.turn_number,
        "input": facts.input,
        "messageId": facts.message_id,
        "inputId": options.and_then(|options| options.input_id.as_ref()),
        "automationId": automation_id,
        "offPeakTaskId": off_peak.and_then(|options| options.off_peak_task_id.as_ref()),
        "offPeakRunType": off_peak.and_then(|options| options.off_peak_run_type),
        "foregroundExecutionId": facts.foreground_execution_id,
        "queryId": facts.query_id,
        "inputSource": options.and_then(|options| options.input_source),
        "inputVisibility": options.and_then(|options| options.input_visibility),
        "originMeta": options.and_then(|options| options.origin_meta.as_ref()),
        "epilogueStart": options.and_then(|options| options.epilogue_start),
        "backgroundSource": options.and_then(|options| options.background_source),
        "targetId": options.and_then(|options| options.target_id.as_ref()),
        "intent": options.and_then(|options| options.intent.as_ref()),
        "attachments": facts.attachments,
    }))
}

/// `Date.now()`.
fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

/// `executeTurn(input, attachments?, options?)`.
pub fn execute_turn(
    runtime: &AgentRuntime,
    input: &str,
    attachments: Option<Vec<TurnAttachment>>,
    options: Option<ExecuteTurnOptions>,
) -> Result<TurnResult, RuntimeError> {
    let mut options = options;
    if let Some(current) = options.as_mut()
        && current.model_execution.is_some()
    {
        current.model_execution =
            capture_highspeed_fallback_selection(runtime, current.model_execution.take());
    }
    let root_trace_context = runtime.lock().root_trace_context.clone();
    let trace_context = options
        .as_ref()
        .and_then(|options| options.trace_context.clone())
        .unwrap_or(root_trace_context);
    let accepted_options = options.clone();
    let accepted_trace_context = trace_context.clone();
    let weak = runtime.weak();
    let input = input.to_owned();
    let abort_signal = options
        .as_ref()
        .and_then(|options| options.abort_signal.clone());
    enqueue_cancellable_runtime_command::<TurnResult>(
        runtime,
        EnqueueCancellableRuntimeCommandInput {
            abort_signal,
            on_command_accepted: Some(Box::new(move || {
                // The original executeTurn shares the admission semantics of the protocol;
                // once the loop starts it never writes an old selection back.
                drop(zc_rt::registry::spawn(
                    "turn.accept_submission_model_selection",
                    move || {
                        let Some(runtime) = weak.upgrade() else {
                            return;
                        };
                        let accept = accepted_options
                            .as_ref()
                            .and_then(|options| options.model_execution.as_ref())
                            .map(|execution| AcceptSubmissionModelExecution {
                                selection_scope: execution.selection_scope,
                                selection_fallback: execution.selection_fallback.clone(),
                                highspeed_fallback_selection: execution
                                    .highspeed_fallback_selection
                                    .clone(),
                            });
                        if let Err(error) = accept_submission_model_selection(
                            &runtime,
                            accepted_options
                                .as_ref()
                                .and_then(|options| options.intent.as_ref()),
                            &accepted_trace_context,
                            accept.as_ref(),
                        ) {
                            let logger = runtime.lock().logger.clone();
                            if let Some(logger) = logger {
                                logger.warn(
                                    "Accepted model selection projection failed",
                                    Some(&LogContext {
                                        extra: Map::from_iter([(
                                            "error".to_owned(),
                                            json!(error.to_string()),
                                        )]),
                                        ..LogContext::default()
                                    }),
                                );
                            }
                        }
                    },
                ));
                Ok(())
            })),
            on_command_cancelled: None,
            create_command: Box::new(move |resolver| {
                RuntimeCommand::Prompt(Box::new(PromptRuntimeCommand {
                    base: RuntimeCommandBase {
                        off_peak_execution_id: None,
                        created_at: SystemClock::new().wall_ms(),
                        id: create_runtime_command_id(),
                        priority: RuntimeCommandPriority::Next,
                        trace_context,
                    },
                    attachments,
                    input,
                    options,
                    start_reservation: None,
                    reject: resolver.clone(),
                    resolve: resolver,
                }))
            }),
        },
    )
    // `return promise`: the abort is the submit's business (a queued command rejects with
    // the turn-cancelled error there, a running one through the turn's own failure path), so
    // the caller waits on the settled result and never on the abort signal itself.
    .wait(&CancelToken::new())
    .map_err(RuntimeError::from)?
}

/// The `creationFallback` of the original.
#[derive(Debug, Clone)]
struct CreationFallback {
    reason: zc_contracts::interfaces::session_port::HighspeedFallbackReason,
    from_model_selection: ModelSelection,
    to_model_selection: ModelSelection,
}

/// The closure-captured mutable state of `executeTurnCommand`.
struct TurnCommandFrame {
    turn_trace_context: TraceContext,
    turn_phase: String,
    turn_failure_handled: bool,
    /// Set where the main chain rethrows the creation failure itself (its object identity).
    creation_failure_rethrown: bool,
    /// `finishPreparation`; `None` is the original's `() => {}`.
    finish_preparation: Option<LocalTurnPreparationEnd>,
    active_turn: Option<ActiveTurnSteeringState>,
    started_target: Option<SessionGoal>,
    target_run_heartbeat: Option<CancelToken>,
    user_message_id: Option<MessageId>,
    loop_state: Option<RegularTurnLoopState>,
    should_retry_title_generation_after_turn: bool,
    events: Vec<SessionEvent>,
    turn_machine: TurnMachineImpl,
}

impl TurnCommandFrame {
    /// `startTurnPhase(phase)`.
    fn start_turn_phase(&mut self, runtime: &AgentRuntime, phase: &str) -> i64 {
        let stage = preparation_stage(phase);
        self.finish_preparation =
            stage.map(|stage| begin_preparation(&self.turn_trace_context, stage));
        self.turn_phase = phase.to_owned();
        let started_at = SystemClock::new().wall_ms();
        log_info(
            runtime,
            "Turn phase started",
            &self.turn_trace_context,
            json!({
                "event": "turn.phase.started",
                "module": "core.runtime",
                "phase": phase,
                "status": "started",
            }),
        );
        started_at
    }

    /// `completeTurnPhase(phase, startedAt)`.
    fn complete_turn_phase(&mut self, runtime: &AgentRuntime, phase: &str, started_at: i64) {
        if let Some(finish_preparation) = self.finish_preparation.as_mut() {
            finish_preparation.end(None);
        }
        log_info(
            runtime,
            "Turn phase completed",
            &self.turn_trace_context,
            json!({
                "durationMs": SystemClock::new().wall_ms() - started_at,
                "event": "turn.phase.completed",
                "module": "core.runtime",
                "phase": phase,
                "status": "completed",
            }),
        );
    }
}

/// Everything `executeTurnCommand` freezes before its first await.
struct AdmittedTurn {
    options: Option<ExecuteTurnOptions>,
    admitted_model_selection: Option<ModelSelection>,
    highspeed_fallback_selection: Option<ModelSelection>,
    admitted_output_style: Option<OutputStylePromptConfig>,
    /// `Null`: no `/compact` command; `Absent`: `/compact` without instructions.
    compact_instructions: zc_json::Maybe<String>,
    rewind_command: Option<ParsedRewindCommand>,
    turn_id: TurnId,
    query_id: QueryId,
    display_input: String,
    trace_id: String,
    turn_started_at_ms: i64,
    target_run_input_id: String,
    turn_abort_signal: CancelToken,
}

/// `executeTurnCommand(input, attachments?, options?, startReservation?)`.
pub fn execute_turn_command(
    runtime: &AgentRuntime,
    input: &str,
    attachments: Option<Vec<TurnAttachment>>,
    options: Option<ExecuteTurnOptions>,
    start_reservation: Option<ActiveTurnStartReservation>,
) -> Result<TurnResult, RuntimeError> {
    // An ordinary turn used to read the Session Selection / output style only after the
    // async initialization finished; a model switch during it crossed the admission
    // boundary and affected a turn already started. Freeze this turn's facts here, before
    // any await; later changes apply only to the next turn.
    // `prepareOffPeakTurn(options)`: off-peak is not ported (project decision); the options
    // pass through unchanged.
    let session_selection = get_session_model_selection(runtime);
    let admitted_model_selection = options
        .as_ref()
        .and_then(|options| options.intent.as_ref())
        .and_then(|intent| intent.model_selection.clone())
        .or_else(|| match options.as_ref() {
            Some(options) if options.execution_selection.is_some() => {
                options.execution_selection.clone()
            }
            _ => session_selection.clone(),
        });
    // During a speed-up turn a new input may update the Session continuation selection;
    // an expired card must fall back to the plain model of this turn's start.
    let highspeed_fallback_selection = options
        .as_ref()
        .and_then(|options| options.model_execution.as_ref())
        .filter(|execution| execution.selection_fallback.is_some())
        .and_then(
            |execution| match execution.highspeed_fallback_selection.as_ref() {
                Some(selection) => Some(selection.clone()),
                None => session_selection.clone(),
            },
        );
    let (admitted_output_style, root_trace_context, session_id, turn_number) = {
        let internal = runtime.lock();
        (
            internal.config.output_style.clone(),
            internal.root_trace_context.clone(),
            internal.session_id.clone(),
            internal.turn_number,
        )
    };
    let compact_instructions = parse_compact_command(input);
    let rewind_command = parse_rewind_command(input);
    let turn_id = start_reservation
        .as_ref()
        .map(|reservation| reservation.turn_id.clone())
        .unwrap_or_else(|| create_turn_id(None));
    let query_id: QueryId = options
        .as_ref()
        .and_then(|options| options.query_id.clone())
        .or_else(|| {
            options
                .as_ref()
                .and_then(|options| options.input_id.clone())
        })
        .unwrap_or_else(create_query_id);
    let display_input = options
        .as_ref()
        .and_then(|options| options.display_input.clone())
        .unwrap_or_else(|| input.to_owned());
    let turn_trace_context = match start_reservation.as_ref() {
        Some(reservation) => reservation.trace_context.clone(),
        None => create_child_trace_context(
            options
                .as_ref()
                .and_then(|options| options.trace_context.as_ref())
                .unwrap_or(&root_trace_context),
            CreateChildTraceContextOptions {
                query_id: Some(query_id.clone()),
                session_id: Some(session_id.clone()),
                turn_id: Some(turn_id.clone()),
                attributes: Some(Map::from_iter([(
                    "turnNumber".to_owned(),
                    json!(turn_number),
                )])),
            },
        ),
    };
    let trace_id = turn_trace_context.trace_id.clone();
    let turn_started_at_ms = now_ms();
    let target_run_input_id = options
        .as_ref()
        .and_then(|options| options.input_id.clone())
        .unwrap_or_else(|| turn_id.to_string());
    let turn_machine = TurnMachineImpl::create(
        session_id.clone(),
        turn_number,
        input.to_owned(),
        Some(trace_id.clone()),
        Some(turn_id.clone()),
    );
    runtime.lock().current_turn_file_changes = Default::default();
    if start_reservation.is_none() {
        reserve_turn_start(
            runtime,
            &turn_id,
            &turn_trace_context,
            ActiveTurnKind::Regular,
        )?;
    }

    let turn_abort_scope = create_turn_abort_scope(
        options
            .as_ref()
            .and_then(|options| options.abort_signal.as_ref()),
    );
    let turn_abort_signal = turn_abort_scope.signal.clone();
    // Root-cause candidate of a live "worked N seconds" without a terminal state: an await
    // rejection before the inner turn try/catch escaping directly. Record the phase and
    // whether the inner handler saw it, so that production logs show where it stuck.
    let mut frame = TurnCommandFrame {
        turn_trace_context: turn_trace_context.clone(),
        turn_phase: "queued".to_owned(),
        turn_failure_handled: false,
        creation_failure_rethrown: false,
        finish_preparation: None,
        active_turn: None,
        started_target: None,
        target_run_heartbeat: None,
        user_message_id: None,
        loop_state: None,
        should_retry_title_generation_after_turn: false,
        events: Vec::new(),
        turn_machine,
    };
    // `agentTelemetry.turn(...)` and its `run` / `finish*` calls: telemetry is not ported.
    let admitted = AdmittedTurn {
        options,
        admitted_model_selection,
        highspeed_fallback_selection,
        admitted_output_style,
        compact_instructions,
        rewind_command,
        turn_id: turn_id.clone(),
        query_id,
        display_input,
        trace_id,
        turn_started_at_ms,
        target_run_input_id,
        turn_abort_signal: turn_abort_signal.clone(),
    };

    // `runWithContextAsync(turnTraceContext, execute)`: the body runs directly, the trace
    // context travels in the frame.
    let outcome = execute_turn_body(
        runtime,
        input,
        attachments.as_deref(),
        &admitted,
        &mut frame,
    );
    let result = match outcome {
        Ok(result) => Ok(result),
        Err(error) => {
            if !frame.turn_failure_handled {
                log_warn(
                    runtime,
                    "Turn execution escaped lifecycle handler",
                    &turn_trace_context,
                    json!({
                        "durationMs": now_ms() - turn_started_at_ms,
                        "errorMessage": error.message(),
                        "event": "turn.lifecycle.unhandled_rejection",
                        "module": "core.runtime",
                        "phase": frame.turn_phase,
                        "status": "failed",
                    }),
                );
            }
            Err(error)
        }
    };

    // `.finally(async () => { ... })`.
    dispose_project_memory_recall_prefetch(runtime);
    if let Some(heartbeat) = frame.target_run_heartbeat.take() {
        // `clearInterval(targetRunHeartbeat)`.
        heartbeat.cancel(zc_rt::CancelReason::Superseded);
    }
    release_turn_start(runtime, &turn_id);
    clear_browser_turn_state(&session_id, &turn_id);
    finish_active_turn(runtime, frame.active_turn.as_ref());
    // `offPeakTurn.release(outcome)`: off-peak is not ported (project decision).
    turn_abort_scope.dispose();
    let browser_control_port = runtime.lock().browser_control_port.clone();
    if let Some(port) = browser_control_port
        && let Err(error) = port.turn_ended(
            &BrowserControlListInput {
                session_id: session_id.to_string(),
                turn_id: Some(turn_id.to_string()),
                trace_context: Some(turn_trace_context.clone()),
            },
            &CancelToken::new(),
        )
    {
        // A failed lifecycle cleanup must not override a main turn that already
        // completed or failed; the backend releases again at session close.
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = logger {
            logger.warn(
                "Browser turn cleanup failed",
                Some(&LogContext {
                    event: Some("browser.turn_cleanup.failed".to_owned()),
                    turn_id: Some(turn_id.to_string()),
                    extra: Map::from_iter([("error".to_owned(), json!(error.to_string()))]),
                    ..LogContext::default()
                }),
            );
        }
    }
    result
}

/// `execute` (the body of `runWithContextAsync(turnTraceContext, async () => { ... })`).
fn execute_turn_body(
    runtime: &AgentRuntime,
    input: &str,
    attachments: Option<&[TurnAttachment]>,
    admitted: &AdmittedTurn,
    frame: &mut TurnCommandFrame,
) -> Result<TurnResult, RuntimeError> {
    let options = admitted.options.as_ref();
    let turn_trace_context = frame.turn_trace_context.clone();
    let turn_abort_signal = &admitted.turn_abort_signal;
    let turn_id = &admitted.turn_id;
    // `performance.timeOrigin + performance.now()`: the wall clock in milliseconds.
    let execution_started_at = SystemClock::new().wall_ms();
    begin_preparation(&turn_trace_context, PreparationStage::Execution).end(None);
    throw_if_turn_aborted(Some(turn_abort_signal)).map_err(|error| RuntimeError::from(*error))?;
    let mut admitted_model: Option<Arc<dyn Model>> = None;
    let mut effective_execution_selection = admitted.admitted_model_selection.clone();
    let mut effective_request_dependencies = options
        .and_then(|options| options.model_execution.as_ref())
        .and_then(|execution| execution.request_dependencies.clone());
    let mut creation_fallback: Option<CreationFallback> = None;
    // A regular turn whose model creation fails still keeps the admitted input; only the
    // original error is recorded here, the main lifecycle persists and finishes it.
    let mut creation_failure: Option<RuntimeError> = None;
    // The creation-time fallback matched but no candidate could be created: the TurnError
    // attribution carries that fact so that the renderer can void the matching card.
    let mut creation_fallback_unavailable = false;
    let model_execution = options.and_then(|options| options.model_execution.as_ref());
    let creation = if admitted.rewind_command.is_none() {
        create_turn_model(
            runtime,
            CreateTurnModelOptions {
                request_dependencies: model_execution
                    .and_then(|execution| execution.request_dependencies.clone()),
                selection: admitted.admitted_model_selection.clone(),
                // An execution handle with a fallback declaration gets 0 retries: a failure
                // goes straight to the turn step's fallback to the session model.
                retry_budget: resolve_execution_model_retry_budget(
                    ResolveExecutionModelRetryBudgetInput {
                        selection: admitted.admitted_model_selection.as_ref(),
                        selection_fallback: model_execution
                            .and_then(|execution| execution.selection_fallback.as_ref()),
                    },
                ),
            },
        )
        .map(Some)
    } else {
        Ok(None)
    };
    match creation {
        Ok(model) => admitted_model = model,
        Err(error) => {
            let mut reported_creation_error = error.clone();
            // The matcher reads `error.code` off the thrown value.
            let error_value = json!({ "message": error.message(), "code": error.code() });
            let creation_fallback_match = match_execution_selection_creation_fallback(
                MatchExecutionSelectionCreationFallbackInput {
                    error: &error_value,
                    selection: admitted.admitted_model_selection.as_ref(),
                    selection_fallback: model_execution
                        .and_then(|execution| execution.selection_fallback.as_ref()),
                    selection_scope: model_execution
                        .and_then(|execution| execution.selection_scope),
                },
            );
            let selection_fallback =
                model_execution.and_then(|execution| execution.selection_fallback.as_ref());
            if let (Some(fallback_match), Some(admitted_selection), Some(selection_fallback)) = (
                creation_fallback_match.as_ref(),
                admitted.admitted_model_selection.as_ref(),
                selection_fallback,
            ) {
                let mut skipped_candidates: Vec<Value> = Vec::new();
                let candidates = resolve_execution_fallback_candidates(
                    ResolveExecutionFallbackCandidatesInput {
                        declared_target: selection_fallback.target.as_ref(),
                        execution_provider_id: &admitted_selection.provider_id,
                        session_selection: admitted.highspeed_fallback_selection.as_ref(),
                    },
                );
                for candidate in candidates {
                    match create_turn_model(
                        runtime,
                        CreateTurnModelOptions {
                            selection: Some(candidate.selection.clone()),
                            ..CreateTurnModelOptions::default()
                        },
                    ) {
                        Ok(model) => {
                            admitted_model = Some(model);
                            effective_execution_selection = Some(candidate.selection.clone());
                            effective_request_dependencies = None;
                            creation_fallback = Some(CreationFallback {
                                reason: fallback_match.reason,
                                from_model_selection: admitted_selection.clone(),
                                to_model_selection: candidate.selection.clone(),
                            });
                            let mut fields = json!({
                                "event": "model.execution_selection.creation_fallback",
                                "module": "core.runtime",
                                "status": "completed",
                                "reason": fallback_match.reason,
                                "fromProviderId": admitted_selection.provider_id,
                                "fromModelId": admitted_selection.model_id,
                                "toProviderId": candidate.selection.provider_id,
                                "toModelId": candidate.selection.model_id,
                                "toSource": candidate.source.as_str(),
                                "errorMessage": error.message(),
                            });
                            if !skipped_candidates.is_empty()
                                && let Some(object) = fields.as_object_mut()
                            {
                                object
                                    .insert("skippedCandidates".into(), json!(skipped_candidates));
                            }
                            log_warn(
                                runtime,
                                "Execution model selection was unavailable; falling back before the request",
                                &turn_trace_context,
                                fields,
                            );
                            break;
                        }
                        Err(fallback_error) => {
                            // Once Highspeed is confirmed unavailable and the plain model
                            // cannot be created either, the user sees an actionable plain
                            // model error, not the hidden execution provider's registry error.
                            reported_creation_error = fallback_error.clone();
                            skipped_candidates.push(json!({
                                "source": candidate.source.as_str(),
                                "providerId": candidate.selection.provider_id,
                                "modelId": candidate.selection.model_id,
                                "error": fallback_error.message(),
                            }));
                        }
                    }
                }
                if creation_fallback.is_none() {
                    creation_fallback_unavailable = true;
                    log_warn(
                        runtime,
                        "Execution model selection was unavailable and no fallback model could be created",
                        &turn_trace_context,
                        json!({
                            "event": "model.execution_selection.creation_fallback_unavailable",
                            "module": "core.runtime",
                            "status": "failed",
                            "reason": fallback_match.reason,
                            "fromProviderId": admitted_selection.provider_id,
                            "fromModelId": admitted_selection.model_id,
                            "skippedCandidates": skipped_candidates,
                            "errorMessage": error.message(),
                        }),
                    );
                }
            }
            // Root cause: while a provider/model was briefly missing from the registry, the
            // old logic ended the turn before the request and the request-time
            // selectionFallback never ran. After creating the declared target the turn
            // continues on the existing main chain.
            if admitted_model.is_none() {
                if admitted.compact_instructions.is_null() {
                    // Root cause: after the branch cut of edit/retry is committed, the
                    // registry may still change before core creates the model; the
                    // admitted input must become TurnStarted plus a persisted message, or
                    // only the history truncation remains. Only the error is recorded
                    // here; persistence and the terminal state belong to the main chain.
                    creation_failure = Some(reported_creation_error);
                } else {
                    // /compact produces no user message; a creation failure writes the
                    // terminal state directly.
                    frame.turn_failure_handled = true;
                    let core_error = create_turn_failure_error(
                        &reported_creation_error,
                        Some(turn_abort_signal),
                        MODEL_CREATION_FAILED_MESSAGE,
                    );
                    append_turn_outcome_event(
                        runtime,
                        AppendTurnOutcomeEventInput {
                            core_error: &core_error,
                            events: &mut frame.events,
                            duration_ms: now_ms() - admitted.turn_started_at_ms,
                            turn_phase: MODEL_CREATION_TURN_PHASE,
                            input_id: options.and_then(|options| options.input_id.as_deref()),
                            // The card identity follows the intent frozen at admission,
                            // never a reverse lookup of userInput in a paged window.
                            highspeed_card_id: options
                                .and_then(|options| options.intent.as_ref())
                                .and_then(|intent| intent.highspeed.as_ref())
                                .map(|highspeed| highspeed.card_id.as_str()),
                            highspeed_fallback_unavailable: Some(creation_fallback_unavailable),
                            trace_context: &turn_trace_context,
                            fallback_message: MODEL_CREATION_FAILED_MESSAGE,
                            log_event: "turn.failed",
                            log_label: "Turn",
                            preserve_queue_auto_drain_on_cancel: None,
                            background_subagent_result_consumed: None,
                            workflow_result_consumed: None,
                            history_round_count: None,
                        },
                    )?;
                    return Err(RuntimeError::from(core_error));
                }
            }
        }
    }
    let mut phase_started_at: i64;
    // Root cause: running Context/SessionStart after a creation error was settled let a
    // second I/O error overwrite it before TurnStarted and consumed the one-shot
    // SessionStart early. A failed turn skips them and reuses only the input persistence
    // and terminal chain.
    if creation_failure.is_none() {
        phase_started_at = frame.start_turn_phase(runtime, "context_initialization");
        let context_initialized = runtime.lock().context_initialized;
        if context_initialized {
            // Every later model step re-projects the Context by the Model that step holds;
            // the Session Selection decides only which Model is created later.
            rebuild_context_prefix(
                runtime,
                RebuildContextPrefixOptions {
                    model: admitted_model.clone(),
                    turn_request_entries: None,
                },
            )?;
        } else {
            // The first initialization builds and installs the full Context with the
            // admitted Model; a rebuild right after would build the same prefix twice.
            ensure_context_initialized(runtime, &turn_trace_context, admitted_model.as_ref())?;
        }
        frame.complete_turn_phase(runtime, "context_initialization", phase_started_at);
        throw_if_turn_aborted(Some(turn_abort_signal))
            .map_err(|error| RuntimeError::from(*error))?;
        phase_started_at = frame.start_turn_phase(runtime, "session_start_hooks");
        let session_start_model = admitted_model.as_ref().map(|model| MessageModelIdentity {
            provider_id: model.provider_id().clone(),
            model_id: model.model_id().clone(),
        });
        let session_start_hook_result = run_session_start_hooks(
            runtime,
            SessionStartHookSource::Startup,
            &turn_trace_context,
            Some(turn_abort_signal),
            session_start_model.as_ref(),
        )?;
        frame.complete_turn_phase(runtime, "session_start_hooks", phase_started_at);
        inject_hook_additional_context_into_message_history(
            runtime,
            HookEventName::SessionStart,
            &session_start_hook_result.additional_contexts,
        );
    }

    if !admitted.compact_instructions.is_null() {
        let compact_instructions = admitted.compact_instructions.value_ref();
        let compact_model = apply_submission_execution_state(
            runtime,
            options.and_then(|options| options.intent.as_ref()),
            &turn_trace_context,
            model_execution,
            admitted_model.clone(),
        )?;
        return execute_manual_compact(
            runtime,
            input,
            compact_instructions.map(String::as_str),
            turn_id,
            &turn_trace_context,
            ManualCompactTail {
                abort_signal: Some(turn_abort_signal),
                input_id: options.and_then(|options| options.input_id.as_deref()),
                model: compact_model.as_ref(),
            },
        );
    }
    if let Some(rewind_command) = admitted.rewind_command.as_ref() {
        return execute_rewind_command(
            runtime,
            input,
            rewind_command,
            turn_id,
            &turn_trace_context,
            Some(turn_abort_signal),
            options.and_then(|options| options.input_id.as_deref()),
        );
    }
    // A creation-failed turn never enters a model step, so a guide cannot be consumed;
    // when it is not steerable, the caller routes to the queue.
    frame.active_turn = Some(begin_active_turn(
        runtime,
        turn_id,
        &turn_trace_context,
        ActiveTurnKind::Regular,
        creation_failure.is_none(),
        Some(BeginActiveTurnOptions {
            input_id: options.and_then(|options| options.input_id.clone()),
        }),
    )?);
    log_info(
        runtime,
        "Turn started",
        &turn_trace_context,
        json!({
            "event": "turn.started",
            "inputLength": input.encode_utf16().count(),
            "module": "core.runtime",
            "status": "started",
        }),
    );

    frame.turn_machine = TurnMachineImpl::new(
        frame
            .turn_machine
            .start()
            .map_err(|error| RuntimeError::from(*error))?,
    );
    phase_started_at = frame.start_turn_phase(runtime, "session_persistence");
    ensure_session_persisted(runtime, &admitted.display_input, &turn_trace_context)?;
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    ensure_group_task_permission_scope(
        session_store.as_deref(),
        &session_id,
        options.and_then(|options| options.intent.as_ref()),
    )?;
    // An execution-scoped temporary provider (an off-peak task, say) owns its own model
    // and does not rewrite the Session Selection; only an ordinary submission applies its
    // atomic selection when it really starts. A creation-failed turn does not apply it
    // (creating again would throw outside the main try) and takes no target turn.
    let submission_model = if creation_failure.is_some() {
        None
    } else {
        apply_submission_execution_state(
            runtime,
            options.and_then(|options| options.intent.as_ref()),
            &turn_trace_context,
            model_execution,
            admitted_model.clone(),
        )?
    };
    frame.started_target = if creation_failure.is_some() {
        None
    } else {
        read_session_target_for_context(runtime, &turn_trace_context)?
    };
    frame.complete_turn_phase(runtime, "target_read", phase_started_at);
    if frame
        .started_target
        .as_ref()
        .is_none_or(|target| target.status.as_str() != "active")
    {
        frame.started_target = None;
    }
    let user_message_id = if options.is_some_and(|options| options.skip_input_record == Some(true))
    {
        options
            .and_then(|options| options.recorded_input_message_id.clone())
            .unwrap_or_else(|| create_message_id(None))
    } else {
        create_message_id(None)
    };
    frame.user_message_id = Some(user_message_id.clone());
    // Attachment display metadata goes down with TurnStarted (v4 projection: userInput
    // row.attachments). The workspace checkpoint hangs on the user messageId; the id is
    // made before TurnStarted so that the projection finds the turn's file checkpoint.
    let attachment_metas = summarize_turn_attachments_for_event(attachments);
    let (turn_number, foreground_execution_id) = {
        let internal = runtime.lock();
        (
            internal.turn_number,
            internal
                .active_foreground_execution
                .as_ref()
                .map(|execution| execution.foreground_execution_id.clone()),
        )
    };
    let payload = turn_started_payload(
        TurnStartedFacts {
            execution_started_at: json!(execution_started_at),
            turn_number: json!(turn_number),
            input: json!(admitted.display_input),
            message_id: json!(user_message_id),
            foreground_execution_id: json!(foreground_execution_id),
            query_id: json!(admitted.query_id),
            attachments: json!(attachment_metas),
        },
        options,
    );
    let turn_started_event = create_event(
        runtime,
        SessionEventType::TurnStarted,
        payload,
        &turn_trace_context,
    );
    phase_started_at = frame.start_turn_phase(runtime, "turn_started_event");
    append_event(runtime, turn_started_event.clone(), &turn_trace_context)?;
    frame.complete_turn_phase(runtime, "turn_started_event", phase_started_at);
    frame.events.push(turn_started_event);
    phase_started_at = frame.start_turn_phase(runtime, "target_accounting");
    frame.started_target = start_target_turn_accounting(
        runtime,
        StartTargetTurnAccountingInput {
            input_id: admitted.target_run_input_id.clone(),
            started_at_ms: admitted.turn_started_at_ms,
            started_target: frame.started_target.clone(),
            trace_context: turn_trace_context.clone(),
        },
    );
    frame.complete_turn_phase(runtime, "target_accounting", phase_started_at);
    if let Some(started_target) = frame.started_target.clone()
        && session_store
            .as_ref()
            .is_some_and(|store| store.implements(SessionStoreOptionalMethod::HeartbeatTargetRun))
    {
        frame.target_run_heartbeat = Some(start_target_run_heartbeat(
            runtime,
            admitted.target_run_input_id.clone(),
            started_target,
            turn_trace_context.clone(),
        ));
    }

    match execute_turn_main(
        runtime,
        input,
        attachments,
        admitted,
        frame,
        MainTurnInputs {
            admitted_model: admitted_model.clone(),
            submission_model,
            effective_execution_selection,
            effective_request_dependencies,
            creation_fallback: creation_fallback.clone(),
            creation_failure: creation_failure.clone(),
            user_message_id: user_message_id.clone(),
        },
    ) {
        Ok(result) => Ok(result),
        Err(error) => Err(handle_turn_failure(
            runtime,
            admitted,
            frame,
            error,
            creation_failure,
            creation_fallback_unavailable,
            user_message_id,
        )),
    }
}

/// `setInterval(() => void trackResidencyBlockingWork(heartbeat...), 15 s).unref()`.
fn start_target_run_heartbeat(
    runtime: &AgentRuntime,
    input_id: String,
    started_target: SessionGoal,
    trace_context: TraceContext,
) -> CancelToken {
    let token = CancelToken::new();
    let thread_token = token.clone();
    let weak = runtime.weak();
    // The loop ends when the token is cancelled (`clearInterval`) or the runtime is gone;
    // between two beats the thread holds only the `Weak`.
    drop(zc_rt::registry::spawn(
        "turn.target_run_heartbeat",
        move || {
            while !thread_token.wait(Duration::from_millis(TARGET_RUN_HEARTBEAT_MS)) {
                let Some(runtime) = weak.upgrade() else {
                    return;
                };
                let input = HeartbeatTargetTurnAccountingInput {
                    input_id: input_id.clone(),
                    seen_at_ms: now_ms(),
                    started_target: Some(started_target.clone()),
                    trace_context: trace_context.clone(),
                };
                // `void` of the original: the result is not awaited.
                let _ = track_residency_blocking_work(&runtime, || {
                    heartbeat_target_turn_accounting(&runtime, input);
                    Ok(())
                });
            }
        },
    ));
    token
}

/// What the inner try of `execute` reads from the outer part.
struct MainTurnInputs {
    admitted_model: Option<Arc<dyn Model>>,
    submission_model: Option<Arc<dyn Model>>,
    effective_execution_selection: Option<ModelSelection>,
    effective_request_dependencies: Option<ModelRequestDependencies>,
    creation_fallback: Option<CreationFallback>,
    creation_failure: Option<RuntimeError>,
    user_message_id: MessageId,
}

/// The inner `try { ... }` of `execute`.
fn execute_turn_main(
    runtime: &AgentRuntime,
    input: &str,
    attachments: Option<&[TurnAttachment]>,
    admitted: &AdmittedTurn,
    frame: &mut TurnCommandFrame,
    inputs: MainTurnInputs,
) -> Result<TurnResult, RuntimeError> {
    let options = admitted.options.as_ref();
    let turn_trace_context = frame.turn_trace_context.clone();
    let turn_abort_signal = &admitted.turn_abort_signal;
    let turn_id = &admitted.turn_id;
    let user_message_id = inputs.user_message_id.clone();
    let mut phase_started_at = frame.start_turn_phase(runtime, "user_prompt_hooks");
    let user_prompt_hook_result: HookRunResult =
        if options.is_some_and(|options| options.skip_user_prompt_submit_hooks == Some(true)) {
            HookRunResult::default()
        } else {
            run_user_prompt_submit_hooks(
                runtime,
                input,
                attachments,
                &turn_trace_context,
                Some(turn_abort_signal),
            )?
        };
    frame.complete_turn_phase(runtime, "user_prompt_hooks", phase_started_at);
    if user_prompt_hook_result.prevent_continuation == Some(true) {
        let response = user_prompt_hook_result
            .stop_reason
            .clone()
            .unwrap_or_else(|| "Prompt blocked by UserPromptSubmit hook.".to_owned());
        if let Some(active_turn) = frame.active_turn.as_mut() {
            active_turn.steerable = false;
            let mut internal = runtime.lock();
            if let Some(current) = internal
                .active_turn
                .as_mut()
                .filter(|current| current.turn_id == active_turn.turn_id)
            {
                current.steerable = false;
            }
        }
        frame.turn_machine = TurnMachineImpl::new(
            frame
                .turn_machine
                .complete(&response, Some(TurnResultType::Success))
                .map_err(|error| RuntimeError::from(*error))?,
        );
        let turn_usage = create_model_usage_summary_from_events(&frame.events);
        let cache_stats = runtime.lock().message_history.get_cache_stats();
        let complete_event = create_event(
            runtime,
            SessionEventType::TurnComplete,
            without_absent_keys(json!({
                "response": response,
                "tokenCount": 0,
                "usage": turn_usage,
                "toolCallCount": 0,
                "duration": now_ms() - frame.turn_machine.state().started_at,
                "resultType": "success",
                "cacheStats": cache_stats,
                "inputId": options.and_then(|options| options.input_id.clone()),
            })),
            &turn_trace_context,
        );
        append_event(runtime, complete_event.clone(), &turn_trace_context)?;
        frame.events.push(complete_event);
        record_turn_usage_fact(
            runtime,
            RecordTurnUsageFactInput {
                completed_at: now_ms(),
                events: &frame.events,
                started_at: admitted.turn_started_at_ms,
                status: TurnUsageFactStatus::Completed,
                trace_context: turn_trace_context.clone(),
                turn_id: turn_id.clone(),
                error: None,
                user_message_id: None,
            },
        )?;
        runtime.lock().turn_number += 1;
        let projection = rebuild_projection(runtime)?;
        account_target_turn_completion(
            runtime,
            AccountTargetTurnCompletionInput {
                input_id: admitted.target_run_input_id.clone(),
                started_at_ms: admitted.turn_started_at_ms,
                started_target: frame.started_target.clone(),
                trace_context: turn_trace_context.clone(),
                usage: turn_usage,
            },
        );
        return Ok(TurnResult {
            response,
            turn_id: turn_id.clone(),
            trace_id: admitted.trace_id.clone(),
            usage: turn_usage,
            events: frame.events.clone(),
            projection,
        });
    }
    inject_hook_additional_context_into_message_history(
        runtime,
        HookEventName::UserPromptSubmit,
        &user_prompt_hook_result.additional_contexts,
    );
    inject_referenced_session_context_reminder_into_message_history(runtime, input, options);
    // Topic source text is read on demand by the standard text attachment; a trusted
    // source archive must not generate hidden context again.
    inject_date_change_reminder_into_message_history(runtime);
    let (
        artifact_store,
        file_system_port,
        image_processor_port,
        session_id,
        working_directory,
        logger,
    ) = {
        let internal = runtime.lock();
        (
            internal.artifact_store.clone(),
            internal.file_system_port.clone(),
            internal.image_processor_port.clone(),
            internal.session_id.clone(),
            internal.working_directory.clone(),
            internal.logger.clone(),
        )
    };
    let resolved_attachments = resolve_turn_attachments(
        attachments,
        ResolveAttachmentOptions {
            abort_signal: Some(turn_abort_signal),
            artifact_store: artifact_store.as_deref(),
            file_system_port: file_system_port.as_deref(),
            image_processor_port: image_processor_port.as_deref(),
            session_id: Some(session_id.as_str()),
            trace_context: &turn_trace_context,
            turn_id: Some(turn_id.as_str()),
            working_directory: &working_directory,
        },
    )?;
    log_resolved_turn_attachments(
        logger.as_deref(),
        &turn_trace_context,
        &resolved_attachments,
    );
    let shared_context_refs = options
        .and_then(|options| options.shared_context_refs.clone())
        .or_else(|| {
            options
                .and_then(|options| options.intent.as_ref())
                .and_then(|intent| intent.shared_context_refs.clone())
        });
    if let Some(shared_context_refs) = shared_context_refs.filter(|refs| !refs.is_empty()) {
        let reference = shared_context_refs
            .first()
            .filter(|reference| reference.kind == SharedContextRefKind::SharedContextImport)
            .ok_or_else(|| RuntimeError::new("invalid shared context reference"))?;
        let session_store = runtime
            .lock()
            .session_store
            .clone()
            .ok_or_else(|| RuntimeError::new("shared context import storage is unavailable"))?;
        let already_hydrated = runtime
            .lock()
            .message_history
            .borrow_read_only_runtime_entries()
            .iter()
            .any(|entry| match entry {
                RuntimeMessageEntry::Attachment(_) => false,
                RuntimeMessageEntry::Message(message) => {
                    message.metadata.as_ref().map(|metadata| &metadata.source)
                        == Some(&RuntimeMessageSource::Runtime(
                            RuntimeOwnMessageSource::SharedContext,
                        ))
                }
            });
        if !already_hydrated {
            let imported_messages = session_store.messages(&session_id)?;
            let context_text = imported_messages
                .iter()
                .find(|message| match &message.info {
                    MessageInfo::User(user) => {
                        user.source == Some(SyntheticUserMessageSource::SharedContext)
                            && user
                                .metadata
                                .as_ref()
                                .and_then(|metadata| metadata.get("contextId"))
                                .and_then(Value::as_str)
                                == Some(reference.context_id.as_str())
                    }
                    MessageInfo::Assistant(_) => false,
                })
                .map(|message| {
                    message
                        .parts
                        .iter()
                        .filter_map(|part| match part {
                            MessagePart::Text(part) => Some(part.text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        .trim()
                        .to_owned()
                })
                .filter(|text| !text.is_empty())
                .ok_or_else(|| RuntimeError::new("shared context content is unavailable"))?;
            runtime.lock().message_history.add_user(
                ModelMessageContent::Text(context_text),
                Some(runtime_metadata_for_synthetic_user_message_source(
                    SyntheticUserMessageSource::SharedContext,
                )),
            );
        }
    }
    persist_pending_model_change_timeline(runtime, &turn_trace_context)?;
    let skip_input_record = options.is_some_and(|options| options.skip_input_record == Some(true));
    let model_only = options.and_then(|options| options.input_visibility.as_ref())
        == Some(&MessageVisibility::ModelOnly);
    if !skip_input_record
        && model_only
        && let Some(options) = options
    {
        let input_source = options
            .input_source
            .unwrap_or(SyntheticUserMessageSource::GoalContinuation);
        let user_content = build_user_content_from_turn(input, &resolved_attachments);
        runtime.lock().message_history.add_user(
            user_content,
            runtime_input_metadata(&json!(options.input_presentation)).or_else(|| {
                Some(runtime_metadata_for_synthetic_user_message_source(
                    input_source,
                ))
            }),
        );
        // The /goal automatic continuation is an internal user-role input the runtime
        // injects for the model, not a new chat message. Persistence keeps the raw input
        // for restore and diagnosis, but model-only semantics keep the UI snapshot from
        // rendering it as a user bubble.
        let mut metadata = Map::new();
        if let Some(target_id) = options.target_id.as_ref() {
            metadata.insert("targetId".into(), json!(target_id));
        }
        if let Some(presentation) = options.input_presentation.as_ref() {
            metadata.insert("inputPresentation".into(), json!(presentation));
        }
        metadata.insert("visibility".into(), json!("model-only"));
        persist_synthetic_user_notice_for_session(
            runtime,
            PersistSyntheticUserNoticeInput {
                message_id: user_message_id.clone(),
                metadata: Some(metadata),
                session_id: session_id.clone(),
                source: input_source,
                text: input.to_owned(),
                trace_context: turn_trace_context.clone(),
                visibility: Some(MessageVisibility::ModelOnly),
            },
        )?;
    } else if !skip_input_record {
        let metadata = runtime_input_metadata(&json!(
            options.and_then(|options| options.input_presentation)
        ));
        let entries = build_runtime_user_entries_from_turn(
            &with_conversation_quotes(
                input,
                options
                    .and_then(|options| options.intent.as_ref())
                    .and_then(|intent| intent.conversation_quotes.as_deref()),
                options
                    .and_then(|options| options.intent.as_ref())
                    .and_then(|intent| intent.bot_group_source.as_ref()),
            ),
            &resolved_attachments,
            &BuildRuntimeUserEntriesOptions {
                browser_ambient_context: options
                    .and_then(|options| options.browser_ambient_context.as_ref())
                    .map(|context| ConversationBrowserAmbientContext {
                        tab_count: i64::try_from(context.tab_count).unwrap_or(i64::MAX),
                        current_url: context.current_url.clone(),
                    }),
            },
        )
        .into_iter()
        .map(|mut entry| {
            if let RuntimeMessageEntry::Message(message) = &mut entry
                && let Some(metadata) = metadata.clone()
            {
                message.metadata = Some(metadata);
            }
            entry
        })
        .collect::<Vec<_>>();
        runtime.lock().message_history.add_entries(&entries);
        // /init and custom slash commands expand the model input into a long internal
        // prompt. The model-visible history uses the expanded input, but the UI, the
        // session title and the restore snapshot show only the raw query the user sent.
        persist_user_prompt(
            runtime,
            &user_message_id,
            &admitted.display_input,
            Some(&resolved_attachments),
            &turn_trace_context,
            Some(PersistUserPromptOptions {
                intent: options.and_then(|options| options.intent.clone()),
                input_presentation: options.and_then(|options| options.input_presentation),
                session_input_id: options
                    .and_then(|options| options.intent.as_ref())
                    .map(|intent| intent.queue_item_id.clone()),
                source_command_id: options.and_then(|options| options.input_id.clone()),
                epilogue_start: options
                    .and_then(|options| options.epilogue_start)
                    .map(|start| usize::try_from(start).unwrap_or(usize::MAX)),
                ..PersistUserPromptOptions::default()
            }),
        )?;
    }
    if let Some(creation_failure) = inputs.creation_failure.clone() {
        // The admitted input is persisted with TurnStarted and the user message; no agent
        // preparation, no title, no model request: the terminal state is written by the
        // catch below.
        frame.creation_failure_rethrown = true;
        return Err(creation_failure);
    }
    if let Some(creation_fallback) = inputs.creation_fallback.as_ref() {
        // TurnStarted and the user message are persisted first, so that both projections
        // tie the fallback fact to the same input row.
        let mut payload = Map::new();
        if let Some(input_id) = options.and_then(|options| options.input_id.clone()) {
            payload.insert("inputId".into(), json!(input_id));
        }
        payload.insert("reason".into(), json!(creation_fallback.reason));
        payload.insert(
            "fromModelSelection".into(),
            json!(creation_fallback.from_model_selection),
        );
        payload.insert(
            "toModelSelection".into(),
            json!(creation_fallback.to_model_selection),
        );
        let fallback_event = create_event(
            runtime,
            SessionEventType::TurnExecutionModelFallback,
            Value::Object(payload),
            &turn_trace_context,
        );
        append_event(runtime, fallback_event.clone(), &turn_trace_context)?;
        frame.events.push(fallback_event);
    }
    // The configuration read used to precede the input display and persistence; a failure
    // made a sent message vanish. The turn's definitions are fixed after the input record;
    // errors and cancellation reuse this layer's finish, without a title or model request.
    let prepare_agent_definitions = runtime.lock().prepare_agent_definitions.clone();
    prepare_agent_definitions(PrepareAgentDefinitionsInput {
        signal: turn_abort_signal.clone(),
        trace_context: turn_trace_context.clone(),
    })?;
    throw_if_turn_aborted(Some(turn_abort_signal)).map_err(|error| RuntimeError::from(*error))?;
    if !skip_input_record && !model_only {
        // The title generation used to start only after the main turn succeeded; when the
        // user stopped the first request, the generated title never ran. It starts
        // asynchronously right after the first query is persisted.
        let title_generation_started = maybe_start_session_title_generation(
            runtime,
            &admitted.display_input,
            &user_message_id,
            &turn_trace_context,
            Some(MaybeStartSessionTitleGenerationOptions {
                defer_if_provider_runtime_headers_refresh: Some(true),
                off_peak_execution_id: options
                    .and_then(|options| options.off_peak_execution_id.clone()),
                ..Default::default()
            }),
        );
        frame.should_retry_title_generation_after_turn = !title_generation_started;
    }
    // The plugin reminder is appended only after the user message is in history and the
    // session store, so that the provider shape is user then system and cold hydration
    // restores the same causal order. Only the persisted canonical displayInput is parsed
    // (an expanded command template must not gain user-reference semantics); a model-only
    // continuation carries no new user intent and is not parsed again.
    if !model_only {
        crate::runtime::methods::plugin_reference::inject_plugin_reference_reminder_from_turn(
            runtime,
            &admitted.display_input,
            &turn_trace_context,
            options.and_then(|options| options.tool_disallowlist.as_deref()),
        )?;
    }

    runtime.lock().message_history.set_cache_miss();
    let loop_model = inputs
        .submission_model
        .clone()
        .or_else(|| inputs.admitted_model.clone())
        .ok_or_else(|| RuntimeError::new("Turn model was not created before execution"))?;
    start_project_memory_recall_prefetch(
        runtime,
        StartProjectMemoryRecallPrefetchInput {
            model: loop_model.clone(),
            trace_context: turn_trace_context.clone(),
            turn_abort_signal: turn_abort_signal.clone(),
        },
        ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH,
    );
    let model_execution = options.and_then(|options| options.model_execution.as_ref());
    let entries = runtime
        .lock()
        .message_history
        .borrow_read_only_runtime_entries()
        .to_vec();
    frame.loop_state = Some(RegularTurnLoopState {
        active_turn: frame.active_turn.clone(),
        automation_id: options.and_then(|options| options.automation_id.clone()),
        // The identity of an off-peak dispatched turn enters the loop state, so that the
        // tool execution boundary denies OffPeakCreate.
        off_peak_task_id: options.and_then(|options| options.off_peak_task_id.clone()),
        off_peak_execution_id: options.and_then(|options| options.off_peak_execution_id.clone()),
        anomaly_warnings_injected: 0,
        background_subagent_result_consumed: options
            .is_some_and(|options| options.background_subagent_result_consumed == Some(true)),
        workflow_result_consumed: options
            .is_some_and(|options| options.workflow_result_consumed == Some(true)),
        completed_real_tool_result_batch: false,
        current_user_message_id: user_message_id.clone(),
        events: std::mem::take(&mut frame.events),
        input: input.to_owned(),
        input_id: options.and_then(|options| options.input_id.clone()),
        model_response: String::new(),
        model: loop_model,
        model_selection_scope: model_execution
            .and_then(|execution| execution.selection_scope)
            .map(|scope| match scope {
                ModelExecutionSelectionScope::Execution => TurnModelSelectionScope::Execution,
            }),
        // The speed-up card fallback uses only the start snapshot, never a user selection
        // admitted later.
        selection_fallback: if inputs.creation_fallback.is_none() {
            model_execution.and_then(|execution| execution.selection_fallback.clone())
        } else {
            None
        },
        highspeed_fallback_selection: if inputs.creation_fallback.is_none()
            && model_execution.is_some_and(|execution| execution.selection_fallback.is_some())
        {
            admitted.highspeed_fallback_selection.clone()
        } else {
            None
        },
        subagent_model_override: match (
            model_execution.and_then(|execution| execution.subagents.as_ref()),
            inputs.effective_execution_selection.clone(),
        ) {
            (Some(subagents), Some(selection)) => Some(SubagentModelOverride {
                selection,
                request_dependencies: inputs.effective_request_dependencies.clone(),
                background: match subagents.background {
                    ModelExecutionSubagentBackground::Deny => SubagentBackgroundPolicy::Deny,
                    ModelExecutionSubagentBackground::Allow => SubagentBackgroundPolicy::Allow,
                },
            }),
            _ => None,
        },
        model_step_count: 0,
        history_round_count: 0,
        reactive_compact_attempted_in_current_model_step: false,
        repeated_tool_call_signature: None,
        repeated_tool_call_streak_count: 0,
        stop_hook_continuation_count: 0,
        stream_recovery_retry_count: 0,
        token_count: 0,
        tool_call_count: 0,
        // The turn borrows the canonical member set once and advances it by explicit
        // commits; the entries follow MessageHistory's immutability contract.
        turn_request_state: TurnRequestState {
            entries,
            output_token_continuation_count: 0,
        },
        tool_disallowlist: options.and_then(|options| options.tool_disallowlist.clone()),
        trace_id: admitted.trace_id.clone(),
        turn_abort_signal: turn_abort_signal.clone(),
        turn_id: turn_id.clone(),
        turn_machine: frame.turn_machine.clone(),
        turn_output_style: admitted.admitted_output_style.clone(),
        turn_trace_context: turn_trace_context.clone(),
        user_message_id: user_message_id.clone(),
        automation_create_limit_reached: None,
        compact_tracking: None,
        drained_steer_for_next_request: None,
        highspeed_fallback_unavailable: None,
        pending_stream_recovery_request: None,
        stable_product_start_message_id: None,
        stable_boundary_assistant_message_id: None,
    });

    {
        let mut internal = runtime.lock();
        let turn_id = frame.active_turn.as_ref().map(|turn| turn.turn_id.clone());
        open_goal_state_change_reminder_deferral(
            internal
                .active_turn
                .as_mut()
                .filter(|current| Some(&current.turn_id) == turn_id.as_ref()),
        );
    }
    phase_started_at = frame.start_turn_phase(runtime, "regular_turn_loop");
    let loop_result = {
        let loop_state = frame.loop_state.as_mut().expect("loop state was just set");
        run_regular_turn_loop(runtime, loop_state)
    };
    if loop_result.is_ok() {
        frame.complete_turn_phase(runtime, "regular_turn_loop", phase_started_at);
    }
    // `finally`.
    if let Some(loop_state) = frame.loop_state.as_mut() {
        finish_output_token_recovery(&mut loop_state.turn_request_state);
        // The loop state owns the event list while the loop runs; hand it back.
        frame.events = std::mem::take(&mut loop_state.events);
    }
    let close_result = close_goal_state_change_reminder_deferral(
        runtime,
        frame.active_turn.as_ref().map(|turn| &turn.turn_id),
        &turn_trace_context,
    );
    loop_result?;
    close_result?;
    let loop_state = frame.loop_state.as_mut().expect("loop state was just set");
    frame.turn_machine = loop_state.turn_machine.clone();

    let turn_usage = create_model_usage_summary_from_events(&frame.events);
    // Goal usage / active run settle first, then the exact goal/verifier boundary; only
    // when both are persisted may TurnComplete open the final assistant fork.
    account_target_turn_completion(
        runtime,
        AccountTargetTurnCompletionInput {
            input_id: admitted.target_run_input_id.clone(),
            started_at_ms: admitted.turn_started_at_ms,
            started_target: frame.started_target.clone(),
            trace_context: turn_trace_context.clone(),
            usage: turn_usage,
        },
    );
    if let (Some(start_message_id), Some(boundary_message_id)) = (
        loop_state.stable_product_start_message_id.clone(),
        loop_state.stable_boundary_assistant_message_id.clone(),
    ) {
        persist_stable_fork_completion_boundary(
            runtime,
            PersistStableForkCompletionBoundaryInput {
                boundary_message_id,
                start_message_id,
                history_round_count: loop_state.history_round_count,
                trace_context: turn_trace_context.clone(),
            },
        )?;
    }
    if let Some(boundary_message_id) = loop_state.stable_boundary_assistant_message_id.clone() {
        append_browser_turn_screenshot(runtime, loop_state, &boundary_message_id);
    }
    let cache_stats = runtime.lock().message_history.get_cache_stats();
    let mut payload = Map::new();
    payload.insert("response".into(), json!(loop_state.model_response));
    payload.insert("tokenCount".into(), json!(loop_state.token_count));
    payload.insert("usage".into(), json!(turn_usage));
    payload.insert("toolCallCount".into(), json!(loop_state.tool_call_count));
    payload.insert(
        "historyRoundCount".into(),
        json!(loop_state.history_round_count),
    );
    payload.insert(
        "duration".into(),
        json!(now_ms() - frame.turn_machine.state().started_at),
    );
    payload.insert("resultType".into(), json!("success"));
    if loop_state.background_subagent_result_consumed {
        payload.insert("backgroundSubagentResultConsumed".into(), json!(true));
    }
    if loop_state.workflow_result_consumed {
        payload.insert("workflowResultConsumed".into(), json!(true));
    }
    payload.insert("cacheStats".into(), json!(cache_stats));
    payload.insert(
        "inputId".into(),
        json!(options.and_then(|options| options.input_id.clone())),
    );
    let complete_event = create_event(
        runtime,
        SessionEventType::TurnComplete,
        without_absent_keys(Value::Object(payload)),
        &turn_trace_context,
    );
    append_event(runtime, complete_event.clone(), &turn_trace_context)?;
    frame.events.push(complete_event);
    record_turn_usage_fact(
        runtime,
        RecordTurnUsageFactInput {
            completed_at: now_ms(),
            events: &frame.events,
            started_at: admitted.turn_started_at_ms,
            status: TurnUsageFactStatus::Completed,
            trace_context: turn_trace_context.clone(),
            turn_id: turn_id.clone(),
            user_message_id: Some(user_message_id.clone()),
            error: None,
        },
    )?;
    if frame.should_retry_title_generation_after_turn {
        // A model that refreshes provider runtime headers before a request would take the
        // auth refresh window if the title ran before the main turn, failing the real
        // user message.
        maybe_start_deferred_session_title_generation(
            runtime,
            &admitted.display_input,
            &user_message_id,
            &turn_trace_context,
            options.and_then(|options| options.off_peak_execution_id.clone()),
        );
    }
    runtime.lock().turn_number += 1;

    let projection = rebuild_projection(runtime)?;
    let loop_state = frame.loop_state.as_ref().expect("loop state was just set");
    log_info(
        runtime,
        "Turn completed",
        &turn_trace_context,
        json!({
            "durationMs": now_ms() - frame.turn_machine.state().started_at,
            "event": "turn.completed",
            "module": "core.runtime",
            "status": "completed",
            "toolCallCount": loop_state.tool_call_count,
        }),
    );
    // The single-turn execution policy suppresses only this successful turn's background
    // extraction; it does not change the Session Memory configuration.
    if model_execution.and_then(|execution| execution.memory_extraction)
        != Some(ModelExecutionMemoryExtraction::Skip)
    {
        schedule_project_memory_extraction(
            runtime,
            ScheduleProjectMemoryExtractionInput {
                model: loop_state.model.clone(),
                trace_context: turn_trace_context.clone(),
            },
        )?;
    }

    Ok(TurnResult {
        response: loop_state.model_response.clone(),
        turn_id: turn_id.clone(),
        trace_id: admitted.trace_id.clone(),
        usage: turn_usage,
        events: frame.events.clone(),
        projection,
    })
}

/// The inner `catch (error) { ... throw coreError; }` of `execute`.
fn handle_turn_failure(
    runtime: &AgentRuntime,
    admitted: &AdmittedTurn,
    frame: &mut TurnCommandFrame,
    error: RuntimeError,
    creation_failure: Option<RuntimeError>,
    creation_fallback_unavailable: bool,
    user_message_id: MessageId,
) -> RuntimeError {
    frame.turn_failure_handled = true;
    let options = admitted.options.as_ref();
    let turn_trace_context = frame.turn_trace_context.clone();
    let turn_abort_signal = &admitted.turn_abort_signal;
    // The events may still sit in the loop state when the loop itself failed.
    if let Some(loop_state) = frame.loop_state.as_mut()
        && !loop_state.events.is_empty()
    {
        frame.events.append(&mut loop_state.events);
    }
    // CR-01: a creation-failed turn enters the main chain only to keep the admitted input.
    // An ordinary persistence failure must not overwrite the model creation error and is
    // only warned. A user cancellation still ends as cancelled; a host fault arrives only
    // through the abort signal and createTurnFailureError recognises it first.
    let reported_creation_failure =
        creation_failure.filter(|_| !is_turn_cancellation_error(&error, Some(turn_abort_signal)));
    // `error !== reportedCreationFailure` (object identity): the error is that object exactly
    // when the main chain rethrew it at the one place that sets `creation_failure_rethrown`.
    if reported_creation_failure.is_some() && !frame.creation_failure_rethrown {
        log_warn(
            runtime,
            "Accepted input persistence failed after model creation failed",
            &turn_trace_context,
            json!({
                "errorMessage": error.message(),
                "event": "turn.model_creation.input_persistence_failed",
                "module": "core.runtime",
                "status": "failed",
            }),
        );
    }
    let fallback_message = if reported_creation_failure.is_some() {
        MODEL_CREATION_FAILED_MESSAGE
    } else {
        TURN_EXECUTION_FAILED_MESSAGE
    };
    let core_error: CoreError = create_turn_failure_error(
        reported_creation_failure.as_ref().unwrap_or(&error),
        Some(turn_abort_signal),
        fallback_message,
    );
    let cancelled = core_error.type_ == CoreErrorType::TurnCancelled;
    let preserve_queue_auto_drain_on_cancel = cancelled
        && runtime
            .lock()
            .active_foreground_execution
            .as_ref()
            .is_some_and(|execution| execution.preserve_queue_auto_drain_on_cancel);
    let mut tail = || -> Result<(), RuntimeError> {
        let finished_target = finish_target_turn_accounting(
            runtime,
            FinishTargetTurnAccountingInput {
                ended_at_ms: now_ms(),
                input_id: admitted.target_run_input_id.clone(),
                started_target: frame.started_target.clone(),
                status: cancelled.then_some(GoalStatus::Paused),
                trace_context: turn_trace_context.clone(),
            },
        );
        if finished_target.as_ref().map(|target| &target.target_id)
            == frame
                .started_target
                .as_ref()
                .map(|target| &target.target_id)
        {
            frame.started_target = finished_target;
        }
        if cancelled {
            pause_active_target_for_cancellation(runtime, &turn_trace_context)?;
            if let Some(active_turn) = frame.active_turn.as_ref() {
                fallback_pending_guides_to_queue(
                    runtime,
                    FallbackPendingGuidesToQueueOptions {
                        active_turn,
                        events: Some(&mut frame.events),
                        reason_code: GuideFallbackReasonCode::TurnInterrupted,
                        trace_context: turn_trace_context.clone(),
                    },
                )?;
            }
        }
        // An ordinary TurnError ends only the current turn and does not revoke future
        // input already accepted. The V4 TurnError projection error-pauses the queue; the
        // runtime closes the inline drain in step and keeps the queued inputs until the
        // user explicitly continues.
        if frame.active_turn.is_some() && !cancelled {
            let pending_inputs = rebuild_projection(runtime)?.pending_steer_inputs;
            if !pending_inputs.is_empty() {
                let mut internal = runtime.lock();
                internal.queue_auto_drain = false;
                internal.queue_external_drain_active = false;
            }
        } else if let Some(active_turn) = frame.active_turn.as_ref()
            && cancelled
            && !preserve_queue_auto_drain_on_cancel
        {
            let mut internal = runtime.lock();
            let pending = internal
                .active_turn
                .as_ref()
                .filter(|current| current.turn_id == active_turn.turn_id)
                .map_or(active_turn.pending_inputs.len(), |current| {
                    current.pending_inputs.len()
                });
            if pending > 0 {
                // The runtime grant follows the projection: on TurnComplete(cancelled)
                // with queue > 0 the projection sets queue.autoDrain false (held); the
                // runtime drain gate must flip too, or a turn started while held drains
                // later items and diverges from the projection.
                internal.queue_auto_drain = false;
                internal.queue_external_drain_active = false;
            }
        }

        // A background wake may be cancelled before loopState is initialised; the
        // dequeued result fact is still kept.
        let background_subagent_result_consumed = options
            .is_some_and(|options| options.background_subagent_result_consumed == Some(true))
            || frame
                .loop_state
                .as_ref()
                .is_some_and(|state| state.background_subagent_result_consumed);
        let workflow_result_consumed = options
            .is_some_and(|options| options.workflow_result_consumed == Some(true))
            || frame
                .loop_state
                .as_ref()
                .is_some_and(|state| state.workflow_result_consumed);
        let turn_phase = if reported_creation_failure.is_some() {
            MODEL_CREATION_TURN_PHASE
        } else {
            frame.turn_machine.state.phase.as_str()
        };
        let highspeed_fallback_unavailable = creation_fallback_unavailable
            || frame
                .loop_state
                .as_ref()
                .is_some_and(|state| state.highspeed_fallback_unavailable == Some(true));
        let history_round_count = frame
            .loop_state
            .as_ref()
            .map(|state| state.history_round_count);
        let duration_ms = now_ms() - frame.turn_machine.state.started_at;
        append_turn_outcome_event(
            runtime,
            AppendTurnOutcomeEventInput {
                core_error: &core_error,
                events: &mut frame.events,
                duration_ms,
                turn_phase,
                input_id: options.and_then(|options| options.input_id.as_deref()),
                highspeed_card_id: options
                    .and_then(|options| options.intent.as_ref())
                    .and_then(|intent| intent.highspeed.as_ref())
                    .map(|highspeed| highspeed.card_id.as_str()),
                highspeed_fallback_unavailable: Some(highspeed_fallback_unavailable),
                trace_context: &turn_trace_context,
                fallback_message,
                log_event: "turn.failed",
                log_label: "Turn",
                preserve_queue_auto_drain_on_cancel: Some(preserve_queue_auto_drain_on_cancel),
                background_subagent_result_consumed: Some(background_subagent_result_consumed),
                workflow_result_consumed: Some(workflow_result_consumed),
                history_round_count,
            },
        )?;
        record_turn_usage_fact(
            runtime,
            RecordTurnUsageFactInput {
                completed_at: now_ms(),
                error: Some(RuntimeError::from(core_error.clone())),
                events: &frame.events,
                started_at: admitted.turn_started_at_ms,
                status: if cancelled {
                    TurnUsageFactStatus::Cancelled
                } else {
                    TurnUsageFactStatus::Error
                },
                trace_context: turn_trace_context.clone(),
                turn_id: admitted.turn_id.clone(),
                user_message_id: Some(user_message_id.clone()),
            },
        )?;
        Ok(())
    };
    // A rejection inside the catch escapes in the original in place of `coreError`.
    match tail() {
        Ok(()) => RuntimeError::from(core_error),
        Err(escaped) => escaped,
    }
}

#[cfg(test)]
mod payload_tests {
    use super::*;

    /// Every `turn_started` row of lanes/t23/turn_payload_probe.out, compared as text: the order
    /// of the keys and the absence of the unset ones count.
    #[test]
    fn turn_started_payloads_have_the_recorded_keys() {
        let mut rows = 0;
        for line in include_str!("../../../../../lanes/t23/turn_payload_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            if row[1] != "turn_started" {
                continue;
            }
            rows += 1;
            let recorded = &row[2];
            let mut options = ExecuteTurnOptions::default();
            match row[0].as_str().expect("a case") {
                "input id" => options.input_id = Some("in_1".to_string()),
                "automation" => {
                    options.input_id = Some("in_1".to_string());
                    options.automation_id = Some("auto_1".to_string());
                    options.off_peak_task_id = Some("off_1".to_string());
                }
                "off peak" => {
                    options.off_peak_task_id = Some("off_1".to_string());
                    options.off_peak_run_type =
                        serde_json::from_value(json!("resume")).expect("a run type");
                }
                "off peak without type" => options.off_peak_task_id = Some("off_1".to_string()),
                "source" => {
                    let of = |key: &str| recorded[key].clone();
                    options.input_source =
                        serde_json::from_value(of("inputSource")).expect("a source");
                    options.input_visibility =
                        serde_json::from_value(of("inputVisibility")).expect("a visibility");
                    options.origin_meta =
                        serde_json::from_value(of("originMeta")).expect("an origin");
                    options.epilogue_start = Some(0);
                    options.background_source =
                        serde_json::from_value(of("backgroundSource")).expect("a source");
                    options.target_id = Some("target_1".to_string());
                    options.intent = serde_json::from_value(of("intent")).expect("an intent");
                }
                _ => {}
            }
            let of = |key: &str| recorded.get(key).cloned().unwrap_or_default();
            let facts = || TurnStartedFacts {
                execution_started_at: of("executionStartedAt"),
                turn_number: of("turnNumber"),
                input: of("input"),
                message_id: of("messageId"),
                foreground_execution_id: of("foregroundExecutionId"),
                query_id: of("queryId"),
                attachments: of("attachments"),
            };
            let answer = turn_started_payload(facts(), Some(&options));
            assert_eq!(answer.to_string(), recorded.to_string(), "row {line}");
            if row[0] == "none" {
                assert_eq!(turn_started_payload(facts(), None), answer);
            }
        }
        assert_eq!(rows, 9);
    }
}

/// End to end turns over a constructed runtime; values pinned by
/// `lanes/t11/turn_e2e_probe.ts` (2026-12-09, rows `plain.*`, `tool.*`, `cancel.*`): the
/// original's runtime from its own fixture, the original's recording session store and a
/// scripted streaming model (`modelStreaming: "on"`, title generation off).
#[cfg(test)]
mod runtime_tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::session_port::SessionEventSink;
    use zc_contracts::interfaces::session_store_port::SessionStorePort;
    use zc_contracts::model::index::{
        ModelErrorCode, ModelId, ModelProtocolError, ModelProviderId,
    };
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{
        Model, ModelEvent, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties,
        ModelRequest, ModelResult,
    };
    use zc_rt::{CancelReason, CancelToken};

    use super::*;
    use crate::runtime::agent_runtime::test_session_store::RecordingSessionStore;
    use crate::runtime::agent_runtime::test_support::{
        TestRuntimeModel, test_deps, test_runtime_with, test_session_id,
    };
    use crate::runtime::methods::config::on_runtime::subscribe_events;
    use crate::runtime::types::{
        AgentRuntimeConfig, ExecuteTurnOptionsBase, ModelStreamingMode, TitleGenerationConfig,
    };

    /// The agent listing reminder the original persists after the user prompt.
    const AGENT_LISTING: &str = concat!(
        "Available agent types for the Agent tool:\n",
        "- Explore: Read-only search agent for broad fan-out searches - when answering means ",
        "sweeping many files, directories, or naming conventions and you only need the ",
        "conclusion, not the file dumps. It reads excerpts rather than whole files, so it ",
        "locates code; it doesn't review or audit it. Specify search breadth: \"medium\" for ",
        "moderate exploration, \"very thorough\" for multiple locations and naming conventions. ",
        "(Tools: Read, Bash, WebFetch, WebSearch, TodoWrite)\n",
        "- general-purpose: General-purpose agent for researching complex questions, searching ",
        "for code, and executing multi-step tasks. When you are searching for a keyword or file ",
        "and are not confident that you will find the right match in the first few tries use ",
        "this agent to perform the search for you. (Tools: *)\n\n",
        "When you launch multiple agents for independent work, send them in a single message ",
        "with multiple tool uses so they run concurrently."
    );

    /// One scripted model step: the events its stream yields.
    type Script = Arc<Vec<Vec<Value>>>;

    /// `createTestModelFactory({ streamText })` of the probe: the fixture's model whose stream
    /// answers the next scripted step; with `abort` it yields `text_start` and
    /// `text_delta "partial"`, fires the abort signal and fails as the probe's stream throws.
    struct ScriptedModel {
        base: Box<dyn Model>,
        script: Script,
        requests: Arc<AtomicUsize>,
        abort: Option<CancelToken>,
        received: Received,
        on_first_stream: Option<FirstStreamHook>,
    }

    /// Called once when the first stream opens (the probe's steer inside `streamText`).
    type FirstStreamHook = Arc<dyn Fn() + Send + Sync>;

    /// The messages of every request, each as the probe's `summarize` prints it.
    type Received = Arc<Mutex<Vec<Value>>>;

    /// The probe's `summarize(m)`: `[role, text of each content block, call:<name>...]`,
    /// a system text by its length in UTF-16 units.
    fn summarize(message: &Value) -> Value {
        let role = message["role"].as_str().unwrap_or("").to_string();
        let blocks = match &message["content"] {
            Value::String(text) => vec![json!({ "type": "text", "text": text })],
            Value::Array(blocks) => blocks.clone(),
            _ => Vec::new(),
        };
        let mut row = vec![json!(role)];
        for block in blocks {
            let text = block["text"].as_str().unwrap_or("");
            row.push(json!(match block["type"].as_str() {
                Some("text") if role == "system" =>
                    format!("system:{}", text.encode_utf16().count()),
                Some("text") => text.to_string(),
                other => other.unwrap_or("").to_string(),
            }));
        }
        for call in message["toolCalls"].as_array().into_iter().flatten() {
            row.push(json!(format!(
                "call:{}",
                call["name"].as_str().unwrap_or("")
            )));
        }
        Value::Array(row)
    }

    struct ScriptedStream {
        events: std::vec::IntoIter<ModelEvent>,
        abort: Option<CancelToken>,
        /// The probe's `throw new ModelProtocolError(code, message)` before the first event.
        error: Option<ModelProtocolError>,
    }

    impl ModelEventStream for ScriptedStream {
        fn next(
            &mut self,
            _cancel: &CancelToken,
        ) -> Result<Option<ModelEvent>, ModelProtocolError> {
            if let Some(error) = self.error.take() {
                return Err(error);
            }
            match self.events.next() {
                Some(event) => Ok(Some(event)),
                None => match self.abort.take() {
                    Some(abort) => {
                        abort.cancel(CancelReason::User);
                        Err(ModelProtocolError::new(
                            ModelErrorCode::ModelRequestCancelled,
                            "aborted",
                            None,
                        ))
                    }
                    None => Ok(None),
                },
            }
        }
    }

    impl Model for ScriptedModel {
        fn provider_id(&self) -> &ModelProviderId {
            self.base.provider_id()
        }
        fn model_id(&self) -> &ModelId {
            self.base.model_id()
        }
        fn properties(&self) -> &ModelProperties {
            self.base.properties()
        }
        fn option_specs(&self) -> &ModelOptionSpecs {
            self.base.option_specs()
        }
        fn options(&self) -> &ModelOptions {
            self.base.options()
        }
        fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
            Box::new(ScriptedModel {
                base: self.base.bind(options),
                script: Arc::clone(&self.script),
                requests: Arc::clone(&self.requests),
                abort: self.abort.clone(),
                received: Arc::clone(&self.received),
                on_first_stream: self.on_first_stream.clone(),
            })
        }
        fn generate_text(
            &self,
            request: &ModelRequest,
            invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            self.base.generate_text(request, invocation)
        }
        fn stream_text(
            &self,
            request: &ModelRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            let summary = request
                .messages
                .iter()
                .map(|message| summarize(&serde_json::to_value(message).expect("serializes")))
                .collect();
            self.received
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(Value::Array(summary));
            let index = self.requests.fetch_add(1, Ordering::SeqCst);
            if index == 0
                && let Some(hook) = &self.on_first_stream
            {
                hook();
            }
            let step = self.script.get(index).cloned().unwrap_or_default();
            // A step `[{ "error": { "code", "message" } }]` throws as the probe's `step.error`.
            let error = step
                .first()
                .and_then(|event| event.get("error"))
                .map(|error| {
                    ModelProtocolError::new(
                        serde_json::from_value(error["code"].clone()).expect("a model error code"),
                        error["message"].as_str().unwrap_or(""),
                        None,
                    )
                });
            let events = match error {
                Some(_) => Vec::new(),
                None => step
                    .into_iter()
                    .map(|event| serde_json::from_value(event).expect("a scripted event parses"))
                    .collect::<Vec<ModelEvent>>(),
            };
            Ok(Box::new(ScriptedStream {
                events: events.into_iter(),
                abort: self.abort.clone(),
                error,
            }))
        }
    }

    struct EventTypes(Mutex<Vec<String>>);

    impl SessionEventSink for EventTypes {
        fn on_session_event(&self, event: &SessionEvent) {
            self.0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(event_type(event));
        }
    }

    fn event_type(event: &SessionEvent) -> String {
        serde_json::to_value(event.type_)
            .ok()
            .and_then(|value| value.as_str().map(String::from))
            .unwrap_or_default()
    }

    fn text_step(text: &str) -> Vec<Value> {
        vec![
            json!({ "type": "text_start", "id": "txt" }),
            json!({ "type": "text_delta", "id": "txt", "text": text }),
            json!({ "type": "text_end", "id": "txt" }),
            json!({ "type": "finish", "finishReason": "stop",
                    "usage": { "inputTokens": 10, "outputTokens": 5 } }),
        ]
    }

    struct Outcome {
        result: Result<TurnResult, RuntimeError>,
        /// The results of the prompts after the first (`run_prompts`).
        later_results: Vec<Result<TurnResult, RuntimeError>>,
        /// The steer result (`run_prompts` with `steer`).
        steer: Option<Value>,
        requests: usize,
        received: Vec<Value>,
        event_types: Vec<String>,
        messages: Vec<(String, Vec<String>)>,
        store: Arc<RecordingSessionStore>,
    }

    /// The probe's `run(label, steps, abortMidStream)`.
    fn run(script: Vec<Vec<Value>>, abort_mid_stream: bool) -> Outcome {
        run_prompts(script, abort_mid_stream, &["Say hello."], None)
    }

    /// The probe's `run(label, steps, abortMidStream, prompts, steer)`: one runtime, one
    /// `executeTurn` per prompt in order; with `steer`, `steerTurn(steer)` is called when the
    /// first stream opens and its result is kept.
    fn run_prompts(
        script: Vec<Vec<Value>>,
        abort_mid_stream: bool,
        prompts: &[&str],
        steer: Option<&str>,
    ) -> Outcome {
        run_driven(script, abort_mid_stream, prompts, steer, false)
    }

    /// [`run_prompts`]; with `queued`, the probe's `queue` case: every prompt is one prompt
    /// command (`cmd-N`, priority next, created at 0, trace `trace-queue`) enqueued back to
    /// back through `enqueue_runtime_command`, then each command's promise is awaited in order.
    fn run_driven(
        script: Vec<Vec<Value>>,
        abort_mid_stream: bool,
        prompts: &[&str],
        steer: Option<&str>,
        queued: bool,
    ) -> Outcome {
        let runtime_slot: Arc<std::sync::OnceLock<std::sync::Weak<AgentRuntime>>> =
            Arc::new(std::sync::OnceLock::new());
        let steer_result: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
        let on_first_stream = steer.map(|input| {
            let input = input.to_string();
            let slot = Arc::clone(&runtime_slot);
            let kept = Arc::clone(&steer_result);
            Arc::new(move || {
                let runtime = slot
                    .get()
                    .and_then(std::sync::Weak::upgrade)
                    .expect("the runtime is set before the turn");
                let result = crate::runtime::methods::steering::steer_turn(
                    &runtime,
                    crate::runtime::internal_methods::SteerInputArg::Text(input.clone()),
                )
                .map(|result| serde_json::to_value(result).expect("serializes"))
                .unwrap_or_else(|error| json!({ "thrown": error.message() }));
                *kept.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(result);
            }) as FirstStreamHook
        });
        let (store, port) = RecordingSessionStore::new_port();
        let abort = CancelToken::new();
        let requests = Arc::new(AtomicUsize::new(0));
        let received: Received = Arc::new(Mutex::new(Vec::new()));
        let script: Script = Arc::new(script);
        let factory_requests = Arc::clone(&requests);
        let factory_received = Arc::clone(&received);
        let factory_abort = abort_mid_stream.then(|| abort.clone());
        let mut deps = test_deps();
        deps.session_store = Some(port);
        deps.model_factory = Arc::new(move |input| {
            Ok(Arc::new(ScriptedModel {
                base: Box::new(TestRuntimeModel::new(&input.selection)),
                script: Arc::clone(&script),
                requests: Arc::clone(&factory_requests),
                abort: factory_abort.clone(),
                received: Arc::clone(&factory_received),
                on_first_stream: on_first_stream.clone(),
            }) as Arc<dyn Model>)
        });
        let runtime = test_runtime_with(
            AgentRuntimeConfig {
                title_generation: Some(TitleGenerationConfig {
                    enabled: Some(false),
                    ..Default::default()
                }),
                model_streaming: Some(ModelStreamingMode::On),
                ..Default::default()
            },
            deps,
        );
        let _ = runtime_slot.set(Arc::downgrade(&runtime));
        let sink = Arc::new(EventTypes(Mutex::new(Vec::new())));
        let _unsubscribe = subscribe_events(&runtime, sink.clone());
        let mut results = if queued {
            let deferreds = prompts
                .iter()
                .enumerate()
                .map(|(index, prompt)| {
                    let (resolver, deferred) = zc_rt::deferred();
                    crate::runtime::methods::runtime_command_queue::enqueue_runtime_command(
                        &runtime,
                        crate::runtime::command_queue::RuntimeCommand::Prompt(Box::new(
                            crate::runtime::command_queue::PromptRuntimeCommand {
                                base: crate::runtime::command_queue::RuntimeCommandBase {
                                    off_peak_execution_id: None,
                                    created_at: 0,
                                    id: format!("cmd-{}", index + 1),
                                    priority:
                                        crate::runtime::command_queue::RuntimeCommandPriority::Next,
                                    trace_context: TraceContext::new("trace-queue"),
                                },
                                attachments: None,
                                input: prompt.to_string(),
                                options: Some(ExecuteTurnOptions {
                                    base: ExecuteTurnOptionsBase {
                                        abort_signal: Some(abort.clone()),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                }),
                                start_reservation: None,
                                reject: resolver.clone(),
                                resolve: resolver,
                            },
                        )),
                    );
                    deferred
                })
                .collect::<Vec<_>>();
            deferreds
                .into_iter()
                .map(|deferred| {
                    deferred
                        .wait(&CancelToken::new())
                        .expect("the command's promise settles")
                })
                .collect::<Vec<_>>()
        } else {
            prompts
                .iter()
                .map(|prompt| {
                    execute_turn(
                        &runtime,
                        prompt,
                        None,
                        Some(ExecuteTurnOptions {
                            base: ExecuteTurnOptionsBase {
                                abort_signal: Some(abort.clone()),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    )
                })
                .collect::<Vec<_>>()
        };
        let result = results.remove(0);
        let event_types = sink
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        let messages = store
            .messages(&test_session_id())
            .expect("the recording store lists messages")
            .into_iter()
            .map(|message| {
                let info = serde_json::to_value(&message.info).expect("a message serializes");
                let parts = message
                    .parts
                    .iter()
                    .map(|part| {
                        let part = serde_json::to_value(part).expect("a part serializes");
                        match part["type"].as_str().unwrap_or_default() {
                            "text" => format!("text:{}", part["text"].as_str().unwrap_or("")),
                            "tool" => format!(
                                "tool:{}:{}:{}",
                                part["tool"].as_str().unwrap_or(""),
                                part["state"]["status"].as_str().unwrap_or(""),
                                serde_json::to_string(
                                    part["state"].get("output").unwrap_or(&Value::Null)
                                )
                                .unwrap_or_default()
                            ),
                            other => other.to_string(),
                        }
                    })
                    .collect();
                (info["role"].as_str().unwrap_or("").to_string(), parts)
            })
            .collect();
        let received = received
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        Outcome {
            result,
            later_results: results,
            steer: steer_result
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .take(),
            requests: requests.load(Ordering::SeqCst),
            received,
            event_types,
            messages,
            store,
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    fn message(role: &str, parts: &[&str]) -> (String, Vec<String>) {
        (role.to_string(), strings(parts))
    }

    fn projection_row(result: &TurnResult) -> Value {
        let projection = serde_json::to_value(&result.projection).expect("projection serializes");
        json!([
            projection["status"],
            projection["mode"],
            projection["turnCount"],
            projection["totalTokenCount"],
            projection["contextUsed"],
            projection["currentTurnId"] == json!(result.turn_id),
        ])
    }

    fn usage(requests: i64, input: i64, output: i64) -> Value {
        json!({
            "source": "provider", "modelRequestCount": requests, "inputTokens": input,
            "outputTokens": output, "totalTokens": input + output, "cacheReadTokens": 0,
            "cacheWriteTokens": 0, "reasoningTokens": 0, "webFetchRequests": 0,
            "webSearchRequests": 0
        })
    }

    #[test]
    fn a_plain_turn_answers_one_text() {
        let outcome = run(vec![text_step("Hello there.")], false);
        let result = outcome.result.expect("the plain turn resolves");
        assert_eq!(result.response, "Hello there.");
        assert_eq!(json!(result.usage), usage(1, 10, 5));
        assert_eq!(
            result.events.iter().map(event_type).collect::<Vec<_>>(),
            strings(&[
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        assert_eq!(
            projection_row(&result),
            json!(["idle", "build", 1, 15, 15, true])
        );
        assert_eq!(outcome.requests, 1);
        assert_eq!(
            outcome.event_types,
            strings(&[
                "session_title_updated",
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        let answer = ["step-start", "text:Hello there.", "step-finish"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:Say hello."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &answer),
                message("assistant", &answer),
                message("assistant", &answer),
            ]
        );
        assert_eq!(
            outcome.store.read_todos(&test_session_id()).expect("reads"),
            []
        );
    }

    #[test]
    fn a_turn_with_a_todo_write_call_runs_the_tool_and_answers() {
        let tool_step = vec![
            json!({ "type": "tool_call", "toolCall": { "id": "call-1", "name": "TodoWrite",
                "input": { "todos": [
                    { "content": "Greet", "status": "in_progress", "priority": "high" }
                ] } } }),
            json!({ "type": "finish", "finishReason": "tool-calls",
                    "usage": { "inputTokens": 10, "outputTokens": 5 } }),
        ];
        let outcome = run(vec![tool_step, text_step("Done.")], false);
        let result = outcome.result.expect("the tool turn resolves");
        assert_eq!(result.response, "Done.");
        assert_eq!(json!(result.usage), usage(2, 20, 10));
        assert_eq!(
            result.events.iter().map(event_type).collect::<Vec<_>>(),
            strings(&[
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "streaming_tool_ledger_updated",
                "tool_call_scheduled",
                "streaming_tool_ledger_updated",
                "streaming_tool_ledger_updated",
                "tool_batch_complete",
                "stream_recovery_anchor_created",
                "streaming_tool_ledger_updated",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        assert_eq!(
            projection_row(&result),
            json!(["idle", "build", 1, 30, 15, true])
        );
        assert_eq!(outcome.requests, 2);
        assert_eq!(
            outcome.event_types,
            strings(&[
                "session_title_updated",
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "streaming_tool_ledger_updated",
                "tool_call_scheduled",
                "streaming_tool_ledger_updated",
                "streaming_tool_ledger_updated",
                "tool_call_started",
                "tool_call_result",
                "tool_batch_complete",
                "stream_recovery_anchor_created",
                "streaming_tool_ledger_updated",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        let output = concat!(
            r#""{\"oldTodos\":[],\"todos\":[{\"content\":\"Greet\",\"status\":\"in_progress\","#,
            r#"\"priority\":\"high\"}],\"summary\":{\"total\":1,\"pending\":0,\"inProgress\":1,"#,
            r#"\"completed\":0}}""#
        );
        let completed = format!("tool:TodoWrite:completed:{output}");
        let tool_parts = [
            "step-start",
            "tool:TodoWrite:pending:null",
            "tool:TodoWrite:running:null",
            completed.as_str(),
            "step-finish",
        ];
        let answer = ["step-start", "text:Done.", "step-finish"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:Say hello."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &tool_parts),
                message("assistant", &tool_parts),
                message("assistant", &answer),
                message("assistant", &answer),
                message("assistant", &answer),
            ]
        );
        assert_eq!(
            json!(outcome.store.read_todos(&test_session_id()).expect("reads")),
            json!([{ "content": "Greet", "status": "in_progress", "priority": "high" }])
        );
    }

    #[test]
    fn an_abort_while_the_stream_is_open_cancels_the_turn() {
        let partial = vec![
            json!({ "type": "text_start", "id": "txt" }),
            json!({ "type": "text_delta", "id": "txt", "text": "partial" }),
        ];
        let outcome = run(vec![partial], true);
        let error = match outcome.result {
            Ok(_) => panic!("the cancelled turn must reject"),
            Err(error) => error,
        };
        assert_eq!(
            (error.name(), error.message(), error.code()),
            (
                "Error",
                "Turn was cancelled.".to_string(),
                Some("TURN_CANCELLED")
            )
        );
        assert_eq!(outcome.requests, 1);
        assert_eq!(
            outcome.event_types,
            strings(&[
                "session_title_updated",
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "turn_complete",
            ])
        );
        let partial_parts = ["step-start", "text:partial"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:Say hello."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &partial_parts),
                message("assistant", &partial_parts),
            ]
        );
        assert_eq!(
            outcome.store.read_todos(&test_session_id()).expect("reads"),
            []
        );
    }

    /// Case (d), rows `two.*` (tenth run): two prompts on one runtime; the second request
    /// carries the first turn's prompt and answer before the new prompt.
    #[test]
    fn two_prompts_in_a_row_carry_the_first_turn_into_the_second_request() {
        let outcome = run_prompts(
            vec![text_step("First answer."), text_step("Second answer.")],
            false,
            &["Say hello.", "Say it again."],
            None,
        );
        let turn_events = strings(&[
            "turn_started",
            "model_request",
            "model_streaming",
            "model_streaming",
            "model_streaming",
            "model_streaming",
            "model_complete",
            "turn_complete",
        ]);
        let first = outcome.result.expect("the first turn resolves");
        assert_eq!(first.response, "First answer.");
        assert_eq!(json!(first.usage), usage(1, 10, 5));
        assert_eq!(
            first.events.iter().map(event_type).collect::<Vec<_>>(),
            turn_events
        );
        assert_eq!(
            projection_row(&first),
            json!(["idle", "build", 1, 15, 15, true])
        );
        assert_eq!(outcome.later_results.len(), 1);
        let second = match outcome.later_results.into_iter().next() {
            Some(Ok(result)) => result,
            Some(Err(error)) => panic!("the second turn rejected: {error}"),
            None => panic!("the second turn ran"),
        };
        assert_eq!(second.response, "Second answer.");
        assert_eq!(json!(second.usage), usage(1, 10, 5));
        assert_eq!(
            second.events.iter().map(event_type).collect::<Vec<_>>(),
            turn_events
        );
        assert_eq!(
            projection_row(&second),
            json!(["idle", "build", 2, 30, 15, true])
        );
        assert_eq!(outcome.requests, 2);
        let listing = format!("<system-reminder>\n{AGENT_LISTING}\n</system-reminder>");
        let head = json!([
            ["system", "system:42"],
            ["system", "system:1211"],
            ["system", "system:5242"],
            ["user", listing],
            ["user", "Say hello."]
        ]);
        let mut second_request = head.as_array().cloned().unwrap_or_default();
        second_request.push(json!(["assistant", "First answer."]));
        second_request.push(json!(["user", "Say it again."]));
        assert_eq!(outcome.received, vec![head, Value::Array(second_request)]);
        let mut sink_events = strings(&["session_title_updated"]);
        sink_events.extend(turn_events.iter().cloned());
        sink_events.extend(turn_events.iter().cloned());
        assert_eq!(outcome.event_types, sink_events);
        let first_answer = ["step-start", "text:First answer.", "step-finish"];
        let second_answer = ["step-start", "text:Second answer.", "step-finish"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:Say hello."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &first_answer),
                message("assistant", &first_answer),
                message("assistant", &first_answer),
                message("user", &["text:Say it again."]),
                message("assistant", &second_answer),
                message("assistant", &second_answer),
                message("assistant", &second_answer),
            ]
        );
        assert_eq!(
            outcome.store.read_todos(&test_session_id()).expect("reads"),
            []
        );
    }

    /// Case (e), rows `steer.*` (tenth run): `steerTurn("Also say bye.")` while the first
    /// stream is open is queued (queue length 1, sink `turn_steer_queued` after
    /// `model_request`); the model's step ends with `stop`, so the turn answers with one
    /// request and the steered input never reaches the model in this turn.
    #[test]
    fn a_steered_input_while_the_stream_is_open_is_queued() {
        let outcome = run_prompts(
            vec![text_step("Hello."), text_step("Bye.")],
            false,
            &["Say hello."],
            Some("Also say bye."),
        );
        let mut steer = outcome.steer.clone().expect("the steer ran");
        assert!(
            steer["pendingInputId"]
                .as_str()
                .is_some_and(|id| id.starts_with("pending_turn_"))
        );
        steer["pendingInputId"] = json!("<pending-input-id>");
        let result = outcome.result.expect("the steered turn resolves");
        assert_eq!(steer["turnId"], json!(result.turn_id));
        steer["turnId"] = json!("<turn-id>");
        assert_eq!(
            steer,
            json!({ "kind": "queued", "pendingInputId": "<pending-input-id>",
                    "queueLength": 1, "turnId": "<turn-id>" })
        );
        assert_eq!(result.response, "Hello.");
        assert_eq!(json!(result.usage), usage(1, 10, 5));
        let turn_events = [
            "turn_started",
            "model_request",
            "model_streaming",
            "model_streaming",
            "model_streaming",
            "model_streaming",
            "model_complete",
            "turn_complete",
        ];
        assert_eq!(
            result.events.iter().map(event_type).collect::<Vec<_>>(),
            strings(&turn_events)
        );
        assert_eq!(
            projection_row(&result),
            json!(["idle", "build", 1, 15, 15, true])
        );
        assert_eq!(outcome.requests, 1);
        let listing = format!("<system-reminder>\n{AGENT_LISTING}\n</system-reminder>");
        assert_eq!(
            outcome.received,
            vec![json!([
                ["system", "system:42"],
                ["system", "system:1211"],
                ["system", "system:5242"],
                ["user", listing],
                ["user", "Say hello."]
            ])]
        );
        assert_eq!(
            outcome.event_types,
            strings(&[
                "session_title_updated",
                "turn_started",
                "model_request",
                "turn_steer_queued",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        let answer = ["step-start", "text:Hello.", "step-finish"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:Say hello."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &answer),
                message("assistant", &answer),
                message("assistant", &answer),
            ]
        );
        assert_eq!(
            outcome.store.read_todos(&test_session_id()).expect("reads"),
            []
        );
    }

    /// Case (f), rows `badtool.*` (tenth run): TodoWrite with `todos: "not a list"`; the
    /// model's second request carries the input validation error as the tool message, the
    /// sink shows `tool_call_error`, the tool part ends `error`, the turn answers.
    #[test]
    fn a_tool_call_with_invalid_input_returns_the_validation_error_to_the_model() {
        let tool_step = vec![
            json!({ "type": "tool_call", "toolCall": { "id": "call-1", "name": "TodoWrite",
                "input": { "todos": "not a list" } } }),
            json!({ "type": "finish", "finishReason": "tool-calls",
                    "usage": { "inputTokens": 10, "outputTokens": 5 } }),
        ];
        let outcome = run_prompts(
            vec![tool_step, text_step("Sorry.")],
            false,
            &["Say hello."],
            None,
        );
        let result = outcome.result.expect("the turn resolves");
        assert_eq!(result.response, "Sorry.");
        assert_eq!(json!(result.usage), usage(2, 20, 10));
        assert_eq!(
            result.events.iter().map(event_type).collect::<Vec<_>>(),
            strings(&[
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "streaming_tool_ledger_updated",
                "tool_call_scheduled",
                "streaming_tool_ledger_updated",
                "streaming_tool_ledger_updated",
                "tool_batch_complete",
                "stream_recovery_anchor_created",
                "streaming_tool_ledger_updated",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        assert_eq!(
            projection_row(&result),
            json!(["idle", "build", 1, 30, 15, true])
        );
        assert_eq!(outcome.requests, 2);
        let listing = format!("<system-reminder>\n{AGENT_LISTING}\n</system-reminder>");
        let head = json!([
            ["system", "system:42"],
            ["system", "system:1211"],
            ["system", "system:5242"],
            ["user", listing],
            ["user", "Say hello."]
        ]);
        let mut second = head.as_array().cloned().unwrap_or_default();
        second.push(json!(["assistant", "", "call:TodoWrite"]));
        second.push(json!([
            "tool",
            concat!(
                "<tool_use_error>InputValidationError: TodoWrite failed due to the following ",
                "issue:\nThe parameter `todos` type is expected as `array` but provided as ",
                "`string`</tool_use_error>"
            )
        ]));
        assert_eq!(outcome.received, vec![head, Value::Array(second)]);
        assert_eq!(
            outcome.event_types,
            strings(&[
                "session_title_updated",
                "turn_started",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "streaming_tool_ledger_updated",
                "tool_call_scheduled",
                "streaming_tool_ledger_updated",
                "streaming_tool_ledger_updated",
                "tool_call_error",
                "tool_batch_complete",
                "stream_recovery_anchor_created",
                "streaming_tool_ledger_updated",
                "model_request",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_streaming",
                "model_complete",
                "turn_complete",
            ])
        );
        let tool_parts = [
            "step-start",
            "tool:TodoWrite:pending:null",
            "tool:TodoWrite:running:null",
            "tool:TodoWrite:error:null",
            "step-finish",
        ];
        let answer = ["step-start", "text:Sorry.", "step-finish"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:Say hello."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &tool_parts),
                message("assistant", &tool_parts),
                message("assistant", &answer),
                message("assistant", &answer),
                message("assistant", &answer),
            ]
        );
        assert_eq!(
            outcome.store.read_todos(&test_session_id()).expect("reads"),
            []
        );
    }

    /// Case (g), rows `ratelimit.*` and `badrequest.*` (tenth run): the scripted stream
    /// throws a `ModelProtocolError` before its first event. The original's runtime has no
    /// retry of its own over the model (the retry budget belongs to the provider transport):
    /// a rate limit and an invalid request both fail the turn with one request.
    #[test]
    fn a_model_error_fails_the_turn_without_a_runtime_retry() {
        for (code, text) in [
            ("model_rate_limited", "rate limited"),
            ("invalid_model_request", "bad request"),
        ] {
            let failing = vec![json!({ "error": { "code": code, "message": text } })];
            let outcome = run_prompts(
                vec![failing, text_step("never")],
                false,
                &["Say hello."],
                None,
            );
            let error = match outcome.result {
                Ok(_) => panic!("{code}: the turn must reject"),
                Err(error) => error,
            };
            assert_eq!(
                (error.name(), error.message(), error.code()),
                (
                    "Error",
                    "Turn execution failed".to_string(),
                    Some("UNKNOWN_ERROR")
                ),
                "{code}"
            );
            assert_eq!(outcome.requests, 1, "{code}");
            assert_eq!(
                outcome.event_types,
                strings(&[
                    "session_title_updated",
                    "turn_started",
                    "model_request",
                    "turn_error",
                ]),
                "{code}"
            );
            assert_eq!(
                outcome.messages,
                vec![
                    message("user", &["text:Say hello."]),
                    message("user", &[&format!("text:{AGENT_LISTING}")]),
                    message("assistant", &["step-start"]),
                    message("assistant", &["step-start"]),
                ],
                "{code}"
            );
        }
    }

    /// Case (h), rows `queue.*` (tenth run): two prompt commands enqueued back to back are
    /// drained in order; the second turn sees the first in its request.
    #[test]
    fn two_queued_prompt_commands_drain_in_order() {
        let outcome = run_driven(
            vec![text_step("One."), text_step("Two."), text_step("never")],
            false,
            &["First.", "Second."],
            None,
            true,
        );
        let first = outcome.result.expect("cmd-1 resolves");
        assert_eq!(first.response, "One.");
        let projection = serde_json::to_value(&first.projection).expect("serializes");
        assert_eq!(
            json!([projection["turnCount"], projection["totalTokenCount"]]),
            json!([1, 15])
        );
        let second = match outcome.later_results.into_iter().next() {
            Some(Ok(result)) => result,
            Some(Err(error)) => panic!("cmd-2 rejected: {error}"),
            None => panic!("cmd-2 ran"),
        };
        assert_eq!(second.response, "Two.");
        let projection = serde_json::to_value(&second.projection).expect("serializes");
        assert_eq!(
            json!([projection["turnCount"], projection["totalTokenCount"]]),
            json!([2, 30])
        );
        assert_eq!(outcome.requests, 2);
        let listing = format!("<system-reminder>\n{AGENT_LISTING}\n</system-reminder>");
        let head = json!([
            ["system", "system:42"],
            ["system", "system:1211"],
            ["system", "system:5242"],
            ["user", listing],
            ["user", "First."]
        ]);
        let mut second_request = head.as_array().cloned().unwrap_or_default();
        second_request.push(json!(["assistant", "One."]));
        second_request.push(json!(["user", "Second."]));
        assert_eq!(outcome.received, vec![head, Value::Array(second_request)]);
        let turn_events = [
            "turn_started",
            "model_request",
            "model_streaming",
            "model_streaming",
            "model_streaming",
            "model_streaming",
            "model_complete",
            "turn_complete",
        ];
        let mut sink_events = strings(&["session_title_updated"]);
        sink_events.extend(strings(&turn_events));
        sink_events.extend(strings(&turn_events));
        assert_eq!(outcome.event_types, sink_events);
        let one = ["step-start", "text:One.", "step-finish"];
        let two = ["step-start", "text:Two.", "step-finish"];
        assert_eq!(
            outcome.messages,
            vec![
                message("user", &["text:First."]),
                message("user", &[&format!("text:{AGENT_LISTING}")]),
                message("assistant", &one),
                message("assistant", &one),
                message("assistant", &one),
                message("user", &["text:Second."]),
                message("assistant", &two),
                message("assistant", &two),
                message("assistant", &two),
            ]
        );
        assert_eq!(
            outcome.store.read_todos(&test_session_id()).expect("reads"),
            []
        );
    }
}
