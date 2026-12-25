//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-model.ts` (218 lines): the
//! model selection a submission carries (admission, publication, persistence) and the model a
//! turn runs on.
//!
//! Mapping: the two module-level `WeakMap`s keyed by the runtime are process-wide maps keyed by
//! the runtime's address (as in methods/events.rs); [`turn_model_state_delete`] forgets a runtime
//! (the `WeakMap` forgetting a collected runtime; R-T10-1 asks lane t5 to call it from `Drop`).
//! The chained `persisted` promise of an admission is a `SharedPromise` resolved after the
//! previous admission's promise settled and this selection was saved; every waiter clones it.
//! `TurnInputIntentMetadata.admissionSeq` is an `i64` in the contracts, so
//! `Number.isFinite(admissionSeq)` is always true here. The `Pick<ModelExecutionContext, ..>`
//! parameter of `acceptSubmissionModelSelection` is [`AcceptSubmissionModelExecution`], whose
//! `selection_scope` is optional as in the original (types.rs declares the context's field as
//! required, R-T10-2). `persistRuntimeModelSelection` never rejects (it catches the store's
//! error and logs it); it returns `Result` because its callers (events.rs) chain it with `?`.
//!
//! In `createTurnModel` the refresh hook's trace context is the runtime's root trace: the
//! original reads `getCurrentModelInvocationContext()?.traceContext`, an `AsyncLocalStorage`
//! the port does not have (deps.rs, decision C1), so the fallback is always taken. The hook is
//! built per request from the model handle as `createRuntimeModel` returned it.
//!
//! [`apply_submission_execution_state`] calls lane t11's
//! `crate::runtime::methods::steering::emit_model_selected` (the original defines
//! `emitModelSelected` in steering.ts, not model.ts).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_port::TurnInputIntentMetadata;
use zc_contracts::interfaces::session_store_port::{
    EntryTime, SESSION_ENTRY_MODEL_SELECTION, SessionEntryInfo, SessionStoreOptionalMethod,
};
use zc_contracts::logging::logger::LogContext;
use zc_contracts::model::index::ModelRetryBudget;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;
use zc_shared::model_selection::ModelSelection;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::config::on_runtime::{
    get_session_model_selection, set_session_model_selection,
};
use crate::runtime::model_selection::clone_model_selection;
use crate::runtime::off_peak::runtime::{accept_off_peak_user_takeover, selection_for_persistence};
use crate::runtime::types::{
    ModelExecutionContext, ModelExecutionSelectionFallback, ModelExecutionSelectionScope,
    RuntimeError, SharedPromise,
};

use crate::runtime::execution_state::{
    ExecutionStateChangeCause, ExecutionStateChangeInput, ExecutionStateChangeSource,
    apply_runtime_execution_state,
};
use crate::runtime::internal_methods::EmitModelSelectedOptions;
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::runtime_model::{
    CreateRuntimeModelInput, create_runtime_model, with_model_invocation_context,
};
use crate::runtime::methods::steering::emit_model_selected;
use zc_contracts::model::invocation_context::{ModelInvocationContext, ModelRequestDependencies};
use zc_contracts::model::model::{Model, ModelRequest};

/// The key of a runtime in the process-wide maps below (the original's `WeakMap` key).
fn runtime_key(runtime: &AgentRuntime) -> usize {
    runtime as *const AgentRuntime as usize
}

/// One entry of `selectionAdmissions`.
#[derive(Clone)]
struct SelectionAdmission {
    sequence: i64,
    command_id: String,
    persisted: SharedPromise<Result<(), RuntimeError>>,
}

/// `selectionAdmissions`.
fn selection_admissions() -> &'static Mutex<HashMap<usize, SelectionAdmission>> {
    static ADMISSIONS: OnceLock<Mutex<HashMap<usize, SelectionAdmission>>> = OnceLock::new();
    ADMISSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `publishedSelections`: only the display boundary before and after `ModelSelected`; it takes
/// no part in model choice, continuation or persistence. A present key with `None` is the
/// original's `set(runtime, undefined)`.
fn published_selections() -> &'static Mutex<HashMap<usize, Option<ModelSelection>>> {
    static PUBLISHED: OnceLock<Mutex<HashMap<usize, Option<ModelSelection>>>> = OnceLock::new();
    PUBLISHED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Removes the runtime's entries of both maps (the `WeakMap`s forget a collected runtime).
pub fn turn_model_state_delete(runtime: &AgentRuntime) {
    let key = runtime_key(runtime);
    selection_admissions()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
    published_selections()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
}

/// Whether the maps hold an entry under this address (for the test of the runtime's `Drop`).
#[cfg(test)]
pub(crate) fn turn_model_state_holds(address: usize) -> [bool; 2] {
    [
        selection_admissions()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&address),
        published_selections()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&address),
    ]
}

/// `captureHighspeedFallbackSelection(runtime, execution)`: pins the old session candidate
/// first, then admits the user's selection; when the declared target fails, the original
/// session model is still there to fall back to.
pub fn capture_highspeed_fallback_selection(
    runtime: &AgentRuntime,
    execution: Option<ModelExecutionContext>,
) -> Option<ModelExecutionContext> {
    let execution = execution?;
    if execution.selection_fallback.is_none() {
        return Some(execution);
    }
    Some(ModelExecutionContext {
        highspeed_fallback_selection: get_session_model_selection(runtime),
        ..execution
    })
}

/// `recordPublishedModelSelection(runtime, selection)`.
pub fn record_published_model_selection(runtime: &AgentRuntime, selection: &ModelSelection) {
    published_selections()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(runtime_key(runtime), Some(clone_model_selection(selection)));
}

/// The `modelExecution` parameter of `acceptSubmissionModelSelection`:
/// `Pick<ModelExecutionContext, "selectionScope" | "selectionFallback"> &
/// { highspeedFallbackSelection?: ModelSelection }`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AcceptSubmissionModelExecution {
    /// `selectionScope`.
    pub selection_scope: Option<ModelExecutionSelectionScope>,
    /// `selectionFallback`.
    pub selection_fallback: Option<ModelExecutionSelectionFallback>,
    /// `highspeedFallbackSelection`.
    pub highspeed_fallback_selection: Option<ModelSelection>,
}

/// `acceptSubmissionModelSelection(runtime, intent, traceContext, modelExecution?)`: the serial
/// admission sequence decides the continuation's selection; a queue consumer only runs its own
/// snapshot and can never write back over a newer selection. Returns after the admission's
/// save settled (the original's returned promise, awaited).
pub fn accept_submission_model_selection(
    runtime: &AgentRuntime,
    intent: Option<&TurnInputIntentMetadata>,
    _trace_context: &TraceContext,
    model_execution: Option<&AcceptSubmissionModelExecution>,
) -> Result<(), RuntimeError> {
    let selection = match model_execution {
        Some(execution)
            if execution.selection_scope == Some(ModelExecutionSelectionScope::Execution) =>
        {
            execution
                .selection_fallback
                .as_ref()
                .and_then(|fallback| fallback.target.clone())
                .or_else(|| execution.highspeed_fallback_selection.clone())
        }
        _ => intent.and_then(|intent| intent.model_selection.clone()),
    };
    let (Some(selection), Some(intent)) = (selection, intent) else {
        return Ok(());
    };
    let key = runtime_key(runtime);
    let previous = selection_admissions()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&key)
        .cloned();
    if let Some(previous) = &previous
        && (previous.command_id == intent.source_command_id
            || intent.admission_seq <= previous.sequence)
    {
        return wait_persisted(&previous.persisted);
    }
    let previous_selection = get_session_model_selection(runtime);
    published_selections()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .entry(key)
        .or_insert(previous_selection);
    let applied_selection = clone_model_selection(&selection);
    set_session_model_selection(runtime, Some(applied_selection.clone()));
    accept_off_peak_user_takeover(runtime);
    // Saves are serialised so that an old asynchronous write never lands after a newer
    // selection; no second input queue is introduced.
    let persisted = SharedPromise::new();
    selection_admissions()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(
            key,
            SelectionAdmission {
                sequence: intent.admission_seq,
                command_id: intent.source_command_id.clone(),
                persisted: persisted.clone(),
            },
        );
    let outcome = previous
        .map_or(Ok(()), |previous| wait_persisted(&previous.persisted))
        .and_then(|()| {
            // The entry of a new session is written by `ensureSessionPersisted` when it is
            // created, so that no write fails on the foreign key first.
            if runtime.lock().session_persisted {
                persist_runtime_model_selection(runtime, &applied_selection)
            } else {
                Ok(())
            }
        });
    persisted.resolve(outcome.clone());
    outcome
}

/// Waits for a stored admission promise (never cancelled: the original awaits it plainly).
fn wait_persisted(persisted: &SharedPromise<Result<(), RuntimeError>>) -> Result<(), RuntimeError> {
    persisted.wait(&CancelToken::new())?
}

/// The input of [`resolve_execution_model_retry_budget`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResolveExecutionModelRetryBudgetInput<'a> {
    /// `selection`.
    pub selection: Option<&'a ModelSelection>,
    /// `selectionFallback`.
    pub selection_fallback: Option<&'a ModelExecutionSelectionFallback>,
}

/// `resolveExecutionModelRetryBudget(input)`: an execution handle with a fallback declaration
/// whose selection points at the declared provider is allowed exactly one physical request; on
/// failure the core falls back to the session model and continues the turn (spec section 2.2,
/// "accelerated requests: 0 retries"). Every other handle returns `None` and keeps the default
/// budget of its task type.
pub fn resolve_execution_model_retry_budget(
    input: ResolveExecutionModelRetryBudgetInput<'_>,
) -> Option<ModelRetryBudget> {
    let (Some(selection), Some(selection_fallback)) = (input.selection, input.selection_fallback)
    else {
        return None;
    };
    (selection.provider_id == selection_fallback.provider_id)
        .then_some(ModelRetryBudget::SingleAttempt)
}

/// The options of [`create_turn_model`].
#[derive(Clone, Default)]
pub struct CreateTurnModelOptions {
    /// `selection`.
    pub selection: Option<ModelSelection>,
    /// `requestDependencies`.
    pub request_dependencies: Option<ModelRequestDependencies>,
    /// `retryBudget`.
    pub retry_budget: Option<ModelRetryBudget>,
}

/// `createTurnModel(runtime, options = {})`.
pub fn create_turn_model(
    runtime: &AgentRuntime,
    options: CreateTurnModelOptions,
) -> Result<Arc<dyn Model>, RuntimeError> {
    let selection = options
        .selection
        .or_else(|| get_session_model_selection(runtime));
    let model = create_runtime_model(
        runtime,
        CreateRuntimeModelInput {
            selection,
            request_dependencies: options.request_dependencies,
            scope: None,
            retry_budget: options.retry_budget,
        },
    )?;
    let runtime_weak = runtime.weak();
    let inner = Arc::clone(&model);
    Ok(with_model_invocation_context(
        model,
        Arc::new(move |request: &ModelRequest| {
            let Some(runtime) = runtime_weak.upgrade() else {
                return ModelInvocationContext::default();
            };
            let trace_context = runtime.lock().root_trace_context.clone();
            ModelInvocationContext {
                refresh_runtime_headers_before_attempt:
                    create_refresh_runtime_headers_before_model_attempt(
                        &runtime,
                        CreateRefreshRuntimeHeadersInput {
                            abort_signal: request.cancel.clone(),
                            model: inner.as_ref(),
                            trace_context,
                        },
                    ),
                ..ModelInvocationContext::default()
            }
        }),
    ))
}

/// `applySubmissionExecutionState(runtime, intent, traceContext, modelExecution?,
/// preparedModel?)`: applies a submission's execution configuration when it really starts, or
/// when a guide is consumed by the next model step. The selection only decides newly created
/// models; a model another loop already holds is never changed.
pub fn apply_submission_execution_state(
    runtime: &AgentRuntime,
    intent: Option<&TurnInputIntentMetadata>,
    trace_context: &TraceContext,
    model_execution: Option<&ModelExecutionContext>,
    prepared_model: Option<std::sync::Arc<dyn Model>>,
) -> Result<Option<std::sync::Arc<dyn Model>>, RuntimeError> {
    let selection = intent.and_then(|intent| intent.model_selection.clone());
    let mut model = prepared_model;
    if let Some(selection) = &selection {
        if model.is_none() {
            model = Some(create_turn_model(
                runtime,
                CreateTurnModelOptions {
                    selection: Some(selection.clone()),
                    request_dependencies: model_execution
                        .and_then(|execution| execution.request_dependencies.clone()),
                    retry_budget: resolve_execution_model_retry_budget(
                        ResolveExecutionModelRetryBudgetInput {
                            selection: Some(selection),
                            selection_fallback: model_execution
                                .and_then(|execution| execution.selection_fallback.as_ref()),
                        },
                    ),
                },
            )?);
        }
        let accept = model_execution.map(|execution| AcceptSubmissionModelExecution {
            selection_scope: execution.selection_scope,
            selection_fallback: execution.selection_fallback.clone(),
            highspeed_fallback_selection: execution.highspeed_fallback_selection.clone(),
        });
        accept_submission_model_selection(runtime, intent, trace_context, accept.as_ref())?;
        if model_execution.and_then(|execution| execution.selection_scope)
            != Some(ModelExecutionSelectionScope::Execution)
        {
            // ModelSelected shows the switch of the real loop; admission only saves the
            // intent and creates no callable model early.
            let key = runtime_key(runtime);
            let previous_selection = published_selections()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(key, Some(clone_model_selection(selection)))
                .flatten();
            if !same_model_selection(previous_selection.as_ref(), selection) {
                let model = model.clone().expect("the model was created above");
                emit_model_selected(
                    runtime,
                    EmitModelSelectedOptions {
                        effective_reasoning_level: model.options().reasoning_level.clone(),
                        supported_thought_levels: Some(
                            model.option_specs().reasoning_level.values.clone(),
                        ),
                        model: Some(model),
                        model_selection: selection.clone(),
                        previous_model_selection: Some(previous_selection),
                        origin: None,
                        trace_context: trace_context.clone(),
                    },
                )?;
            }
        }
    }
    if let Some(intent) = intent
        && (intent.mode.is_some() || intent.plan_enabled.is_some())
    {
        apply_runtime_execution_state(
            runtime,
            ExecutionStateChangeInput {
                mode: intent.mode.and_then(|mode| {
                    serde_json::to_value(mode)
                        .ok()
                        .and_then(|value| value.as_str().map(str::to_string))
                }),
                plan_enabled: intent.plan_enabled,
            },
            ExecutionStateChangeCause {
                source: ExecutionStateChangeSource::Command,
                tool_call_id: None,
                trace_context: Some(trace_context.clone()),
            },
        )?;
    }
    Ok(model)
}

/// `sameModelSelection(left, right)`.
pub fn same_model_selection(left: Option<&ModelSelection>, right: &ModelSelection) -> bool {
    let Some(left) = left else {
        return false;
    };
    left.provider_id == right.provider_id
        && left.model_id == right.model_id
        && left
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.as_ref())
            == right
                .options
                .as_ref()
                .and_then(|options| options.reasoning_level.as_ref())
}

/// `persistRuntimeModelSelection(runtime, selection)`: saves the selection as the session's
/// `runtime/model_selection` entry; a failed save is logged and swallowed.
pub fn persist_runtime_model_selection(
    runtime: &AgentRuntime,
    selection: &ModelSelection,
) -> Result<(), RuntimeError> {
    let (session_store, session_id, logger, now) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
            internal.now.clone(),
        )
    };
    let Some(session_store) = session_store
        .filter(|store| store.implements(SessionStoreOptionalMethod::SaveSessionEntry))
    else {
        return Ok(());
    };
    let Some(persistent_selection) = selection_for_persistence(runtime, Some(selection.clone()))
    else {
        return Ok(());
    };
    let timestamp = now();
    let saved = session_store.save_session_entry(&SessionEntryInfo {
        id: format!("{session_id}:runtime-model-selection"),
        session_id: session_id.clone(),
        type_: SESSION_ENTRY_MODEL_SELECTION.to_string(),
        touch_session: Some(false),
        time: EntryTime {
            created: timestamp,
            updated: timestamp,
        },
        data: serde_json::to_value(&persistent_selection).unwrap_or(Value::Null),
    });
    if let Err(error) = saved
        && let Some(logger) = &logger
    {
        let mut extra = Map::new();
        extra.insert("error".to_string(), json!(error.to_string()));
        extra.insert("modelId".to_string(), json!(selection.model_id));
        extra.insert("providerId".to_string(), json!(selection.provider_id));
        if let Some(level) = selection
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.as_ref())
        {
            extra.insert("thoughtLevel".to_string(), json!(level));
        }
        logger.warn(
            "Session model selection persistence failed",
            Some(&LogContext {
                event: Some("session.model_selection.persist_failed".to_string()),
                module: Some("core.runtime".to_string()),
                status: Some(zc_contracts::logging::logger::LogStatus::Failed),
                extra,
                ..LogContext::default()
            }),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_shared::model_selection::ModelSelectionOptions;

    fn selection(provider: &str, model: &str, level: Option<&str>) -> ModelSelection {
        ModelSelection {
            provider_id: provider.to_string(),
            model_id: model.to_string(),
            options: level.map(|level| ModelSelectionOptions {
                reasoning_level: Some(level.to_string()),
            }),
        }
    }

    fn fallback(provider: &str) -> ModelExecutionSelectionFallback {
        ModelExecutionSelectionFallback {
            provider_id: provider.to_string(),
            rules: Vec::new(),
            target: None,
        }
    }

    // Values pinned by lanes/t10/turn_model_probe.ts.
    #[test]
    fn same_model_selection_compares_provider_model_and_level() {
        let a = selection("p", "m", Some("high"));
        let cases = [
            (None, selection("p", "m", None), false),
            (Some(a.clone()), selection("p", "m", Some("high")), true),
            (Some(a.clone()), selection("p", "m", Some("low")), false),
            (Some(a.clone()), selection("p", "m", None), false),
            (Some(a.clone()), selection("q", "m", Some("high")), false),
            (Some(a), selection("p", "n", Some("high")), false),
            (
                Some(selection("p", "m", None)),
                selection("p", "m", None),
                true,
            ),
        ];
        for (left, right, expected) in cases {
            assert_eq!(same_model_selection(left.as_ref(), &right), expected);
        }
    }

    #[test]
    fn retry_budget_is_single_attempt_only_on_the_declared_provider() {
        let on = selection("fast", "m", None);
        let off = selection("slow", "m", None);
        let declared = fallback("fast");
        let cases = [
            (None, Some(&declared), None),
            (Some(&on), None, None),
            (
                Some(&on),
                Some(&declared),
                Some(ModelRetryBudget::SingleAttempt),
            ),
            (Some(&off), Some(&declared), None),
        ];
        for (selection, selection_fallback, expected) in cases {
            assert_eq!(
                resolve_execution_model_retry_budget(ResolveExecutionModelRetryBudgetInput {
                    selection,
                    selection_fallback,
                }),
                expected
            );
        }
    }
}
