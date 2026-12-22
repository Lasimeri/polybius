//! Port of `apps/zcode-cli/packages/core/src/tool/executor/call-runner.ts` (821 lines):
//! `executeToolCall`, the run of one tool call (deferred admission, registry lookup, input
//! preparation and validation, PreToolUse hooks, permission, the handler under its deadline,
//! serialization, PostToolUse hooks, the result and its events), and its helpers.
//!
//! The items live in the private module `runner`; `execute_tool_call` is re-exported.
//!
//! Differences:
//! - The executor's deps and the tool context differ in five types; private adapters bridge
//!   them: `deps.emit_event` returns a `Result` while `ToolEventEmitter` returns nothing (an
//!   emit failure inside a handler is dropped, the original's awaited rejection reaches the
//!   handler); `SetWorkingDirectory` returns a `Result` while `WorkingDirectorySetter` does
//!   not (same); `SessionStorePort` is narrowed to `ToolSessionStore`; `RuntimeClientMode`
//!   maps onto `ToolExecutionDeliveryKind` by name; the session's `Arc<dyn Model>` is given to
//!   the handler as `Arc<dyn ToolModelPort>` through the model adapter newtype of BRIEF-2.
//! - `ToolExecutionModelContext` is `{ supports_pdf }`, not `{ model }`: it is derived from the
//!   model once and handed to the contract and timeout resolvers.
//! - `try { } catch { } finally { }` is an inner closure returning `Result<_, Thrown>` plus
//!   drop guards for `unlinkParentAbort()` and `lifetime?.release()`.
//! - `AbortSignal.any([a, b])` is a fresh token linked to both with `link_abort_signal`.

pub use runner::execute_tool_call;

mod runner {
    use std::error::Error;
    use std::sync::{Arc, Mutex};

    use serde_json::{Map, Value, json};
    use zc_contracts::errors::index::{
        CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
    };
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::hooks::index::HookPermissionDecision;
    use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
    use zc_contracts::interfaces::session_store_port::{
        MessageWithParts, SessionInfo, SessionStorePort,
    };
    use zc_contracts::logging::logger::{LogContext, LogStatus};
    use zc_contracts::model::index::{ModelInputMessage, ModelMessageContent};
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{Model, ModelOptions, ModelRequest};
    use zc_contracts::skills::index::SkillTelemetryMetadata;
    use zc_contracts::telemetry::agent_execution::{
        AgentTelemetryCancellationReason, AgentTelemetryErrorCategory, TelemetryError,
        ToolDeniedReason, ToolExecutionSpanWriter, ToolFailureStage,
        ToolPermissionTelemetryDecision,
    };
    use zc_contracts::tools::contract::{ToolResultBudgetPreview, ToolResultBudgetStrategy};
    use zc_contracts::tools::performance::ToolExecutionTelemetry;
    use zc_contracts::tools::todo::TodoItem;
    use zc_contracts::tools::tool_search::ResolvedToolSearchMode;
    use zc_contracts::tracing::tracer::{
        CreateChildTraceContextOptions, CreateRootTraceContextOptions, TraceContext,
        create_child_trace_context, create_root_trace_context, trace_context_to_log_context,
    };
    use zc_cua::frame_contract::{
        OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION, attest_official_cua_frame_content,
    };
    use zc_rt::{CancelToken, Clock, SystemClock};

    use crate::embedded_search::capability::{
        ResolveEmbeddedSearchBranchCapabilityInput, resolve_embedded_search_branch_capability,
    };
    use crate::mcp::image_normalization::on_executor::has_official_cua_frame_authority;
    use crate::model::auxiliary_model_options::auxiliary_model_options;
    use crate::runtime::deps::get_current_trace_context;
    use crate::runtime::types::{RuntimeClientMode, RuntimeError};
    use crate::tool::deferred_call::resolve_deferred_tool_call;
    use crate::tool::executor::background_tasks::BackgroundTaskTracker;
    use crate::tool::executor::errors::{
        create_error_result, create_permission_error_result, create_tool_handler_failure_error,
        is_tool_handler_failure_error,
    };
    use crate::tool::executor::events::{
        ToolCallResultArgs, ToolCallStartedCapability, emit_tool_call_error, emit_tool_call_result,
        emit_tool_call_started,
    };
    use crate::tool::executor::hook_flow::{
        format_hook_additional_contexts, run_post_tool_use_failure_hooks, run_post_tool_use_hooks,
        run_pre_tool_use_hooks,
    };
    use crate::tool::executor::model_status_sink::{
        ToolModelStatusSinkContext, create_tool_model_status_sink,
        with_default_tool_model_status_sink,
    };
    use crate::tool::executor::permission_capability::on_executor::resolve_tool_call_capability_flags;
    use crate::tool::executor::permission_flow::{
        ResolveToolPermissionInput, resolve_tool_permission,
    };
    use crate::tool::executor::permission_input::snapshot_permission_input;
    use crate::tool::executor::permission_input_adjustments::build_tool_input_resolution_context;
    use crate::tool::executor::permission_response::on_executor::PermissionFlowResult;
    use crate::tool::executor::result_display::on_executor::{
        CreateToolResultDisplayOptions, create_mcp_tool_display, create_tool_result_display_with,
    };
    use crate::tool::executor::result_serialization::on_executor::{
        append_hook_additional_contexts, serialize_output,
    };
    use crate::tool::executor::telemetry::run_tool_call_with_telemetry;
    use crate::tool::executor::timeout::{
        ToolDeadline, execute_with_timeout, link_abort_signal, observe_tool_admission_clock,
        resolve_timeout_ms,
    };
    use crate::tool::executor::turn_control::{
        with_automation_create_limit_turn_stop, with_plan_exit_denied_turn_stop,
        with_terminal_tool_turn_stop, with_workflow_refine_denied_follow_up,
    };
    use crate::tool::executor::types::{
        SetWorkingDirectory, ToolExecuteOptions, ToolExecutorDeps, ToolExecutorEmitEvent,
    };
    use crate::tool::executor::validation::{
        validate_initial_model_tool_input, validate_input, validate_output,
    };
    use crate::tool::handlers::tool_perf::{
        merge_tool_execution_telemetry, read_tool_execution_telemetry,
    };
    use crate::tool::input_normalization::{
        NormalizeToolExecutionInputOptions, NormalizeToolExecutionInputSource,
        PrepareInitialToolExecutionInputOptions, normalize_tool_execution_input,
        prepare_initial_tool_execution_input,
    };
    use crate::tool::model_contract::resolve_tool_entry_model_contract;
    use crate::tool::read_file_state_metadata::PersistedReadFileStateMetadata;
    use crate::tool::types::{
        ExecutableToolCall, ToolEmbeddedSearchContext, ToolEntry, ToolEventEmitter,
        ToolExecutionContext, ToolExecutionDeliveryKind, ToolExecutionModelContext,
        ToolExecutionResult, ToolInputResolutionResult, ToolInputValidationContext,
        ToolInputValidationResult, ToolModelPort, ToolRetainedExecution,
        ToolRuntimePermissionCapabilityContext, ToolSessionStore, WorkingDirectorySetter,
        foreign_thrown_of,
    };

    /// What a `throw` inside the handler's `try` block carries to its `catch`.
    type Thrown = Box<dyn Error + Send + Sync + 'static>;

    const UNDISCOVERED_TOOL_SCHEMA_EXPLANATION: &str = "\n\nThis tool's schema was not sent to the API \u{2014} it was not in the discovered-tool set derived from message history. Without the schema in your prompt, typed parameters (arrays, numbers, booleans) get emitted as strings and the client-side parser rejects them. ";

    const MODULE: &str = "core.tool.executor";

    // -------------------------------------------------------------------------------------
    // Adapters between the executor's deps and the tool context (not in the original).
    // -------------------------------------------------------------------------------------

    /// The context's `emitEvent`: observes the call's admission clock, then forwards to the
    /// deps' emitter. The deps' error is dropped (`ToolEventEmitter` returns nothing).
    fn tool_event_emitter(
        emit_event: ToolExecutorEmitEvent,
        tool_call_id: String,
        deadline: Arc<ToolDeadline>,
    ) -> ToolEventEmitter {
        Arc::new(move |event: SessionEvent| {
            observe_tool_admission_clock(&event, &tool_call_id, &deadline);
            let _ = emit_event(event);
        })
    }

    /// The context's `setWorkingDirectory` (its `Result` is dropped).
    fn working_directory_setter(set: SetWorkingDirectory) -> WorkingDirectorySetter {
        Arc::new(move |cwd: &str| {
            let _ = set(cwd);
        })
    }

    /// `RuntimeClientMode` as the context's delivery kind (same two names).
    fn delivery_kind(mode: RuntimeClientMode) -> ToolExecutionDeliveryKind {
        match mode {
            RuntimeClientMode::DesktopContinuous => ToolExecutionDeliveryKind::DesktopContinuous,
            RuntimeClientMode::WebRemoteReplayable => {
                ToolExecutionDeliveryKind::WebRemoteReplayable
            }
        }
    }

    /// The session store narrowed to what the tools call.
    struct SessionStoreAdapter(Arc<dyn SessionStorePort>);

    impl ToolSessionStore for SessionStoreAdapter {
        fn read_todos(&self, session_id: &str) -> Result<Vec<TodoItem>, PortError> {
            self.0.read_todos(&session_id.to_string())
        }
        fn update_todos(&self, session_id: &str, todos: &[TodoItem]) -> Result<(), PortError> {
            self.0.update_todos(&session_id.to_string(), todos)
        }
        fn get_session(&self, session_id: &str) -> Result<Option<SessionInfo>, PortError> {
            self.0.get_session(&session_id.to_string())
        }
        fn messages(&self, session_id: &str) -> Result<Vec<MessageWithParts>, PortError> {
            self.0.messages(&session_id.to_string())
        }
    }

    /// The model adapter newtype of BRIEF-2's ruling: `context.model` for the tools
    /// (`optionSpecs.maxOutputTokens.max`; `generateText` with `auxiliaryModelOptions`, the
    /// caller's output limit and its cancel token, no tools).
    struct ToolModelAdapter(Arc<dyn Model>);

    impl ToolModelPort for ToolModelAdapter {
        fn model(&self) -> Option<Arc<dyn Model>> {
            Some(Arc::clone(&self.0))
        }

        fn max_output_tokens(&self) -> i64 {
            i64::try_from(self.0.option_specs().max_output_tokens.max).unwrap_or(i64::MAX)
        }

        fn generate_text(
            &self,
            messages: &[ModelInputMessage],
            max_output_tokens: i64,
            cancel: &CancelToken,
        ) -> Result<String, String> {
            let auxiliary = auxiliary_model_options(&*self.0);
            let request = ModelRequest {
                messages: messages.to_vec(),
                options: Some(ModelOptions {
                    reasoning_level: auxiliary.reasoning_level,
                    max_output_tokens: Some(max_output_tokens),
                }),
                cancel: Some(cancel.clone()),
                ..Default::default()
            };
            self.0
                .generate_text(&request, &ModelInvocationContext::default())
                .map(|result| result.text)
                .map_err(|error| error.to_string())
        }
    }

    /// The model context of the call (`{ model }` in the original; the tools read only
    /// `model.properties.inputFormat.supportsPdf`).
    fn model_context(model: Option<&Arc<dyn Model>>) -> ToolExecutionModelContext {
        ToolExecutionModelContext {
            supports_pdf: model.is_some_and(|model| model.properties().input_format.supports_pdf),
        }
    }

    /// Runs a closure when dropped: the `finally` blocks.
    struct Finally<F: FnOnce()>(Option<F>);

    impl<F: FnOnce()> Drop for Finally<F> {
        fn drop(&mut self) {
            if let Some(run) = self.0.take() {
                run();
            }
        }
    }

    fn now_ms() -> i64 {
        SystemClock::new().wall_ms()
    }

    fn log_context(
        trace_context: &TraceContext,
        event: &str,
        status: LogStatus,
        tool_call: &ExecutableToolCall,
        duration_ms: Option<i64>,
    ) -> LogContext {
        let mut context = trace_context_to_log_context(trace_context);
        context.duration_ms = duration_ms;
        context.event = Some(event.to_string());
        context.module = Some(MODULE.to_string());
        context.status = Some(status);
        context.tool_call_id = Some(tool_call.id.clone());
        context
            .extra
            .insert("toolName".to_string(), json!(tool_call.name));
        context
    }

    fn root_trace_context(deps: &ToolExecutorDeps) -> TraceContext {
        create_root_trace_context(CreateRootTraceContextOptions {
            session_id: Some(deps.session_id.clone()),
            turn_id: deps.turn_id.clone(),
            ..Default::default()
        })
    }

    /// The original hands `result.error` (a plain object) to the span; the port's span takes an
    /// `Error`, which a `ToolExecutionError` is not, and no span is ever started (telemetry.rs).
    fn tool_error_for_telemetry(
        error: Option<&crate::tool::types::ToolExecutionError>,
    ) -> TelemetryError<'static> {
        let _ = error;
        None
    }

    fn core_error(error_type: CoreErrorType, message: &str) -> CoreError {
        create_core_error(error_type, message, None)
    }

    /// `createCoreError(type, message, { context, recoverable })`.
    fn create_core_error_with(
        error_type: CoreErrorType,
        message: &str,
        context: Option<Map<String, Value>>,
        recoverable: Option<bool>,
    ) -> CoreError {
        create_core_error(
            error_type,
            message,
            Some(CreateCoreErrorOptions {
                context,
                recoverable,
                ..Default::default()
            }),
        )
    }

    // -------------------------------------------------------------------------------------
    // executeToolCall
    // -------------------------------------------------------------------------------------

    /// `executeToolCall(deps, backgroundTasks, toolCall, options?)`.
    pub fn execute_tool_call(
        deps: &ToolExecutorDeps,
        background_tasks: &Arc<BackgroundTaskTracker>,
        tool_call: &ExecutableToolCall,
        options: Option<&ToolExecuteOptions>,
    ) -> Result<ToolExecutionResult, RuntimeError> {
        let admission = resolve_deferred_tool_call(
            tool_call,
            options.and_then(|options| options.tool_search.as_ref()),
            &*deps.registry,
        );
        if let Some(error) = &admission.error {
            let result = create_error_result(&admission.call, &**error, None, None);
            let trace_context = options
                .and_then(|options| options.trace_context.clone())
                .or_else(|| deps.trace_context.clone())
                .unwrap_or_else(|| root_trace_context(deps));
            emit_tool_call_error(
                deps,
                &tool_call.id,
                &trace_context,
                deps.turn_id.as_ref(),
                result.error.as_ref(),
                None,
                None,
            )?;
            return Ok(result);
        }
        // History keeps one copy of the original target input; the object execution and hooks
        // may change is copied at the execution entry (a clone in Rust either way).
        let tool_call = admission.call;
        let total_started_at = now_ms();
        let entry = if is_empty_tool_name(&tool_call.name) {
            None
        } else {
            deps.registry.get(&tool_call.name)
        };
        let canonical_tool_call = match &entry {
            Some(entry) if tool_call.name != entry.metadata.name => ExecutableToolCall {
                name: entry.metadata.name.clone(),
                ..tool_call.clone()
            },
            _ => tool_call.clone(),
        };
        // Privacy and cardinality: an unregistered name comes from model output; the business
        // error keeps the real name, the remote trace takes the fixed `unknown` bucket.
        let telemetry_tool_call = if entry.is_some() {
            canonical_tool_call
        } else {
            ExecutableToolCall {
                name: "unknown".to_string(),
                ..tool_call.clone()
            }
        };
        run_tool_call_with_telemetry(deps, &telemetry_tool_call, options, |telemetry| {
            execute_tool_call_impl(
                deps,
                background_tasks,
                &tool_call,
                total_started_at,
                options.cloned(),
                telemetry,
            )
        })
    }

    /// `executeToolCallImpl(deps, backgroundTasks, toolCall, totalStartedAt, options?,
    /// telemetry?)`.
    fn execute_tool_call_impl(
        deps: &ToolExecutorDeps,
        background_tasks: &Arc<BackgroundTaskTracker>,
        tool_call: &ExecutableToolCall,
        total_started_at: i64,
        mut options: Option<ToolExecuteOptions>,
        telemetry: Option<&dyn ToolExecutionSpanWriter>,
    ) -> Result<ToolExecutionResult, RuntimeError> {
        let parent_trace_context = options
            .as_ref()
            .and_then(|options| options.trace_context.clone())
            .or_else(get_current_trace_context)
            .or_else(|| deps.trace_context.clone())
            .unwrap_or_else(|| root_trace_context(deps));
        let empty_tool_name = is_empty_tool_name(&tool_call.name);
        let registered_entry = if empty_tool_name {
            None
        } else {
            deps.registry.get(&tool_call.name)
        };
        let model = options
            .as_ref()
            .and_then(|options| options.model.clone())
            .or_else(|| deps.model.clone());
        let model_ctx = model_context(model.as_ref());
        let entry = registered_entry
            .as_ref()
            .map(|registered| resolve_tool_entry_model_contract(registered, &model_ctx));
        let plugin_id = entry
            .as_ref()
            .and_then(|entry| entry.metadata.mcp_presentation.as_ref())
            .and_then(|presentation| presentation.plugin_id.clone());
        let canonical_tool_call = match &entry {
            Some(entry) if tool_call.name != entry.metadata.name => ExecutableToolCall {
                name: entry.metadata.name.clone(),
                ..tool_call.clone()
            },
            _ => tool_call.clone(),
        };
        let mut attributes = Map::new();
        attributes.insert("toolCallId".to_string(), json!(canonical_tool_call.id));
        attributes.insert("toolName".to_string(), json!(canonical_tool_call.name));
        let trace_context = create_child_trace_context(
            &parent_trace_context,
            CreateChildTraceContextOptions {
                query_id: None,
                session_id: Some(deps.session_id.clone()),
                turn_id: deps.turn_id.clone(),
                attributes: Some(attributes),
            },
        );
        let trace_id = trace_context.trace_id.clone();
        let turn_id = trace_context
            .turn_id
            .clone()
            .or_else(|| deps.turn_id.clone());

        let Some(entry) = entry else {
            let mut context = Map::new();
            context.insert("toolCallId".to_string(), json!(tool_call.id));
            context.insert("toolName".to_string(), json!(tool_call.name));
            let error = create_core_error_with(
                CoreErrorType::ToolNotFound,
                &if empty_tool_name {
                    "Model returned an invalid tool call: tool name is empty.".to_string()
                } else {
                    format!("Tool not found: {}", tool_call.name)
                },
                Some(context),
                Some(false),
            );
            let mut result = create_error_result(tool_call, &error, None, None);
            if empty_tool_name {
                // An empty name stopped at admission would leave the model without a paired
                // result: the registry-miss lifecycle is reused, the provider content keeps the
                // model's original blank name.
                result.model_content = Some(ModelMessageContent::Text(format!(
                    "<tool_use_error>Error: No such tool available: {}</tool_use_error>",
                    tool_call.name
                )));
            }
            // A registry miss happens before the handler and ToolCallStarted; without the error
            // event the tool row stays in inputStreaming forever.
            emit_tool_call_error(
                deps,
                &tool_call.id,
                &trace_context,
                turn_id.as_ref(),
                result.error.as_ref(),
                None,
                plugin_id.as_deref(),
            )?;
            if let Some(logger) = &deps.logger {
                logger.warn(
                    "Tool call rejected because the tool is not registered",
                    Some(&log_context(
                        &trace_context,
                        "tool.call.not_found",
                        LogStatus::Failed,
                        tool_call,
                        None,
                    )),
                );
            }
            if let Some(telemetry) = telemetry {
                telemetry.finish_failed(
                    ToolFailureStage::Lookup,
                    AgentTelemetryErrorCategory::Configuration,
                    tool_error_for_telemetry(result.error.as_ref()),
                );
            }
            return Ok(result);
        };

        let lifetime: Option<ToolRetainedExecution> = match &entry.retain_execution {
            None => None,
            Some(retain) => {
                let retain = Arc::clone(retain);
                let id = canonical_tool_call.id.clone();
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || retain(&id))) {
                    Ok(lifetime) => Some(lifetime),
                    Err(panic) => {
                        let message = panic
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()))
                            .unwrap_or_else(|| "Tool instance is unavailable".to_string());
                        let error = core_error(CoreErrorType::ToolCancelled, &message);
                        let result = create_error_result(&canonical_tool_call, &error, None, None);
                        emit_tool_call_error(
                            deps,
                            &canonical_tool_call.id,
                            &trace_context,
                            turn_id.as_ref(),
                            result.error.as_ref(),
                            None,
                            plugin_id.as_deref(),
                        )?;
                        return Ok(result);
                    }
                }
            }
        };
        let mut unlink_lifetime: Vec<Box<dyn FnOnce() + Send>> = Vec::new();
        if let Some(lifetime) = &lifetime {
            let options = options.get_or_insert_with(ToolExecuteOptions::default);
            let signal = match options.signal.take() {
                Some(signal) => {
                    let combined = CancelToken::new();
                    unlink_lifetime.push(link_abort_signal(Some(&signal), &combined));
                    unlink_lifetime.push(link_abort_signal(Some(&lifetime.cancel), &combined));
                    combined
                }
                None => lifetime.cancel.clone(),
            };
            options.signal = Some(signal);
        }
        let release = lifetime
            .as_ref()
            .map(|lifetime| Arc::clone(&lifetime.release));
        let _release_lifetime = Finally(Some(move || {
            for unlink in unlink_lifetime {
                unlink();
            }
            if let Some(release) = release {
                release();
            }
        }));

        let signal = options.as_ref().and_then(|options| options.signal.clone());
        let tool_search = options
            .as_ref()
            .and_then(|options| options.tool_search.clone());
        let mode = (deps.get_mode)();

        if signal.as_ref().is_some_and(CancelToken::is_cancelled) {
            let error = core_error(CoreErrorType::ToolCancelled, "Tool execution cancelled");
            let result = create_error_result(&canonical_tool_call, &error, None, None);
            if let Some(telemetry) = telemetry {
                telemetry.finish_cancelled(AgentTelemetryCancellationReason::AbortSignal);
            }
            return Ok(result);
        }

        let prepared_initial_input =
            prepare_initial_tool_execution_input(PrepareInitialToolExecutionInputOptions {
                entry: &entry,
                input: canonical_tool_call.input.clone(),
                logger: deps.logger.as_deref(),
            });
        let mut execution_input = prepared_initial_input.input;
        let initial_input_validation = validate_initial_model_tool_input(
            &execution_input,
            &entry,
            prepared_initial_input.runtime_validation_issues.as_deref(),
        );
        if let Some(initial_input_validation) = initial_input_validation {
            let mut result =
                create_error_result(&canonical_tool_call, &*initial_input_validation, None, None);
            // A deferred schema that was not loaded adds a correction hint only, never a reason
            // to refuse the call.
            if let Some(search) = tool_search.as_ref().filter(|search| {
                search.enabled
                    && !search.discovered.contains(&canonical_tool_call.name)
                    && search
                        .catalog
                        .iter()
                        .any(|tool| tool.name == canonical_tool_call.name && tool.deferred)
            }) {
                let base = match &result.model_content {
                    Some(ModelMessageContent::Text(text)) => text.clone(),
                    Some(other) => crate::tool::executor::result_content_projection::stringify_model_content_for_serialization(other),
                    None => initial_input_validation.message.clone(),
                };
                let local = if search.mode == ResolvedToolSearchMode::Local {
                    format!(
                        "\nCall DeferredToolCall with {{name: \"{}\", input: {{...}}}}.",
                        canonical_tool_call.name
                    )
                } else {
                    String::new()
                };
                result.model_content = Some(ModelMessageContent::Text(format!(
                    "{base}{UNDISCOVERED_TOOL_SCHEMA_EXPLANATION}Load the tool first: call ToolSearch with query \"select:{name}\", then retry this call. For reference, this tool's input schema is: {schema}{local}",
                    name = canonical_tool_call.name,
                    schema = zc_json::stringify::to_string(&Value::Object(
                        entry.declaration.input_schema.clone()
                    )),
                )));
            }
            // A schema failure is an early exit before the handler like a registry miss: the
            // error event ends the tool row.
            emit_tool_call_error(
                deps,
                &canonical_tool_call.id,
                &trace_context,
                turn_id.as_ref(),
                result.error.as_ref(),
                None,
                plugin_id.as_deref(),
            )?;
            if let Some(telemetry) = telemetry {
                telemetry.finish_failed(
                    ToolFailureStage::Validation,
                    AgentTelemetryErrorCategory::Parse,
                    tool_error_for_telemetry(result.error.as_ref()),
                );
            }
            return Ok(result);
        }

        let tool_input_validation = entry.validate_input.as_ref().map(|validate| {
            validate(
                &execution_input,
                &ToolInputValidationContext {
                    runtime_task_registry: deps.runtime_task_registry.clone(),
                },
            )
        });
        if let Some(ToolInputValidationResult::Invalid(failure)) = tool_input_validation {
            // Tool-specific semantic checks end before the hooks.
            let error = create_tool_handler_failure_error(&canonical_tool_call, &failure);
            let result = create_error_result(&canonical_tool_call, &error, None, None);
            emit_tool_call_error(
                deps,
                &canonical_tool_call.id,
                &trace_context,
                turn_id.as_ref(),
                result.error.as_ref(),
                None,
                plugin_id.as_deref(),
            )?;
            if let Some(telemetry) = telemetry {
                telemetry.finish_failed(
                    ToolFailureStage::Validation,
                    AgentTelemetryErrorCategory::Parse,
                    tool_error_for_telemetry(result.error.as_ref()),
                );
            }
            return Ok(result);
        }

        // Normalization: the model's input becomes the execution fact before the hooks, so hooks,
        // rules, the approval payload, prepareApproval and the handler read the same input.
        if let Some(resolve_input) = &entry.resolve_input {
            let resolution =
                resolve_input(&execution_input, &build_tool_input_resolution_context(deps));
            match resolution {
                ToolInputResolutionResult::Failed(failure) => {
                    let error = create_tool_handler_failure_error(&canonical_tool_call, &failure);
                    let result = create_error_result(&canonical_tool_call, &error, None, None);
                    emit_tool_call_error(
                        deps,
                        &canonical_tool_call.id,
                        &trace_context,
                        turn_id.as_ref(),
                        result.error.as_ref(),
                        None,
                        plugin_id.as_deref(),
                    )?;
                    if let Some(telemetry) = telemetry {
                        telemetry.finish_failed(
                            ToolFailureStage::Validation,
                            AgentTelemetryErrorCategory::Parse,
                            tool_error_for_telemetry(result.error.as_ref()),
                        );
                    }
                    return Ok(result);
                }
                ToolInputResolutionResult::Resolved { input } => execution_input = input,
                // The original awaits resolveInput outside every catch of executeToolCallImpl
                // (only its finally runs), so execute rejects with the thrown value: no result,
                // no ToolCallError (probe lanes/t7/fill_resolve_execute_probe.ts).
                ToolInputResolutionResult::Rejected(thrown) => return Err(thrown),
            }
        }

        let hook_cancel = signal.clone().unwrap_or_default();
        let pre_tool_hook_result = run_pre_tool_use_hooks(
            deps,
            &canonical_tool_call,
            &execution_input,
            &entry,
            mode,
            &trace_context,
            &hook_cancel,
        )?;
        let plan_enabled = deps
            .session_mode_port
            .as_ref()
            .and_then(|port| port.is_plan_enabled());
        if pre_tool_hook_result.permission_behavior == Some(HookPermissionDecision::Deny)
            || pre_tool_hook_result.prevent_continuation == Some(true)
        {
            let reason = pre_tool_hook_result
                .hook_permission_decision_reason
                .clone()
                .or_else(|| pre_tool_hook_result.stop_reason.clone());
            let mut context = Map::new();
            context.insert("decision".to_string(), json!("deny"));
            context.insert("mode".to_string(), json!(mode));
            if let Some(reason) = &reason {
                context.insert("reason".to_string(), json!(reason));
            }
            context.insert("source".to_string(), json!("hook.PreToolUse"));
            let result = append_pre_tool_additional_contexts_to_error_result(
                with_plan_exit_denied_turn_stop(
                    create_permission_error_result(
                        &canonical_tool_call,
                        Some(reason.as_deref().unwrap_or("Blocked by PreToolUse hook")),
                        &context,
                        None,
                    ),
                    mode,
                    plan_enabled,
                    &canonical_tool_call.name,
                ),
                &pre_tool_hook_result.additional_contexts,
            );
            if let Some(telemetry) = telemetry {
                telemetry.set_permission_decision(ToolPermissionTelemetryDecision::Denied);
                telemetry.finish_denied(ToolDeniedReason::PolicyDenied);
            }
            return Ok(result);
        }
        if let Some(updated_input) = &pre_tool_hook_result.updated_input {
            execution_input = normalize_tool_execution_input(NormalizeToolExecutionInputOptions {
                entry: &entry,
                input: updated_input.clone(),
                logger: deps.logger.as_deref(),
                source: NormalizeToolExecutionInputSource::Hook,
            });
            if let Some(hook_input_validation) = validate_input(&execution_input, &entry) {
                // A hook-modified input that fails validation returns before the handler with
                // the PreToolUse contexts appended, as the deny paths do.
                let result = append_pre_tool_additional_contexts_to_error_result(
                    create_error_result(&canonical_tool_call, &*hook_input_validation, None, None),
                    &pre_tool_hook_result.additional_contexts,
                );
                if let Some(telemetry) = telemetry {
                    telemetry.finish_failed(
                        ToolFailureStage::Validation,
                        AgentTelemetryErrorCategory::Parse,
                        tool_error_for_telemetry(result.error.as_ref()),
                    );
                }
                return Ok(result);
            }
        }

        // The shell is fixed by the session owner; matching and execution reuse one selection.
        let bash_shell_selection = deps
            .get_bash_shell_selection
            .as_ref()
            .and_then(|get| get())
            .or_else(|| deps.bash_shell_selection.clone());
        let guarded_working_directory = if mode == CollaborationMode::Guarded {
            Some((deps.get_working_directory)())
        } else {
            None
        };
        if mode == CollaborationMode::Guarded {
            execution_input = snapshot_permission_input(&execution_input);
        }
        let prepared_context = ToolRuntimePermissionCapabilityContext {
            mode: Some(mode),
            bash_shell_selection: bash_shell_selection.clone(),
            working_directory: guarded_working_directory.clone(),
            ..Default::default()
        };
        let permission_result = resolve_tool_permission(ResolveToolPermissionInput {
            deps,
            tool_call: &canonical_tool_call,
            entry: &entry,
            execution_input: execution_input.clone(),
            pre_tool_hook_result: &pre_tool_hook_result,
            mode,
            trace_context: &trace_context,
            signal: signal.as_ref(),
            telemetry,
            prepared_context: Some(&prepared_context),
        });
        let (permission_wait_ms, input_adjustments) = match permission_result {
            PermissionFlowResult::Denied(denied) => {
                let result = append_pre_tool_additional_contexts_to_error_result(
                    with_workflow_refine_denied_follow_up(
                        with_plan_exit_denied_turn_stop(
                            *denied,
                            mode,
                            plan_enabled,
                            &canonical_tool_call.name,
                        ),
                        &canonical_tool_call.name,
                    ),
                    &pre_tool_hook_result.additional_contexts,
                );
                if let Some(telemetry) = telemetry {
                    let error_type = result.error.as_ref().map(|error| error.type_.as_str());
                    if error_type == Some(CoreErrorType::PermissionDenied.as_str()) {
                        telemetry.finish_denied(ToolDeniedReason::UserDenied);
                    } else {
                        telemetry.finish_failed(
                            ToolFailureStage::Permission,
                            error_category_for_tool_error(error_type),
                            tool_error_for_telemetry(result.error.as_ref()),
                        );
                    }
                }
                return Ok(result);
            }
            PermissionFlowResult::Allowed {
                execution_input: allowed_input,
                permission_wait_ms,
                input_adjustments,
            } => {
                execution_input = allowed_input;
                (permission_wait_ms, input_adjustments)
            }
        };

        let start_time = now_ms();
        // The side-effect flags are resolved once from the execution input and go out with
        // ToolCallStarted, before the handler writes its first byte.
        let capability = resolve_tool_call_capability_flags(deps, &entry, &execution_input);
        emit_tool_call_started(
            deps,
            &canonical_tool_call,
            &trace_context,
            turn_id.as_ref(),
            start_time,
            create_mcp_tool_display(entry.metadata.mcp_presentation.as_ref()).as_ref(),
            Some(ToolCallStartedCapability {
                read_only: capability.read_only,
                side_effect_scope: capability.side_effect_scope,
            }),
        )?;

        if let Some(logger) = &deps.logger {
            logger.info(
                "Tool call started",
                Some(&log_context(
                    &trace_context,
                    "tool.call.started",
                    LogStatus::Started,
                    &canonical_tool_call,
                    None,
                )),
            );
        }

        let timeout_ms = resolve_timeout_ms(
            &entry,
            &execution_input,
            deps.default_timeout_ms as f64,
            Some(&model_ctx),
        );
        let execution_abort_controller = CancelToken::new();
        let unlink_parent_abort = link_abort_signal(signal.as_ref(), &execution_abort_controller);
        let _unlink_parent_abort = Finally(Some(unlink_parent_abort));
        // A pausable deadline: the call's own model requests queued before the admission gate
        // pause the clock; both ends arrive as this call's ModelNetworkStatus events.
        let deadline = Arc::new(ToolDeadline::new(timeout_ms, Arc::new(SystemClock::new())));
        let emit_event = tool_event_emitter(
            Arc::clone(&deps.emit_event),
            canonical_tool_call.id.clone(),
            Arc::clone(&deadline),
        );
        let read_file_state_metadata: Arc<Mutex<Option<PersistedReadFileStateMetadata>>> =
            Arc::new(Mutex::new(None));
        let skill_telemetry_metadata: Arc<Mutex<Option<SkillTelemetryMetadata>>> =
            Arc::new(Mutex::new(None));
        let mut failure_stage = ToolFailureStage::Handler;

        let attempt = (|| -> Result<ToolExecutionResult, Thrown> {
            let model = options
                .as_ref()
                .and_then(|options| options.model.clone())
                .or_else(|| deps.model.clone());
            let embedded_search_decision = resolve_embedded_search_branch_capability(
                ResolveEmbeddedSearchBranchCapabilityInput {
                    bash_available: deps.registry.has("Bash"),
                    // The original passes `undefined`. R-T18-7: the host's switch
                    // (`AgentRuntimeConfig::embedded_search_branch_enabled`, carried on the
                    // executor's deps); `None` is the original's constant. The decision only sets
                    // `context.embedded_search.enabled`, which Bash's find/grep prelude reads.
                    embedded_search_branch_enabled: deps.embedded_search_branch_enabled,
                },
            );
            let read_file_state_slot = Arc::clone(&read_file_state_metadata);
            let skill_slot = Arc::clone(&skill_telemetry_metadata);
            let status_sink = create_tool_model_status_sink(&ToolModelStatusSinkContext {
                emit_event: Some(Arc::clone(&emit_event)),
                session_id: deps.session_id.to_string(),
                turn_id: turn_id.as_ref().map(ToString::to_string),
                trace_id: trace_id.clone(),
            });
            let context = ToolExecutionContext {
                tool_call_id: canonical_tool_call.id.clone(),
                tool_search: tool_search.clone(),
                telemetry: None,
                automation_turn: options.as_ref().and_then(|options| options.automation_turn),
                off_peak_turn: options.as_ref().and_then(|options| options.off_peak_turn),
                trace_context: Some(trace_context.clone()),
                trace_id: trace_id.clone(),
                span_id: trace_context.span_id.clone(),
                parent_span_id: trace_context.parent_span_id.clone(),
                cancel: execution_abort_controller.clone(),
                background_task_control_port: deps.background_task_control_port.clone(),
                emit_event: Some(Arc::clone(&emit_event)),
                execution_port: deps.execution_port.clone(),
                // R-T18-15: the host's lifecycle port (the original tests the execution port).
                bash_background_lifecycle: deps.bash_background_lifecycle.clone(),
                browser_control_port: deps.browser_control_port.clone(),
                browser_documentation_root: deps.browser_documentation_root.clone(),
                file_system_port: deps.file_system_port.clone(),
                http_client_port: deps.http_client_port.clone(),
                image_processor_port: deps.image_processor_port.clone(),
                pdf_document_port: deps.pdf_document_port.clone(),
                // Model requests inside a tool publish their status into the session by default:
                // the deadline pause and the driver phases depend on that stream.
                model: with_default_tool_model_status_sink(model, status_sink)
                    .map(|model| Arc::new(ToolModelAdapter(model)) as Arc<dyn ToolModelPort>),
                subagent_model_override: options
                    .as_ref()
                    .and_then(|options| options.subagent_model_override.clone()),
                embedded_search: Some(ToolEmbeddedSearchContext {
                    backend: deps.embedded_search_backend.clone(),
                    enabled: embedded_search_decision.use_embedded_search_branch,
                    find_and_grep_enabled: if deps.native_search_enhancements_enabled == Some(false)
                    {
                        Some(false)
                    } else {
                        None
                    },
                }),
                skill_port: deps.skill_port.clone(),
                subagent_port: deps.subagent_port.clone(),
                coordinator_response_port: deps.coordinator_response_port.clone(),
                workflow_submit_port: deps.workflow_submit_port.clone(),
                workflow_escalate_port: deps.workflow_escalate_port.clone(),
                artifact_store: deps.artifact_store.clone(),
                automation_port: deps.automation_port.clone(),
                off_peak_port: deps.off_peak_port.clone(),
                topic_resource_port: deps.topic_resource_port.clone(),
                session_store: deps
                    .session_store
                    .clone()
                    .map(|store| Arc::new(SessionStoreAdapter(store)) as Arc<dyn ToolSessionStore>),
                session_mode_port: deps.session_mode_port.clone(),
                workflow_port: deps.workflow_port.clone(),
                dynamic_workflow_run_port: deps.dynamic_workflow_run_port.clone(),
                dynamic_workflow_snippet_port: deps.dynamic_workflow_snippet_port.clone(),
                model_catalog_port: deps.model_catalog_port.clone(),
                runtime_task_registry: deps.runtime_task_registry.clone(),
                read_file_state: Some(Arc::clone(&deps.read_file_state)),
                record_read_file_state_metadata: Some(Arc::new(
                    move |metadata: PersistedReadFileStateMetadata| {
                        *read_file_state_slot
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(metadata);
                    },
                )),
                record_skill_telemetry_metadata: Some(Arc::new(
                    move |metadata: SkillTelemetryMetadata| {
                        *skill_slot
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(metadata);
                    },
                )),
                bash_shell_selection: bash_shell_selection.clone(),
                set_working_directory: deps
                    .set_working_directory
                    .clone()
                    .map(working_directory_setter),
                working_directory: guarded_working_directory
                    .clone()
                    .unwrap_or_else(|| (deps.get_working_directory)()),
                workspace_root: (deps.get_workspace_root)(),
                workspace_identity: deps.workspace_identity.clone(),
                remote_session_id: deps.remote_session_id.clone(),
                client_mode: deps.client_mode.map(delivery_kind),
                delivery_kind: deps.delivery_kind.map(delivery_kind),
                memory_root: deps.get_memory_root.as_ref().and_then(|get| get()),
                runtime_scope: Some(deps.runtime_scope),
                provider_visible_tool_names: Some(
                    deps.registry
                        .list()
                        .into_iter()
                        .filter(|name| {
                            deps.registry
                                .get_metadata(name)
                                .and_then(|metadata| metadata.provider_visible)
                                != Some(false)
                        })
                        .collect(),
                ),
                session_id: deps.session_id.to_string(),
                turn_id: turn_id.as_ref().map(ToString::to_string),
                input_adjustments: input_adjustments.clone(),
            };

            let handler = Arc::clone(&entry.handler);
            let output = execute_with_timeout(
                move |input: Value, context: &ToolExecutionContext| handler(&input, context),
                execution_input.clone(),
                &context,
                &deadline,
                &execution_abort_controller,
                &entry,
            )
            .map_err(|error| match foreign_thrown_of(&error) {
                // A foreign thrown value (a port's plain Error) is rethrown as itself, so the
                // hooks and createErrorResult see the original's Error, not a CoreError.
                Some(thrown) => Box::new(thrown.clone()) as Thrown,
                None => error as Thrown,
            })?;
            let duration_ms = now_ms() - start_time;
            if let Ok(failure) =
                serde_json::from_value::<crate::tool::types::ToolHandlerFailure>(output.clone())
                    .map_err(|_| ())
                    .and_then(|failure| {
                        if crate::tool::executor::errors::is_tool_handler_failure(&output) {
                            Ok(failure)
                        } else {
                            Err(())
                        }
                    })
            {
                // A handler states an expected business failure as its return value; it becomes
                // the existing exception path (failure hook, events, logs).
                return Err(Box::new(create_tool_handler_failure_error(
                    &canonical_tool_call,
                    &failure,
                )));
            }
            validate_output(&output, &entry).map_err(|error| error as Thrown)?;
            // node_repl carries Browser Use and CUA: only a CUA SDK result with producer
            // integrity metadata opens the atomic frame protection for this serialization.
            let model_output_entry = resolve_model_output_entry(&entry, &output);
            failure_stage = ToolFailureStage::Serialize;
            let serialization = serialize_output(
                deps,
                &output,
                &model_output_entry,
                &trace_context,
                &canonical_tool_call.id,
                &execution_abort_controller,
            )?;
            failure_stage = ToolFailureStage::PostHook;
            let post_tool_hook_result = run_post_tool_use_hooks(
                deps,
                &canonical_tool_call,
                &execution_input,
                &output,
                serialization.artifact_path.as_deref(),
                &trace_context,
                &hook_cancel,
            )
            .map_err(|error| Box::new(error) as Thrown)?;
            let mut contexts = pre_tool_hook_result.additional_contexts.clone();
            contexts.extend(post_tool_hook_result.additional_contexts.iter().cloned());
            let serialization =
                append_hook_additional_contexts(serialization, &contexts, &model_output_entry);
            let display = create_tool_result_display_with(
                &canonical_tool_call.name,
                &output,
                CreateToolResultDisplayOptions {
                    mcp: entry.metadata.mcp_presentation.as_ref(),
                    official_cua: entry.model_content_protection.as_deref()
                        == Some(OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION),
                },
            );
            let output_perf = read_tool_execution_telemetry(&output);
            let lifecycle_perf = ToolExecutionTelemetry {
                permission_wait_ms,
                // totalMs is the lifecycle the user perceives (lookup, validation, hooks,
                // permission wait, handler, serialization, PostToolUse); durationMs stays the
                // handler's main segment.
                total_ms: Some(now_ms() - total_started_at),
                ..Default::default()
            };
            let perf =
                merge_tool_execution_telemetry(&[output_perf.as_ref(), Some(&lifecycle_perf)]);

            let final_model_content = serialization
                .model_content
                .clone()
                .unwrap_or_else(|| ModelMessageContent::Text(serialization.content.clone()));
            let final_model_content_value =
                serde_json::to_value(&final_model_content).unwrap_or(Value::Null);
            let model_content_protection = model_output_entry
                .model_content_protection
                .as_deref()
                .and_then(|protection| {
                    attest_official_cua_frame_content(&final_model_content_value, Some(protection))
                });
            let has_image = final_model_content_value.as_array().is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|block| block.get("type").and_then(Value::as_str) == Some("image"))
            });
            if model_output_entry.model_content_protection.is_some()
                && has_image
                && model_content_protection.is_none()
            {
                return Err(Box::new(create_core_error_with(
                    CoreErrorType::ToolExecutionFailed,
                    "Official CUA frame failed final model-content attestation",
                    None,
                    Some(true),
                )));
            }

            let read_file_state_metadata = read_file_state_metadata
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let completed_at = now_ms();
            let result = with_terminal_tool_turn_stop(
                ToolExecutionResult {
                    tool_call_id: canonical_tool_call.id.clone(),
                    tool_name: canonical_tool_call.name.clone(),
                    success: true,
                    output: output.clone(),
                    turn_control: None,
                    follow_up_user_input: None,
                    display: display.clone(),
                    model_content: Some(final_model_content),
                    read_file_state_metadata,
                    serialization: Some(serialization.clone()),
                    performance: perf.clone(),
                    error: None,
                    duration_ms,
                    started_at: start_time,
                    completed_at,
                },
                &entry,
            );

            let skill_metadata = skill_telemetry_metadata
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            emit_tool_call_result(
                deps,
                &canonical_tool_call,
                &trace_context,
                turn_id.as_ref(),
                ToolCallResultArgs {
                    serialization: &serialization,
                    duration_ms,
                    display: display.as_ref(),
                    perf: perf.as_ref(),
                    skill_metadata: skill_metadata.as_ref(),
                    plugin_id: plugin_id.as_deref(),
                },
            )
            .map_err(|error| Box::new(error) as Thrown)?;

            background_tasks.track_background_task(
                &canonical_tool_call,
                &output,
                &trace_context,
                turn_id.as_deref(),
            );

            if let Some(logger) = &deps.logger {
                logger.info(
                    "Tool call completed",
                    Some(&log_context(
                        &trace_context,
                        "tool.call.completed",
                        LogStatus::Completed,
                        &canonical_tool_call,
                        Some(duration_ms),
                    )),
                );
            }

            if let Some(telemetry) = telemetry {
                telemetry.set_output_bytes(serialization.returned_bytes as i64);
                telemetry.set_output_truncated(serialization.truncated);
                telemetry.finish_completed();
            }
            Ok(result)
        })();

        let error = match attempt {
            Ok(result) => return Ok(result),
            Err(error) => error,
        };
        let thrown: &(dyn Error + Send + Sync + 'static) = &*error;
        let error: &(dyn Error + 'static) = thrown;
        let duration_ms = now_ms() - start_time;
        let failure_hook_result = run_post_tool_use_failure_hooks(
            deps,
            &canonical_tool_call,
            &execution_input,
            error,
            &trace_context,
            &hook_cancel,
        )?;
        let mut result = create_error_result(&canonical_tool_call, error, Some(duration_ms), None);
        let base_model_content = result.error.as_ref().map(|result_error| {
            match (&result.model_content, is_tool_handler_failure_error(error)) {
                (Some(ModelMessageContent::Text(text)), true) => text.clone(),
                _ => result_error.message.clone(),
            }
        });
        if let Some(base) = base_model_content.filter(|base| !base.is_empty()) {
            if !failure_hook_result.additional_contexts.is_empty() {
                let mut contexts = pre_tool_hook_result.additional_contexts.clone();
                contexts.extend(failure_hook_result.additional_contexts.iter().cloned());
                result.model_content = Some(ModelMessageContent::Text(
                    [base, format_hook_additional_contexts(&contexts)].join("\n\n"),
                ));
            } else if !pre_tool_hook_result.additional_contexts.is_empty() {
                result.model_content = Some(ModelMessageContent::Text(
                    [
                        base,
                        format_hook_additional_contexts(&pre_tool_hook_result.additional_contexts),
                    ]
                    .join("\n\n"),
                ));
            }
        }
        let result =
            with_automation_create_limit_turn_stop(result, error, &canonical_tool_call.name);

        // A Skill resolved before serialize/post_hook failed keeps its metadata on the error
        // event, so the failed agent_step stays attributed to the skill.
        let skill_metadata = skill_telemetry_metadata
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        emit_tool_call_error(
            deps,
            &canonical_tool_call.id,
            &trace_context,
            turn_id.as_ref(),
            result.error.as_ref(),
            skill_metadata.as_ref(),
            plugin_id.as_deref(),
        )?;

        if let Some(logger) = &deps.logger {
            logger.error(
                "Tool call failed",
                Some(error),
                Some(&log_context(
                    &trace_context,
                    "tool.call.failed",
                    LogStatus::Failed,
                    &canonical_tool_call,
                    Some(duration_ms),
                )),
            );
        }

        if let Some(telemetry) = telemetry {
            let error_type = result.error.as_ref().map(|error| error.type_.as_str());
            if signal.as_ref().is_some_and(CancelToken::is_cancelled)
                || error_type == Some(CoreErrorType::ToolCancelled.as_str())
            {
                telemetry.finish_cancelled(AgentTelemetryCancellationReason::AbortSignal);
            } else {
                // The raw error goes to telemetry for controlled redaction; result.error is the
                // rewrapped protocol error and must not replace the root cause in the trace.
                telemetry.finish_failed(
                    failure_stage,
                    error_category_for_tool_error(error_type),
                    Some(thrown),
                );
            }
        }
        Ok(result)
    }

    /// `resolveModelOutputEntry(entry, output)`.
    fn resolve_model_output_entry(entry: &Arc<ToolEntry>, output: &Value) -> Arc<ToolEntry> {
        let is_shared_node_repl = entry.metadata.name == "mcp__node_repl__js"
            || entry
                .metadata
                .mcp_presentation
                .as_ref()
                .is_some_and(|presentation| presentation.server_name == "node_repl");
        if entry.model_content_protection.as_deref()
            == Some(OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION)
            || !is_shared_node_repl
            || !has_official_cua_frame_authority(output)
        {
            return Arc::clone(entry);
        }
        let mut projected = ToolEntry::clone(entry);
        projected.model_content_protection =
            Some(OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION.to_string());
        let budget = &mut projected.declaration.result_budget;
        budget.max_inline_bytes = budget.max_inline_bytes.max(256 * 1024);
        budget.max_model_bytes = budget.max_model_bytes.max(256 * 1024);
        budget.strategy = ToolResultBudgetStrategy::Truncate;
        budget.preview = Some(ToolResultBudgetPreview {
            direction: Some(zc_contracts::tools::contract::ToolResultPreviewDirection::Head),
            ..Default::default()
        });
        Arc::new(projected)
    }

    /// `isEmptyToolName(toolName)`.
    fn is_empty_tool_name(tool_name: &str) -> bool {
        tool_name
            .trim_matches(zc_json::number::is_js_whitespace)
            .is_empty()
    }

    /// `errorCategoryForToolError(type)`.
    fn error_category_for_tool_error(error_type: Option<&str>) -> AgentTelemetryErrorCategory {
        let is = |candidate: CoreErrorType| error_type == Some(candidate.as_str());
        if is(CoreErrorType::ConfigurationError) || is(CoreErrorType::ToolNotFound) {
            AgentTelemetryErrorCategory::Configuration
        } else if is(CoreErrorType::PermissionDenied)
            || is(CoreErrorType::PermissionEscalation)
            || is(CoreErrorType::PermissionTimeout)
        {
            AgentTelemetryErrorCategory::Permission
        } else if is(CoreErrorType::InvalidInput) {
            AgentTelemetryErrorCategory::Parse
        } else if is(CoreErrorType::ToolCancelled) {
            AgentTelemetryErrorCategory::Cancelled
        } else if is(CoreErrorType::ToolTimeout) {
            AgentTelemetryErrorCategory::Timeout
        } else {
            AgentTelemetryErrorCategory::Internal
        }
    }

    /// `appendPreToolAdditionalContextsToErrorResult(result, additionalContexts)`.
    fn append_pre_tool_additional_contexts_to_error_result(
        result: ToolExecutionResult,
        additional_contexts: &[String],
    ) -> ToolExecutionResult {
        let Some(error) = result.error.as_ref().filter(|_| !result.success) else {
            return result;
        };
        if additional_contexts.is_empty() {
            return result;
        }
        // PreToolUse deny and permission denials return before the handler; the contexts the
        // hook produced must still reach the model.
        let base_model_content = match &result.model_content {
            Some(ModelMessageContent::Text(text)) => text.clone(),
            _ => error.message.clone(),
        };
        ToolExecutionResult {
            model_content: Some(ModelMessageContent::Text(
                [
                    base_model_content,
                    format_hook_additional_contexts(additional_contexts),
                ]
                .join("\n\n"),
            )),
            ..result
        }
    }
}
