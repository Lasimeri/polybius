//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-execution-fallback.ts` (292
//! lines): the fallback of an execution-scoped (highspeed) model selection to the original
//! model (docs/highspeed/highspeed-card-spec.md section 2.2): two pure matchers, the pure
//! candidate resolution, and the application that swaps the loop's model once.
//!
//! Differences from the TypeScript:
//! - `error: unknown` is the error's JSON projection (`&Value`), as every error helper of the
//!   port takes it (`is_model_context_exceeded_error`, `project_execution_error_payload`);
//!   `"code" in error` is `error.get("code")`, `error instanceof Error ? error.message :
//!   String(error)` is [`error_message`].
//! - `streamingToolCoordinator.settleForModelFallback` is a closure argument.
//! - Spread-conditional log fields (`...(x !== undefined ? {x} : {})`) insert the key only when
//!   present.

pub use unverified::*;

mod unverified {
    use std::sync::Arc;

    use crate::runtime::deps::trace_log_context;
    use zc_contracts::events::session_events::{
        ErrorAttributionSource, SessionEventType, TurnExecutionModelFallbackPayload,
        TurnExecutionModelFallbackReason,
    };
    use zc_contracts::interfaces::session_port::HighspeedFallbackReason;
    use zc_contracts::interfaces::shared::MessageId;
    use zc_contracts::model::index::ModelErrorCode;
    use zc_contracts::model::model::Model;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_json::value::{Map, Value, json};
    use zc_rt::{Clock, SystemClock};
    use zc_shared::model_selection::ModelSelection;

    use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
    use crate::errors::error_payload::project_execution_error_payload;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::model_errors::is_model_context_exceeded_error;
    use crate::runtime::internal_turn_methods::{
        AssistantMessageUpdate, AssistantMessageUpdateError,
    };
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::methods::message_persistence::persist_assistant_message;
    use crate::runtime::methods::turn_loop_state::{
        RegularTurnLoopState, record_model_history_round,
    };
    use crate::runtime::methods::turn_model::{CreateTurnModelOptions, create_turn_model};
    use crate::runtime::types::{
        ModelExecutionSelectionFallback, ModelExecutionSelectionScope, RuntimeError,
    };
    use zc_contracts::events::stream_recovery_events::{
        STREAM_RECOVERY_DISCARDED_ERROR_NAME, STREAM_RECOVERY_DISCARDED_FINISH,
    };

    /// `ExecutionSelectionFallbackMatch`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ExecutionSelectionFallbackMatch {
        /// `reason`.
        pub reason: TurnExecutionModelFallbackReason,
        /// `providerErrorCode?`.
        pub provider_error_code: Option<String>,
        /// `statusCode?`.
        pub status_code: Option<i64>,
    }

    /// `ExecutionSelectionCreationFallbackMatch` (`reason: "highspeed_selection_unavailable"`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ExecutionSelectionCreationFallbackMatch {
        /// `reason`.
        pub reason: HighspeedFallbackReason,
    }

    /// `ExecutionFallbackCandidateSource`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ExecutionFallbackCandidateSource {
        /// `"declared_target"`.
        DeclaredTarget,
        /// `"session_selection"`.
        SessionSelection,
    }

    impl ExecutionFallbackCandidateSource {
        /// The wire value.
        pub const fn as_str(self) -> &'static str {
            match self {
                Self::DeclaredTarget => "declared_target",
                Self::SessionSelection => "session_selection",
            }
        }
    }

    /// `ExecutionFallbackCandidate`.
    #[derive(Debug, Clone, PartialEq)]
    pub struct ExecutionFallbackCandidate {
        /// `source`.
        pub source: ExecutionFallbackCandidateSource,
        /// `selection`.
        pub selection: ModelSelection,
    }

    /// `ExecutionSelectionFallbackResult`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ExecutionSelectionFallbackResult {
        /// `applied`.
        pub applied: bool,
        /// `settledAcceptedTools`.
        pub settled_accepted_tools: bool,
    }

    /// The input of [`match_execution_selection_creation_fallback`].
    pub struct MatchExecutionSelectionCreationFallbackInput<'a> {
        /// `error`.
        pub error: &'a Value,
        /// `selection`.
        pub selection: Option<&'a ModelSelection>,
        /// `selectionFallback`.
        pub selection_fallback: Option<&'a ModelExecutionSelectionFallback>,
        /// `selectionScope`.
        pub selection_scope: Option<ModelExecutionSelectionScope>,
    }

    /// `matchExecutionSelectionCreationFallback(input)`: an execution-scoped selection that
    /// cannot be resolved before the request falls back to the declared target. Only an explicit
    /// registry resolution error is accepted; configuration or request construction errors are
    /// never swallowed.
    pub fn match_execution_selection_creation_fallback(
        input: MatchExecutionSelectionCreationFallbackInput<'_>,
    ) -> Option<ExecutionSelectionCreationFallbackMatch> {
        let fallback = input.selection_fallback?;
        let selection = input.selection?;
        if input.selection_scope != Some(ModelExecutionSelectionScope::Execution) {
            return None;
        }
        if selection.provider_id != fallback.provider_id {
            return None;
        }
        let code = input
            .error
            .as_object()
            .and_then(|object| object.get("code"));
        let is_registry_miss = matches!(
            code.and_then(Value::as_str),
            Some(code) if code == ModelErrorCode::ProviderNotFound.as_str()
                || code == ModelErrorCode::ModelNotFound.as_str()
        );
        if !is_registry_miss {
            return None;
        }
        Some(ExecutionSelectionCreationFallbackMatch {
            reason: HighspeedFallbackReason::HighspeedSelectionUnavailable,
        })
    }

    /// The input of [`resolve_execution_fallback_candidates`].
    pub struct ResolveExecutionFallbackCandidatesInput<'a> {
        /// `declaredTarget`.
        pub declared_target: Option<&'a ModelSelection>,
        /// `executionProviderId`.
        pub execution_provider_id: &'a str,
        /// `sessionSelection`.
        pub session_selection: Option<&'a ModelSelection>,
    }

    /// `resolveExecutionFallbackCandidates(input)`: the declared target first, then the
    /// session's resident selection; never the execution provider itself; duplicates once.
    pub fn resolve_execution_fallback_candidates(
        input: ResolveExecutionFallbackCandidatesInput<'_>,
    ) -> Vec<ExecutionFallbackCandidate> {
        let mut candidates: Vec<ExecutionFallbackCandidate> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut push = |source: ExecutionFallbackCandidateSource,
                        selection: Option<&ModelSelection>| {
            let Some(selection) = selection else { return };
            if selection.provider_id == input.execution_provider_id {
                return;
            }
            let reasoning_level = selection
                .options
                .as_ref()
                .and_then(|options| options.reasoning_level.as_deref())
                .unwrap_or("");
            let key = format!(
                "{}/{}${}",
                selection.provider_id, selection.model_id, reasoning_level
            );
            if seen.contains(&key) {
                return;
            }
            seen.push(key);
            candidates.push(ExecutionFallbackCandidate {
                source,
                selection: selection.clone(),
            });
        };
        push(
            ExecutionFallbackCandidateSource::DeclaredTarget,
            input.declared_target,
        );
        push(
            ExecutionFallbackCandidateSource::SessionSelection,
            input.session_selection,
        );
        candidates
    }

    /// The input of [`match_execution_selection_fallback`].
    pub struct MatchExecutionSelectionFallbackInput<'a> {
        /// `error`.
        pub error: &'a Value,
        /// `executionProviderId`.
        pub execution_provider_id: &'a str,
        /// `selectionFallback`.
        pub selection_fallback: Option<&'a ModelExecutionSelectionFallback>,
        /// `turnAborted`.
        pub turn_aborted: bool,
    }

    /// `matchExecutionSelectionFallback(input)`: whether this request failure hits the
    /// fallback declaration of the execution selection. Cancellation and a context overflow
    /// never fall back; the failure must be attributed by the adapter to the declared
    /// provider / network boundary; rules match in declaration order.
    pub fn match_execution_selection_fallback(
        input: MatchExecutionSelectionFallbackInput<'_>,
    ) -> Option<ExecutionSelectionFallbackMatch> {
        let fallback = input.selection_fallback?;
        if input.turn_aborted {
            return None;
        }
        if input.execution_provider_id != fallback.provider_id {
            return None;
        }
        if is_model_context_exceeded_error(input.error) {
            return None;
        }
        let attribution = project_execution_error_payload(input.error, None).attribution;
        let attribution = attribution?;
        // A rule without an error code used to accept unattributed errors too, so a failed
        // stream event write was read as a provider failure and triggered a second request.
        if !matches!(
            attribution.source,
            Some(ErrorAttributionSource::Provider) | Some(ErrorAttributionSource::Network)
        ) || attribution.provider_id.as_deref() != Some(fallback.provider_id.as_str())
        {
            return None;
        }
        let provider_error_code = attribution.provider_error_code.clone();
        let rule = fallback.rules.iter().find(|candidate| {
            candidate.provider_error_code.is_none()
                || candidate.provider_error_code == provider_error_code
        })?;
        Some(ExecutionSelectionFallbackMatch {
            reason: rule.reason,
            provider_error_code,
            status_code: attribution.status_code,
        })
    }

    /// `error instanceof Error ? error.message : String(error)` over the JSON projection.
    fn error_message(error: &Value) -> String {
        match error {
            Value::String(text) => text.clone(),
            Value::Object(object) => match object.get("message") {
                Some(Value::String(message)) => message.clone(),
                _ => "[object Object]".to_string(),
            },
            other => other.to_string(),
        }
    }

    /// The input of [`apply_execution_selection_fallback`].
    pub struct ApplyExecutionSelectionFallbackInput<'a> {
        /// `assistantCreatedAt`.
        pub assistant_created_at: i64,
        /// `assistantMessageId`.
        pub assistant_message_id: &'a MessageId,
        /// `error`.
        pub error: &'a Value,
        /// `executionModel`.
        pub execution_model: &'a Arc<dyn Model>,
        /// `match`.
        pub match_: &'a ExecutionSelectionFallbackMatch,
        /// `modelTraceContext`.
        pub model_trace_context: &'a TraceContext,
        /// `(createdAt) => streamingToolCoordinator.settleForModelFallback(state, createdAt)`:
        /// the state is passed in, since the fallback holds it (request R-T10-11).
        pub settle_for_model_fallback:
            &'a mut dyn FnMut(&mut RegularTurnLoopState, i64) -> Result<bool, RuntimeError>,
    }

    fn skipped_entry(candidate: &ExecutionFallbackCandidate, error: &RuntimeError) -> Value {
        json!({
            "source": candidate.source.as_str(),
            "providerId": candidate.selection.provider_id,
            "modelId": candidate.selection.model_id,
            "error": error.to_string(),
        })
    }

    /// `applyExecutionSelectionFallback(runtime, state, input)`: continue this turn on the
    /// original model, keep the committed history, replace only the model of later requests,
    /// fall back once. The settlement of accepted tools is returned even when there is no
    /// target, so the caller keeps the original error and does not abandon twice.
    pub fn apply_execution_selection_fallback(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        input: ApplyExecutionSelectionFallbackInput<'_>,
    ) -> Result<ExecutionSelectionFallbackResult, RuntimeError> {
        let execution_model_selection = ModelSelection {
            provider_id: input.execution_model.provider_id().to_string(),
            model_id: input.execution_model.model_id().to_string(),
            options: None,
        };
        let execution_provider_id = execution_model_selection.provider_id.clone();
        let declared_target = state
            .selection_fallback
            .as_ref()
            .and_then(|fallback| fallback.target.clone());
        // Later input may have updated the session; the old highspeed round reads only the
        // ordinary selection fixed at its start.
        let session_selection = state.highspeed_fallback_selection.clone();
        // The fallback request uses the user's own regular authentication: no request
        // dependencies of this execution, the retry budget back to the default.
        let candidates =
            resolve_execution_fallback_candidates(ResolveExecutionFallbackCandidatesInput {
                declared_target: declared_target.as_ref(),
                execution_provider_id: &execution_provider_id,
                session_selection: session_selection.as_ref(),
            });
        let mut skipped_candidates: Vec<Value> = Vec::new();
        let mut resolved: Option<(ExecutionFallbackCandidate, Arc<dyn Model>)> = None;
        for candidate in candidates {
            // A target the current registry cannot resolve throws while building the model:
            // skip to the next candidate, never replace the real highspeed failure.
            match create_turn_model(
                runtime,
                CreateTurnModelOptions {
                    selection: Some(candidate.selection.clone()),
                    ..CreateTurnModelOptions::default()
                },
            ) {
                Ok(model) => {
                    resolved = Some((candidate, model));
                    break;
                }
                Err(error) => skipped_candidates.push(skipped_entry(&candidate, &error)),
            }
        }
        let mut failure_attribution = Map::new();
        if let Some(status_code) = input.match_.status_code {
            failure_attribution.insert("statusCode".into(), json!(status_code));
        }
        if let Some(code) = input.match_.provider_error_code.as_ref() {
            failure_attribution.insert("providerErrorCode".into(), json!(code));
        }
        failure_attribution.insert("errorMessage".into(), json!(error_message(input.error)));
        // Closing the accepted tools and continuing the model request are two decisions: the
        // coordinator commits live / durable / cold history first.
        let settled_accepted_tools =
            (input.settle_for_model_fallback)(state, input.assistant_created_at)?;
        let logger = runtime.lock().logger.clone();
        let reason_value = serde_json::to_value(input.match_.reason).unwrap_or(Value::Null);
        let Some((candidate, fallback_model)) = resolved else {
            // No target: the turn fails with the real error, but leaves a trace.
            if let Some(logger) = logger.as_ref() {
                let mut context = Map::new();
                context.insert(
                    "event".into(),
                    json!("model.execution_selection.fallback_unavailable"),
                );
                context.insert("module".into(), json!("core.runtime"));
                context.insert("status".into(), json!("failed"));
                context.insert("reason".into(), reason_value);
                context.insert("fromProviderId".into(), json!(execution_provider_id));
                context.insert(
                    "fromModelId".into(),
                    json!(execution_model_selection.model_id),
                );
                context.insert("hasDeclaredTarget".into(), json!(declared_target.is_some()));
                context.insert(
                    "hasSessionSelection".into(),
                    json!(session_selection.is_some()),
                );
                context.insert("skippedCandidates".into(), Value::Array(skipped_candidates));
                context.extend(failure_attribution);
                logger.warn(
                    "Execution model request failed but no fallback target could be resolved",
                    Some(&trace_log_context(
                        input.model_trace_context,
                        Value::Object(context),
                    )),
                );
            }
            // No fallback event for the renderer to void the card: the turn error attribution
            // is published from this state flag (spec 2.2).
            state.highspeed_fallback_unavailable = Some(true);
            return Ok(ExecutionSelectionFallbackResult {
                applied: false,
                settled_accepted_tools,
            });
        };
        let fallback_selection = candidate.selection.clone();
        // The fallback hides the real fault of the highspeed endpoint; one warn with the
        // attribution fields only (no credentials, no request body).
        if let Some(logger) = logger.as_ref() {
            let mut context = Map::new();
            context.insert("event".into(), json!("model.execution_selection.fallback"));
            context.insert("module".into(), json!("core.runtime"));
            context.insert("status".into(), json!("completed"));
            context.insert("reason".into(), reason_value);
            context.insert("fromProviderId".into(), json!(execution_provider_id));
            context.insert(
                "fromModelId".into(),
                json!(execution_model_selection.model_id),
            );
            context.insert("toProviderId".into(), json!(fallback_selection.provider_id));
            context.insert("toModelId".into(), json!(fallback_selection.model_id));
            context.insert("toSource".into(), json!(candidate.source.as_str()));
            if !skipped_candidates.is_empty() {
                context.insert("skippedCandidates".into(), Value::Array(skipped_candidates));
            }
            context.extend(failure_attribution);
            logger.warn(
                "Execution model request failed; falling back to the original model",
                Some(&trace_log_context(
                    input.model_trace_context,
                    Value::Object(context),
                )),
            );
        }
        let mut discarded_data = Map::new();
        discarded_data.insert(
            "message".into(),
            json!(
                "Execution-model output was discarded before continuing with the fallback model."
            ),
        );
        persist_assistant_message(
            runtime,
            input.assistant_message_id,
            &state.user_message_id,
            input.assistant_created_at,
            Some(AssistantMessageUpdate {
                completed: Some(SystemClock::new().wall_ms()),
                // Writing only `completed` would let a process that exits before the fallback
                // answer is persisted be read as a success by the cold recovery.
                error: Some(AssistantMessageUpdateError {
                    name: STREAM_RECOVERY_DISCARDED_ERROR_NAME.to_string(),
                    data: Some(discarded_data),
                }),
                finish: Some(STREAM_RECOVERY_DISCARDED_FINISH.to_string()),
                tokens: None,
            }),
            input.model_trace_context,
            Some(input.execution_model),
        )?;
        let fallback_event = create_event(
            runtime,
            SessionEventType::TurnExecutionModelFallback,
            serde_json::to_value(TurnExecutionModelFallbackPayload {
                input_id: state.input_id.clone(),
                reason: input.match_.reason,
                from_model_selection: execution_model_selection,
                to_model_selection: ModelSelection {
                    provider_id: fallback_selection.provider_id.clone(),
                    model_id: fallback_selection.model_id.clone(),
                    options: None,
                },
            })
            .unwrap_or(Value::Null),
            &state.turn_trace_context,
        );
        append_event(runtime, fallback_event.clone(), &state.turn_trace_context)?;
        state.events.push(fallback_event);
        state.model = fallback_model;
        // Fall back once: when the ordinary model fails again, the turn fails with that error.
        state.selection_fallback = None;
        if !settled_accepted_tools {
            state.model_response = String::new();
            state.model_step_count += 1;
            record_model_history_round(state);
            let received = state
                .turn_machine
                .receive_model_response("")
                .map_err(|error| RuntimeError::from(*error))?;
            state.turn_machine = TurnMachineImpl::new(received);
            let aggregated = state
                .turn_machine
                .aggregate_results()
                .map_err(|error| RuntimeError::from(*error))?;
            state.turn_machine = TurnMachineImpl::new(aggregated);
        }
        Ok(ExecutionSelectionFallbackResult {
            applied: true,
            settled_accepted_tools,
        })
    }

    // Test of `apply_execution_selection_fallback`: WAITS ON: AgentRuntime::new.
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::runtime::types::ModelExecutionSelectionFallbackRule;

        fn sel(provider_id: &str, model_id: &str, reasoning_level: Option<&str>) -> ModelSelection {
            serde_json::from_value(match reasoning_level {
                None => json!({ "providerId": provider_id, "modelId": model_id }),
                Some(level) => json!({
                    "providerId": provider_id,
                    "modelId": model_id,
                    "options": { "reasoningLevel": level },
                }),
            })
            .expect("selection")
        }

        /// Pinned by `lanes/t11/continuation_probe.ts` (run 2026-12-08), the four `candidates`
        /// lines: duplicates once (same key), a different reasoning level is a second
        /// candidate, the execution provider is never a candidate, nothing in gives nothing.
        #[test]
        fn fallback_candidates_match_the_original() {
            let run = |declared: Option<ModelSelection>, session: Option<ModelSelection>| {
                resolve_execution_fallback_candidates(ResolveExecutionFallbackCandidatesInput {
                    declared_target: declared.as_ref(),
                    execution_provider_id: "fast",
                    session_selection: session.as_ref(),
                })
                .into_iter()
                .map(|candidate| {
                    (
                        candidate.source.as_str(),
                        serde_json::to_value(candidate.selection).expect("json"),
                    )
                })
                .collect::<Vec<_>>()
            };
            assert_eq!(
                run(Some(sel("p1", "m1", None)), Some(sel("p1", "m1", None))),
                vec![(
                    "declared_target",
                    json!({ "providerId": "p1", "modelId": "m1" })
                )]
            );
            assert_eq!(
                run(
                    Some(sel("p1", "m1", None)),
                    Some(sel("p1", "m1", Some("high")))
                ),
                vec![
                    (
                        "declared_target",
                        json!({ "providerId": "p1", "modelId": "m1" })
                    ),
                    (
                        "session_selection",
                        json!({ "providerId": "p1", "modelId": "m1", "options": { "reasoningLevel": "high" } })
                    ),
                ]
            );
            assert_eq!(
                run(Some(sel("fast", "m1", None)), Some(sel("p2", "m2", None))),
                vec![(
                    "session_selection",
                    json!({ "providerId": "p2", "modelId": "m2" })
                )]
            );
            assert!(run(None, None).is_empty());
        }

        /// Pinned by the probe, the six `creation` lines: only a registry miss
        /// (provider_not_found / model_not_found) of the declared provider in execution scope.
        #[test]
        fn creation_fallback_matches_the_original() {
            let fallback = ModelExecutionSelectionFallback {
                provider_id: "fast".to_string(),
                rules: vec![ModelExecutionSelectionFallbackRule {
                    reason: HighspeedFallbackReason::HighspeedRequestFailed,
                    provider_error_code: None,
                }],
                target: None,
            };
            let run =
                |error: Value, provider: &str, scope: Option<ModelExecutionSelectionScope>| {
                    let selection = sel(provider, "m", None);
                    match_execution_selection_creation_fallback(
                        MatchExecutionSelectionCreationFallbackInput {
                            error: &error,
                            selection: Some(&selection),
                            selection_fallback: Some(&fallback),
                            selection_scope: scope,
                        },
                    )
                    .map(|matched| matched.reason)
                };
            let execution = Some(ModelExecutionSelectionScope::Execution);
            let unavailable = Some(HighspeedFallbackReason::HighspeedSelectionUnavailable);
            assert_eq!(
                run(json!({ "code": "provider_not_found" }), "fast", execution),
                unavailable
            );
            assert_eq!(
                run(json!({ "code": "model_not_found" }), "fast", execution),
                unavailable
            );
            assert_eq!(run(json!({ "code": "other" }), "fast", execution), None);
            assert_eq!(
                run(json!({ "code": "model_not_found" }), "slow", execution),
                None
            );
            assert_eq!(
                run(json!({ "code": "model_not_found" }), "fast", None),
                None
            );
            assert_eq!(run(json!("model_not_found"), "fast", execution), None);
        }
    }
}
