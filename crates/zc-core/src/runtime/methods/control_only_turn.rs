//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/control-only-turn.ts` (259
//! lines): the shared boundary of a controlOnly user turn (the external `/goal` query and a
//! workflow started directly from the hub). Neither goes through `executeTurn`, both persist
//! one user-visible role=user message, feed it into the runtime history, and add a complete
//! turn boundary without model output (`TurnStarted{executionKind:"controlOnly"}` +
//! `TurnComplete{response:""}`).
//!
//! Differences from the TypeScript:
//! - `persistMessage` and `afterTurnBoundary` are closures (`FnOnce`), run with the lock
//!   released.
//! - The event payloads are built as JSON objects with the original's keys (spread-conditional
//!   keys inserted only when present), the shape `create_event` takes.
//! - `Object.fromEntries(getTools().map(t => [t.name, true]))` is a map built from
//!   `config::on_runtime::get_tools` (gated in lane t5).

pub use unverified::*;

mod unverified {
    use zc_contracts::interfaces::session_store_port::{
        CreatedTime, MessageInfo, MessagePart, StartEndTime, TextPart, TextPartType,
        UserMessageInfo, UserRole,
    };
    use zc_contracts::interfaces::shared::{MessageId, create_part_id};
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_json::value::{Map, Value, json};
    use zc_rt::{Clock, SystemClock};

    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::{
        SyntheticUserMessageSource, TurnInputIntentMetadata, WorkflowLaunchMeta,
    };
    use crate::runtime::methods::config::on_runtime::{get_session_model_selection, get_tools};
    use crate::runtime::methods::message_persistence::{persist_message, persist_part};
    use crate::runtime::methods::projection_anchor::build_projection_anchor;
    use crate::runtime::types::RuntimeError;

    use crate::agent::message_history::real_user_runtime_metadata;
    use crate::runtime::command_queue::ControlOnlyTurnRuntimeCommand;
    use crate::runtime::helpers::conversation::build_user_content_from_turn;
    use crate::runtime::methods::context::ensure_context_initialized;
    use crate::runtime::methods::events::{append_event, create_event, ensure_session_persisted};
    use zc_contracts::events::session_events::SessionEventType;
    use zc_contracts::interfaces::shared::{create_message_id, create_turn_id};
    // The imports of record_external_user_prompt (gated, see there).
    #[cfg(any())]
    use crate::runtime::internal_turn_methods::PersistUserPromptOptions;
    #[cfg(any())]
    use crate::runtime::methods::goal_summary_title::maybe_start_goal_summary_title_generation;
    #[cfg(any())]
    use crate::runtime::methods::message_persistence::persist_user_prompt;
    #[cfg(any())]
    use crate::runtime::methods::session_title::maybe_start_session_title_generation;
    #[cfg(any())]
    use crate::runtime::types::TurnExecutionKind;
    use zc_contracts::tracing::tracer::{
        CreateChildTraceContextOptions, create_child_trace_context,
    };

    /// The options of [`emit_control_only_user_turn`].
    pub struct EmitControlOnlyUserTurnOptions<'a> {
        /// `messageId`.
        pub message_id: MessageId,
        /// The first-input title seed of `ensureSessionPersisted`.
        pub title_input: String,
        /// The visible text that enters the runtime history.
        pub history_text: String,
        /// `TurnStarted.input` (the degraded rendering of old clients / the TUI).
        pub turn_input: String,
        /// `traceContext`.
        pub trace_context: TraceContext,
        /// `inputId?`.
        pub input_id: Option<String>,
        /// `inputSource?`.
        pub input_source: Option<SyntheticUserMessageSource>,
        /// `workflowLaunch?`.
        pub workflow_launch: Option<WorkflowLaunchMeta>,
        /// `intent?`.
        pub intent: Option<TurnInputIntentMetadata>,
        /// Persists this user message (real or synthetic): the one real difference of the paths.
        pub persist_message: Box<dyn FnOnce() -> Result<(), RuntimeError> + 'a>,
        /// The optional side effect after the session's first save and before turnNumber moves.
        pub after_turn_boundary: Option<Box<dyn FnOnce() + 'a>>,
    }

    /// `emitControlOnlyUserTurn(options)`.
    pub fn emit_control_only_user_turn(
        runtime: &AgentRuntime,
        options: EmitControlOnlyUserTurnOptions<'_>,
    ) -> Result<(), RuntimeError> {
        let message_id = options.message_id.clone();
        let trace_context = options.trace_context.clone();
        // The /goal entry may come before the first turn wrote the runtime history; adding the
        // user first would let the lazy context init rebuild the history and drop this query.
        ensure_context_initialized(runtime, &trace_context, None)?;
        ensure_session_persisted(runtime, &options.title_input, &trace_context)?;
        // The entry carries the user's real intent: runtime history and session store get the
        // same visible user intent.
        runtime.lock().message_history.add_user(
            build_user_content_from_turn(&options.history_text, &[]),
            Some(real_user_runtime_metadata()),
        );
        (options.persist_message)()?;
        // A complete turn boundary without model output for this real user input; later goal
        // continuations open their own turn and never a second user bubble.
        let turn_id = create_turn_id(None);
        let turn_number = runtime.lock().turn_number;
        let mut attributes = Map::new();
        attributes.insert("turnNumber".into(), json!(turn_number));
        let turn_trace_context = create_child_trace_context(
            &trace_context,
            CreateChildTraceContextOptions {
                turn_id: Some(turn_id),
                attributes: Some(attributes),
                ..CreateChildTraceContextOptions::default()
            },
        );
        let mut started = Map::new();
        started.insert("turnNumber".into(), json!(turn_number));
        started.insert("input".into(), json!(options.turn_input));
        started.insert("messageId".into(), json!(message_id));
        if let Some(input_id) = options.input_id.as_ref().filter(|id| !id.is_empty()) {
            started.insert("inputId".into(), json!(input_id));
        }
        // A visible query needs its own turn to show live, but it runs no agent; without this
        // state the modelChange marker shows a 0 ms control turn as "worked 1 second".
        started.insert("executionKind".into(), json!("controlOnly"));
        if let Some(source) = options.input_source {
            started.insert(
                "inputSource".into(),
                serde_json::to_value(source).unwrap_or(Value::Null),
            );
        }
        if let Some(launch) = options.workflow_launch.as_ref() {
            started.insert(
                "workflowLaunch".into(),
                serde_json::to_value(launch).unwrap_or(Value::Null),
            );
        }
        if let Some(intent) = options.intent.as_ref() {
            started.insert(
                "intent".into(),
                serde_json::to_value(intent).unwrap_or(Value::Null),
            );
        }
        let started_event = create_event(
            runtime,
            SessionEventType::TurnStarted,
            Value::Object(started),
            &turn_trace_context,
        );
        append_event(runtime, started_event, &turn_trace_context)?;
        let mut complete = Map::new();
        complete.insert("response".into(), json!(""));
        complete.insert("tokenCount".into(), json!(0));
        complete.insert("toolCallCount".into(), json!(0));
        complete.insert("duration".into(), json!(0));
        complete.insert("resultType".into(), json!("success"));
        if let Some(input_id) = options.input_id.as_ref().filter(|id| !id.is_empty()) {
            complete.insert("inputId".into(), json!(input_id));
        }
        let complete_event = create_event(
            runtime,
            SessionEventType::TurnComplete,
            Value::Object(complete),
            &turn_trace_context,
        );
        append_event(runtime, complete_event, &turn_trace_context)?;
        if let Some(after) = options.after_turn_boundary {
            after();
        }
        let mut internal = runtime.lock();
        internal.turn_number += 1;
        internal.message_history.set_cache_miss();
        Ok(())
    }

    /// The options of [`persist_workflow_launch_user_message`].
    pub struct PersistWorkflowLaunchUserMessageOptions {
        /// `messageID`.
        pub message_id: MessageId,
        /// `text`.
        pub text: String,
        /// `meta`.
        pub meta: WorkflowLaunchMeta,
        /// `traceContext`.
        pub trace_context: TraceContext,
    }

    /// `persistWorkflowLaunchUserMessage(options)`: a synthetic message that is semantically
    /// the user's real action (`source: "workflow_launch"`, `origin: "real_user"`, visible on
    /// the ui, provider and transcript surfaces).
    pub fn persist_workflow_launch_user_message(
        runtime: &AgentRuntime,
        options: PersistWorkflowLaunchUserMessageOptions,
    ) -> Result<(), RuntimeError> {
        let (has_store, session_id, agent_name, system_prompt) = {
            let mut internal = runtime.lock();
            internal.latest_conversation_message_id = Some(options.message_id.clone());
            (
                internal.session_store.is_some(),
                internal.session_id.clone(),
                internal.config.agent_name.clone(),
                internal.config.system_prompt.clone(),
            )
        };
        if !has_store {
            return Ok(());
        }

        let created = SystemClock::new().wall_ms();
        let mut metadata = Map::new();
        metadata.insert(
            "workflowLaunch".into(),
            serde_json::to_value(&options.meta).unwrap_or(Value::Null),
        );
        let tools: Map<String, Value> = get_tools(runtime, None)?
            .into_iter()
            .map(|tool| (tool.name, Value::Bool(true)))
            .collect();
        let semantics = serde_json::from_value(json!({
            // The user's real action, not a system reminder of agent_runtime.
            "origin": "real_user",
            "kind": "user_prompt",
            "source": "workflow_launch",
            "uiVisibility": "visible",
            "providerVisibility": "visible",
            "transcriptVisibility": "visible",
        }))
        .map_err(|error| RuntimeError::new(error.to_string()))?;
        let message = MessageInfo::User(UserMessageInfo {
            id: options.message_id.clone(),
            session_id: session_id.clone(),
            role: UserRole::default(),
            time: CreatedTime { created },
            format: None,
            summary: None,
            agent: agent_name.unwrap_or_else(|| "zcode-agent".to_string()),
            // Cold recovery source: the hydration rebuilds the launch card row from it.
            metadata: Some(metadata),
            model_selection: get_session_model_selection(runtime),
            system: system_prompt,
            context_snapshot: None,
            semantics: Some(semantics),
            anchor: build_projection_anchor(
                &options.trace_context,
                serde_json::from_value(json!("realUser")).ok(),
                None,
            ),
            source: Some(SyntheticUserMessageSource::WorkflowLaunch),
            synthetic: Some(true),
            tools: Some(tools),
            visibility: serde_json::from_value(json!("user-visible")).ok(),
            extra: Map::new(),
        });
        persist_message(runtime, &message, &options.trace_context, None)?;
        let mut part_metadata = Map::new();
        part_metadata.insert("source".into(), json!("workflow_launch"));
        part_metadata.insert("visibility".into(), json!("user-visible"));
        persist_part(
            runtime,
            &MessagePart::Text(TextPart {
                id: create_part_id(None),
                session_id,
                message_id: options.message_id,
                type_: TextPartType::default(),
                text: options.text,
                synthetic: Some(true),
                ignored: None,
                time: Some(StartEndTime {
                    start: created,
                    end: Some(created),
                }),
                metadata: Some(part_metadata),
                extra: Map::new(),
            }),
            &options.trace_context,
            None,
        )
    }

    /// The queue's command carries the protocol's `WorkflowLaunchMeta`
    /// (`zc_shared::zcode_protocol_v4::workflow_row_meta`), the session events the contract's;
    /// the original has one type, both Rust types have the same serde shape, so the value
    /// passes through its JSON form unchanged.
    fn workflow_launch_from_command(
        meta: &zc_shared::zcode_protocol_v4::workflow_row_meta::WorkflowLaunchMeta,
    ) -> Result<WorkflowLaunchMeta, RuntimeError> {
        serde_json::to_value(meta)
            .and_then(serde_json::from_value)
            .map_err(|error| RuntimeError::new(error.to_string()))
    }

    /// `runControlOnlyTurnCommand(command)`: a queued controlOnly turn, the same landing as the
    /// hub's launch turn; the queue decides the timing.
    pub fn run_control_only_turn_command(
        runtime: &AgentRuntime,
        command: &ControlOnlyTurnRuntimeCommand,
    ) -> Result<(), RuntimeError> {
        let message_id = create_message_id(None);
        let persist_id = message_id.clone();
        let workflow_launch = workflow_launch_from_command(&command.workflow_launch)?;
        let persist_meta = workflow_launch.clone();
        emit_control_only_user_turn(
            runtime,
            EmitControlOnlyUserTurnOptions {
                message_id,
                title_input: command.title_input.clone(),
                history_text: command.text.clone(),
                turn_input: command.text.clone(),
                trace_context: command.base.trace_context.clone(),
                input_id: command.input_id.clone(),
                input_source: Some(SyntheticUserMessageSource::WorkflowLaunch),
                workflow_launch: Some(workflow_launch),
                intent: None,
                persist_message: Box::new(move || {
                    persist_workflow_launch_user_message(
                        runtime,
                        PersistWorkflowLaunchUserMessageOptions {
                            message_id: persist_id,
                            text: command.text.clone(),
                            meta: persist_meta,
                            trace_context: command.base.trace_context.clone(),
                        },
                    )
                }),
                after_turn_boundary: None,
            },
        )
    }

    /// The options of [`record_external_user_prompt`].
    #[derive(Default)]
    pub struct RecordExternalUserPromptOptions {
        /// `goalSummaryTargetID?`.
        pub goal_summary_target_id: Option<String>,
        /// `traceContext?`.
        pub trace_context: Option<TraceContext>,
        /// `intent?`.
        pub intent: Option<TurnInputIntentMetadata>,
    }

    /// `recordExternalUserPrompt(input, options?)`.
    // WAITS ON: crate::runtime::methods::session_title::maybe_start_session_title_generation and
    // crate::runtime::methods::goal_summary_title::maybe_start_goal_summary_title_generation
    // (both files are skeletons, lane t5).
    #[cfg(any())]
    pub fn record_external_user_prompt(
        runtime: &AgentRuntime,
        input: &str,
        options: Option<RecordExternalUserPromptOptions>,
    ) -> Result<MessageId, RuntimeError> {
        let options = options.unwrap_or_default();
        let trace_context = options
            .trace_context
            .clone()
            .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
        // `options?.intent?.text?.trim() || input`.
        let canonical_input = options
            .intent
            .as_ref()
            .and_then(|intent| intent.text.as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or(input)
            .to_string();
        let message_id = create_message_id(None);
        let persist_id = message_id.clone();
        let persist_trace = trace_context.clone();
        let persist_intent = options.intent.clone();
        let title_id = message_id.clone();
        let title_trace = trace_context.clone();
        let title_input = canonical_input.clone();
        let goal_summary_target_id = options.goal_summary_target_id.clone();
        emit_control_only_user_turn(
            runtime,
            EmitControlOnlyUserTurnOptions {
                message_id: message_id.clone(),
                title_input: canonical_input,
                history_text: input.to_string(),
                turn_input: input.to_string(),
                trace_context,
                input_id: options
                    .intent
                    .as_ref()
                    .and_then(|intent| intent.source_command_id.clone()),
                input_source: None,
                workflow_launch: None,
                intent: options.intent.clone(),
                // The /goal command does not go through submitPrompt, but the objective of the
                // first goal is the user's real query; continuation reminders stay model-only.
                persist_message: Box::new(move || {
                    let session_input_id = persist_intent
                        .as_ref()
                        .and_then(|intent| intent.queue_item_id.clone());
                    persist_user_prompt(
                        runtime,
                        &persist_id,
                        input,
                        None,
                        &persist_trace,
                        Some(PersistUserPromptOptions {
                            intent: persist_intent,
                            session_input_id,
                            execution_kind: Some(TurnExecutionKind::ControlOnly),
                            ..PersistUserPromptOptions::default()
                        }),
                    )
                }),
                after_turn_boundary: Some(Box::new(move || {
                    // The first query starts the title sidecar while turnNumber is still 0;
                    // otherwise the first-turn gate takes it for a later turn.
                    let title_generation_started = maybe_start_session_title_generation(
                        runtime,
                        &title_input,
                        &title_id,
                        &title_trace,
                        goal_summary_target_id.clone(),
                    );
                    if !title_generation_started
                        && let Some(target_id) = goal_summary_target_id.as_ref()
                    {
                        maybe_start_goal_summary_title_generation(
                            runtime,
                            &title_input,
                            target_id,
                            Some(&title_trace),
                        );
                    }
                })),
            },
        )?;
        Ok(message_id)
    }
}
