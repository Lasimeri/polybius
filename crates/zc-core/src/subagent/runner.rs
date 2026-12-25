//! Port of `apps/zcode-cli/packages/core/src/subagent/runner.ts`: what SendMessage to a local
//! agent answers (`sendMessageToLocalAgent`'s texts and records): the pending message made from
//! the request (`createRuntimeTaskPendingMessage`), the success for each delivery
//! (`createSendMessageSuccess`) and the failure (`createSendMessageFailure`) with the refusal
//! texts; the tools a profile's launch allows (`resolveAllowedTools`, BRIEF-17); and the runner
//! itself: launch, run, start and stop (`launch_inner`, `run_inner`, `start_inner`,
//! `stop_task_inner`), the delivery to a running agent, the resume of an ended one, the watchdog,
//! the background run with its completion and its files.
//!
//! Not checked: whether every function of the original's file is here, and whether the chat
//! screen's own port (`polybius::chat_subagent::ScreenSubagentPort`) is still used.
//!
//! Every expected value in the tests is pinned by lanes/t3/message_texts_probe.ts (`send.*`) and
//! lanes/t3/send_message_probe.ts (`R.sendResult`).

use zc_contracts::interfaces::subagent_port::{
    SubagentSendMessageDelivery, SubagentSendMessageRequest, SubagentSendMessageResult,
    SubagentSendMessageStatus, SubagentTaskStatus,
};

use crate::runtime_task::registry::{
    RuntimeTaskPendingMessage, RuntimeTaskPendingMessageOrigin, RuntimeTaskSnapshot,
};
use crate::subagent::profile::{AgentProfile, is_built_in_explore_agent_profile};
use crate::subagent::tool_policy::filter_subagent_child_tool_names;

/// `SendMessage was aborted for <to>.` (the call was cancelled before it started).
pub fn send_message_aborted_text(to: &str) -> String {
    format!("SendMessage was aborted for {to}.")
}

/// `No active local_agent task found for target <to>.` (no task, or not a local agent).
pub fn no_local_agent_task_text(to: &str) -> String {
    format!("No active local_agent task found for target {to}.")
}

/// `Cannot resume local agent <id>: profile <type> is unavailable.`
pub fn profile_unavailable_text(agent_id: &str, agent_type: &str) -> String {
    format!("Cannot resume local agent {agent_id}: profile {agent_type} is unavailable.")
}

/// `Cannot resume local agent <id>: missing child session id.`
pub fn missing_child_session_text(agent_id: &str) -> String {
    format!("Cannot resume local agent {agent_id}: missing child session id.")
}

/// A task's status as the original prints it (`completed`, `killed`, ...).
pub fn task_status_text(status: SubagentTaskStatus) -> &'static str {
    match status {
        SubagentTaskStatus::Running => "running",
        SubagentTaskStatus::Completed => "completed",
        SubagentTaskStatus::Failed => "failed",
        SubagentTaskStatus::Cancelled => "cancelled",
        SubagentTaskStatus::Killed => "killed",
        SubagentTaskStatus::Stopped => "stopped",
        SubagentTaskStatus::Lost => "lost",
    }
}

/// `msg_<uuid>`, the id of a message to an agent.
pub fn create_send_message_id() -> String {
    format!("msg_{}", zc_libs::ids::uuid_v4())
}

/// `createRuntimeTaskPendingMessage`: the request as a meta message from the coordinator's call,
/// queued at `queued_at` (epoch ms).
pub fn create_runtime_task_pending_message(
    request: &SubagentSendMessageRequest,
    queued_at: i64,
) -> RuntimeTaskPendingMessage {
    RuntimeTaskPendingMessage {
        id: create_send_message_id(),
        is_meta: Some(true),
        message: request.message.clone(),
        origin: Some(RuntimeTaskPendingMessageOrigin {
            tool_call_id: Some(request.parent_tool_call_id.clone()),
        }),
        queued_at,
        summary: Some(request.summary.clone()),
        trace_context: Some(request.trace.clone()),
    }
}

/// `createSendMessageSuccess(task, message, delivery)`: the model's text for `delivery`; a
/// resumed agent names `task`'s (old) status and output file.
pub fn create_send_message_success(
    task: &RuntimeTaskSnapshot,
    message_id: &str,
    delivery: SubagentSendMessageDelivery,
) -> SubagentSendMessageResult {
    let agent_id = &task.agent_id;
    let provider_message = match delivery {
        SubagentSendMessageDelivery::Queued => {
            format!("Message queued for delivery to {agent_id} at its next tool round.")
        }
        SubagentSendMessageDelivery::ResumedBackground => format!(
            "Agent \"{agent_id}\" was stopped ({}); resumed it in the background with your message. You'll be notified when it finishes. Output: {}",
            task_status_text(task.status),
            task.output_file.as_deref().unwrap_or("undefined"),
        ),
        SubagentSendMessageDelivery::Steered => {
            format!("Message {message_id} was sent to its active turn for local agent {agent_id}.")
        }
    };
    SubagentSendMessageResult {
        status: SubagentSendMessageStatus::Success,
        message_id: message_id.to_string(),
        delivery: Some(delivery),
        message: Some(provider_message),
        error: None,
        agent_id: Some(agent_id.clone()),
        task_id: Some(task.task_id.clone()),
        output_file: task.output_file.clone(),
    }
}

/// `createSendMessageFailure(request, error)`: a failed result under a new message id.
pub fn create_send_message_failure(to: &str, error: &str) -> SubagentSendMessageResult {
    SubagentSendMessageResult {
        status: SubagentSendMessageStatus::Failed,
        message_id: create_send_message_id(),
        delivery: None,
        message: Some(error.to_string()),
        error: Some(error.to_string()),
        agent_id: Some(to.to_string()),
        task_id: None,
        output_file: None,
    }
}

/// `resolveAllowedTools`: the tools a launch of `profile` allows: the built-in Explore's allowed
/// tools (`explore_allowed`, the port's `getAllowedTools`), else the profile's list (none: an
/// empty list, which the runtime reads as "inherit every tool"); `Skill` added when the profile
/// preloads skills and does not disallow it; never the plan tools or a disallowed tool.
pub fn resolve_allowed_tools(profile: &AgentProfile, explore_allowed: &[&str]) -> Vec<String> {
    let mut base: Vec<String> = if is_built_in_explore_agent_profile(profile) {
        explore_allowed
            .iter()
            .map(|name| name.to_string())
            .collect()
    } else {
        profile.tools.clone().unwrap_or_default()
    };
    let disallowed = profile.disallowed_tools.as_deref().unwrap_or_default();
    if profile
        .skills
        .as_ref()
        .is_some_and(|skills| !skills.is_empty())
        && !disallowed.iter().any(|name| name == "Skill")
    {
        base.push("Skill".to_string());
    }
    filter_subagent_child_tool_names(&base, profile.disallowed_tools.as_deref())
}

/// The original's runner over the runtime (lane t12): `createExploreSubagentPort` and every
/// function of `runner.ts` in the original's order. The texts and records above are reached,
/// never copied (`createRuntimeTaskPendingMessage`, `createSendMessageSuccess`,
/// `createSendMessageFailure`, `resolveAllowedTools`).
///
/// Threads instead of promises (PORTING.md section 5, lanes/t5/STATUS.md section 2): a
/// `void promise` runs on a named thread of `zc_rt::registry`; a promise awaited by several
/// parties is a `SharedPromise`; `Promise.race` is one mailbox; `setTimeout` and `Date.now()`
/// are the clock of the options (`clock`, a Rust addition). An `AbortController` whose reason is
/// read back (`signal.reason`) is a [`SubagentTaskAbortHandle`]: the reason is stored before the
/// token is cancelled.
///
/// The usage of a child (`aggregateModelUsage` and its helpers) stands at the end; the rest is
/// in [`explore_port`].
pub mod on_runtime {
    use serde_json::Value;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::model::index::{
        ModelServerToolUsage, ModelUsage, get_model_usage_total_tokens, has_model_usage,
    };

    /// The port and every other function of `runner.ts`, in the original's order.
    pub mod explore_port {
        use super::*;
        use std::path::Path;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex, Weak};
        use std::time::Duration;

        use serde::Serialize;
        use serde_json::{Map, Value, json};
        use zc_contracts::config::index::DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS;
        use zc_contracts::errors::index::{
            CoreErrorType, CreateCoreErrorOptions, create_core_error,
        };
        use zc_contracts::events::session_events::{
            BackgroundResultOriginMeta, BackgroundSource, CreateSessionEventOptions, SessionEvent,
            SessionEventType, create_session_event,
        };
        use zc_contracts::interfaces::session_port::PortError;
        use zc_contracts::interfaces::shared::{SessionId, create_session_id, create_trace_id};
        use zc_contracts::interfaces::subagent_port::{
            SubagentBackgroundPolicy, SubagentLaunchOptions, SubagentLaunchRequest,
            SubagentOptionalMethod, SubagentPort, SubagentRunOptions, SubagentRunRequest,
            SubagentSendMessageDelivery, SubagentSendMessageOptions, SubagentSendMessageRequest,
            SubagentSendMessageResult, SubagentStartOptions, SubagentStartRequest,
            SubagentTaskSnapshot, SubagentTaskStatus,
        };
        use zc_contracts::logging::logger::{LogContext, Logger};
        use zc_contracts::model::index::ModelUsage;
        use zc_contracts::tools::agent::AgentTextContentBlockType;
        use zc_contracts::tools::agent::{AgentErrorCode, AgentOutput, AgentTextContentBlock};
        use zc_contracts::tracing::tracer::{
            CreateChildTraceContextOptions, TraceContext, create_child_trace_context,
            trace_context_to_log_context,
        };
        use zc_rt::{CancelGuard, CancelReason, CancelToken, Clock, Scheduled, mailbox};

        use super::super::{
            create_runtime_task_pending_message, create_send_message_failure,
            create_send_message_success, missing_child_session_text, no_local_agent_task_text,
            profile_unavailable_text, resolve_allowed_tools as resolve_allowed_tools_core,
            send_message_aborted_text,
        };
        use crate::errors::error_payload::{
            ErrorPayloadRole, select_execution_error_message, with_error_payload_role,
        };
        use crate::runtime::types::{RuntimeError, SharedPromise, ThrownError};
        use crate::runtime_task::registry::{
            InMemoryRuntimeTaskRegistry, RuntimeTaskMessageSink, RuntimeTaskPendingMessage,
            RuntimeTaskRegistry, RuntimeTaskSnapshot, RuntimeTaskType, RuntimeTaskUsageSnapshot,
            is_terminal_runtime_task,
        };
        use crate::subagent::completion_notification::{
            LocalAgentTaskNotificationInput, LocalAgentTaskNotificationStatus,
            format_local_agent_task_notification,
        };
        use crate::subagent::definitions::GetAgentDefinitions;
        use crate::subagent::explore_tools::EXPLORE_AGENT_ALLOWED_TOOLS;
        use crate::subagent::profile::{
            AgentProfile, BuiltInSubagentModelSelectionOverrides,
            is_built_in_explore_agent_profile, normalize_agent_profiles,
        };

        // -----------------------------------------------
        // Types of the port
        // -----------------------------------------------

        /// `onSessionReady`: called once the child session is persisted and readable, before the
        /// first model step.
        pub type SessionReadyHook = Arc<dyn Fn() -> Result<(), RuntimeError> + Send + Sync>;

        /// `registerMessageSink`.
        pub type RegisterMessageSink = Arc<dyn Fn(Arc<dyn RuntimeTaskMessageSink>) + Send + Sync>;

        /// `reportActivity`.
        pub type ReportActivity = Arc<dyn Fn() + Send + Sync>;

        /// `ExploreSubagentRuntimeRequest`.
        #[derive(Clone)]
        pub struct ExploreSubagentRuntimeRequest {
            pub agent_id: String,
            pub agent_type: String,
            pub allowed_tools: Vec<String>,
            /// Every read returns the registry's current foreground/background state (the
            /// original's getter `background`).
            pub background: Arc<dyn Fn() -> bool + Send + Sync>,
            pub disallowed_tools: Option<Vec<String>>,
            pub session_id: SessionId,
            pub description: String,
            pub max_turns: Option<i64>,
            /// Called after the child session is persisted and readable by projection/query, before
            /// the first model execution.
            pub on_session_ready: Option<SessionReadyHook>,
            pub permission_mode: Option<zc_shared::subagents_types::AgentPermissionMode>,
            pub prompt: String,
            pub profile: AgentProfile,
            pub register_message_sink: Option<RegisterMessageSink>,
            pub report_activity: Option<ReportActivity>,
            pub resume_from_store: Option<bool>,
            pub system_prompt: Option<String>,
            pub working_directory: String,
            pub workspace_root: String,
            pub trace_context: TraceContext,
        }

        /// `ExploreSubagentRuntimeResult`.
        #[derive(Debug, Clone)]
        pub struct ExploreSubagentRuntimeResult {
            pub response: String,
            pub trace_id: String,
            pub events: Vec<SessionEvent>,
        }

        /// `ParentTaskNotificationCommand`.
        #[derive(Debug, Clone)]
        pub struct ParentTaskNotificationCommand {
            pub origin_meta: BackgroundResultOriginMeta,
            pub text: String,
            pub trace_context: TraceContext,
            pub task_id: String,
        }

        /// `EnqueueParentTaskNotification`: a background completion must be written synchronously
        /// into the parent runtime's command queue (the original returns `undefined` so that an
        /// async enqueue is refused by the type checker); an `Err` is the original's throw.
        pub type EnqueueParentTaskNotification =
            Arc<dyn Fn(ParentTaskNotificationCommand) -> Result<(), RuntimeError> + Send + Sync>;

        /// `runExploreAgent(request, options)`; the options' `signal` is `cancel`.
        pub type RunExploreAgent = Arc<
            dyn Fn(
                    ExploreSubagentRuntimeRequest,
                    &SubagentRunOptions,
                    &CancelToken,
                ) -> Result<ExploreSubagentRuntimeResult, RuntimeError>
                + Send
                + Sync,
        >;

        /// `emitParentEvent(event, traceContext)`.
        pub type EmitParentEvent =
            Arc<dyn Fn(SessionEvent, &TraceContext) -> Result<(), RuntimeError> + Send + Sync>;

        /// `getAllowedTools(profile)`.
        pub type GetAllowedTools = Arc<dyn Fn(&AgentProfile) -> Vec<String> + Send + Sync>;

        /// `ExploreSubagentPortOptions`. `clock` is a Rust addition: the original's `Date.now()` and
        /// `setTimeout`.
        #[derive(Clone)]
        pub struct ExploreSubagentPortOptions {
            pub run_explore_agent: RunExploreAgent,
            pub emit_parent_event: EmitParentEvent,
            pub enqueue_parent_task_notification: Option<EnqueueParentTaskNotification>,
            pub output_root_dir: Option<String>,
            pub profiles: Option<Vec<AgentProfile>>,
            pub get_agent_definitions: Option<GetAgentDefinitions>,
            pub built_in_model_selection_overrides: Option<BuiltInSubagentModelSelectionOverrides>,
            pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
            pub create_agent_id: Option<Arc<dyn Fn() -> String + Send + Sync>>,
            pub get_allowed_tools: Option<GetAllowedTools>,
            pub inactivity_timeout_ms: Option<f64>,
            pub auto_background_ms: Option<f64>,
            pub logger: Option<Arc<dyn Logger>>,
            pub clock: Arc<dyn Clock>,
        }

        /// The original's `Map<string, AbortController>` of running tasks.
        type AbortControllers = Arc<Mutex<Vec<(String, Arc<TaskAbortInner>)>>>;

        fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
            mutex
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        /// The port object `createExploreSubagentPort` returns.
        pub struct ExploreSubagentPort {
            options: Arc<ExploreSubagentPortOptions>,
            registry: Arc<dyn RuntimeTaskRegistry>,
            abort_controllers: AbortControllers,
            borrowed_foreground_agent_ids: Arc<Mutex<Vec<String>>>,
            initial_profiles: Vec<AgentProfile>,
            auto_background_ms: Option<u64>,
        }

        /// `createExploreSubagentPort(options)`.
        pub fn create_explore_subagent_port(
            options: ExploreSubagentPortOptions,
        ) -> ExploreSubagentPort {
            let registry: Arc<dyn RuntimeTaskRegistry> = options
                .runtime_task_registry
                .clone()
                .unwrap_or_else(|| Arc::new(InMemoryRuntimeTaskRegistry::new()));
            let initial_profiles = normalize_agent_profiles(
                options.profiles.as_deref().unwrap_or_default(),
                options.built_in_model_selection_overrides.as_ref(),
            );
            let auto_background_ms = normalize_auto_background_ms(options.auto_background_ms);
            ExploreSubagentPort {
                options: Arc::new(options),
                registry,
                abort_controllers: Arc::new(Mutex::new(Vec::new())),
                borrowed_foreground_agent_ids: Arc::new(Mutex::new(Vec::new())),
                initial_profiles,
                auto_background_ms,
            }
        }

        /// A rejected promise of the runner as the port's error: a cancellation stays one, a core
        /// error keeps the name `CoreError`, anything else its own name.
        fn to_port_error(error: RuntimeError) -> PortError {
            match error {
                RuntimeError::Cancelled(reason) => PortError::Cancelled(reason),
                RuntimeError::Thrown(thrown) if thrown.core.is_some() => {
                    PortError::named("CoreError", thrown.message)
                }
                RuntimeError::Thrown(thrown) => PortError::named(thrown.name, thrown.message),
            }
        }

        /// `isCoreError(error)` of a thrown value.
        fn is_core_runtime_error(error: &RuntimeError) -> bool {
            matches!(error, RuntimeError::Thrown(thrown) if thrown.core.is_some())
        }

        /// A core error with `context` and the flags the original passes.
        fn core_error(
            type_: CoreErrorType,
            message: &str,
            context: Map<String, Value>,
            cause: Option<RuntimeError>,
            retryable: bool,
        ) -> RuntimeError {
            RuntimeError::from(create_core_error(
                type_,
                message,
                Some(CreateCoreErrorOptions {
                    cause: cause
                        .map(|cause| Arc::new(cause) as Arc<dyn std::error::Error + Send + Sync>),
                    context: Some(context),
                    recoverable: Some(true),
                    retryable: retryable.then_some(true),
                }),
            ))
        }

        /// An object of the entries that are present (a JavaScript object literal whose
        /// `undefined` values vanish when it is serialized).
        fn object(entries: Vec<(&str, Option<Value>)>) -> Map<String, Value> {
            let mut map = Map::new();
            for (key, value) in entries {
                if let Some(value) = value {
                    map.insert(key.to_string(), value);
                }
            }
            map
        }

        /// A present value.
        fn some<T: Serialize>(value: T) -> Option<Value> {
            serde_json::to_value(value).ok()
        }

        /// `{ ...traceContextToLogContext(trace), ...fields }`.
        fn log_context(trace: &TraceContext, fields: Map<String, Value>) -> LogContext {
            let mut merged = match serde_json::to_value(trace_context_to_log_context(trace)) {
                Ok(Value::Object(map)) => map,
                _ => Map::new(),
            };
            merged.extend(fields);
            serde_json::from_value(Value::Object(merged)).unwrap_or_default()
        }

        impl ExploreSubagentPort {
            /// `getProfiles`.
            fn get_profiles(&self) -> Vec<AgentProfile> {
                match &self.options.get_agent_definitions {
                    Some(get_agent_definitions) => get_agent_definitions().active_agents,
                    None => self.initial_profiles.clone(),
                }
            }

            fn remove_borrowed(&self, agent_id: &str) {
                lock(&self.borrowed_foreground_agent_ids).retain(|id| id != agent_id);
            }

            /// `launch(rawRequest, launchOptions)`.
            fn launch_inner(
                &self,
                raw_request: &SubagentLaunchRequest,
                launch_options: &SubagentLaunchOptions,
                cancel: &CancelToken,
            ) -> Result<AgentOutput, RuntimeError> {
                let (profile, request) =
                    resolve_agent_profile_for_request(&self.get_profiles(), &raw_request.run)?;
                let execution_request = to_subagent_execution_request(&SubagentLaunchRequest {
                    run: request,
                    run_in_background: raw_request.run_in_background,
                });
                let background_requested =
                    raw_request.run_in_background == Some(true) || profile.background == Some(true);
                if background_requested {
                    if launch_options
                        .model_override
                        .as_ref()
                        .is_some_and(|model_override| {
                            model_override.background == SubagentBackgroundPolicy::Deny
                        })
                    {
                        // A one-shot model and dynamic credentials cannot leave the parent loop's
                        // lifetime for the background.
                        return Err(core_error(
                            CoreErrorType::ToolExecutionFailed,
                            "Idle-time tasks do not support background agents. Run this agent in the foreground.",
                            object(vec![
                                ("code", some(AgentErrorCode::BackgroundUnavailable.as_str())),
                                ("agentType", some(&raw_request.run.agent_type)),
                                (
                                    "parentToolCallId",
                                    some(&raw_request.run.parent_tool_call_id),
                                ),
                            ]),
                            None,
                            false,
                        ));
                    }
                    return self.start_inner(
                        &execution_request,
                        &SubagentStartOptions {
                            model: launch_options.model.clone(),
                            model_override: launch_options.model_override.clone(),
                        },
                        cancel,
                    );
                }
                self.run_inner(&execution_request, launch_options, cancel)
            }

            /// `run(rawRequest, runOptions)`.
            fn run_inner(
                &self,
                raw_request: &SubagentRunRequest,
                run_options: &SubagentRunOptions,
                cancel: &CancelToken,
            ) -> Result<AgentOutput, RuntimeError> {
                let options = &self.options;
                let registry = &self.registry;
                let (profile, request) =
                    resolve_agent_profile_for_request(&self.get_profiles(), raw_request)?;
                let lifecycle = create_subagent_lifecycle(options, &request, &profile);
                let started_at = lifecycle.started_at;

                registry.register(create_runtime_task_snapshot(
                    CreateRuntimeTaskSnapshotInput {
                        is_backgrounded: false,
                        lifecycle: &lifecycle,
                        request: &request,
                        started_at,
                        status: SubagentTaskStatus::Running,
                    },
                ));
                if let Err(error) =
                    write_agent_metadata_file(options, &lifecycle, &request, "running", Map::new())
                {
                    // The child runtime has not started when the start metadata fails; a running
                    // task left behind would make the parent think a background task still runs.
                    registry.remove(&lifecycle.agent_id);
                    return Err(error);
                }

                let task_abort = create_subagent_task_abort_controller(
                    &self.abort_controllers,
                    &lifecycle.agent_id,
                    Some(cancel),
                );
                let has_foreground_model_override = run_options
                    .model_override
                    .as_ref()
                    .is_some_and(|model_override| {
                        model_override.background == SubagentBackgroundPolicy::Deny
                    });
                if has_foreground_model_override {
                    lock(&self.borrowed_foreground_agent_ids).push(lifecycle.agent_id.clone());
                }
                let activity_watchdog =
                    create_subagent_activity_watchdog(CreateSubagentActivityWatchdogOptions {
                        abort: task_abort.clone(),
                        lifecycle: lifecycle.clone(),
                        logger: options.logger.clone(),
                        request: request.clone(),
                        timeout_ms: options
                            .inactivity_timeout_ms
                            .unwrap_or(DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS as f64),
                        clock: options.clock.clone(),
                    });
                let ready_gate = create_subagent_session_ready_gate();
                // The child's persistence or resume may hang before onSessionReady; the watchdog
                // and the abort guard cover the whole setup.
                activity_watchdog.start();
                let completion: SharedPromise<Result<CompletedAgentRun, RuntimeError>> =
                    SharedPromise::new();
                let (race_sender, race_mailbox) = mailbox::<RunRaceEvent>();
                {
                    let options = options.clone();
                    let request = request.clone();
                    let lifecycle = lifecycle.clone();
                    let registry = registry.clone();
                    let child_options = SubagentRunOptions {
                        model: run_options.model.clone(),
                        model_override: run_options.model_override.clone(),
                    };
                    let signal = task_abort.signal();
                    let watchdog = activity_watchdog.clone();
                    let ready_gate = ready_gate.clone();
                    let completion = completion.clone();
                    let race_sender = race_sender.clone();
                    let allowed_tools = resolve_allowed_tools(&profile, &options);
                    let model = profile.model_selection.as_ref().map(|selection| {
                        format!("{}/{}", selection.provider_id, selection.model_id)
                    });
                    zc_rt::registry::spawn("subagent-run", move || {
                        let ready_options = options.clone();
                        let ready_request = request.clone();
                        let ready_lifecycle = lifecycle.clone();
                        let ready_gate_on_ready = ready_gate.clone();
                        let on_session_ready: SessionReadyHook = Arc::new(move || {
                            emit_subagent_event(
                                &ready_options,
                                SessionEventType::SubagentSpawned,
                                &ready_request,
                                &ready_lifecycle.run_trace_context,
                                object(vec![
                                    ("agentId", some(&ready_lifecycle.agent_id)),
                                    ("agentType", some(&ready_request.agent_type)),
                                    ("childSessionId", some(&ready_lifecycle.child_session_id)),
                                    ("description", some(&ready_request.description)),
                                    ("prompt", some(&ready_request.prompt)),
                                    ("parentToolCallId", some(&ready_request.parent_tool_call_id)),
                                    ("status", some("running")),
                                    ("allowedTools", some(&allowed_tools)),
                                    ("model", model.as_ref().and_then(some)),
                                ]),
                            )?;
                            ready_gate_on_ready.resolve(Ok(()));
                            Ok(())
                        });
                        let report_activity: ReportActivity = {
                            let watchdog = watchdog.clone();
                            Arc::new(move || watchdog.report_activity())
                        };
                        let result = run_agent_to_completion(
                            &options,
                            &request,
                            &lifecycle,
                            &registry,
                            &child_options,
                            &signal,
                            MonitorOptions {
                                report_activity: Some(report_activity),
                            },
                            SubagentExecutionOptions {
                                resume_from_store: None,
                                on_session_ready: Some(on_session_ready),
                                on_session_start_failed: None,
                            },
                        );
                        // `void completionPromise.catch((error) => readyGate.reject(error))`.
                        if let Err(error) = &result {
                            ready_gate.resolve(Err(error.clone()));
                        }
                        completion.resolve(result);
                        let _ = race_sender.send(RunRaceEvent::Completed);
                    });
                }
                if let Err(error) = guard_subagent_promise_with_abort(
                    &ready_gate,
                    &request,
                    &lifecycle,
                    Some(&task_abort),
                ) {
                    activity_watchdog.stop();
                    task_abort.abort(error.clone());
                    task_abort.dispose();
                    self.remove_borrowed(&lifecycle.agent_id);
                    registry.remove(&lifecycle.agent_id);
                    return Err(error);
                }

                if let Some(logger) = &options.logger {
                    logger.info(
                        "Explore subagent spawned",
                        Some(&log_context(
                            &lifecycle.run_trace_context,
                            object(vec![
                                ("agentId", some(&lifecycle.agent_id)),
                                ("agentType", some(&request.agent_type)),
                                ("event", some("subagent.spawned")),
                                ("module", some("core.subagent")),
                                ("parentToolCallId", some(&request.parent_tool_call_id)),
                                ("status", some("started")),
                            ]),
                        )),
                    );
                }

                // The race's own waiters end with it: their token is cancelled before the winner's
                // result is used.
                let race_cancel = task_abort.signal().child();
                let mut auto_background_timer: Option<AutoBackgroundTimer> = None;
                let outcome = (|| -> Result<AgentOutput, RuntimeError> {
                    auto_background_timer =
                        match (has_foreground_model_override, self.auto_background_ms) {
                            (false, Some(auto_background_ms)) => {
                                let race_sender = race_sender.clone();
                                Some(create_auto_background_timer(
                                    registry,
                                    &lifecycle.agent_id,
                                    auto_background_ms,
                                    Some(&task_abort.signal()),
                                    &options.clock,
                                    Box::new(move |kind| {
                                        let _ = race_sender.send(RunRaceEvent::Background(kind));
                                    }),
                                ))
                            }
                            _ => None,
                        };
                    if !has_foreground_model_override {
                        let registry = registry.clone();
                        let agent_id = lifecycle.agent_id.clone();
                        let race_cancel = race_cancel.clone();
                        let race_sender = race_sender.clone();
                        zc_rt::registry::spawn("subagent-background-request", move || {
                            if let Ok(task) =
                                registry.wait_for_background_request(&agent_id, &race_cancel)
                            {
                                let _ = race_sender.send(RunRaceEvent::Background(match task {
                                    Some(_) => BackgroundRaceKind::Backgrounded,
                                    None => BackgroundRaceKind::Ignored,
                                }));
                            }
                        });
                    }
                    let winner = match race_mailbox.recv(&task_abort.signal()) {
                        Ok(event) => event,
                        Err(_) => {
                            return Err(abort_rejection(&task_abort, &request, &lifecycle));
                        }
                    };
                    race_cancel.cancel(CancelReason::Superseded);

                    if winner == RunRaceEvent::Background(BackgroundRaceKind::Backgrounded) {
                        task_abort.detach_parent();
                        activity_watchdog.stop();
                        {
                            let options = options.clone();
                            let request = request.clone();
                            let lifecycle = lifecycle.clone();
                            let registry = registry.clone();
                            let completion = completion.clone();
                            let task_abort = task_abort.clone();
                            zc_rt::registry::spawn("subagent-background-finalize", move || {
                                let finalized = match completion.wait(&CancelToken::new()) {
                                    Ok(Ok(completed)) => finalize_background_completion(
                                        &options, &request, &lifecycle, &registry, &completed,
                                    ),
                                    Ok(Err(error)) => Err(error),
                                    Err(error) => Err(RuntimeError::from(error)),
                                };
                                if let Err(error) = finalized {
                                    let _ = finalize_background_failure(
                                        &options, &request, &lifecycle, &registry, &error,
                                    );
                                }
                                task_abort.dispose();
                            });
                        }
                        return Ok(create_agent_backgrounded_output(&request, &lifecycle));
                    }

                    // The original's two branches (completed winner / ignored background) both
                    // await the guarded completion.
                    let completed = guard_subagent_promise_with_abort(
                        &completion,
                        &request,
                        &lifecycle,
                        Some(&task_abort),
                    )?;
                    if let Some(timer) = &auto_background_timer {
                        timer.cancel();
                    }
                    activity_watchdog.stop();
                    task_abort.dispose();
                    self.remove_borrowed(&lifecycle.agent_id);

                    write_completed_agent_artifacts(
                        options,
                        &lifecycle,
                        &request,
                        &completed.output,
                    )?;
                    let output = completed.output.clone();
                    let completed_at = options.clock.wall_ms();
                    registry.update(&lifecycle.agent_id, &mut |task| RuntimeTaskSnapshot {
                        status: SubagentTaskStatus::Completed,
                        completed_at: Some(completed_at),
                        output: Some(output.clone().into_output()),
                        usage: Some(completed_usage(&output)),
                        ..without_runtime_message_state(task)
                    });

                    emit_subagent_event(
                        options,
                        SessionEventType::SubagentStopped,
                        &request,
                        &lifecycle.run_trace_context,
                        object(vec![
                            ("agentId", some(&lifecycle.agent_id)),
                            ("agentType", some(&request.agent_type)),
                            ("childSessionId", some(&lifecycle.child_session_id)),
                            ("parentToolCallId", some(&request.parent_tool_call_id)),
                            ("status", some("completed")),
                            ("totalDurationMs", some(output.total_duration_ms)),
                            ("totalToolUseCount", some(output.total_tool_use_count)),
                            ("totalTokens", output.total_tokens.and_then(some)),
                        ]),
                    )?;

                    if let Some(logger) = &options.logger {
                        logger.info(
                            "Explore subagent completed",
                            Some(&log_context(
                                &lifecycle.run_trace_context,
                                object(vec![
                                    ("agentId", some(&lifecycle.agent_id)),
                                    ("durationMs", some(output.total_duration_ms)),
                                    ("event", some("subagent.completed")),
                                    ("module", some("core.subagent")),
                                    ("status", some("completed")),
                                    ("totalToolUseCount", some(output.total_tool_use_count)),
                                    ("totalTokens", output.total_tokens.and_then(some)),
                                ]),
                            )),
                        );
                    }

                    Ok(output.into_output())
                })();
                let result = match outcome {
                    Ok(output) => Ok(output),
                    Err(error) => {
                        activity_watchdog.stop();
                        task_abort.dispose();
                        self.remove_borrowed(&lifecycle.agent_id);
                        let total_duration_ms = options.clock.wall_ms() - lifecycle.started_at;
                        let error_message = error.message();
                        let caught = (|| -> Result<(), RuntimeError> {
                            write_failed_agent_artifacts(
                                options,
                                &lifecycle,
                                &request,
                                &error_message,
                            )?;
                            let completed_at = options.clock.wall_ms();
                            registry.update(&lifecycle.agent_id, &mut |task| RuntimeTaskSnapshot {
                                status: SubagentTaskStatus::Failed,
                                completed_at: Some(completed_at),
                                error: Some(error_message.clone()),
                                usage: Some(RuntimeTaskUsageSnapshot {
                                    duration_ms: Some(total_duration_ms as f64),
                                    ..RuntimeTaskUsageSnapshot::default()
                                }),
                                ..without_runtime_message_state(task)
                            });
                            emit_subagent_event(
                                options,
                                SessionEventType::SubagentStopped,
                                &request,
                                &lifecycle.run_trace_context,
                                object(vec![
                                    ("agentId", some(&lifecycle.agent_id)),
                                    ("agentType", some(&request.agent_type)),
                                    ("childSessionId", some(&lifecycle.child_session_id)),
                                    ("parentToolCallId", some(&request.parent_tool_call_id)),
                                    ("status", some("failed")),
                                    ("totalDurationMs", some(total_duration_ms)),
                                    ("error", some(&error_message)),
                                ]),
                            )
                        })();
                        match caught {
                            Err(thrown) => Err(thrown),
                            Ok(()) if is_core_runtime_error(&error) => Err(error),
                            Ok(()) => {
                                // This layer describes only the parent Agent tool call's lifecycle
                                // failure; the real provider or model error is in the cause chain.
                                let context = with_error_payload_role(
                                    Some(&object(vec![
                                        ("code", some(AgentErrorCode::ChildRuntimeFailed.as_str())),
                                        ("agentId", some(&lifecycle.agent_id)),
                                        ("agentType", some(&request.agent_type)),
                                        ("parentToolCallId", some(&request.parent_tool_call_id)),
                                    ])),
                                    ErrorPayloadRole::Wrapper,
                                );
                                Err(core_error(
                                    CoreErrorType::ToolExecutionFailed,
                                    "Explore subagent failed",
                                    context,
                                    Some(error),
                                    false,
                                ))
                            }
                        }
                    }
                };
                activity_watchdog.stop();
                if let Some(timer) = &auto_background_timer {
                    timer.cancel();
                }
                result
            }

            /// `start(rawRequest, startOptions)`.
            fn start_inner(
                &self,
                raw_request: &SubagentStartRequest,
                start_options: &SubagentStartOptions,
                cancel: &CancelToken,
            ) -> Result<AgentOutput, RuntimeError> {
                let options = &self.options;
                let registry = &self.registry;
                let (profile, request) =
                    resolve_agent_profile_for_request(&self.get_profiles(), raw_request)?;
                let lifecycle = create_subagent_lifecycle(options, &request, &profile);
                let started_at = lifecycle.started_at;
                let output = create_agent_backgrounded_output(&request, &lifecycle);

                registry.register(create_runtime_task_snapshot(
                    CreateRuntimeTaskSnapshotInput {
                        is_backgrounded: true,
                        lifecycle: &lifecycle,
                        request: &request,
                        started_at,
                        status: SubagentTaskStatus::Running,
                    },
                ));
                if let Err(error) =
                    write_agent_metadata_file(options, &lifecycle, &request, "running", Map::new())
                {
                    // A failed setup removes the record: no fake running background task.
                    registry.remove(&lifecycle.agent_id);
                    return Err(error);
                }

                let task_abort = create_subagent_task_abort_controller(
                    &self.abort_controllers,
                    &lifecycle.agent_id,
                    None,
                );
                if let Some(reason) = cancel.reason() {
                    task_abort.abort(RuntimeError::Cancelled(reason));
                }
                let ready_gate = create_subagent_session_ready_gate();
                {
                    let options = options.clone();
                    let request = request.clone();
                    let lifecycle = lifecycle.clone();
                    let registry = registry.clone();
                    let child_options = SubagentRunOptions {
                        model: start_options.model.clone(),
                        model_override: start_options.model_override.clone(),
                    };
                    let signal = task_abort.signal();
                    let allowed_tools = resolve_allowed_tools(&profile, &options);
                    let model = profile.model_selection.as_ref().map(|selection| {
                        format!("{}/{}", selection.provider_id, selection.model_id)
                    });
                    let ready_gate_on_ready = ready_gate.clone();
                    let ready_gate_on_failure = ready_gate.clone();
                    let ready_options = options.clone();
                    let ready_request = request.clone();
                    let ready_lifecycle = lifecycle.clone();
                    let on_session_ready: SessionReadyHook = Arc::new(move || {
                        emit_subagent_event(
                            &ready_options,
                            SessionEventType::SubagentSpawned,
                            &ready_request,
                            &ready_lifecycle.run_trace_context,
                            object(vec![
                                ("agentId", some(&ready_lifecycle.agent_id)),
                                ("agentType", some(&ready_request.agent_type)),
                                ("background", some(true)),
                                ("childSessionId", some(&ready_lifecycle.child_session_id)),
                                ("description", some(&ready_request.description)),
                                ("prompt", some(&ready_request.prompt)),
                                ("parentToolCallId", some(&ready_request.parent_tool_call_id)),
                                ("status", some("running")),
                                ("allowedTools", some(&allowed_tools)),
                                ("outputFile", some(&ready_lifecycle.output_file)),
                                ("model", model.as_ref().and_then(some)),
                            ]),
                        )?;
                        ready_gate_on_ready.resolve(Ok(()));
                        Ok(())
                    });
                    let task_abort_on_settled = task_abort.clone();
                    zc_rt::registry::spawn("subagent-background", move || {
                        run_background_agent(
                            &options,
                            &request,
                            &lifecycle,
                            &registry,
                            &child_options,
                            &signal,
                            SubagentExecutionOptions {
                                resume_from_store: None,
                                on_session_ready: Some(on_session_ready),
                                on_session_start_failed: Some(Arc::new(move |error| {
                                    ready_gate_on_failure.resolve(Err(error));
                                })),
                            },
                            Some(Box::new(move || task_abort_on_settled.dispose())),
                        );
                    });
                }
                let ready = ready_gate
                    .wait(&CancelToken::new())
                    .map_err(RuntimeError::from)
                    .and_then(|ready| ready);
                if let Err(error) = ready {
                    task_abort.abort(error.clone());
                    registry.remove(&lifecycle.agent_id);
                    return Err(error);
                }

                if let Some(logger) = &options.logger {
                    logger.info(
                        "Explore subagent background task started",
                        Some(&log_context(
                            &lifecycle.run_trace_context,
                            object(vec![
                                ("agentId", some(&lifecycle.agent_id)),
                                ("agentType", some(&request.agent_type)),
                                ("event", some("subagent.background.started")),
                                ("module", some("core.subagent")),
                                ("parentToolCallId", some(&request.parent_tool_call_id)),
                                ("status", some("started")),
                            ]),
                        )),
                    );
                }
                Ok(output)
            }

            /// `stopTask(taskId, stopOptions)`.
            fn stop_task_inner(
                &self,
                task_id: &str,
                cancel: &CancelToken,
            ) -> Result<Option<RuntimeTaskSnapshot>, RuntimeError> {
                if let Some(reason) = cancel.reason() {
                    return Err(RuntimeError::Cancelled(reason));
                }
                let Some(task) = self.registry.get(task_id) else {
                    return Ok(None);
                };
                if task.type_ != RuntimeTaskType::LocalAgent {
                    return Ok(Some(task));
                }
                if is_terminal_runtime_task(task.status) {
                    return Ok(Some(task));
                }

                let Some(stopped) =
                    create_background_stopped_task(&self.options, &self.registry, &task)
                else {
                    return Ok(None);
                };
                let abort_controllers = self.abort_controllers.clone();
                let task_id = task_id.to_string();
                finalize_background_stopped(
                    &self.options,
                    &self.registry,
                    &stopped,
                    Some(Box::new(move || {
                        let controller = {
                            let mut controllers = lock(&abort_controllers);
                            let found = controllers
                                .iter()
                                .find(|(id, _)| *id == task_id)
                                .map(|(_, controller)| controller.clone());
                            controllers.retain(|(id, _)| *id != task_id);
                            found
                        };
                        if let Some(controller) = controller {
                            controller.abort(RuntimeError::new(format!(
                                "{}: {task_id}",
                                BACKGROUND_AGENT_STOPPED_STATE.message
                            )));
                        }
                    })),
                )
            }
        }

        /// A snapshot of the registry as the port's task snapshot (`RuntimeTaskSnapshot extends
        /// SubagentTaskSnapshot`).
        fn to_subagent_task_snapshot(task: RuntimeTaskSnapshot) -> SubagentTaskSnapshot {
            SubagentTaskSnapshot {
                task_id: task.task_id,
                agent_id: task.agent_id,
                agent_type: task.agent_type,
                description: task.description,
                status: task.status,
                started_at: task.started_at,
                completed_at: task.completed_at,
                child_session_id: task.child_session_id,
                parent_tool_call_id: task.parent_tool_call_id,
                pid: task.pid,
                error: task.error,
                output: task.output,
                output_file: task.output_file,
                notified: task.notified,
            }
        }

        impl SubagentPort for ExploreSubagentPort {
            fn implements(&self, method: SubagentOptionalMethod) -> bool {
                matches!(
                    method,
                    SubagentOptionalMethod::Start
                        | SubagentOptionalMethod::BackgroundTask
                        | SubagentOptionalMethod::GetTask
                        | SubagentOptionalMethod::WaitForTask
                        | SubagentOptionalMethod::StopTask
                        | SubagentOptionalMethod::SendMessage
                )
            }

            fn launch(
                &self,
                request: &SubagentLaunchRequest,
                options: &SubagentLaunchOptions,
                cancel: &CancelToken,
            ) -> Result<AgentOutput, PortError> {
                self.launch_inner(request, options, cancel)
                    .map_err(to_port_error)
            }

            fn run(
                &self,
                request: &SubagentRunRequest,
                options: &SubagentRunOptions,
                cancel: &CancelToken,
            ) -> Result<AgentOutput, PortError> {
                self.run_inner(request, options, cancel)
                    .map_err(to_port_error)
            }

            fn start(
                &self,
                request: &SubagentStartRequest,
                options: &SubagentStartOptions,
                cancel: &CancelToken,
            ) -> Result<AgentOutput, PortError> {
                self.start_inner(request, options, cancel)
                    .map_err(to_port_error)
            }

            /// `getTask(taskId)`.
            fn get_task(&self, task_id: &str) -> Result<Option<SubagentTaskSnapshot>, PortError> {
                Ok(self.registry.get(task_id).map(to_subagent_task_snapshot))
            }

            /// `backgroundTask(taskId)`.
            fn background_task(
                &self,
                task_id: &str,
            ) -> Result<Option<SubagentTaskSnapshot>, PortError> {
                if lock(&self.borrowed_foreground_agent_ids)
                    .iter()
                    .any(|id| id == task_id)
                {
                    return Ok(self.registry.get(task_id).map(to_subagent_task_snapshot));
                }
                self.registry.request_background(task_id);
                Ok(self.registry.get(task_id).map(to_subagent_task_snapshot))
            }

            /// `waitForTask(taskId, waitOptions)`.
            fn wait_for_task(
                &self,
                task_id: &str,
                cancel: &CancelToken,
            ) -> Result<Option<SubagentTaskSnapshot>, PortError> {
                self.registry
                    .wait_for_terminal(task_id, cancel)
                    .map(|task| task.map(to_subagent_task_snapshot))
                    .map_err(PortError::Cancelled)
            }

            fn stop_task(
                &self,
                task_id: &str,
                cancel: &CancelToken,
            ) -> Result<Option<SubagentTaskSnapshot>, PortError> {
                self.stop_task_inner(task_id, cancel)
                    .map(|task| task.map(to_subagent_task_snapshot))
                    .map_err(to_port_error)
            }

            /// `sendMessage(request, sendOptions)`.
            fn send_message(
                &self,
                request: &SubagentSendMessageRequest,
                options: &SubagentSendMessageOptions,
                cancel: &CancelToken,
            ) -> Result<SubagentSendMessageResult, PortError> {
                send_message_to_local_agent(
                    &self.options,
                    &self.get_profiles(),
                    &self.registry,
                    &self.abort_controllers,
                    request,
                    options,
                    cancel,
                )
                .map_err(to_port_error)
            }
        }

        // -----------------------------------------------
        // The lifecycle of one child
        // -----------------------------------------------

        /// `SubagentLifecycle`.
        #[derive(Debug, Clone)]
        struct SubagentLifecycle {
            agent_id: String,
            child_session_id: SessionId,
            metadata_file: String,
            output_file: String,
            task_output_file: String,
            profile: AgentProfile,
            /// Epoch ms.
            started_at: i64,
            run_trace_context: TraceContext,
            child_trace_context: TraceContext,
        }

        /// `AgentProfileResolution` (a short-lived value: the profile stays inline).
        #[derive(Debug, Clone, PartialEq)]
        #[allow(clippy::large_enum_variant)]
        enum AgentProfileResolution {
            Matched {
                profile: AgentProfile,
            },
            NotFound {
                available_agent_types: Vec<String>,
            },
            Ambiguous {
                available_agent_types: Vec<String>,
                matches: Vec<String>,
            },
        }

        /// `{ kind: "backgrounded" | "ignored" }`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum BackgroundRaceKind {
            Backgrounded,
            Ignored,
        }

        /// One contender of `run`'s `Promise.race` (the completion, the background request, the
        /// auto-background timer).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum RunRaceEvent {
            Completed,
            Background(BackgroundRaceKind),
        }

        /// `AutoBackgroundTimer`.
        /// The original's `promise` member is read through `notify` (the run's race mailbox); the
        /// shared state keeps the promise itself.
        struct AutoBackgroundTimer {
            shared: Arc<AutoBackgroundTimerShared>,
        }

        struct AutoBackgroundTimerShared {
            state: Mutex<AutoBackgroundTimerState>,
            promise: SharedPromise<BackgroundRaceKind>,
            notify: Box<dyn Fn(BackgroundRaceKind) + Send + Sync>,
        }

        struct AutoBackgroundTimerState {
            finished: bool,
            timer: Option<Scheduled>,
            abort_guard: Option<CancelGuard>,
        }

        impl AutoBackgroundTimerShared {
            /// `complete(value)`.
            fn complete(&self, value: BackgroundRaceKind) {
                let (timer, guard) = {
                    let mut state = lock(&self.state);
                    if state.finished {
                        return;
                    }
                    state.finished = true;
                    (state.timer.take(), state.abort_guard.take())
                };
                drop(timer);
                drop(guard);
                self.promise.resolve(value);
                (self.notify)(value);
            }
        }

        impl AutoBackgroundTimer {
            /// `cancel()`.
            fn cancel(&self) {
                self.shared.complete(BackgroundRaceKind::Ignored);
            }
        }

        /// `SubagentTaskAbortHandle`: the controller of one task, with the reason it was aborted
        /// with (stored before its token is cancelled).
        #[derive(Clone)]
        struct SubagentTaskAbortHandle {
            inner: Arc<TaskAbortInner>,
        }

        struct TaskAbortInner {
            agent_id: String,
            signal: CancelToken,
            reason: Mutex<Option<RuntimeError>>,
            parent_guard: Mutex<Option<CancelGuard>>,
            abort_controllers: AbortControllers,
        }

        impl TaskAbortInner {
            /// `controller.abort(reason)`: the first reason wins.
            fn abort(&self, reason: RuntimeError) {
                {
                    let mut slot = lock(&self.reason);
                    if slot.is_some() || self.signal.is_cancelled() {
                        return;
                    }
                    *slot = Some(reason.clone());
                }
                let cancel_reason = match reason {
                    RuntimeError::Cancelled(reason) => reason,
                    RuntimeError::Thrown(thrown) => CancelReason::Other(thrown.message),
                };
                self.signal.cancel(cancel_reason);
            }

            /// `signal.reason`.
            fn reason(&self) -> Option<RuntimeError> {
                lock(&self.reason)
                    .clone()
                    .or_else(|| self.signal.reason().map(RuntimeError::Cancelled))
            }
        }

        impl SubagentTaskAbortHandle {
            fn abort(&self, reason: RuntimeError) {
                self.inner.abort(reason);
            }

            fn signal(&self) -> CancelToken {
                self.inner.signal.clone()
            }

            fn detach_parent(&self) {
                let guard = lock(&self.inner.parent_guard).take();
                drop(guard);
            }

            fn dispose(&self) {
                self.detach_parent();
                lock(&self.inner.abort_controllers).retain(|(id, controller)| {
                    !(*id == self.inner.agent_id && Arc::ptr_eq(controller, &self.inner))
                });
            }
        }

        /// `createSubagentTaskAbortController(abortControllers, agentId, parentSignal)`.
        fn create_subagent_task_abort_controller(
            abort_controllers: &AbortControllers,
            agent_id: &str,
            parent_signal: Option<&CancelToken>,
        ) -> SubagentTaskAbortHandle {
            let inner = Arc::new(TaskAbortInner {
                agent_id: agent_id.to_string(),
                signal: CancelToken::new(),
                reason: Mutex::new(None),
                parent_guard: Mutex::new(None),
                abort_controllers: abort_controllers.clone(),
            });
            {
                let mut controllers = lock(abort_controllers);
                match controllers.iter_mut().find(|(id, _)| id == agent_id) {
                    Some(entry) => entry.1 = inner.clone(),
                    None => controllers.push((agent_id.to_string(), inner.clone())),
                }
            }
            if let Some(parent_signal) = parent_signal {
                match parent_signal.reason() {
                    Some(reason) => inner.abort(RuntimeError::Cancelled(reason)),
                    None => {
                        let weak: Weak<TaskAbortInner> = Arc::downgrade(&inner);
                        let guard = parent_signal.on_cancel(move |reason| {
                            if let Some(inner) = weak.upgrade() {
                                inner.abort(RuntimeError::Cancelled(reason.clone()));
                            }
                        });
                        *lock(&inner.parent_guard) = Some(guard);
                    }
                }
            }
            SubagentTaskAbortHandle { inner }
        }

        /// `normalizeAutoBackgroundMs(value)`.
        fn normalize_auto_background_ms(value: Option<f64>) -> Option<u64> {
            match value {
                Some(value) if value.is_finite() && value > 0.0 => Some(value.trunc() as u64),
                _ => None,
            }
        }

        /// `createAutoBackgroundTimer(registry, agentId, timeoutMs, signal)`; `notify` receives the
        /// value the promise settles with (it joins `run`'s race).
        fn create_auto_background_timer(
            registry: &Arc<dyn RuntimeTaskRegistry>,
            agent_id: &str,
            timeout_ms: u64,
            signal: Option<&CancelToken>,
            clock: &Arc<dyn Clock>,
            notify: Box<dyn Fn(BackgroundRaceKind) + Send + Sync>,
        ) -> AutoBackgroundTimer {
            let promise = SharedPromise::new();
            let shared = Arc::new(AutoBackgroundTimerShared {
                state: Mutex::new(AutoBackgroundTimerState {
                    finished: false,
                    timer: None,
                    abort_guard: None,
                }),
                promise,
                notify,
            });
            if signal.is_some_and(CancelToken::is_cancelled) {
                shared.complete(BackgroundRaceKind::Ignored);
                return AutoBackgroundTimer { shared };
            }
            let timer = {
                let weak = Arc::downgrade(&shared);
                let registry = registry.clone();
                let agent_id = agent_id.to_string();
                clock.schedule(
                    Duration::from_millis(timeout_ms),
                    Box::new(move || {
                        if let Some(shared) = weak.upgrade() {
                            shared.complete(if registry.request_background(&agent_id) {
                                BackgroundRaceKind::Backgrounded
                            } else {
                                BackgroundRaceKind::Ignored
                            });
                        }
                    }),
                )
            };
            let abort_guard = signal.map(|signal| {
                let weak = Arc::downgrade(&shared);
                signal.on_cancel(move |_| {
                    if let Some(shared) = weak.upgrade() {
                        shared.complete(BackgroundRaceKind::Ignored);
                    }
                })
            });
            {
                let mut state = lock(&shared.state);
                if !state.finished {
                    state.timer = Some(timer);
                    state.abort_guard = abort_guard;
                }
            }
            AutoBackgroundTimer { shared }
        }

        /// `resolveAgentProfileForRequest(profiles, request)`.
        fn resolve_agent_profile_for_request(
            profiles: &[AgentProfile],
            request: &SubagentRunRequest,
        ) -> Result<(AgentProfile, SubagentRunRequest), RuntimeError> {
            match resolve_agent_profile_by_type(profiles, &request.agent_type) {
                AgentProfileResolution::Matched { profile } => {
                    let request = if profile.name == request.agent_type {
                        request.clone()
                    } else {
                        // The model may write subagent_type with a near spelling (case,
                        // separators); the toolset, events and metadata all rely on the canonical
                        // agentType, so it is settled at the entry.
                        SubagentRunRequest {
                            agent_type: profile.name.clone(),
                            ..request.clone()
                        }
                    };
                    Ok((profile, request))
                }
                AgentProfileResolution::Ambiguous { matches, .. } => Err(core_error(
                    CoreErrorType::ToolExecutionFailed,
                    &[
                        format!("Agent type '{}' is ambiguous", request.agent_type),
                        format!("matches {}", matches.join(", ")),
                        format!("Use the exact name: {}", matches.join(" or ")),
                    ]
                    .join(" \u{2014} "),
                    object(vec![
                        ("code", some(AgentErrorCode::UnknownAgentType.as_str())),
                        ("agentType", some(&request.agent_type)),
                        ("matches", some(&matches)),
                        ("parentToolCallId", some(&request.parent_tool_call_id)),
                    ]),
                    None,
                    false,
                )),
                AgentProfileResolution::NotFound {
                    available_agent_types,
                } => Err(core_error(
                    CoreErrorType::ToolExecutionFailed,
                    &format!(
                        "Agent type '{}' not found. Available agents: {}",
                        request.agent_type,
                        available_agent_types.join(", ")
                    ),
                    object(vec![
                        ("code", some(AgentErrorCode::UnknownAgentType.as_str())),
                        ("agentType", some(&request.agent_type)),
                        ("availableAgentTypes", some(&available_agent_types)),
                        ("parentToolCallId", some(&request.parent_tool_call_id)),
                    ]),
                    None,
                    false,
                )),
            }
        }

        /// `resolveAgentProfileByType(profiles, requestedAgentType)`.
        fn resolve_agent_profile_by_type(
            profiles: &[AgentProfile],
            requested_agent_type: &str,
        ) -> AgentProfileResolution {
            if let Some(exact) = profiles
                .iter()
                .find(|candidate| candidate.name == requested_agent_type)
            {
                return AgentProfileResolution::Matched {
                    profile: exact.clone(),
                };
            }

            let available_agent_types: Vec<String> = profiles
                .iter()
                .map(|profile| profile.name.clone())
                .collect();

            let Some(requested_normalized) = normalize_agent_type_for_match(requested_agent_type)
            else {
                return AgentProfileResolution::NotFound {
                    available_agent_types,
                };
            };

            let normalized_matches: Vec<&AgentProfile> = profiles
                .iter()
                .filter(|candidate| {
                    normalize_agent_type_for_match(&candidate.name).as_deref()
                        == Some(requested_normalized.as_str())
                })
                .collect();
            if let [only] = normalized_matches.as_slice() {
                return AgentProfileResolution::Matched {
                    profile: (*only).clone(),
                };
            }
            if normalized_matches.len() > 1 {
                return AgentProfileResolution::Ambiguous {
                    available_agent_types,
                    matches: normalized_matches
                        .iter()
                        .map(|profile| profile.name.clone())
                        .collect(),
                };
            }

            AgentProfileResolution::NotFound {
                available_agent_types,
            }
        }

        /// The compatibility forms of NFKC that a typed agent name can carry: the fullwidth ASCII
        /// forms (U+FF01 to U+FF5E) and the ideographic space. The crate has no Unicode
        /// normalization tables (no new dependency), so the other compatibility mappings of
        /// `normalize("NFKC")` are not applied.
        fn nfkc_fullwidth(c: char) -> char {
            match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                '\u{3000}' => ' ',
                _ => c,
            }
        }

        /// `\p{Pd}`: the dash punctuation of Unicode.
        fn is_dash_punctuation(c: char) -> bool {
            matches!(
                c,
                '-' | '\u{058A}' | '\u{05BE}' | '\u{1400}' | '\u{1806}' | '\u{2010}'
                    ..='\u{2015}'
                        | '\u{2E17}'
                        | '\u{2E1A}'
                        | '\u{2E3A}'
                        | '\u{2E3B}'
                        | '\u{2E40}'
                        | '\u{2E5D}'
                        | '\u{301C}'
                        | '\u{3030}'
                        | '\u{30A0}'
                        | '\u{FE31}'
                        | '\u{FE32}'
                        | '\u{FE58}'
                        | '\u{FE63}'
                        | '\u{FF0D}'
                        | '\u{10EAD}'
            )
        }

        /// `normalizeAgentTypeForMatch(agentType)`: trimmed, NFKC (fullwidth forms only, see
        /// [`nfkc_fullwidth`]), lower case, without white space, dashes and underscores.
        fn normalize_agent_type_for_match(agent_type: &str) -> Option<String> {
            let normalized: String = agent_type
                .trim()
                .chars()
                .map(nfkc_fullwidth)
                .collect::<String>()
                .to_lowercase()
                .chars()
                .filter(|c| !(c.is_whitespace() || is_dash_punctuation(*c) || *c == '_'))
                .collect();
            (!normalized.is_empty()).then_some(normalized)
        }

        /// `toSubagentExecutionRequest(request)`: the request without `runInBackground`.
        fn to_subagent_execution_request(request: &SubagentLaunchRequest) -> SubagentRunRequest {
            request.run.clone()
        }

        /// The default output root, `join(tmpdir(), "zcode-agents")`.
        fn default_output_root_dir() -> String {
            std::env::temp_dir()
                .join("zcode-agents")
                .to_string_lossy()
                .into_owned()
        }

        /// `path.join(base, ...parts)` for POSIX paths: empty parts are skipped, `.` and `..` are
        /// folded, a trailing separator stays, `.` when nothing is left.
        fn join_path(base: &str, parts: &[&str]) -> String {
            let filled: Vec<&str> = std::iter::once(base)
                .chain(parts.iter().copied())
                .filter(|part| !part.is_empty())
                .collect();
            let joined = filled.join("/");
            let absolute = joined.starts_with('/');
            let mut kept: Vec<&str> = Vec::new();
            for segment in joined.split('/') {
                match segment {
                    "" | "." => {}
                    ".." if kept.last().is_some_and(|last| *last != "..") => {
                        kept.pop();
                    }
                    ".." if absolute => {}
                    other => kept.push(other),
                }
            }
            let folded = kept.join("/");
            let trailing = if joined.ends_with('/') { "/" } else { "" };
            match (absolute, folded.is_empty()) {
                (true, true) => "/".to_string(),
                (true, false) => format!("/{folded}{trailing}"),
                (false, true) => format!(".{trailing}"),
                (false, false) => format!("{folded}{trailing}"),
            }
        }

        fn dirname(path: &str) -> String {
            Path::new(path)
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_else(|| ".".to_string())
        }

        /// `createSubagentLifecycle(options, request, profile)`.
        fn create_subagent_lifecycle(
            options: &ExploreSubagentPortOptions,
            request: &SubagentRunRequest,
            profile: &AgentProfile,
        ) -> SubagentLifecycle {
            let agent_id = match &options.create_agent_id {
                Some(create_agent_id) => create_agent_id(),
                None => format!("agent_{}", zc_libs::ids::uuid_v4()),
            };
            let child_session_id = create_session_id(Some(&format!("subagent_{agent_id}")));
            let started_at = options.clock.wall_ms();
            let agent_output_dir = join_path(
                &options
                    .output_root_dir
                    .clone()
                    .unwrap_or_else(default_output_root_dir),
                &[&request.session_id, &agent_id],
            );
            lifecycle_in(
                agent_id,
                child_session_id,
                &agent_output_dir,
                profile,
                started_at,
                request,
                false,
            )
        }

        /// The shared tail of the two lifecycle constructors: the files under `agent_output_dir`
        /// and the two trace contexts (`resumed: true` in their attributes for a resume).
        fn lifecycle_in(
            agent_id: String,
            child_session_id: SessionId,
            agent_output_dir: &str,
            profile: &AgentProfile,
            started_at: i64,
            request: &SubagentRunRequest,
            resumed: bool,
        ) -> SubagentLifecycle {
            let metadata_file = join_path(agent_output_dir, &["metadata.json"]);
            let output_file = join_path(agent_output_dir, &["output.txt"]);
            let task_output_file = join_path(agent_output_dir, &["task.output"]);
            let resumed_value = resumed.then_some(Value::Bool(true));
            let run_trace_context = create_child_trace_context(
                &request.trace,
                CreateChildTraceContextOptions {
                    query_id: None,
                    session_id: Some(request.session_id.clone()),
                    turn_id: request.turn_id.clone(),
                    attributes: Some(object(vec![
                        ("agentId", some(&agent_id)),
                        ("agentType", some(&request.agent_type)),
                        ("parentToolCallId", some(&request.parent_tool_call_id)),
                        ("resumed", resumed_value.clone()),
                    ])),
                },
            );
            let child_trace_context = create_child_trace_context(
                &run_trace_context,
                CreateChildTraceContextOptions {
                    query_id: None,
                    session_id: Some(child_session_id.clone()),
                    turn_id: request.turn_id.clone(),
                    attributes: Some(object(vec![
                        ("agentId", some(&agent_id)),
                        ("agentType", some(&request.agent_type)),
                        ("parentSessionId", some(&request.session_id)),
                        ("parentToolCallId", some(&request.parent_tool_call_id)),
                        ("resumed", resumed_value),
                    ])),
                },
            );

            SubagentLifecycle {
                agent_id,
                child_session_id,
                metadata_file,
                output_file,
                task_output_file,
                profile: profile.clone(),
                started_at,
                run_trace_context,
                child_trace_context,
            }
        }

        /// `createSubagentLifecycleFromTask(options, request, profile, task)`.
        fn create_subagent_lifecycle_from_task(
            options: &ExploreSubagentPortOptions,
            request: &SubagentRunRequest,
            profile: &AgentProfile,
            task: &RuntimeTaskSnapshot,
        ) -> Option<SubagentLifecycle> {
            let child_session_id = task.child_session_id.clone()?;
            let agent_id = task.agent_id.clone();
            let started_at = options.clock.wall_ms();
            let agent_output_dir = match &task.output_file {
                Some(output_file) => dirname(output_file),
                None => join_path(
                    &options
                        .output_root_dir
                        .clone()
                        .unwrap_or_else(default_output_root_dir),
                    &[&request.session_id, &agent_id],
                ),
            };
            Some(lifecycle_in(
                agent_id,
                child_session_id,
                &agent_output_dir,
                profile,
                started_at,
                request,
                true,
            ))
        }

        // -----------------------------------------------
        // SendMessage
        // -----------------------------------------------

        /// `sendMessageToLocalAgent(options, getProfiles, registry, abortControllers, request,
        /// sendOptions)`; `profiles` is `getProfiles()` (read once, where the original reads it).
        fn send_message_to_local_agent(
            options: &Arc<ExploreSubagentPortOptions>,
            profiles: &[AgentProfile],
            registry: &Arc<dyn RuntimeTaskRegistry>,
            abort_controllers: &AbortControllers,
            request: &SubagentSendMessageRequest,
            send_options: &SubagentSendMessageOptions,
            cancel: &CancelToken,
        ) -> Result<SubagentSendMessageResult, RuntimeError> {
            if cancel.is_cancelled() {
                return Ok(create_send_message_failure(
                    &request.to,
                    &send_message_aborted_text(&request.to),
                ));
            }

            let task = match registry.get(&request.to) {
                Some(task) if task.type_ == RuntimeTaskType::LocalAgent => task,
                _ => {
                    return Ok(create_send_message_failure(
                        &request.to,
                        &no_local_agent_task_text(&request.to),
                    ));
                }
            };

            let message = create_runtime_task_pending_message(request, options.clock.wall_ms());
            if !is_terminal_runtime_task(task.status) {
                return Ok(deliver_message_to_running_agent(registry, &task, message));
            }

            resume_terminal_agent_in_background(
                options,
                profiles,
                registry,
                abort_controllers,
                &task,
                request,
                &message,
                send_options,
            )
        }

        /// `deliverMessageToRunningAgent(registry, task, message)`.
        fn deliver_message_to_running_agent(
            registry: &Arc<dyn RuntimeTaskRegistry>,
            task: &RuntimeTaskSnapshot,
            message: RuntimeTaskPendingMessage,
        ) -> SubagentSendMessageResult {
            if let Some(sink) = &task.message_sink {
                return match sink.0.send(&message) {
                    Ok(delivery) => create_send_message_success(
                        task,
                        &message.id,
                        match delivery {
                            crate::runtime_task::registry::RuntimeTaskMessageDelivery::Queued => {
                                SubagentSendMessageDelivery::Queued
                            }
                            crate::runtime_task::registry::RuntimeTaskMessageDelivery::Steered => {
                                SubagentSendMessageDelivery::Steered
                            }
                        },
                    ),
                    Err(_) => {
                        let id = message.id.clone();
                        registry.queue_message(&task.task_id, message);
                        create_send_message_success(task, &id, SubagentSendMessageDelivery::Queued)
                    }
                };
            }

            let id = message.id.clone();
            registry.queue_message(&task.task_id, message);
            create_send_message_success(task, &id, SubagentSendMessageDelivery::Queued)
        }

        /// `resumeTerminalAgentInBackground(options, profiles, registry, abortControllers, task,
        /// request, message, sendOptions)`.
        #[allow(clippy::too_many_arguments)]
        fn resume_terminal_agent_in_background(
            options: &Arc<ExploreSubagentPortOptions>,
            profiles: &[AgentProfile],
            registry: &Arc<dyn RuntimeTaskRegistry>,
            abort_controllers: &AbortControllers,
            task: &RuntimeTaskSnapshot,
            request: &SubagentSendMessageRequest,
            message: &RuntimeTaskPendingMessage,
            send_options: &SubagentSendMessageOptions,
        ) -> Result<SubagentSendMessageResult, RuntimeError> {
            let Some(profile) = profiles
                .iter()
                .find(|candidate| candidate.name == task.agent_type)
            else {
                return Ok(create_send_message_failure(
                    &request.to,
                    &profile_unavailable_text(&task.agent_id, &task.agent_type),
                ));
            };

            let resume_request = SubagentRunRequest {
                session_id: request.session_id.clone(),
                turn_id: request.turn_id.clone(),
                parent_tool_call_id: request.parent_tool_call_id.clone(),
                agent_type: task.agent_type.clone(),
                description: if request.summary.is_empty() {
                    task.description.clone()
                } else {
                    request.summary.clone()
                },
                prompt: request.message.clone(),
                caller_can_read_output_file: None,
                working_directory: request.working_directory.clone(),
                workspace_root: request.workspace_root.clone(),
                trace: request.trace.clone(),
            };
            let Some(lifecycle) =
                create_subagent_lifecycle_from_task(options, &resume_request, profile, task)
            else {
                return Ok(create_send_message_failure(
                    &request.to,
                    &missing_child_session_text(&task.agent_id),
                ));
            };
            let started_at = lifecycle.started_at;
            let previous_task = task.clone();
            registry.register(create_runtime_task_snapshot(
                CreateRuntimeTaskSnapshotInput {
                    is_backgrounded: true,
                    lifecycle: &lifecycle,
                    request: &resume_request,
                    started_at,
                    status: SubagentTaskStatus::Running,
                },
            ));
            if let Err(error) = write_agent_metadata_file(
                options,
                &lifecycle,
                &resume_request,
                "running",
                object(vec![
                    (
                        "resumedAt",
                        some(zc_json::date::to_iso(options.clock.wall_ms())),
                    ),
                    ("resumedFromMessageId", some(&message.id)),
                ]),
            ) {
                // A failed SendMessage resume setup must not overwrite the terminal task: the old
                // snapshot comes back, so that a new turn that never started is not left running.
                registry.register(previous_task);
                return Err(error);
            }

            let task_abort =
                create_subagent_task_abort_controller(abort_controllers, &lifecycle.agent_id, None);
            let ready_gate = create_subagent_session_ready_gate();
            {
                let options = options.clone();
                let request = resume_request.clone();
                let lifecycle = lifecycle.clone();
                let registry = registry.clone();
                let child_options = SubagentRunOptions {
                    model: send_options.model.clone(),
                    model_override: send_options.model_override.clone(),
                };
                let signal = task_abort.signal();
                let ready_gate_on_ready = ready_gate.clone();
                let ready_gate_on_failure = ready_gate.clone();
                let ready_options = options.clone();
                let ready_request = request.clone();
                let ready_lifecycle = lifecycle.clone();
                let on_session_ready: SessionReadyHook = Arc::new(move || {
                    emit_subagent_event(
                        &ready_options,
                        SessionEventType::SubagentSpawned,
                        &ready_request,
                        &ready_lifecycle.run_trace_context,
                        object(vec![
                            ("agentId", some(&ready_lifecycle.agent_id)),
                            ("agentType", some(&ready_request.agent_type)),
                            ("background", some(true)),
                            ("childSessionId", some(&ready_lifecycle.child_session_id)),
                            ("description", some(&ready_request.description)),
                            ("outputFile", some(&ready_lifecycle.output_file)),
                            ("parentToolCallId", some(&ready_request.parent_tool_call_id)),
                            ("prompt", some(&ready_request.prompt)),
                            ("resumed", some(true)),
                            ("status", some("running")),
                        ]),
                    )?;
                    ready_gate_on_ready.resolve(Ok(()));
                    Ok(())
                });
                let task_abort_on_settled = task_abort.clone();
                zc_rt::registry::spawn("subagent-background", move || {
                    run_background_agent(
                        &options,
                        &request,
                        &lifecycle,
                        &registry,
                        &child_options,
                        &signal,
                        SubagentExecutionOptions {
                            resume_from_store: Some(true),
                            on_session_ready: Some(on_session_ready),
                            on_session_start_failed: Some(Arc::new(move |error| {
                                ready_gate_on_failure.resolve(Err(error));
                            })),
                        },
                        Some(Box::new(move || task_abort_on_settled.dispose())),
                    );
                });
            }
            let ready = ready_gate
                .wait(&CancelToken::new())
                .map_err(RuntimeError::from)
                .and_then(|ready| ready);
            if let Err(error) = ready {
                task_abort.abort(error.clone());
                registry.register(previous_task);
                return Err(error);
            }
            // The terminal state belongs to the old snapshot, the resume's output path to the new
            // lifecycle: the old snapshot's optional outputFile is not this result's.
            let mut resumed = task.clone();
            resumed.output_file = Some(lifecycle.output_file.clone());
            Ok(create_send_message_success(
                &resumed,
                &message.id,
                SubagentSendMessageDelivery::ResumedBackground,
            ))
        }

        // -----------------------------------------------
        // Running a child
        // -----------------------------------------------

        /// `AgentCompletedOutput`: the `completed` form of [`AgentOutput`] as a record.
        #[derive(Debug, Clone, PartialEq)]
        struct AgentCompletedOutput {
            agent_id: String,
            agent_type: String,
            description: String,
            prompt: String,
            content: Vec<AgentTextContentBlock>,
            total_tool_use_count: i64,
            total_duration_ms: i64,
            total_tokens: Option<i64>,
            usage: Option<ModelUsage>,
        }

        impl AgentCompletedOutput {
            fn into_output(self) -> AgentOutput {
                AgentOutput::Completed {
                    agent_id: self.agent_id,
                    agent_type: self.agent_type,
                    description: self.description,
                    prompt: self.prompt,
                    content: self.content,
                    total_tool_use_count: self.total_tool_use_count,
                    total_duration_ms: self.total_duration_ms,
                    total_tokens: self.total_tokens,
                    usage: self.usage,
                }
            }

            /// `output.content.map((block) => block.text).join("\n\n")`.
            fn text(&self) -> String {
                self.content
                    .iter()
                    .map(|block| block.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            }
        }

        /// `{ events, output }` of a finished child.
        #[derive(Debug, Clone)]
        struct CompletedAgentRun {
            /// The original's object carries the events; no caller of the runner reads them.
            #[allow(dead_code)]
            events: Vec<SessionEvent>,
            output: AgentCompletedOutput,
        }

        /// The registry's usage of a completed child.
        fn completed_usage(output: &AgentCompletedOutput) -> RuntimeTaskUsageSnapshot {
            RuntimeTaskUsageSnapshot {
                duration_ms: Some(output.total_duration_ms as f64),
                model_usage: output.usage,
                tool_use_count: Some(output.total_tool_use_count as f64),
                total_tokens: output.total_tokens.map(|tokens| tokens as f64),
            }
        }

        /// `monitorOptions` of `runAgentToCompletion`.
        #[derive(Clone, Default)]
        struct MonitorOptions {
            report_activity: Option<ReportActivity>,
        }

        /// `runAgentToCompletion(options, request, lifecycle, registry, runOptions, monitorOptions,
        /// executionOptions)`; the run options' `signal` is `cancel`.
        #[allow(clippy::too_many_arguments)]
        fn run_agent_to_completion(
            options: &Arc<ExploreSubagentPortOptions>,
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            run_options: &SubagentRunOptions,
            cancel: &CancelToken,
            monitor_options: MonitorOptions,
            execution_options: SubagentExecutionOptions,
        ) -> Result<CompletedAgentRun, RuntimeError> {
            let session_ready = Arc::new(AtomicBool::new(false));
            let notify_session_ready: SessionReadyHook = {
                let session_ready = session_ready.clone();
                let hook = execution_options.on_session_ready.clone();
                Arc::new(move || {
                    if session_ready.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    if let Some(hook) = &hook {
                        hook()?;
                    }
                    session_ready.store(true, Ordering::SeqCst);
                    Ok(())
                })
            };
            let background: Arc<dyn Fn() -> bool + Send + Sync> = {
                // An explicit background Agent's child tools are mirrored into the parent session;
                // the getter reads the registry at every mirror event, so a foreground child moved
                // to the background later is seen as one (not the false of its start).
                let registry = registry.clone();
                let agent_id = lifecycle.agent_id.clone();
                Arc::new(move || {
                    registry
                        .get(&agent_id)
                        .is_some_and(|task| task.is_backgrounded == Some(true))
                })
            };
            let child_result = (options.run_explore_agent)(
                ExploreSubagentRuntimeRequest {
                    agent_id: lifecycle.agent_id.clone(),
                    agent_type: request.agent_type.clone(),
                    allowed_tools: resolve_allowed_tools(&lifecycle.profile, options),
                    background,
                    disallowed_tools: lifecycle.profile.disallowed_tools.clone(),
                    session_id: lifecycle.child_session_id.clone(),
                    description: request.description.clone(),
                    max_turns: lifecycle
                        .profile
                        .max_turns
                        .map(|turns| i64::try_from(turns).unwrap_or(i64::MAX)),
                    on_session_ready: Some(notify_session_ready.clone()),
                    permission_mode: lifecycle.profile.permission_mode,
                    prompt: request.prompt.clone(),
                    profile: lifecycle.profile.clone(),
                    register_message_sink: Some(create_message_sink_registration(
                        options, lifecycle, registry,
                    )),
                    report_activity: monitor_options.report_activity,
                    resume_from_store: execution_options.resume_from_store,
                    system_prompt: Some(lifecycle.profile.system_prompt.clone()),
                    working_directory: request.working_directory.clone(),
                    workspace_root: request.workspace_root.clone(),
                    trace_context: lifecycle.child_trace_context.clone(),
                },
                run_options,
                cancel,
            )?;
            // Test stubs and older implementations may not call the readiness hook; the real
            // runtime calls it after persisting. The fallback keeps compatibility only.
            notify_session_ready()?;

            let usage = aggregate_model_usage(&child_result.events);
            let total_tokens = usage.as_ref().and_then(|usage| usage.total_tokens);
            let total_tool_use_count = resolve_subagent_tool_use_count(&child_result.events);
            let total_duration_ms = options.clock.wall_ms() - lifecycle.started_at;

            let output = AgentCompletedOutput {
                agent_id: lifecycle.agent_id.clone(),
                agent_type: request.agent_type.clone(),
                description: request.description.clone(),
                prompt: request.prompt.clone(),
                content: vec![AgentTextContentBlock {
                    type_: AgentTextContentBlockType::Text,
                    text: child_result.response,
                }],
                total_tool_use_count,
                total_duration_ms,
                total_tokens,
                usage,
            };

            Ok(CompletedAgentRun {
                events: child_result.events,
                output,
            })
        }

        /// The options of [`create_subagent_activity_watchdog`].
        struct CreateSubagentActivityWatchdogOptions {
            abort: SubagentTaskAbortHandle,
            lifecycle: SubagentLifecycle,
            logger: Option<Arc<dyn Logger>>,
            request: SubagentRunRequest,
            timeout_ms: f64,
            clock: Arc<dyn Clock>,
        }

        /// The watchdog `createSubagentActivityWatchdog` returns (`reportActivity`, `start`,
        /// `stop`); `None` inside is the disabled watchdog of an invalid timeout.
        #[derive(Clone)]
        struct SubagentActivityWatchdog {
            shared: Option<Arc<WatchdogShared>>,
        }

        struct WatchdogShared {
            options: CreateSubagentActivityWatchdogOptions,
            state: Mutex<WatchdogState>,
        }

        struct WatchdogState {
            last_activity_at: i64,
            timer: Option<Scheduled>,
        }

        impl WatchdogShared {
            /// `stop()`.
            fn stop(&self) {
                let timer = lock(&self.state).timer.take();
                drop(timer);
            }

            /// `schedule()`.
            fn schedule(self: &Arc<Self>) {
                self.stop();
                if self.options.abort.signal().is_cancelled() {
                    return;
                }
                let weak = Arc::downgrade(self);
                let timer = self.options.clock.schedule(
                    Duration::from_millis(self.options.timeout_ms as u64),
                    Box::new(move || {
                        if let Some(shared) = weak.upgrade() {
                            shared.fire();
                        }
                    }),
                );
                let replaced = lock(&self.state).timer.replace(timer);
                drop(replaced);
            }

            /// The timer's callback: the inactivity error, logged, aborts the task.
            fn fire(&self) {
                let options = &self.options;
                let idle_ms = options.clock.wall_ms() - lock(&self.state).last_activity_at;
                let timeout_ms = zc_json::number::canonical(options.timeout_ms);
                let error = core_error(
                    CoreErrorType::ToolTimeout,
                    &format!(
                        "Subagent was inactive for {}ms",
                        zc_json::number::to_js_string(options.timeout_ms)
                    ),
                    object(vec![
                        ("code", some(AgentErrorCode::ChildRuntimeFailed.as_str())),
                        ("agentId", some(&options.lifecycle.agent_id)),
                        ("agentType", some(&options.request.agent_type)),
                        ("idleMs", some(idle_ms)),
                        (
                            "parentToolCallId",
                            some(&options.request.parent_tool_call_id),
                        ),
                        ("timeoutMs", timeout_ms.clone().map(Value::Number)),
                    ]),
                    None,
                    true,
                );
                if let Some(logger) = &options.logger {
                    logger.warn(
                        "Explore subagent activity watchdog fired",
                        Some(&log_context(
                            &options.lifecycle.run_trace_context,
                            object(vec![
                                ("agentId", some(&options.lifecycle.agent_id)),
                                ("agentType", some(&options.request.agent_type)),
                                ("event", some("subagent.activity_timeout")),
                                ("idleMs", some(idle_ms)),
                                ("module", some("core.subagent")),
                                (
                                    "parentToolCallId",
                                    some(&options.request.parent_tool_call_id),
                                ),
                                ("status", some("failed")),
                                ("timeoutMs", timeout_ms.map(Value::Number)),
                            ]),
                        )),
                    );
                }
                options.abort.abort(error);
            }

            /// `reportActivity()`.
            fn report_activity(self: &Arc<Self>) {
                lock(&self.state).last_activity_at = self.options.clock.wall_ms();
                self.schedule();
            }
        }

        impl SubagentActivityWatchdog {
            fn report_activity(&self) {
                if let Some(shared) = &self.shared {
                    shared.report_activity();
                }
            }

            fn start(&self) {
                self.report_activity();
            }

            fn stop(&self) {
                if let Some(shared) = &self.shared {
                    shared.stop();
                }
            }
        }

        /// `createSubagentActivityWatchdog(options)`.
        fn create_subagent_activity_watchdog(
            options: CreateSubagentActivityWatchdogOptions,
        ) -> SubagentActivityWatchdog {
            if !options.timeout_ms.is_finite() || options.timeout_ms <= 0.0 {
                return SubagentActivityWatchdog { shared: None };
            }
            let last_activity_at = options.clock.wall_ms();
            SubagentActivityWatchdog {
                shared: Some(Arc::new(WatchdogShared {
                    options,
                    state: Mutex::new(WatchdogState {
                        last_activity_at,
                        timer: None,
                    }),
                })),
            }
        }

        /// The rejection of `guardSubagentPromiseWithAbort` once the task's signal fired: the
        /// reason itself when it is a core error, else the cancellation core error with the reason
        /// as its cause.
        fn abort_rejection(
            abort: &SubagentTaskAbortHandle,
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
        ) -> RuntimeError {
            let reason = abort.inner.reason();
            if let Some(reason) = reason
                .as_ref()
                .filter(|reason| is_core_runtime_error(reason))
            {
                return reason.clone();
            }
            core_error(
                CoreErrorType::ToolCancelled,
                "Agent was cancelled before the subagent returned findings or background launch completed",
                object(vec![
                    ("code", some(AgentErrorCode::ChildRuntimeFailed.as_str())),
                    ("agentId", some(&lifecycle.agent_id)),
                    ("agentType", some(&request.agent_type)),
                    ("parentToolCallId", some(&request.parent_tool_call_id)),
                ]),
                reason,
                false,
            )
        }

        /// `guardSubagentPromiseWithAbort(promise, request, lifecycle, signal)`: the child runtime
        /// or the model adapter may never settle after an abort, so the outer Agent listens to the
        /// signal itself. An abort already fired wins over a settled promise (the original checks
        /// `signal.aborted` before its `then` callbacks run).
        fn guard_subagent_promise_with_abort<T: Clone + Send + 'static>(
            promise: &SharedPromise<Result<T, RuntimeError>>,
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
            abort: Option<&SubagentTaskAbortHandle>,
        ) -> Result<T, RuntimeError> {
            let Some(abort) = abort else {
                return promise
                    .wait(&CancelToken::new())
                    .map_err(RuntimeError::from)
                    .and_then(|result| result);
            };
            let signal = abort.signal();
            if signal.is_cancelled() {
                return Err(abort_rejection(abort, request, lifecycle));
            }
            match promise.wait(&signal) {
                Ok(result) => result,
                Err(_) => Err(abort_rejection(abort, request, lifecycle)),
            }
        }

        /// `runBackgroundAgent(options, request, lifecycle, registry, runOptions, executionOptions,
        /// onSettled)`; blocking, run on its own thread by its callers.
        #[allow(clippy::too_many_arguments)]
        fn run_background_agent(
            options: &Arc<ExploreSubagentPortOptions>,
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            run_options: &SubagentRunOptions,
            cancel: &CancelToken,
            execution_options: SubagentExecutionOptions,
            on_settled: Option<Box<dyn FnOnce() + Send>>,
        ) {
            let session_ready = Arc::new(AtomicBool::new(false));
            let on_session_start_failed = execution_options.on_session_start_failed.clone();
            let outcome = (|| -> Result<(), RuntimeError> {
                let status = registry
                    .get(&lifecycle.agent_id)
                    .map(|task| task.status)
                    .unwrap_or(SubagentTaskStatus::Lost);
                if is_terminal_runtime_task(status) {
                    return Ok(());
                }
                let hook = execution_options.on_session_ready.clone();
                let ready_flag = session_ready.clone();
                let completed = run_agent_to_completion(
                    options,
                    request,
                    lifecycle,
                    registry,
                    run_options,
                    cancel,
                    MonitorOptions::default(),
                    SubagentExecutionOptions {
                        resume_from_store: execution_options.resume_from_store,
                        on_session_ready: Some(Arc::new(move || {
                            if let Some(hook) = &hook {
                                hook()?;
                            }
                            ready_flag.store(true, Ordering::SeqCst);
                            Ok(())
                        })),
                        on_session_start_failed: execution_options.on_session_start_failed.clone(),
                    },
                )?;
                finalize_background_completion(options, request, lifecycle, registry, &completed)
            })();
            if let Err(error) = outcome {
                if !session_ready.load(Ordering::SeqCst) {
                    if let Some(on_session_start_failed) = &on_session_start_failed {
                        on_session_start_failed(error);
                    }
                } else {
                    let _ =
                        finalize_background_failure(options, request, lifecycle, registry, &error);
                }
            }
            if let Some(on_settled) = on_settled {
                on_settled();
            }
        }

        /// `SubagentExecutionOptions`.
        #[derive(Clone, Default)]
        struct SubagentExecutionOptions {
            resume_from_store: Option<bool>,
            on_session_ready: Option<SessionReadyHook>,
            on_session_start_failed: Option<Arc<dyn Fn(RuntimeError) + Send + Sync>>,
        }

        /// `createSubagentSessionReadyGate()`: a promise settled once (`resolve` or `reject`, the
        /// first wins: [`SharedPromise::resolve`] ignores a second settlement).
        fn create_subagent_session_ready_gate() -> SharedPromise<Result<(), RuntimeError>> {
            SharedPromise::new()
        }

        /// `createMessageSinkRegistration(options, lifecycle, registry)`.
        fn create_message_sink_registration(
            options: &Arc<ExploreSubagentPortOptions>,
            lifecycle: &SubagentLifecycle,
            registry: &Arc<dyn RuntimeTaskRegistry>,
        ) -> RegisterMessageSink {
            let options = options.clone();
            let lifecycle = lifecycle.clone();
            let registry = registry.clone();
            Arc::new(move |sink: Arc<dyn RuntimeTaskMessageSink>| {
                let sink_ref =
                    crate::runtime_task::registry::RuntimeTaskMessageSinkRef(sink.clone());
                registry.update(&lifecycle.agent_id, &mut |task| RuntimeTaskSnapshot {
                    message_sink: Some(sink_ref.clone()),
                    ..task.clone()
                });
                let options = options.clone();
                let lifecycle = lifecycle.clone();
                let registry = registry.clone();
                zc_rt::registry::spawn("subagent-message-flush", move || {
                    flush_pending_messages(&options, &lifecycle, &registry, sink.as_ref());
                });
            })
        }

        /// `flushPendingMessages(options, lifecycle, registry, sink)`.
        fn flush_pending_messages(
            options: &ExploreSubagentPortOptions,
            lifecycle: &SubagentLifecycle,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            sink: &dyn RuntimeTaskMessageSink,
        ) {
            let pending = registry.drain_messages(&lifecycle.agent_id);
            for (index, message) in pending.iter().enumerate() {
                if let Err(error) = sink.send(message) {
                    for undelivered in &pending[index..] {
                        registry.queue_message(&lifecycle.agent_id, undelivered.clone());
                    }
                    if let Some(logger) = &options.logger {
                        logger.warn(
                            "Failed to flush pending subagent message",
                            Some(&log_context(
                                &lifecycle.run_trace_context,
                                object(vec![
                                    ("agentId", some(&lifecycle.agent_id)),
                                    ("errorMessage", some(&error.message)),
                                    ("event", some("subagent.message.flush.failed")),
                                    ("module", some("core.subagent")),
                                    ("status", some("failed")),
                                ]),
                            )),
                        );
                    }
                    return;
                }
            }
        }

        /// The input of [`create_runtime_task_snapshot`].
        struct CreateRuntimeTaskSnapshotInput<'a> {
            is_backgrounded: bool,
            lifecycle: &'a SubagentLifecycle,
            request: &'a SubagentRunRequest,
            started_at: i64,
            status: SubagentTaskStatus,
        }

        /// `createRuntimeTaskSnapshot(input)`.
        fn create_runtime_task_snapshot(
            input: CreateRuntimeTaskSnapshotInput<'_>,
        ) -> RuntimeTaskSnapshot {
            let mut task = RuntimeTaskSnapshot::new(
                input.lifecycle.agent_id.clone(),
                RuntimeTaskType::LocalAgent,
                input.started_at,
            );
            task.agent_id = input.lifecycle.agent_id.clone();
            task.agent_type = input.request.agent_type.clone();
            task.child_session_id = Some(input.lifecycle.child_session_id.clone());
            task.description = input.request.description.clone();
            task.is_backgrounded = Some(input.is_backgrounded);
            task.output_file = Some(input.lifecycle.output_file.clone());
            task.parent_tool_call_id = Some(input.request.parent_tool_call_id.clone());
            task.parent_session_id = Some(input.request.session_id.clone());
            task.prompt = Some(input.request.prompt.clone());
            task.status = input.status;
            task.task_type = Some(RuntimeTaskType::LocalAgent);
            task.trace_context = Some(input.lifecycle.run_trace_context.clone());
            task.turn_id = input.request.turn_id.clone();
            task
        }

        /// `withoutRuntimeMessageState(task)`.
        fn without_runtime_message_state(task: &RuntimeTaskSnapshot) -> RuntimeTaskSnapshot {
            RuntimeTaskSnapshot {
                message_sink: None,
                pending_messages: None,
                ..task.clone()
            }
        }

        /// `createAgentBackgroundedOutput(request, lifecycle)`.
        fn create_agent_backgrounded_output(
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
        ) -> AgentOutput {
            AgentOutput::AsyncLaunched {
                is_async: zc_contracts::tools::contract::True,
                agent_id: lifecycle.agent_id.clone(),
                agent_type: request.agent_type.clone(),
                description: request.description.clone(),
                prompt: request.prompt.clone(),
                child_session_id: lifecycle.child_session_id.clone(),
                background_task_id: lifecycle.agent_id.clone(),
                output_file: lifecycle.output_file.clone(),
                can_read_output_file: request.caller_can_read_output_file == Some(true),
            }
        }

        /// `finalizeBackgroundCompletion(options, request, lifecycle, registry, completed)`.
        fn finalize_background_completion(
            options: &ExploreSubagentPortOptions,
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            completed: &CompletedAgentRun,
        ) -> Result<(), RuntimeError> {
            if registry
                .get(&lifecycle.agent_id)
                .is_some_and(|current| is_terminal_runtime_task(current.status))
            {
                return Ok(());
            }

            let output = &completed.output;
            write_completed_agent_artifacts(options, lifecycle, request, output)?;
            let notification =
                format_local_agent_task_notification(&LocalAgentTaskNotificationInput {
                    agent_id: output.agent_id.clone(),
                    agent_type: output.agent_type.clone(),
                    description: output.description.clone(),
                    error: None,
                    output_file: lifecycle.output_file.clone(),
                    parent_tool_call_id: request.parent_tool_call_id.clone(),
                    result: Some(output.text()),
                    status: LocalAgentTaskNotificationStatus::Completed,
                    total_duration_ms: Some(output.total_duration_ms),
                    total_tokens: output.total_tokens,
                    total_tool_use_count: Some(output.total_tool_use_count),
                    usage: output.usage,
                });
            let completed_at = options.clock.wall_ms();
            let task = registry.update(&lifecycle.agent_id, &mut |current| RuntimeTaskSnapshot {
                status: SubagentTaskStatus::Completed,
                completed_at: Some(completed_at),
                output: Some(output.clone().into_output()),
                usage: Some(completed_usage(output)),
                ..without_runtime_message_state(current)
            });
            enqueue_background_notification(
                options,
                registry,
                &lifecycle.agent_id,
                &notification,
                &lifecycle.run_trace_context,
            );
            if let Some(task) = &task {
                emit_background_task_completed_event(
                    options,
                    request,
                    &lifecycle.run_trace_context,
                    task,
                )?;
            }

            emit_subagent_event(
                options,
                SessionEventType::SubagentStopped,
                request,
                &lifecycle.run_trace_context,
                object(vec![
                    ("agentId", some(&lifecycle.agent_id)),
                    ("agentType", some(&request.agent_type)),
                    ("background", some(true)),
                    ("childSessionId", some(&lifecycle.child_session_id)),
                    ("parentToolCallId", some(&request.parent_tool_call_id)),
                    ("status", some("completed")),
                    ("outputFile", some(&lifecycle.output_file)),
                    ("totalDurationMs", some(output.total_duration_ms)),
                    ("totalToolUseCount", some(output.total_tool_use_count)),
                    ("totalTokens", output.total_tokens.and_then(some)),
                ]),
            )?;

            if let Some(logger) = &options.logger {
                logger.info(
                    "Subagent background task completed",
                    Some(&log_context(
                        &lifecycle.run_trace_context,
                        object(vec![
                            ("agentId", some(&lifecycle.agent_id)),
                            ("durationMs", some(output.total_duration_ms)),
                            ("event", some("subagent.background.completed")),
                            ("module", some("core.subagent")),
                            ("status", some("completed")),
                            ("totalToolUseCount", some(output.total_tool_use_count)),
                            ("totalTokens", output.total_tokens.and_then(some)),
                        ]),
                    )),
                );
            }
            Ok(())
        }

        /// The JavaScript error value a thrown [`RuntimeError`] is, as the error payload reader
        /// takes it (`name`, `message`, `code`, `context`, `retryable`, `cause`).
        fn runtime_error_value(error: &RuntimeError) -> Value {
            match error {
                RuntimeError::Cancelled(reason) => json!({
                    "name": "AbortError",
                    "message": reason.to_string(),
                }),
                RuntimeError::Thrown(thrown) => thrown_error_value(thrown),
            }
        }

        fn thrown_error_value(thrown: &ThrownError) -> Value {
            let core = thrown.core.as_deref();
            let context = thrown
                .context
                .as_deref()
                .cloned()
                .or_else(|| core.and_then(|core| core.context.clone()));
            let cause = thrown
                .cause
                .as_deref()
                .map(runtime_error_value)
                .or_else(|| {
                    core.and_then(|core| core.cause.as_ref()).map(|cause| {
                        json!({
                            "name": "Error",
                            "message": cause.to_string(),
                        })
                    })
                });
            Value::Object(object(vec![
                ("name", some(&thrown.name)),
                ("message", some(&thrown.message)),
                ("code", thrown.code.as_ref().and_then(some::<&String>)),
                ("context", context.map(Value::Object)),
                ("retryable", core.map(|core| Value::Bool(core.retryable))),
                ("cause", cause),
            ]))
        }

        /// `finalizeBackgroundFailure(options, request, lifecycle, registry, error)`.
        fn finalize_background_failure(
            options: &ExploreSubagentPortOptions,
            request: &SubagentRunRequest,
            lifecycle: &SubagentLifecycle,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            error: &RuntimeError,
        ) -> Result<(), RuntimeError> {
            if registry
                .get(&lifecycle.agent_id)
                .is_some_and(|current| is_terminal_runtime_task(current.status))
            {
                return Ok(());
            }

            // The background runner usually receives the turn failure wrapper; its own message
            // would replace a provider's 429 text with "Turn execution failed", so the root
            // cause's message is selected, without collapsing white space or truncating it.
            let error_message = select_execution_error_message(&runtime_error_value(error), None);
            let completed_at = options.clock.wall_ms();
            let total_duration_ms = options.clock.wall_ms() - lifecycle.started_at;
            write_failed_agent_artifacts(options, lifecycle, request, &error_message)?;
            let notification =
                format_local_agent_task_notification(&LocalAgentTaskNotificationInput {
                    agent_id: lifecycle.agent_id.clone(),
                    agent_type: request.agent_type.clone(),
                    description: request.description.clone(),
                    error: Some(error_message.clone()),
                    output_file: lifecycle.output_file.clone(),
                    parent_tool_call_id: request.parent_tool_call_id.clone(),
                    result: None,
                    status: LocalAgentTaskNotificationStatus::Failed,
                    total_duration_ms: Some(total_duration_ms),
                    total_tokens: None,
                    total_tool_use_count: None,
                    usage: None,
                });
            let task = registry.update(&lifecycle.agent_id, &mut |current| RuntimeTaskSnapshot {
                status: SubagentTaskStatus::Failed,
                completed_at: Some(completed_at),
                error: Some(error_message.clone()),
                usage: Some(RuntimeTaskUsageSnapshot {
                    duration_ms: Some(total_duration_ms as f64),
                    ..RuntimeTaskUsageSnapshot::default()
                }),
                ..without_runtime_message_state(current)
            });
            enqueue_background_notification(
                options,
                registry,
                &lifecycle.agent_id,
                &notification,
                &lifecycle.run_trace_context,
            );
            if let Some(task) = &task {
                emit_background_task_completed_event(
                    options,
                    request,
                    &lifecycle.run_trace_context,
                    task,
                )?;
            }

            emit_subagent_event(
                options,
                SessionEventType::SubagentStopped,
                request,
                &lifecycle.run_trace_context,
                object(vec![
                    ("agentId", some(&lifecycle.agent_id)),
                    ("agentType", some(&request.agent_type)),
                    ("background", some(true)),
                    ("childSessionId", some(&lifecycle.child_session_id)),
                    ("parentToolCallId", some(&request.parent_tool_call_id)),
                    ("status", some("failed")),
                    ("outputFile", some(&lifecycle.output_file)),
                    ("totalDurationMs", some(total_duration_ms)),
                    ("error", some(&error_message)),
                ]),
            )?;

            if let Some(logger) = &options.logger {
                logger.warn(
                    "Subagent background task failed",
                    Some(&log_context(
                        &lifecycle.run_trace_context,
                        object(vec![
                            ("agentId", some(&lifecycle.agent_id)),
                            ("errorMessage", some(&error_message)),
                            ("event", some("subagent.background.failed")),
                            ("module", some("core.subagent")),
                            ("status", some("failed")),
                        ]),
                    )),
                );
            }
            Ok(())
        }

        /// `StoppedBackgroundAgentTask`.
        #[derive(Debug, Clone)]
        struct StoppedBackgroundAgentTask {
            previous_task: RuntimeTaskSnapshot,
            task: RuntimeTaskSnapshot,
            total_duration_ms: i64,
            trace_context: TraceContext,
        }

        /// `BACKGROUND_AGENT_STOPPED_STATE`.
        struct BackgroundAgentStoppedState {
            background_event_status: &'static str,
            message: &'static str,
            notification_status: LocalAgentTaskNotificationStatus,
            registry_status: SubagentTaskStatus,
            subagent_event_status: &'static str,
        }

        const BACKGROUND_AGENT_STOPPED_STATE: BackgroundAgentStoppedState =
            BackgroundAgentStoppedState {
                background_event_status: "cancelled",
                message: "Background agent task stopped.",
                notification_status: LocalAgentTaskNotificationStatus::Stopped,
                registry_status: SubagentTaskStatus::Killed,
                subagent_event_status: "stopped",
            };

        /// `createBackgroundStoppedTask(registry, task)`.
        fn create_background_stopped_task(
            options: &ExploreSubagentPortOptions,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            task: &RuntimeTaskSnapshot,
        ) -> Option<StoppedBackgroundAgentTask> {
            let current = registry.get(&task.task_id)?;
            if is_terminal_runtime_task(current.status) {
                return None;
            }

            let completed_at = options.clock.wall_ms();
            let total_duration_ms = (completed_at - current.started_at).max(0);
            let stopped = RuntimeTaskSnapshot {
                status: BACKGROUND_AGENT_STOPPED_STATE.registry_status,
                completed_at: Some(completed_at),
                error: Some(BACKGROUND_AGENT_STOPPED_STATE.message.to_string()),
                usage: Some(RuntimeTaskUsageSnapshot {
                    duration_ms: Some(total_duration_ms as f64),
                    ..RuntimeTaskUsageSnapshot::default()
                }),
                ..without_runtime_message_state(&current)
            };

            let trace_context = trace_context_from_runtime_task(&stopped);
            Some(StoppedBackgroundAgentTask {
                previous_task: current,
                task: stopped,
                total_duration_ms,
                trace_context,
            })
        }

        /// `finalizeBackgroundStopped(options, registry, stopped, onCommitted)`.
        fn finalize_background_stopped(
            options: &ExploreSubagentPortOptions,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            stopped: &StoppedBackgroundAgentTask,
            on_committed: Option<Box<dyn FnOnce() + Send>>,
        ) -> Result<Option<RuntimeTaskSnapshot>, RuntimeError> {
            let notification =
                format_local_agent_task_notification(&LocalAgentTaskNotificationInput {
                    agent_id: stopped.task.agent_id.clone(),
                    agent_type: stopped.task.agent_type.clone(),
                    description: stopped.task.description.clone(),
                    error: None,
                    output_file: stopped.task.output_file.clone().unwrap_or_default(),
                    parent_tool_call_id: stopped
                        .task
                        .parent_tool_call_id
                        .clone()
                        .unwrap_or_else(|| stopped.task.task_id.clone()),
                    result: None,
                    status: BACKGROUND_AGENT_STOPPED_STATE.notification_status,
                    total_duration_ms: Some(stopped.total_duration_ms),
                    total_tokens: None,
                    total_tool_use_count: None,
                    usage: None,
                });
            write_stopped_agent_artifacts(options, &stopped.task)?;
            registry.update(&stopped.task.task_id, &mut |current| RuntimeTaskSnapshot {
                notified: current.notified,
                ..stopped.task.clone()
            });
            let enqueued = enqueue_background_notification(
                options,
                registry,
                &stopped.task.task_id,
                &notification,
                &stopped.trace_context,
            );
            if !enqueued {
                registry.register(stopped.previous_task.clone());
                return Err(RuntimeError::new(format!(
                    "Background agent task stopped notification was not enqueued: {}",
                    stopped.task.task_id
                )));
            }

            let Some(committed) = registry.get(&stopped.task.task_id) else {
                return Ok(None);
            };
            if let Some(on_committed) = on_committed {
                on_committed();
            }

            emit_runtime_task_background_completed_event(
                options,
                &committed,
                &stopped.trace_context,
            )?;
            emit_runtime_task_subagent_stopped_event(
                options,
                &committed,
                &stopped.trace_context,
                stopped.total_duration_ms,
            )?;
            if let Some(logger) = &options.logger {
                logger.info(
                    "Subagent background task stopped",
                    Some(&log_context(
                        &stopped.trace_context,
                        object(vec![
                            ("agentId", some(&stopped.task.agent_id)),
                            ("event", some("subagent.background.stopped")),
                            ("module", some("core.subagent")),
                            (
                                "status",
                                some(BACKGROUND_AGENT_STOPPED_STATE.background_event_status),
                            ),
                        ]),
                    )),
                );
            }
            Ok(Some(committed))
        }

        /// A task's status as the original prints it.
        fn task_status_value(status: SubagentTaskStatus) -> Option<Value> {
            some(super::super::task_status_text(status))
        }

        /// `emitBackgroundTaskCompletedEvent(options, request, traceContext, task)`.
        fn emit_background_task_completed_event(
            options: &ExploreSubagentPortOptions,
            request: &SubagentRunRequest,
            trace_context: &TraceContext,
            task: &RuntimeTaskSnapshot,
        ) -> Result<(), RuntimeError> {
            if !is_terminal_runtime_task(task.status) {
                return Ok(());
            }
            emit_subagent_event(
                options,
                SessionEventType::BackgroundTaskCompleted,
                request,
                trace_context,
                object(vec![
                    ("taskId", some(&task.task_id)),
                    ("toolCallId", some(&request.parent_tool_call_id)),
                    ("toolName", some("Agent")),
                    ("taskKind", some("subagent")),
                    (
                        "childSessionId",
                        task.child_session_id.as_ref().and_then(some),
                    ),
                    ("cancellable", some(false)),
                    ("description", some(&task.description)),
                    ("status", task_status_value(task.status)),
                    ("startedAt", some(zc_json::date::to_iso(task.started_at))),
                    (
                        "completedAt",
                        some(zc_json::date::to_iso(
                            task.completed_at.unwrap_or_else(|| options.clock.wall_ms()),
                        )),
                    ),
                    ("outputPath", task.output_file.as_ref().and_then(some)),
                    ("terminalId", some(&task.task_id)),
                ]),
            )
        }

        /// `emitRuntimeTaskBackgroundCompletedEvent(options, task, traceContext)`.
        fn emit_runtime_task_background_completed_event(
            options: &ExploreSubagentPortOptions,
            task: &RuntimeTaskSnapshot,
            trace_context: &TraceContext,
        ) -> Result<(), RuntimeError> {
            let Some(parent_session_id) = &task.parent_session_id else {
                return Ok(());
            };
            let event = create_session_event(
                options.clock.as_ref(),
                SessionEventType::BackgroundTaskCompleted,
                parent_session_id,
                &object(vec![
                    ("taskId", some(&task.task_id)),
                    (
                        "toolCallId",
                        some(task.parent_tool_call_id.as_ref().unwrap_or(&task.task_id)),
                    ),
                    ("toolName", some("Agent")),
                    ("taskKind", some("subagent")),
                    (
                        "childSessionId",
                        task.child_session_id.as_ref().and_then(some),
                    ),
                    ("cancellable", some(false)),
                    ("description", some(&task.description)),
                    (
                        "status",
                        some(BACKGROUND_AGENT_STOPPED_STATE.background_event_status),
                    ),
                    ("startedAt", some(zc_json::date::to_iso(task.started_at))),
                    (
                        "completedAt",
                        some(zc_json::date::to_iso(
                            task.completed_at.unwrap_or_else(|| options.clock.wall_ms()),
                        )),
                    ),
                    ("outputPath", task.output_file.as_ref().and_then(some)),
                    ("terminalId", some(&task.task_id)),
                ]),
                CreateSessionEventOptions {
                    turn_id: task.turn_id.clone(),
                    trace_id: Some(trace_context.trace_id.clone()),
                    sequence_number: None,
                },
            );
            (options.emit_parent_event)(event, trace_context)
        }

        /// `emitRuntimeTaskSubagentStoppedEvent(options, task, traceContext, totalDurationMs)`.
        fn emit_runtime_task_subagent_stopped_event(
            options: &ExploreSubagentPortOptions,
            task: &RuntimeTaskSnapshot,
            trace_context: &TraceContext,
            total_duration_ms: i64,
        ) -> Result<(), RuntimeError> {
            let Some(parent_session_id) = &task.parent_session_id else {
                return Ok(());
            };
            let event = create_session_event(
                options.clock.as_ref(),
                SessionEventType::SubagentStopped,
                parent_session_id,
                &object(vec![
                    ("agentId", some(&task.agent_id)),
                    ("agentType", some(&task.agent_type)),
                    ("background", some(true)),
                    (
                        "childSessionId",
                        task.child_session_id.as_ref().and_then(some),
                    ),
                    (
                        "parentToolCallId",
                        task.parent_tool_call_id.as_ref().and_then(some),
                    ),
                    (
                        "status",
                        some(BACKGROUND_AGENT_STOPPED_STATE.subagent_event_status),
                    ),
                    ("outputFile", task.output_file.as_ref().and_then(some)),
                    ("totalDurationMs", some(total_duration_ms)),
                    ("error", task.error.as_ref().and_then(some)),
                ]),
                CreateSessionEventOptions {
                    turn_id: task.turn_id.clone(),
                    trace_id: Some(trace_context.trace_id.clone()),
                    sequence_number: None,
                },
            );
            (options.emit_parent_event)(event, trace_context)
        }

        /// `enqueueBackgroundNotification(options, registry, taskId, message, traceContext)`.
        fn enqueue_background_notification(
            options: &ExploreSubagentPortOptions,
            registry: &Arc<dyn RuntimeTaskRegistry>,
            task_id: &str,
            message: &str,
            trace_context: &TraceContext,
        ) -> bool {
            let Some(enqueue_parent_task_notification) = &options.enqueue_parent_task_notification
            else {
                if let Some(logger) = &options.logger {
                    logger.warn(
                        "Skipped subagent background notification without parent queue",
                        Some(&log_context(
                            trace_context,
                            object(vec![
                                ("event", some("subagent.background.notification.skipped")),
                                ("module", some("core.subagent")),
                                ("taskId", some(task_id)),
                            ]),
                        )),
                    );
                }
                return false;
            };

            let task = match registry.get(task_id) {
                Some(task) if task.notified != Some(true) => task,
                task => {
                    if let Some(logger) = &options.logger {
                        logger.debug(
                            "Skipped duplicate subagent background notification",
                            Some(&log_context(
                                trace_context,
                                object(vec![
                                    ("event", some("subagent.background.notification.duplicate")),
                                    ("module", some("core.subagent")),
                                    (
                                        "reason",
                                        some(if task.is_some() {
                                            "already_notified"
                                        } else {
                                            "task_missing"
                                        }),
                                    ),
                                    ("taskId", some(task_id)),
                                ]),
                            )),
                        );
                    }
                    return false;
                }
            };

            let title = match task.description.trim() {
                "" => task_id.to_string(),
                trimmed => trimmed.to_string(),
            };
            if let Err(error) = enqueue_parent_task_notification(ParentTaskNotificationCommand {
                origin_meta: BackgroundResultOriginMeta {
                    background_source: BackgroundSource::Subagent,
                    work_id: task_id.to_string(),
                    title,
                    workflow_notification: None,
                    workflow_blocked: None,
                },
                text: message.to_string(),
                trace_context: trace_context.clone(),
                task_id: task_id.to_string(),
            }) {
                if let Some(logger) = &options.logger {
                    logger.warn(
                        "Failed to enqueue subagent background notification",
                        Some(&log_context(
                            trace_context,
                            object(vec![
                                ("errorMessage", some(error.message())),
                                ("event", some("subagent.background.notification.failed")),
                                ("module", some("core.subagent")),
                                ("taskId", some(task_id)),
                            ]),
                        )),
                    );
                }
                return false;
            }

            registry.update(task_id, &mut |current| {
                if current.notified == Some(true) {
                    current.clone()
                } else {
                    RuntimeTaskSnapshot {
                        notified: Some(true),
                        ..current.clone()
                    }
                }
            });
            if let Some(logger) = &options.logger {
                logger.info(
                    "Subagent background notification enqueued",
                    Some(&log_context(
                        trace_context,
                        object(vec![
                            ("event", some("subagent.background.notification.enqueued")),
                            ("module", some("core.subagent")),
                            ("taskId", some(task_id)),
                        ]),
                    )),
                );
            }
            true
        }

        /// `traceContextFromRuntimeTask(task)`.
        fn trace_context_from_runtime_task(task: &RuntimeTaskSnapshot) -> TraceContext {
            task.trace_context.clone().unwrap_or_else(|| TraceContext {
                trace_id: create_trace_id(),
                query_id: None,
                span_id: Some(format!("span_{}", task.task_id)),
                parent_span_id: None,
                parent_id: None,
                session_id: task.parent_session_id.clone(),
                turn_id: task.turn_id.clone(),
                attributes: None,
            })
        }

        /// `emitSubagentEvent(options, type, request, traceContext, payload)`.
        fn emit_subagent_event(
            options: &ExploreSubagentPortOptions,
            type_: SessionEventType,
            request: &SubagentRunRequest,
            trace_context: &TraceContext,
            payload: Map<String, Value>,
        ) -> Result<(), RuntimeError> {
            let event = create_session_event(
                options.clock.as_ref(),
                type_,
                &request.session_id,
                &payload,
                CreateSessionEventOptions {
                    turn_id: request.turn_id.clone(),
                    trace_id: Some(trace_context.trace_id.clone()),
                    sequence_number: None,
                },
            );
            (options.emit_parent_event)(event, trace_context)
        }

        // -----------------------------------------------
        // The files of a child
        // -----------------------------------------------

        /// `writeCompletedAgentArtifacts(lifecycle, request, output)`.
        fn write_completed_agent_artifacts(
            options: &ExploreSubagentPortOptions,
            lifecycle: &SubagentLifecycle,
            request: &SubagentRunRequest,
            output: &AgentCompletedOutput,
        ) -> Result<(), RuntimeError> {
            let text = output.text();
            write_agent_output_files(&lifecycle.output_file, &lifecycle.task_output_file, &text)?;
            // The child's events are persisted by the session event store; no transcript sidecar.
            write_agent_metadata_file(
                options,
                lifecycle,
                request,
                "completed",
                object(vec![
                    (
                        "completedAt",
                        some(zc_json::date::to_iso(options.clock.wall_ms())),
                    ),
                    ("totalDurationMs", some(output.total_duration_ms)),
                    ("totalTokens", output.total_tokens.and_then(some)),
                    ("totalToolUseCount", some(output.total_tool_use_count)),
                    ("usage", output.usage.as_ref().and_then(some)),
                ]),
            )
        }

        /// `writeFailedAgentArtifacts(lifecycle, request, errorMessage)`.
        fn write_failed_agent_artifacts(
            options: &ExploreSubagentPortOptions,
            lifecycle: &SubagentLifecycle,
            request: &SubagentRunRequest,
            error_message: &str,
        ) -> Result<(), RuntimeError> {
            write_agent_output_files(
                &lifecycle.output_file,
                &lifecycle.task_output_file,
                error_message,
            )?;
            write_agent_metadata_file(
                options,
                lifecycle,
                request,
                "failed",
                object(vec![
                    (
                        "completedAt",
                        some(zc_json::date::to_iso(options.clock.wall_ms())),
                    ),
                    ("error", some(error_message)),
                ]),
            )
        }

        /// `JSON.stringify(value, null, 2)` followed by a newline.
        fn pretty_json_line(value: &Map<String, Value>) -> String {
            let text = serde_json::to_string_pretty(value)
                .expect("a map with string keys serializes to JSON");
            format!("{text}\n")
        }

        /// `writeStoppedAgentArtifacts(task)`.
        fn write_stopped_agent_artifacts(
            options: &ExploreSubagentPortOptions,
            task: &RuntimeTaskSnapshot,
        ) -> Result<(), RuntimeError> {
            let Some(output_file) = &task.output_file else {
                return Ok(());
            };
            let output_dir = dirname(output_file);
            let content = format!("{}\n", BACKGROUND_AGENT_STOPPED_STATE.message);
            write_text_file(output_file, &content)?;
            write_text_file(&join_path(&output_dir, &["task.output"]), &content)?;
            let now = zc_json::date::to_iso(options.clock.wall_ms());
            write_text_file(
                &join_path(&output_dir, &["metadata.json"]),
                &pretty_json_line(&object(vec![
                    ("agentId", some(&task.agent_id)),
                    (
                        "childSessionId",
                        task.child_session_id.as_ref().and_then(some),
                    ),
                    ("completedAt", some(&now)),
                    ("description", some(&task.description)),
                    ("outputFile", some(output_file)),
                    (
                        "parentSessionId",
                        task.parent_session_id.as_ref().and_then(some),
                    ),
                    (
                        "parentToolUseId",
                        task.parent_tool_call_id.as_ref().and_then(some),
                    ),
                    ("profileId", some(&task.agent_type)),
                    ("prompt", task.prompt.as_ref().and_then(some)),
                    (
                        "status",
                        some(BACKGROUND_AGENT_STOPPED_STATE.subagent_event_status),
                    ),
                    (
                        "taskOutputFile",
                        some(join_path(&output_dir, &["task.output"])),
                    ),
                    ("updatedAt", some(&now)),
                ])),
            )
        }

        /// `writeAgentOutputFiles(lifecycle, content)`.
        fn write_agent_output_files(
            output_file: &str,
            task_output_file: &str,
            content: &str,
        ) -> Result<(), RuntimeError> {
            write_text_file(output_file, content)?;
            write_text_file(task_output_file, content)
        }

        /// `writeAgentMetadataFile(lifecycle, request, status, extra)`.
        fn write_agent_metadata_file(
            options: &ExploreSubagentPortOptions,
            lifecycle: &SubagentLifecycle,
            request: &SubagentRunRequest,
            status: &str,
            extra: Map<String, Value>,
        ) -> Result<(), RuntimeError> {
            let mut metadata = object(vec![
                ("agentId", some(&lifecycle.agent_id)),
                ("childSessionId", some(&lifecycle.child_session_id)),
                (
                    "createdAt",
                    some(zc_json::date::to_iso(lifecycle.started_at)),
                ),
                ("cwd", some(&request.working_directory)),
                ("description", some(&request.description)),
                ("metadataFile", some(&lifecycle.metadata_file)),
                ("outputFile", some(&lifecycle.output_file)),
                ("parentSessionId", some(&request.session_id)),
                ("parentToolUseId", some(&request.parent_tool_call_id)),
                ("profileId", some(&request.agent_type)),
                ("profileSnapshot", some(&lifecycle.profile)),
                ("prompt", some(&request.prompt)),
                ("status", some(status)),
                ("taskOutputFile", some(&lifecycle.task_output_file)),
                (
                    "updatedAt",
                    some(zc_json::date::to_iso(options.clock.wall_ms())),
                ),
                ("workspaceRoot", some(&request.workspace_root)),
            ]);
            for (key, value) in extra {
                metadata.insert(key, value);
            }
            write_text_file(&lifecycle.metadata_file, &pretty_json_line(&metadata))
        }

        /// `resolveAllowedTools(profile, options)`: the screen's core with the built-in Explore's
        /// tools from `getAllowedTools` (else `EXPLORE_AGENT_ALLOWED_TOOLS`).
        fn resolve_allowed_tools(
            profile: &AgentProfile,
            options: &ExploreSubagentPortOptions,
        ) -> Vec<String> {
            if !is_built_in_explore_agent_profile(profile) {
                return resolve_allowed_tools_core(profile, &[]);
            }
            match &options.get_allowed_tools {
                Some(get_allowed_tools) => {
                    let tools = get_allowed_tools(profile);
                    let names: Vec<&str> = tools.iter().map(String::as_str).collect();
                    resolve_allowed_tools_core(profile, &names)
                }
                None => resolve_allowed_tools_core(profile, EXPLORE_AGENT_ALLOWED_TOOLS),
            }
        }

        /// `writeTextFile(path, content)`: the directory is created first.
        fn write_text_file(path: &str, content: &str) -> Result<(), RuntimeError> {
            std::fs::create_dir_all(dirname(path))
                .and_then(|()| std::fs::write(path, content))
                .map_err(|error| RuntimeError::new(error.to_string()))
        }

        #[cfg(test)]
        mod tests {
            use super::*;

            /// Node's answers for `join` of one to three parts (lanes/t23/path_join_probe.out).
            #[test]
            fn join_answers_as_node_does() {
                let (mut rows, mut wrong) = (0, Vec::new());
                for line in include_str!("../../../../lanes/t23/path_join_probe.out").lines() {
                    let row: Value = serde_json::from_str(line).expect("a row");
                    let args = row["args"].as_array().expect("args");
                    if row["fn"] != "join" || args.is_empty() {
                        continue;
                    }
                    rows += 1;
                    let parts: Vec<&str> = args
                        .iter()
                        .map(|arg| arg.as_str().expect("a text"))
                        .collect();
                    let answer = join_path(parts[0], &parts[1..]);
                    if row["out"] != answer.as_str() {
                        wrong.push(format!("{line} port {answer}"));
                    }
                }
                assert_eq!(rows, 1772);
                assert!(wrong.is_empty(), "{} wrong: {}", wrong.len(), wrong[0]);
            }
        }
    }

    // -----------------------------------------------
    // Usage of a child (`resolveAllowedTools` and `writeTextFile`, which follow it in the
    // original, stand at the end of `explore_port`)
    // -----------------------------------------------

    /// `aggregateModelUsage(events)`.
    pub fn aggregate_model_usage(events: &[SessionEvent]) -> Option<ModelUsage> {
        let mut usage: Option<ModelUsage> = None;

        for event in events {
            let payload = &event.payload;
            // The failure events share the main turn's usage facts; no separate summary state.
            let counts = event.type_ == SessionEventType::ModelComplete
                || (event.type_ == SessionEventType::ModelNetworkStatus
                    && is_record(payload)
                    && payload.get("type").and_then(Value::as_str) == Some("model_request_failed"));
            if !counts {
                continue;
            }
            let Some(raw_usage) = payload.get("usage").filter(|usage| is_record(usage)) else {
                continue;
            };
            let Ok(model_usage) = serde_json::from_value::<ModelUsage>(raw_usage.clone()) else {
                continue;
            };
            if !has_model_usage(Some(&model_usage)) {
                continue;
            }
            add_usage(usage.get_or_insert_with(ModelUsage::default), &model_usage);
        }

        usage
    }

    /// `resolveSubagentToolUseCount(events)`.
    pub fn resolve_subagent_tool_use_count(events: &[SessionEvent]) -> i64 {
        let mut turn_complete_tool_call_count = 0.0_f64;
        let mut saw_turn_complete_tool_call_count = false;

        for event in events {
            if event.type_ != SessionEventType::TurnComplete || !is_record(&event.payload) {
                continue;
            }
            let Some(tool_call_count) = event
                .payload
                .get("toolCallCount")
                .and_then(Value::as_f64)
                .filter(|count| count.is_finite())
            else {
                continue;
            };
            saw_turn_complete_tool_call_count = true;
            turn_complete_tool_call_count += tool_call_count;
        }

        if saw_turn_complete_tool_call_count {
            return turn_complete_tool_call_count as i64;
        }

        // ToolCallResult/ToolCallError are appended to the event store directly and are not
        // always copied into the child's TurnResult.events; the child's TurnComplete
        // toolCallCount is the authoritative count of the loop state.
        events
            .iter()
            .filter(|event| {
                event.type_ == SessionEventType::ToolCallResult
                    || event.type_ == SessionEventType::ToolCallError
            })
            .count() as i64
    }

    /// `addUsage(target, next)`.
    pub fn add_usage(target: &mut ModelUsage, next: &ModelUsage) {
        add_optional_usage_number(&mut target.input_tokens, next.input_tokens);
        add_optional_usage_number(&mut target.output_tokens, next.output_tokens);
        add_optional_usage_number(&mut target.total_tokens, resolve_total_tokens(next));
        add_optional_usage_number(&mut target.cache_read_tokens, next.cache_read_tokens);
        add_optional_usage_number(&mut target.cache_write_tokens, next.cache_write_tokens);
        add_optional_usage_number(&mut target.reasoning_tokens, next.reasoning_tokens);
        let web_search_requests = next
            .server_tool_use
            .as_ref()
            .and_then(|usage| usage.web_search_requests)
            .unwrap_or(0);
        let web_fetch_requests = next
            .server_tool_use
            .as_ref()
            .and_then(|usage| usage.web_fetch_requests)
            .unwrap_or(0);
        if web_search_requests > 0 || web_fetch_requests > 0 {
            let server_tool_use = target
                .server_tool_use
                .get_or_insert_with(ModelServerToolUsage::default);
            server_tool_use.web_search_requests =
                Some(server_tool_use.web_search_requests.unwrap_or(0) + web_search_requests);
            server_tool_use.web_fetch_requests =
                Some(server_tool_use.web_fetch_requests.unwrap_or(0) + web_fetch_requests);
        }
    }

    /// `addOptionalUsageNumber(target, key, value)`: `target` is the field.
    pub fn add_optional_usage_number(target: &mut Option<i64>, value: Option<i64>) {
        let Some(value) = value else {
            return;
        };
        *target = Some(target.unwrap_or(0) + value);
    }

    /// `resolveTotalTokens(usage)`.
    pub fn resolve_total_tokens(usage: &ModelUsage) -> Option<i64> {
        if usage.total_tokens.is_some() {
            return usage.total_tokens;
        }
        if usage.input_tokens.is_none()
            && usage.output_tokens.is_none()
            && usage.cache_read_tokens.is_none()
            && usage.cache_write_tokens.is_none()
        {
            return None;
        }
        Some(get_model_usage_total_tokens(Some(usage)))
    }

    /// `isRecord(value)`.
    pub fn is_record(value: &Value) -> bool {
        value.is_object()
    }

    #[cfg(test)]
    mod tests {
        use serde_json::Map;
        use serde_json::json;
        use std::sync::Arc;
        use zc_contracts::events::session_events::{
            CreateSessionEventOptions, create_session_event,
        };
        use zc_rt::{CancelToken, FakeClock};

        use super::*;
        use crate::subagent::profile::AgentProfile;

        fn event(type_: SessionEventType, payload: Value) -> SessionEvent {
            create_session_event(
                &FakeClock::new(0),
                type_,
                &"sess_p".to_string(),
                &payload,
                CreateSessionEventOptions::default(),
            )
        }

        /// lanes/t12/runner_probe.ts `usageA`, `usageB`, `usageC` (the usage, totalTokens and
        /// totalToolUseCount of `run`'s output for three event lists).
        #[test]
        fn the_usage_and_tool_count_of_a_child_are_the_originals() {
            use SessionEventType::{
                ModelComplete, ModelNetworkStatus, ToolCallError, ToolCallResult, TurnComplete,
            };
            let a = [
                event(
                    ModelComplete,
                    json!({"usage": {"inputTokens": 10, "outputTokens": 5}}),
                ),
                event(
                    ModelNetworkStatus,
                    json!({"type": "model_request_failed", "usage": {"inputTokens": 3, "cacheReadTokens": 2, "serverToolUse": {"webSearchRequests": 1}}}),
                ),
                event(
                    ModelNetworkStatus,
                    json!({"type": "other", "usage": {"inputTokens": 100}}),
                ),
                event(ModelComplete, json!({"usage": {}})),
                event(TurnComplete, json!({"toolCallCount": 2})),
                event(TurnComplete, json!({"toolCallCount": "x"})),
                event(ToolCallResult, json!({})),
                event(ToolCallError, json!({})),
            ];
            let usage = aggregate_model_usage(&a);
            assert_eq!(
                serde_json::to_string(&usage).expect("json"),
                r#"{"inputTokens":13,"outputTokens":5,"totalTokens":18,"cacheReadTokens":2,"serverToolUse":{"webSearchRequests":1,"webFetchRequests":0}}"#
            );
            assert_eq!(usage.and_then(|usage| usage.total_tokens), Some(18));
            assert_eq!(resolve_subagent_tool_use_count(&a), 2);

            let b = [
                event(ToolCallResult, json!({})),
                event(ToolCallError, json!({})),
                event(ToolCallResult, json!({})),
                event(
                    ModelComplete,
                    json!({"usage": {"totalTokens": 7, "reasoningTokens": 1}}),
                ),
            ];
            assert_eq!(
                serde_json::to_string(&aggregate_model_usage(&b)).expect("json"),
                r#"{"totalTokens":7,"reasoningTokens":1}"#
            );
            assert_eq!(resolve_subagent_tool_use_count(&b), 3);

            assert_eq!(aggregate_model_usage(&[]), None);
            assert_eq!(resolve_subagent_tool_use_count(&[]), 0);
        }

        /// A port over a stub `runExploreAgent` (answers `R:<agentType>:<has tools>`) that writes
        /// under `root` and records the parent event types.
        fn stub_port(
            root: &str,
            profiles: Vec<AgentProfile>,
        ) -> (
            explore_port::ExploreSubagentPort,
            Arc<std::sync::Mutex<Vec<Value>>>,
        ) {
            let parent_events = Arc::new(std::sync::Mutex::new(Vec::new()));
            let recorded = parent_events.clone();
            let port = explore_port::create_explore_subagent_port(
                explore_port::ExploreSubagentPortOptions {
                    run_explore_agent: Arc::new(|request, _options, _cancel| {
                        Ok(explore_port::ExploreSubagentRuntimeResult {
                            response: format!(
                                "R:{}:{}",
                                request.agent_type,
                                !request.allowed_tools.is_empty()
                            ),
                            trace_id: "t".to_string(),
                            events: Vec::new(),
                        })
                    }),
                    emit_parent_event: Arc::new(move |event, _trace| {
                        recorded
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(serde_json::to_value(event.type_).expect("type serializes"));
                        Ok(())
                    }),
                    enqueue_parent_task_notification: None,
                    output_root_dir: Some(root.to_string()),
                    profiles: Some(profiles),
                    get_agent_definitions: None,
                    built_in_model_selection_overrides: None,
                    runtime_task_registry: None,
                    create_agent_id: Some(Arc::new(|| "agent_p".to_string())),
                    get_allowed_tools: None,
                    inactivity_timeout_ms: None,
                    auto_background_ms: None,
                    logger: None,
                    clock: Arc::new(FakeClock::new(0)),
                },
            );
            (port, parent_events)
        }

        fn run_request(
            agent_type: &str,
        ) -> zc_contracts::interfaces::subagent_port::SubagentRunRequest {
            serde_json::from_value(json!({
                "sessionId": "sess_p",
                "parentToolCallId": "call_p",
                "agentType": agent_type,
                "description": "D",
                "prompt": "P",
                "workingDirectory": "/w",
                "workspaceRoot": "/w",
                "trace": { "traceId": "t" },
            }))
            .expect("the probe's request parses")
        }

        fn scratch_root(name: &str) -> String {
            format!(
                "{}/../../lanes/t12/scratch/{name}",
                env!("CARGO_MANIFEST_DIR")
            )
        }

        /// lanes/t12/runner_probe.ts `type ..` rows: the agent type resolution of `run`.
        #[test]
        fn the_agent_type_resolution_of_a_run_is_the_originals() {
            use zc_contracts::interfaces::subagent_port::{SubagentPort, SubagentRunOptions};
            let profile = |name: &str, description: &str| -> AgentProfile {
                serde_json::from_value(json!({
                    "name": name, "description": description, "systemPrompt": "", "source": "user",
                }))
                .expect("a user profile parses")
            };
            let (port, _) = stub_port(
                &scratch_root("port_out_types"),
                vec![
                    profile("code-reviewer", "a"),
                    profile("code_reviewer2", "b"),
                    profile("a-b", "c"),
                    profile("a_b", "d"),
                ],
            );
            let available = "general-purpose, Explore, code-reviewer, code_reviewer2, a-b, a_b";
            let rows: [(&str, Result<&str, String>); 8] = [
                ("Explore", Ok("Explore")),
                ("EXPLORE", Ok("Explore")),
                (" general_purpose ", Ok("general-purpose")),
                ("\u{ff25}xplore", Ok("Explore")),
                ("Code Reviewer", Ok("code-reviewer")),
                (
                    "ab",
                    Err("Agent type 'ab' is ambiguous \u{2014} matches a-b, a_b \u{2014} Use the exact name: a-b or a_b".to_string()),
                ),
                ("nope", Err(format!("Agent type 'nope' not found. Available agents: {available}"))),
                ("", Err(format!("Agent type '' not found. Available agents: {available}"))),
            ];
            for (agent_type, expected) in rows {
                let happened = port
                    .run(
                        &run_request(agent_type),
                        &SubagentRunOptions::default(),
                        &CancelToken::new(),
                    )
                    .map(|output| {
                        serde_json::to_value(&output).expect("output serializes")["agentType"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string()
                    })
                    .map_err(|error| error.to_string());
                match expected {
                    Ok(name) => assert_eq!(happened.as_deref(), Ok(name), "{agent_type:?}"),
                    Err(message) => {
                        let error = happened.expect_err(agent_type);
                        assert!(error.contains(&message), "{agent_type:?}: {error}");
                    }
                }
            }
        }

        /// lanes/t12/port_files_probe.ts: one foreground Explore run: its parent events, its
        /// output, and the three files of the lifecycle under the output root.
        #[test]
        fn a_foreground_run_writes_the_originals_files_and_events() {
            use zc_contracts::interfaces::subagent_port::{SubagentPort, SubagentRunOptions};
            let root = scratch_root("port_out_rs");
            let (port, parent_events) = stub_port(&root, Vec::new());
            let output = port
                .run(
                    &run_request("Explore"),
                    &SubagentRunOptions::default(),
                    &CancelToken::new(),
                )
                .expect("the run completes");
            assert_eq!(
                *parent_events.lock().unwrap_or_else(|p| p.into_inner()),
                vec![json!("subagent_spawned"), json!("subagent_stopped")]
            );
            let mut output = serde_json::to_value(&output).expect("output serializes");
            assert!(output["totalDurationMs"].is_number());
            output["totalDurationMs"] = json!("<number>");
            assert_eq!(
                output,
                json!({
                    "status": "completed", "agentId": "agent_p", "agentType": "Explore",
                    "description": "D", "prompt": "P",
                    "content": [{ "type": "text", "text": "R:Explore:true" }],
                    "totalToolUseCount": 0, "totalDurationMs": "<number>",
                })
            );
            let dir = format!("{root}/sess_p/agent_p");
            for file in ["output.txt", "task.output"] {
                assert_eq!(
                    std::fs::read_to_string(format!("{dir}/{file}")).expect(file),
                    "R:Explore:true"
                );
            }
            let metadata: Map<String, Value> = serde_json::from_str(
                &std::fs::read_to_string(format!("{dir}/metadata.json")).expect("metadata"),
            )
            .expect("metadata parses");
            assert_eq!(
                metadata.keys().map(String::as_str).collect::<Vec<_>>(),
                vec![
                    "agentId",
                    "childSessionId",
                    "createdAt",
                    "cwd",
                    "description",
                    "metadataFile",
                    "outputFile",
                    "parentSessionId",
                    "parentToolUseId",
                    "profileId",
                    "profileSnapshot",
                    "prompt",
                    "status",
                    "taskOutputFile",
                    "updatedAt",
                    "workspaceRoot",
                    "completedAt",
                    "totalDurationMs",
                    "totalToolUseCount",
                ]
            );
            assert_eq!(metadata["status"], json!("completed"));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_contracts::tracing::tracer::TraceContext;

    use super::*;
    use crate::runtime_task::registry::RuntimeTaskType;

    fn task(id: &str, status: SubagentTaskStatus, output_file: &str) -> RuntimeTaskSnapshot {
        let mut task = RuntimeTaskSnapshot::new(id, RuntimeTaskType::LocalAgent, 0);
        task.agent_id = id.to_string();
        task.status = status;
        task.output_file = Some(output_file.to_string());
        task
    }

    /// The result as JSON with the random message id replaced (the probe prints `<MSG>`).
    fn json_of(result: &SubagentSendMessageResult) -> Value {
        let mut value = serde_json::to_value(result).expect("json");
        let id = value["messageId"].as_str().expect("id").to_string();
        assert!(id.starts_with("msg_") && id.len() == 40, "{id}");
        value["messageId"] = json!("<MSG>");
        if let Some(text) = value["message"].as_str() {
            value["message"] = json!(text.replace(&id, "<MSG>"));
        }
        value
    }

    /// lanes/t3/message_texts_probe.ts `send.agent_q`, `send.agent_s`, `send.agent_p`,
    /// `send.agent_c`, `send.bash_1`, `send.aborted`; lanes/t3/send_message_probe.ts
    /// `R.sendResult` (the resumed text).
    #[test]
    fn the_results_are_the_originals() {
        let queued = create_send_message_success(
            &task("agent_q", SubagentTaskStatus::Running, "/o/q.txt"),
            &create_send_message_id(),
            SubagentSendMessageDelivery::Queued,
        );
        assert_eq!(
            json_of(&queued),
            json!({"status":"success","messageId":"<MSG>","delivery":"queued","agentId":"agent_q","taskId":"agent_q","outputFile":"/o/q.txt","message":"Message queued for delivery to agent_q at its next tool round."})
        );
        let steered = create_send_message_success(
            &task("agent_s", SubagentTaskStatus::Running, "/o/s.txt"),
            &create_send_message_id(),
            SubagentSendMessageDelivery::Steered,
        );
        assert_eq!(
            json_of(&steered),
            json!({"status":"success","messageId":"<MSG>","delivery":"steered","agentId":"agent_s","taskId":"agent_s","outputFile":"/o/s.txt","message":"Message <MSG> was sent to its active turn for local agent agent_s."})
        );
        let resumed = create_send_message_success(
            &task(
                "agent_r",
                SubagentTaskStatus::Completed,
                "/a/agent_r/output.txt",
            ),
            &create_send_message_id(),
            SubagentSendMessageDelivery::ResumedBackground,
        );
        assert_eq!(
            resumed.message.as_deref(),
            Some(
                "Agent \"agent_r\" was stopped (completed); resumed it in the background with your message. You'll be notified when it finishes. Output: /a/agent_r/output.txt"
            )
        );
        for (to, error) in [
            (
                "agent_p",
                profile_unavailable_text("agent_p", "missing-type"),
            ),
            ("agent_c", missing_child_session_text("agent_c")),
            ("bash_1", no_local_agent_task_text("bash_1")),
            ("agent_s", send_message_aborted_text("agent_s")),
        ] {
            assert_eq!(
                json_of(&create_send_message_failure(to, &error)),
                json!({"status":"failed","messageId":"<MSG>","agentId":to,"error":error,"message":error})
            );
        }
        assert_eq!(
            profile_unavailable_text("agent_p", "missing-type"),
            "Cannot resume local agent agent_p: profile missing-type is unavailable."
        );
        assert_eq!(
            missing_child_session_text("agent_c"),
            "Cannot resume local agent agent_c: missing child session id."
        );
        assert_eq!(
            no_local_agent_task_text("agent_none"),
            "No active local_agent task found for target agent_none."
        );
        assert_eq!(
            send_message_aborted_text("agent_s"),
            "SendMessage was aborted for agent_s."
        );
    }

    /// lanes/t3/message_texts_probe.ts `send.agent_q.pending`.
    #[test]
    fn the_pending_message_is_a_meta_message_from_the_coordinators_call() {
        let request = SubagentSendMessageRequest {
            session_id: "sess_parent".to_string(),
            turn_id: None,
            parent_tool_call_id: "call_send".to_string(),
            to: "agent_q".to_string(),
            summary: "Sum".to_string(),
            message: "Msg".to_string(),
            working_directory: "/w".to_string(),
            workspace_root: "/w".to_string(),
            trace: TraceContext {
                trace_id: "t".to_string(),
                query_id: None,
                span_id: None,
                parent_span_id: None,
                parent_id: None,
                session_id: None,
                turn_id: None,
                attributes: None,
            },
        };
        let message = create_runtime_task_pending_message(&request, 7);
        assert!(message.id.starts_with("msg_") && message.id.len() == 40);
        assert_eq!(message.is_meta, Some(true));
        assert_eq!(message.message, "Msg");
        assert_eq!(
            message.origin,
            Some(RuntimeTaskPendingMessageOrigin {
                tool_call_id: Some("call_send".to_string())
            })
        );
        assert_eq!(message.queued_at, 7);
        assert_eq!(message.summary.as_deref(), Some("Sum"));
        assert_eq!(message.trace_context, Some(request.trace.clone()));
    }
}
