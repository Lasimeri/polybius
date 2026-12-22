//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/subagent.ts`, in part: the two
//! decisions a profile makes about its child that the chat screen needs (lane t3, BRIEF-17):
//! - the child's permission mode (`resolveSubagentPermissionMode`): the parent's mode (plan when
//!   the parent's plan mode is on), changed only by the profile's `permissionMode`;
//!   `bypassPermissions` and `dontAsk` derive yolo (guarded stays guarded), `acceptEdits` edit,
//!   `auto` auto, `plan` plan; a restrict-only profile (the plugin loader's mark) can only tighten
//!   the parent's mode; and the child's execution state (`resolveExecutionState` over it: a plan
//!   child keeps the parent's base mode with plan mode on);
//! - the child's tool allowlist (`resolveSubagentToolAllowlist`): a profile that allows nothing
//!   or `*` inherits every tool the parent has (without the dispatch tools Agent and Task), a
//!   profile with its own list gets that list; the plan tools, the configuration's disallow list
//!   and the profile's disallowed tools are never allowed; RespondToCoordinator always is
//!   (`appendCoordinatorResponseTool`).
//!
//! Not ported here (named): the child runtime itself (`createDefaultSubagentPort`,
//! `runExploreAgent`: the chat screen runs a child as one more run of its turn loop,
//! `polybius::chat_subagent`), the MCP access of a child (the screen borrows the parent's MCP
//! tools by name), the computer-use validation and the official computer-use skills'
//! exclusion from the filtered skill port (no computer use on the screen), the persistent agent
//! memory, the off-peak and model override factories.
//!
//! Also here: the filtered skill port of a child ([`FilteredSkillPort`]): a profile that names
//! skills sees and loads only those.
//!
//! Differences from the TypeScript: the parent's tools are handed in by name (the runtime reads
//! its registry and the MCP snapshot); the result is a `Vec`.

use std::sync::Arc;

use zc_contracts::interfaces::session_port::{
    CollaborationMode, PortError, inherit_permission_mode, restrict_permission_mode,
};
use zc_contracts::skills::index::{
    SkillContent, SkillDiscoverRequest, SkillLoadOutcome, SkillLoadRequest, SkillMetadata,
    SkillOperationOptions, SkillPort,
};
use zc_contracts::tools::respond_to_coordinator::RESPOND_TO_COORDINATOR_TOOL_NAME;
use zc_rt::CancelToken;
use zc_shared::subagents_types::AgentPermissionMode;

use crate::subagent::tool_policy::{
    build_subagent_child_disallow_rules, filter_subagent_child_tool_names,
};
use crate::tool::compat::is_subagent_dispatch_tool_name;

/// `resolveSubagentPermissionMode`. `parent_mode`: the parent's mode as the runtime reads it
/// (`plan` while its plan mode is on, else its configured mode, `None` when unset).
pub fn resolve_subagent_permission_mode(
    parent_mode: Option<CollaborationMode>,
    permission_mode: Option<AgentPermissionMode>,
    restrict_only: bool,
) -> Option<CollaborationMode> {
    // A plugin's declaration may only tighten: the stricter of the parent's mode and the
    // declared one (an unset parent mode compares as build, getMode's default).
    let apply_declared = |mode: CollaborationMode| {
        if restrict_only {
            restrict_permission_mode(parent_mode.unwrap_or(CollaborationMode::Build), mode)
        } else {
            mode
        }
    };
    match permission_mode {
        Some(AgentPermissionMode::BypassPermissions) | Some(AgentPermissionMode::DontAsk) => {
            inherit_permission_mode(parent_mode, Some(CollaborationMode::Yolo)).map(apply_declared)
        }
        Some(AgentPermissionMode::AcceptEdits) => Some(apply_declared(CollaborationMode::Edit)),
        Some(AgentPermissionMode::Auto) => Some(apply_declared(CollaborationMode::Auto)),
        Some(AgentPermissionMode::Plan) => Some(apply_declared(CollaborationMode::Plan)),
        Some(AgentPermissionMode::Default) | None => parent_mode,
    }
}

/// The child's execution state from its resolved mode (`resolveExecutionState({ mode: childMode
/// === "plan" ? config.mode : childMode, planEnabled: childMode === "plan" })`): the base mode
/// and whether plan mode is on. `parent_base_mode`: the parent's configured mode (not plan); a
/// mode that is no execution mode (plan, unset) falls back to build.
pub fn resolve_subagent_execution_state(
    child_mode: Option<CollaborationMode>,
    parent_base_mode: Option<CollaborationMode>,
) -> (CollaborationMode, bool) {
    let execution_mode = |mode: Option<CollaborationMode>| match mode {
        Some(CollaborationMode::Plan) | None => CollaborationMode::Build,
        Some(mode) => mode,
    };
    if child_mode == Some(CollaborationMode::Plan) {
        (execution_mode(parent_base_mode), true)
    } else {
        // `planEnabled: false` is given, so an invalid mode keeps build without plan mode.
        (execution_mode(child_mode), false)
    }
}

/// `resolveSubagentToolAllowlist`. `available`: the parent's tool names (its registry's, then
/// its allowed MCP tools); `allowed`: the request's allowed tools (the runner's
/// `resolveAllowedTools`); `disallowed`: the configuration's disallow list, then the request's
/// disallowed tools.
pub fn resolve_subagent_tool_allowlist(
    available: &[String],
    allowed: &[String],
    disallowed: &[String],
) -> Vec<String> {
    let rules = build_subagent_child_disallow_rules(Some(disallowed));
    let inherits = allowed.is_empty() || allowed.iter().any(|name| name == "*");
    let names = if inherits {
        let mut unique: Vec<String> = Vec::new();
        for name in available {
            if !unique.contains(name) {
                unique.push(name.clone());
            }
        }
        unique
            .into_iter()
            .filter(|name| !is_subagent_dispatch_tool_name(Some(name)))
            .filter(|name| {
                !filter_subagent_child_tool_names(std::slice::from_ref(name), Some(&rules))
                    .is_empty()
            })
            .collect()
    } else {
        filter_subagent_child_tool_names(allowed, Some(&rules))
    };
    append_coordinator_response_tool(names)
}

/// `appendCoordinatorResponseTool`: the child's control channel is not bound by the profile's
/// list (the global disallow list still applies where the runtime registers tools).
fn append_coordinator_response_tool(mut names: Vec<String>) -> Vec<String> {
    if !names
        .iter()
        .any(|name| name == RESPOND_TO_COORDINATOR_TOOL_NAME)
    {
        names.push(RESPOND_TO_COORDINATOR_TOOL_NAME.to_string());
    }
    names
}

/// `FilteredSkillPort` without its computer-use policy (no computer use on the screen): a child
/// whose profile names skills discovers only those (by name or qualified name) and loads only
/// those; a bare name that matches more than one allowed skill is refused.
pub struct FilteredSkillPort {
    parent: Arc<dyn SkillPort>,
    allowed: Option<Vec<String>>,
}

impl FilteredSkillPort {
    /// `resolveSubagentSkillPort`: the parent's port filtered by `skill_names` (none or an empty
    /// list allows every skill).
    pub fn new(parent: Arc<dyn SkillPort>, skill_names: Option<&[String]>) -> FilteredSkillPort {
        FilteredSkillPort {
            parent,
            allowed: skill_names
                .filter(|names| !names.is_empty())
                .map(<[String]>::to_vec),
        }
    }

    /// `isAllowedSkill`.
    pub fn is_allowed_skill(&self, skill: &SkillMetadata) -> bool {
        match &self.allowed {
            None => true,
            Some(allowed) => {
                allowed.contains(&skill.name)
                    || skill
                        .qualified_name
                        .as_ref()
                        .is_some_and(|qualified| allowed.contains(qualified))
            }
        }
    }

    /// The core error of a refused load (`ToolExecutionFailed`, recoverable).
    fn refused(message: &str) -> PortError {
        PortError::named("CoreError", message)
    }
}

impl SkillPort for FilteredSkillPort {
    fn discover_skills(
        &self,
        request: &SkillDiscoverRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillLoadOutcome, PortError> {
        let mut outcome = self.parent.discover_skills(request, options, cancel)?;
        outcome.skills.retain(|skill| self.is_allowed_skill(skill));
        outcome.total_discovered = outcome.skills.len() as i64;
        Ok(outcome)
    }

    fn load_skill(
        &self,
        request: &SkillLoadRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillContent, PortError> {
        // `resolveAllowedSkillRequestName`: bound to the filtered metadata, so that a bare alias
        // never loads a same-named skill the child may not use.
        let outcome = self.discover_skills(
            &SkillDiscoverRequest {
                working_directory: request.working_directory.clone(),
                roots: request.roots.clone(),
                trace: request.trace.clone(),
            },
            options,
            cancel,
        )?;
        let matches: Vec<&SkillMetadata> = outcome
            .skills
            .iter()
            .filter(|skill| {
                skill.name == request.name || skill.qualified_name.as_ref() == Some(&request.name)
            })
            .collect();
        let resolved = match matches.as_slice() {
            [] => return Err(Self::refused("Skill is not allowed for subagent")),
            [skill] => skill
                .qualified_name
                .clone()
                .unwrap_or_else(|| skill.name.clone()),
            _ => {
                return Err(Self::refused(
                    "Skill name is ambiguous for subagent; use the fully qualified skill name",
                ));
            }
        };
        self.parent.load_skill(
            &SkillLoadRequest {
                name: resolved,
                ..request.clone()
            },
            options,
            cancel,
        )
    }
}

/// The original's functions over the runtime (lane t12), in the original's order:
/// `createDefaultSubagentPort` (the runtime's subagent port: the runner of
/// `subagent/runner.rs`'s `on_runtime` with a child `AgentRuntime` per run),
/// `resolveSubagentEmbeddedSearchEnabled`, the model factories of a child, the tool allowlist
/// over the runtime's registry, the MCP access of a child and its checks, the skill port of a
/// child with its computer-use policy, the computer-use validation. The screen's cores above
/// are reached where the logic is the same (`resolve_subagent_permission_mode`,
/// `append_coordinator_response_tool`).
///
/// A runtime method is the callee file's free function with `runtime: &AgentRuntime` first.
/// Closures the port keeps hold the runtime as `Weak` (`runtime.weak()`): the runtime owns the
/// port.
///
/// Written whole; un-gated in the second run. One statement stays gated (R-T10-12): the child's
/// `AgentRuntime::new` in `run_explore_agent_child`.
pub mod on_runtime {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use serde_json::{Map, Value, json};
    use zc_contracts::errors::index::{
        CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
    };
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::mcp_port::{McpConnectionSnapshot, McpPort};
    use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
    use zc_contracts::interfaces::subagent_port::{
        SubagentModelOverride, SubagentPort, SubagentRunOptions,
    };
    use zc_contracts::model::index::{Model, ModelSelection};
    use zc_contracts::skills::index::{
        SkillContent, SkillDiscoverRequest, SkillLoadOutcome, SkillLoadRequest, SkillMetadata,
        SkillOperationOptions, SkillPort,
    };
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::CancelToken;
    use zc_shared::execution_state::{ExecutionStateInput, resolve_execution_state};
    use zc_shared::model_selection::ModelSelectionOptions;

    use super::resolve_subagent_permission_mode;
    use crate::embedded_search::capability::{
        ResolveEmbeddedSearchBranchCapabilityInput, resolve_embedded_search_branch_capability,
    };
    use crate::mcp::name::to_mcp_tool_name;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::child_client_ports::{
        ClientFacingPorts, derive_child_client_ports,
    };
    use crate::runtime::helpers::subagent_selection::{
        SubagentSelectionInput, resolve_subagent_selection,
    };
    use crate::runtime::methods::background_notifications::BackgroundTaskNotificationInput;
    use crate::runtime::methods::background_notifications::enqueue_background_task_notification;
    use crate::runtime::methods::config::on_runtime::{
        get_plan_enabled, get_session_model_selection, get_tools,
    };
    use crate::runtime::methods::events::append_event;
    use crate::runtime::methods::mcp::compute_official_cua_server_names;
    use crate::runtime::methods::resume::resume_from_store;
    use crate::runtime::methods::runtime_command_generation::is_stale_branch_runtime_task_event;
    use crate::runtime::methods::session_shell_environment::get_session_shell_environment;
    use crate::runtime::types::{
        AgentRuntimeDeps, RuntimeError, RuntimeModelFactory, RuntimeModelFactoryInput,
    };
    use crate::subagent::borrowed_mcp_port::create_borrowed_subagent_mcp_access;
    use crate::subagent::computer_use_policy::{
        OfficialCuaPolicy, SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE,
        SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE, create_official_cua_policy,
    };
    use crate::subagent::explore::{ExploreAgentPromptOptions, build_explore_agent_prompt};
    use crate::subagent::explore_tools::build_explore_allowed_tools;
    use crate::subagent::mcp_config::{
        extract_required_mcp_server_names, matches_required_mcp_server,
    };
    use crate::subagent::persistent_memory::{
        LoadPersistentAgentMemoryInput, load_persistent_agent_memory,
    };
    use crate::subagent::profile::is_built_in_explore_agent_profile;
    use crate::subagent::runner::on_runtime::explore_port::{
        ExploreSubagentPortOptions, ExploreSubagentRuntimeRequest, ExploreSubagentRuntimeResult,
        create_explore_subagent_port,
    };
    use crate::subagent::tool_policy::{
        build_subagent_child_disallow_rules, filter_subagent_child_tool_names,
    };
    use crate::tool::compat::is_subagent_dispatch_tool_name;
    use {
        crate::runtime::methods::background::cancel_running_runtime_background_tasks,
        crate::runtime::methods::background_notifications::seal_background_task_notifications,
        crate::runtime::methods::events::{ensure_session_persisted, notify_event_sinks},
        crate::runtime::methods::steering::emit_model_selected,
        crate::runtime::methods::subagent_messages::on_runtime::enqueue_subagent_message,
        crate::runtime::methods::timeline_persistence::record_pending_model_change,
        crate::runtime::methods::turn::execute_turn,
        crate::runtime::methods::turn_model::{
            persist_runtime_model_selection, same_model_selection,
        },
        crate::runtime::model_selection::clone_model_selection,
        crate::runtime::types::{
            AgentRuntimeConfig, AgentRuntimeSubagentsConfig, BackgroundTaskNotificationSealReason,
        },
        crate::subagent::coordinator_response::{
            CreateCoordinatorResponsePortOptions, create_coordinator_response_port,
        },
        crate::subagent::message_steering::create_subagent_message_sink,
        crate::subagent::tool_event_mirror::{
            MirrorSubagentToolEventContext, mirror_subagent_tool_event,
        },
        zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation,
        zc_contracts::interfaces::session_store_port::{
            SESSION_ENTRY_MODEL_SELECTION, SessionTaskType, SyntheticUserMessageSource,
        },
        zc_contracts::model::model::parse_model_selection_value,
    };

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A recoverable core error with `context`.
    fn core_error(
        type_: CoreErrorType,
        message: &str,
        context: Option<Map<String, Value>>,
    ) -> CoreError {
        create_core_error(
            type_,
            message,
            Some(CreateCoreErrorOptions {
                cause: None,
                context,
                recoverable: Some(true),
                retryable: None,
            }),
        )
    }

    /// The runtime of a closure the port keeps (`this`); gone once the runtime is dropped.
    fn upgrade(weak: &std::sync::Weak<AgentRuntime>) -> Result<Arc<AgentRuntime>, RuntimeError> {
        weak.upgrade()
            .ok_or_else(|| RuntimeError::new("The parent runtime is gone"))
    }

    /// The child's `eventSink` (`{ onSessionEvent: async (event) => .. }`). The sink contract
    /// answers no value, so the rejection the original's promise would carry is dropped here.
    struct ChildEventSink<F>(F);

    impl<F> zc_contracts::interfaces::session_port::SessionEventSink for ChildEventSink<F>
    where
        F: Fn(&SessionEvent) -> Result<(), RuntimeError> + Send + Sync,
    {
        fn on_session_event(&self, event: &SessionEvent) {
            let _ = (self.0)(event);
        }
    }

    /// The child runtime as the message sink's `SteerableRuntime` (`steerTurn(input)`). The
    /// steering contract answers a result only; a thrown steer becomes a `turn_not_steerable`
    /// rejection, which the sink reports as the send's failure.
    struct SteerableChildRuntime(Arc<AgentRuntime>);

    impl crate::subagent::message_steering::SteerableRuntime for SteerableChildRuntime {
        fn steer_turn(
            &self,
            input: &crate::subagent::message_steering::SubagentSteerInput,
        ) -> zc_contracts::interfaces::session_port::TurnSteerResult {
            let steer_input = zc_contracts::interfaces::session_port::TurnSteerInput {
                delivery: Some(input.delivery),
                input_presentation: Some(input.input_presentation),
                input: input.input.clone(),
                input_id: Some(input.input_id.clone()),
                trace_context: Some(input.trace_context.clone()),
                ..serde_json::from_value(json!({ "input": "" }))
                    .expect("a TurnSteerInput of one input parses")
            };
            crate::runtime::methods::steering::steer_turn(
                &self.0,
                crate::runtime::internal_methods::SteerInputArg::Input(Box::new(steer_input)),
            )
            .unwrap_or(
                zc_contracts::interfaces::session_port::TurnSteerResult::Rejected {
                    active_turn_id: None,
                    reason:
                        zc_contracts::interfaces::session_port::TurnSteerRejectReason::TurnNotSteerable,
                },
            )
        }
    }

    /// What the port reads of the constructor's `deps` after the constructor returns (the
    /// original keeps the object alive; `AgentRuntimeDeps` is consumed by the constructor and is
    /// not `Clone`). Same field names, so the body reads `deps.<field>` as the original does.
    struct SubagentPortDeps {
        artifact_store: Option<
            Arc<dyn zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort>,
        >,
        execution_port: Option<Arc<dyn zc_contracts::interfaces::execution_port::ExecutionPort>>,
        file_system_port:
            Option<Arc<dyn zc_contracts::interfaces::file_system_port::FileSystemPort>>,
        http_client_port:
            Option<Arc<dyn zc_contracts::interfaces::http_client_port::HttpClientPort>>,
        image_processor_port:
            Option<Arc<dyn zc_contracts::interfaces::image_processor_port::ImageProcessorPort>>,
        pdf_document_port:
            Option<Arc<dyn zc_contracts::interfaces::pdf_document_port::PdfDocumentPort>>,
        resolve_effective_model_selection:
            Option<crate::runtime::types::ResolveEffectiveModelSelection>,
        session_store:
            Option<Arc<dyn zc_contracts::interfaces::session_store_port::SessionStorePort>>,
        tool_scheduler: Option<Arc<crate::tool::scheduler::ToolScheduler>>,
    }

    impl SubagentPortDeps {
        fn of(deps: &AgentRuntimeDeps) -> Self {
            Self {
                artifact_store: deps.artifact_store.clone(),
                execution_port: deps.execution_port.clone(),
                file_system_port: deps.file_system_port.clone(),
                http_client_port: deps.http_client_port.clone(),
                image_processor_port: deps.image_processor_port.clone(),
                pdf_document_port: deps.pdf_document_port.clone(),
                resolve_effective_model_selection: deps.resolve_effective_model_selection.clone(),
                session_store: deps.session_store.clone(),
                tool_scheduler: deps.tool_scheduler.clone(),
            }
        }
    }

    /// `createDefaultSubagentPort(deps)`.
    pub fn create_default_subagent_port(
        runtime: &AgentRuntime,
        deps: &AgentRuntimeDeps,
    ) -> Option<Arc<dyn SubagentPort>> {
        let (subagents, logger, get_agent_definitions, runtime_task_registry) = {
            let internal = runtime.lock();
            (
                internal.config.subagents.clone(),
                internal.logger.clone(),
                internal.get_agent_definitions.clone(),
                internal.runtime_task_registry.clone(),
            )
        };
        // The runner's `clock` option (a Rust addition) is the system clock, as the original's
        // `Date.now` and `setTimeout` are.
        let clock: Arc<dyn zc_rt::Clock> = Arc::new(zc_rt::SystemClock::new());
        if subagents.as_ref().and_then(|subagents| subagents.enabled) == Some(false) {
            return None;
        }
        let subagents = subagents.unwrap_or_default();

        let weak = runtime.weak();
        let emit_weak = weak.clone();
        let enqueue_weak = weak.clone();
        let run_weak = weak;
        let deps = SubagentPortDeps::of(deps);
        Some(Arc::new(create_explore_subagent_port(
            ExploreSubagentPortOptions {
                logger,
                // Milliseconds: the configuration keeps whole numbers, the runner a JS number.
                inactivity_timeout_ms: subagents.inactivity_timeout_ms.map(|ms| ms as f64),
                auto_background_ms: subagents.auto_background_ms.map(|ms| ms as f64),
                output_root_dir: subagents.output_root_dir.clone(),
                profiles: None,
                get_agent_definitions: Some(get_agent_definitions),
                built_in_model_selection_overrides: subagents
                    .built_in_model_selection_overrides
                    .as_ref()
                    .map(|overrides| {
                        crate::subagent::profile::BuiltInSubagentModelSelectionOverrides {
                            general_purpose: overrides.general_purpose.clone(),
                            explore: overrides.explore.clone(),
                        }
                    }),
                runtime_task_registry: Some(runtime_task_registry),
                create_agent_id: None,
                emit_parent_event: Arc::new(
                    move |event: SessionEvent, trace_context: &TraceContext| {
                        let runtime = upgrade(&emit_weak)?;
                        if is_stale_branch_runtime_task_event(&runtime, &event) {
                            return Ok(());
                        }
                        append_event(&runtime, event, trace_context)
                    },
                ),
                enqueue_parent_task_notification: Some(Arc::new(move |notification| {
                    let runtime = upgrade(&enqueue_weak)?;
                    let notification = BackgroundTaskNotificationInput {
                        // The runner's origin meta (contracts) and the queue's (shared protocol
                        // rows) are one wire shape in two crates.
                        origin_meta: serde_json::to_value(&notification.origin_meta)
                            .ok()
                            .and_then(|value| serde_json::from_value(value).ok()),
                        task_id: Some(notification.task_id),
                        text: notification.text,
                        tool_name: None,
                        trace_context: notification.trace_context,
                    };
                    enqueue_background_task_notification(&runtime, notification);
                    Ok(())
                })),
                get_allowed_tools: Some(Arc::new(|_profile| {
                    build_explore_allowed_tools(Some(resolve_subagent_embedded_search_enabled()))
                        .iter()
                        .map(|tool| (*tool).to_string())
                        .collect()
                })),
                run_explore_agent: Arc::new(
                    move |request: ExploreSubagentRuntimeRequest,
                          options: &SubagentRunOptions,
                          cancel: &CancelToken| {
                        let runtime = upgrade(&run_weak)?;
                        run_explore_agent(&runtime, &deps, request, options.clone(), cancel)
                    },
                ),
                clock,
            },
        )))
    }

    /// The `runExploreAgent` of [`create_default_subagent_port`]: builds the child runtime of
    /// one run and executes its turn.
    fn run_explore_agent(
        runtime: &AgentRuntime,
        deps: &SubagentPortDeps,
        request: ExploreSubagentRuntimeRequest,
        options: SubagentRunOptions,
        cancel: &CancelToken,
    ) -> Result<ExploreSubagentRuntimeResult, RuntimeError> {
        // Off-peak branch (child binding, its model override, its release) not ported: R-T5-21.
        run_explore_agent_child(runtime, deps, &request, &options, cancel)
    }

    /// The body of `runExploreAgent` inside its outer `try` (the `finally` releases the child
    /// binding, an off-peak feature: not ported, R-T5-21).
    fn run_explore_agent_child(
        runtime: &AgentRuntime,
        deps: &SubagentPortDeps,
        request: &ExploreSubagentRuntimeRequest,
        options: &SubagentRunOptions,
        cancel: &CancelToken,
    ) -> Result<ExploreSubagentRuntimeResult, RuntimeError> {
        if let Some(report_activity) = &request.report_activity {
            report_activity();
        }
        let built_in_explore = is_built_in_explore_agent_profile(&request.profile);
        let (config, context_source_snapshot, parent_session_id, model_factory, skill_port) = {
            let internal = runtime.lock();
            (
                internal.config.clone(),
                internal.context_source_snapshot.clone(),
                internal.session_id.clone(),
                internal.model_factory.clone(),
                internal.skill_port.clone(),
            )
        };
        let agents_md_instructions = if request.profile.inject_agents_md != Some(false) {
            context_source_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.user_instructions.clone())
        } else {
            None
        };
        let parent_selection = get_session_model_selection(runtime);
        let resolve_by_value = deps
            .resolve_effective_model_selection
            .as_ref()
            .map(|resolve| move |selection: ModelSelection| resolve(&selection));
        let resolved = resolve_subagent_selection(SubagentSelectionInput {
            profile_selection: request.profile.model_selection.as_ref(),
            parent_selection: parent_selection.as_ref(),
            override_selection: options
                .model_override
                .as_ref()
                .map(|model_override| &model_override.selection),
            resolve_selection: resolve_by_value
                .as_ref()
                .map(|resolve| resolve as &dyn Fn(ModelSelection) -> _),
        })
        .map_err(RuntimeError::new)?;
        let profile_child_selection = resolved.selection;
        let has_concrete_model = resolved.has_concrete_model;
        let model_override = options.model_override.clone();
        let inherited_model = if model_override.is_none() && !has_concrete_model {
            options.model.clone()
        } else {
            None
        };
        // The Core Server's override wins over the persisted profile and the parent's model,
        // and is still only a standard Selection.
        let child_selection = match &inherited_model {
            Some(inherited_model) => model_selection_from_active_model(inherited_model.as_ref()),
            None => profile_child_selection,
        };
        let embedded_search_enabled = resolve_subagent_embedded_search_enabled();
        let base_child_env_info = context_source_snapshot
            .as_ref()
            .map(|snapshot| snapshot.env_info.clone())
            .or_else(|| config.env_info.clone())
            .unwrap_or_else(|| zc_contracts::interfaces::context_source_port::EnvInfo {
                cwd: request.working_directory.clone(),
                platform: "unknown".to_string(),
                shell: "unknown".to_string(),
                os_version: "unknown".to_string(),
                node_version: "unknown".to_string(),
                is_git_repository: None,
                git_branch: None,
                git_main_branch: None,
                git_user: None,
                git_status: None,
                git_status_lines: None,
                recent_commits: None,
            });
        let shell_environment = get_session_shell_environment(runtime);
        let bash_shell_selection = shell_environment
            .as_ref()
            .map(|environment| environment.selection.clone());
        let mut child_env_info = base_child_env_info;
        if let Some(shell_environment) = &shell_environment {
            child_env_info.shell = shell_environment.prompt_shell.clone();
        }
        let trimmed_system_prompt = request
            .system_prompt
            .as_deref()
            .map(str::trim)
            .map(str::to_string);
        let base_agent_prompt = if built_in_explore && trimmed_system_prompt.as_deref() == Some("")
        {
            Some(build_explore_agent_prompt(ExploreAgentPromptOptions {
                embedded_search_enabled: Some(embedded_search_enabled),
            }))
        } else {
            trimmed_system_prompt
        };
        let parent_logger = runtime.lock().logger.clone();
        let persistent_memory = load_persistent_agent_memory(LoadPersistentAgentMemoryInput {
            file_system_port: deps.file_system_port.clone(),
            logger: parent_logger.as_deref(),
            memory: config.memory.as_ref(),
            profile: &request.profile,
            trace_context: Some(&request.trace_context),
            workspace_root: &request.workspace_root,
            cancel,
        });
        // An empty agent prompt is no section: only the non-empty parts are joined, the
        // builder adds the block's left edge.
        let agent_prompt = [
            base_agent_prompt,
            persistent_memory
                .as_ref()
                .map(|memory| memory.prompt.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
        let mut child_runtime_env_info = child_env_info;
        child_runtime_env_info.cwd = request.working_directory.clone();
        let mcp_servers = config
            .mcp
            .as_ref()
            .and_then(|mcp| mcp.servers.clone())
            .unwrap_or_default();
        let trusted: BTreeSet<String> = config
            .mcp
            .as_ref()
            .and_then(|mcp| mcp.trusted_official_cua_server_names.clone())
            .unwrap_or_default()
            .into_iter()
            .collect();
        let official_cua_server_names = compute_official_cua_server_names(&mcp_servers, &trusted);
        let preflight_cua_policy = create_official_cua_policy(
            &official_cua_server_names,
            &[],
            config.plugin_reference_catalog.as_ref(),
        );
        validate_subagent_computer_use_configuration(
            request,
            &preflight_cua_policy,
            skill_port.as_ref(),
            cancel,
        )?;
        let child_mcp_access =
            resolve_subagent_mcp_access(runtime, request, &official_cua_server_names, cancel)?;
        let visible_mcp_tool_names: Vec<String> = child_mcp_access
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.tools.iter().map(to_mcp_tool_name).collect())
            .unwrap_or_default();
        let child_tool_allowlist =
            resolve_subagent_tool_allowlist(runtime, request, &visible_mcp_tool_names)?;
        validate_subagent_mcp_requirements(request, &child_tool_allowlist, &child_mcp_access)?;
        let parent_mode = if get_plan_enabled(runtime) {
            Some(CollaborationMode::Plan)
        } else {
            config.mode
        };
        let child_mode = resolve_subagent_permission_mode(
            parent_mode,
            request.permission_mode,
            request.profile.permission_mode_restrict_only == Some(true),
        );
        // The old plan value holds no base permission; after the split the child inherits the
        // parent's base mode. New and resumed child sessions share this state.
        let child_execution_state = resolve_execution_state(
            &ExecutionStateInput {
                mode: if child_mode == Some(CollaborationMode::Plan) {
                    config.mode
                } else {
                    child_mode
                }
                .map(|mode| mode.as_str().to_string()),
                plan_enabled: Some(child_mode == Some(CollaborationMode::Plan)),
            },
            None,
        );
        let child_cua_tools = child_mcp_access
            .parent_snapshot
            .as_ref()
            .or(child_mcp_access.snapshot.as_ref())
            .map(|snapshot| snapshot.tools.clone())
            .unwrap_or_default();
        let child_cua_policy = create_official_cua_policy(
            &official_cua_server_names,
            &child_cua_tools,
            config.plugin_reference_catalog.as_ref(),
        );
        validate_subagent_computer_use_configuration(
            request,
            &child_cua_policy,
            skill_port.as_ref(),
            cancel,
        )?;
        let child_skill_port = resolve_subagent_skill_port(
            skill_port.clone(),
            request.profile.skills.as_deref(),
            child_cua_policy,
        );
        let base_child_model_factory: RuntimeModelFactory =
            match (&model_override, &inherited_model) {
                (Some(model_override), _) => create_subagent_override_model_factory(
                    model_override.clone(),
                    model_factory.clone(),
                ),
                (None, Some(inherited_model)) => create_inherited_subagent_model_factory(
                    child_selection.clone(),
                    inherited_model.clone(),
                    model_factory.clone(),
                ),
                (None, None) => model_factory.clone(),
            };
        let child_model = base_child_model_factory(RuntimeModelFactoryInput {
            selection: child_selection.clone(),
            request_dependencies: None,
        })?;
        let child_model_factory: RuntimeModelFactory = {
            let child_selection = child_selection.clone();
            let child_model = child_model.clone();
            let base = base_child_model_factory.clone();
            Arc::new(move |target: RuntimeModelFactoryInput| {
                if target.selection.provider_id == child_selection.provider_id
                    && target.selection.model_id == child_selection.model_id
                    && reasoning_level(&target.selection) == reasoning_level(&child_selection)
                {
                    Ok(child_model.clone())
                } else {
                    base(target)
                }
            })
        };
        let parent_tool_call_id =
            trace_string_attribute(&request.trace_context, "parentToolCallId");
        // The client-facing ports (permission broker, provider runtime headers): the same
        // derivation as the workflow actors and children, routed to this runtime's session.
        let (permission_broker, provider_runtime_headers_port, browser_control_port) = {
            let internal = runtime.lock();
            (
                internal.permission_broker.clone(),
                internal.provider_runtime_headers_port.clone(),
                internal.browser_control_port.clone(),
            )
        };
        let child_client_ports = derive_child_client_ports(
            &ClientFacingPorts {
                permission_broker: Some(permission_broker),
                provider_runtime_headers_port,
            },
            &crate::subagent::interaction_origin::SubagentInteractionOriginContext {
                agent_id: request.agent_id.clone(),
                agent_type: request.agent_type.clone(),
                child_session_id: request.session_id.clone(),
                description: request.description.clone(),
                parent_session_id: parent_session_id.clone(),
                parent_tool_call_id: parent_tool_call_id.clone(),
                parent_turn_id: request.trace_context.turn_id.clone(),
            },
        );
        // Browser Use: the child shares the conversation's tabs (tabOwner "parent"); a port
        // without forChildSession (headless) falls back to the child's own scope.
        let child_browser_control_port = browser_control_port
            .as_ref()
            .and_then(|port| {
                port.for_child_session(
                    &zc_contracts::interfaces::browser_control_port::BrowserChildSessionInput {
                        child_session_id: request.session_id.to_string(),
                        parent_session_id: parent_session_id.to_string(),
                        tab_owner: Some(
                            zc_contracts::interfaces::browser_control_port::BrowserChildSessionTabOwner::Parent,
                        ),
                    },
                )
            })
            .or(browser_control_port);
        let mirrored_tool_name_by_child_tool_call_id: Arc<Mutex<Vec<(String, String)>>> =
            Arc::new(Mutex::new(Vec::new()));
        let session_ready_notified = std::sync::atomic::AtomicBool::new(false);
        let notify_session_ready = || -> Result<(), RuntimeError> {
            if session_ready_notified.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(());
            }
            if let Some(on_session_ready) = &request.on_session_ready {
                on_session_ready()?;
            }
            session_ready_notified.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        };
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = &logger {
            logger.debug(
                "Starting subagent child runtime",
                Some(
                    &serde_json::from_value(json!({
                        "parentSessionId": parent_session_id,
                        "childSessionId": request.session_id,
                        "agentType": request.agent_type,
                    }))
                    .unwrap_or_default(),
                ),
            );
        }
        {
            // Telemetry is not ported (agentTelemetry, its causation and causation mode).
            let (
                dynamic_workflow_tools_activated,
                model_request_admission,
                permission_service,
                event_store,
                session_store,
                app_version,
            ) = {
                let internal = runtime.lock();
                (
                    internal.dynamic_workflow_tools_activated,
                    internal.model_request_admission.clone(),
                    internal.permission_service.clone(),
                    internal.event_store.clone(),
                    internal.session_store.clone(),
                    internal.app_version.clone(),
                )
            };
            let event_sink_weak = runtime.weak();
            let event_sink_request = request.clone();
            let event_sink_parent_session_id = parent_session_id.clone();
            let event_sink_parent_tool_call_id = parent_tool_call_id.clone();
            let event_sink_mirrored = mirrored_tool_name_by_child_tool_call_id.clone();
            let child_runtime = AgentRuntime::new(
                request.session_id.clone(),
                AgentRuntimeConfig {
                    // The execution state's mode and the configuration's are one wire string.
                    mode: serde_json::to_value(child_execution_state.mode)
                        .ok()
                        .and_then(|mode| serde_json::from_value(mode).ok()),
                    plan_enabled: Some(child_execution_state.plan_enabled),
                    // The model selection shapes more than the final request.model (MCS, the
                    // built-in search, the token and media budgets follow the default model), so a
                    // synchronous child points its whole execution configuration at the parent
                    // turn's snapshot.
                    model_selection: Some(clone_model_selection(&child_selection)),
                    model_context_budget_strategy: config.model_context_budget_strategy,
                    working_directory: Some(request.working_directory.clone()),
                    // Bash cd only changes the execution cwd; without the bound identity the child
                    // lands in another workspace and cannot be opened after a restart.
                    workspace_path: Some(
                        config
                            .workspace_path
                            .clone()
                            .unwrap_or_else(|| request.workspace_root.clone()),
                    ),
                    workspace_identity: config.workspace_identity.clone().or_else(|| {
                        config
                            .memory
                            .as_ref()
                            .and_then(|memory| memory.workspace_identity.as_deref())
                            .map(|identity| identity.trim().to_string())
                    }),
                    // The execution model is projected into the context only from the child's
                    // Active Model; envInfo keeps no second model fact.
                    env_info: Some(child_runtime_env_info),
                    // The child inherits the parent's streaming setting, so that it takes the main
                    // path's streamText semantics.
                    model_streaming: config.model_streaming,
                    bash_timeout_policy: config.bash_timeout_policy,
                    mid_conversation_system: config.mid_conversation_system.clone(),
                    tool_search: config.tool_search.clone(),
                    bash_shell_selection,
                    // The child reuses only the parent's resolved instructions snapshot; the
                    // Project Context is not inherited.
                    current_date: context_source_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.current_date.clone())
                        .or_else(|| config.current_date.clone()),
                    subagent_context: Some(crate::runtime::types::SubagentContextConfig {
                        agent_prompt,
                        user_instructions: agents_md_instructions,
                    }),
                    agent_name: Some(format!("zcode-{}", request.agent_type)),
                    max_turns: Some(
                        request
                            .max_turns
                            .map(|max_turns| max_turns as u64)
                            .or_else(|| {
                                config
                                    .subagents
                                    .as_ref()
                                    .and_then(|subagents| subagents.max_turns)
                            })
                            .unwrap_or(4),
                    ),
                    parent_session_id: Some(parent_session_id.clone()),
                    task_type: Some(SessionTaskType::SubagentChild),
                    // The dynamic workflow gate is inherited structurally: a closed parent with an
                    // open child would make the Agent tool a back door around the gate.
                    dynamic_workflow_enabled: config.dynamic_workflow_enabled,
                    // The child inherits the parent's tool surface of this moment.
                    dynamic_workflow_tools_on_demand: Some(
                        config.dynamic_workflow_tools_on_demand == Some(true)
                            && !dynamic_workflow_tools_activated,
                    ),
                    // The default subagent is general-purpose: the toolset cannot follow
                    // DEFAULT_SUBAGENT_TYPE, or the default agent would get the read-only surface.
                    toolset: Some(if built_in_explore {
                        crate::runtime::types::RuntimeToolset::Explore
                    } else {
                        crate::runtime::types::RuntimeToolset::Main
                    }),
                    tool_allowlist: Some(child_tool_allowlist),
                    tool_disallowlist: config.tool_disallowlist.clone(),
                    embedded_search_backend: config.embedded_search_backend,
                    native_search_enhancements_enabled: config.native_search_enhancements_enabled,
                    // R-T18-7: a child runtime runs with the parent's stated switch (`None`,
                    // the original's constant, when the host stated none).
                    embedded_search_branch_enabled: config.embedded_search_branch_enabled,
                    // R-T18-17: the original's child shares the parent's execution port, so a
                    // child runs Bash in the background as its parent does
                    // (lanes/t18/child_background_probe.ts).
                    bash_background_lifecycle: config.bash_background_lifecycle.clone(),
                    subagents: Some(AgentRuntimeSubagentsConfig {
                        background_bash_max_ms: config
                            .subagents
                            .as_ref()
                            .and_then(|subagents| subagents.background_bash_max_ms),
                        enabled: Some(false),
                        ..AgentRuntimeSubagentsConfig::default()
                    }),
                    mcp: child_mcp_access.config.clone(),
                    ..AgentRuntimeConfig::default()
                },
                AgentRuntimeDeps {
                    // Telemetry is not ported (agentTelemetry, agentTelemetryCausation,
                    // agentTelemetryCausationMode).
                    agent_telemetry: None,
                    agent_telemetry_causation: None,
                    agent_telemetry_causation_mode: None,
                    event_store,
                    session_store: deps.session_store.clone(),
                    // The child inherits the parent's admission port (observer stays observer).
                    model_request_admission,
                    model_factory: child_model_factory,
                    resolve_effective_model_selection: deps
                        .resolve_effective_model_selection
                        .clone(),
                    // Blocking interactions route back to the parent session (the desktop UI
                    // knows only the parent task's session).
                    permission_broker: child_client_ports.permission_broker,
                    provider_runtime_headers_port: child_client_ports.provider_runtime_headers_port,
                    browser_control_port: child_browser_control_port.clone(),
                    coordinator_response_port: Some(create_coordinator_response_port(
                        CreateCoordinatorResponsePortOptions {
                            agent_id: request.agent_id.clone(),
                            agent_type: request.agent_type.clone(),
                            child_session_id: request.session_id.clone(),
                            parent_tool_call_id: parent_tool_call_id.clone(),
                            create_response_id: None,
                            enqueue: {
                                let weak = runtime.weak();
                                Arc::new(move |input| {
                                    if let Some(runtime) = weak.upgrade() {
                                        // The port's input and the runtime's are one shape; the
                                        // child session id is typed on the runtime side.
                                        enqueue_subagent_message(
                                            &runtime,
                                            crate::runtime::types::EnqueueSubagentMessageInput {
                                                response_id: input.response_id,
                                                agent_id: input.agent_id,
                                                agent_type: input.agent_type,
                                                child_session_id: zc_contracts::interfaces::shared::SessionId::from(
                                                    input.child_session_id.as_str(),
                                                ),
                                                child_tool_call_id: input.child_tool_call_id,
                                                parent_tool_call_id: input.parent_tool_call_id,
                                                summary: input.summary,
                                                message: input.message,
                                                trace_context: input.trace_context,
                                            },
                                        );
                                    }
                                    Ok(())
                                })
                            },
                        },
                    )),
                    // Every child (Explore included) inherits the parent's permission service, so
                    // the parent's allowed and disallowed tools and session grants apply.
                    permission_service: Some(permission_service),
                    tool_scheduler: deps.tool_scheduler.clone(),
                    execution_port: deps.execution_port.clone(),
                    file_system_port: deps.file_system_port.clone(),
                    // The child exposes WebFetch, so it inherits the HTTP client port.
                    http_client_port: deps.http_client_port.clone(),
                    image_processor_port: deps.image_processor_port.clone(),
                    pdf_document_port: deps.pdf_document_port.clone(),
                    memory_root: persistent_memory
                        .as_ref()
                        .map(|memory| memory.root_dir.clone()),
                    mcp_port: child_mcp_access.port.clone(),
                    skill_port: child_skill_port,
                    artifact_store: deps.artifact_store.clone(),
                    app_version: Some(app_version),
                    event_sink: Some(Arc::new(ChildEventSink(
                        move |event: &SessionEvent| -> Result<(), RuntimeError> {
                            let Some(runtime) = event_sink_weak.upgrade() else {
                                return Ok(());
                            };
                            if let Some(report_activity) = &event_sink_request.report_activity {
                                report_activity();
                            }
                            // The child's events are stored under its session; the raw child event
                            // only notifies the parent's outside sinks (no second append).
                            notify_event_sinks(
                                &runtime,
                                event,
                                &TraceContext {
                                    session_id: Some(event_sink_request.session_id.clone()),
                                    ..event_sink_request.trace_context.clone()
                                },
                            )?;
                            let mirrored_event = {
                                let mut tool_names = lock(&event_sink_mirrored);
                                mirror_subagent_tool_event(
                                    event,
                                    &mut MirrorSubagentToolEventContext {
                                        agent_id: event_sink_request.agent_id.clone(),
                                        agent_type: event_sink_request.agent_type.clone(),
                                        background: (event_sink_request.background)(),
                                        child_session_id: event_sink_request.session_id.clone(),
                                        description: event_sink_request.description.clone(),
                                        parent_session_id: event_sink_parent_session_id.clone(),
                                        parent_tool_call_id: event_sink_parent_tool_call_id.clone(),
                                        parent_turn_id: event_sink_request
                                            .trace_context
                                            .turn_id
                                            .clone(),
                                        tool_name_by_child_tool_call_id: &mut tool_names,
                                    },
                                )
                            };
                            let Some(mirrored_event) = mirrored_event else {
                                return Ok(());
                            };
                            // The parent mirror keeps its meaning: the parent sees the subagent's
                            // summary and tool activity, never the raw child text.
                            notify_event_sinks(
                                &runtime,
                                &mirrored_event,
                                &TraceContext {
                                    session_id: Some(event_sink_parent_session_id.clone()),
                                    ..event_sink_request.trace_context.clone()
                                },
                            )
                        },
                    ))),
                    logger: logger.clone(),
                    trace_context: Some(request.trace_context.clone()),
                    get_agent_definitions: None,
                    load_agent_definitions: None,
                    session_mailbox_port: None,
                    model_io_dir: None,
                    tool_registry: None,
                    tool_executor: None,
                    hook_runner: None,
                    workspace_hook_admission: None,
                    workspace_hook_snapshot: None,
                    subagent_port: None,
                    workflow_submit_port: None,
                    workflow_submit_schema: None,
                    workflow_escalate_port: None,
                    on_off_peak_lifecycle_event: None,
                    workflow_port: None,
                    dynamic_workflow_run_port: None,
                    dynamic_workflow_snippet_port: None,
                    model_catalog_port: None,
                    runtime_task_registry: None,
                    automation_port: None,
                    off_peak_port: None,
                    topic_resource_port: None,
                    context_source_port: None,
                    context_builder: None,
                    now: None,
                    is_remote_workspace: None,
                },
            )?;

            let resumes_existing_child = request.resume_from_store == Some(true);
            // The off-peak child binding's temporary selection is not ported: R-T5-21.
            let mut previous_selection: Option<ModelSelection> = None;
            if resumes_existing_child {
                let persisted_messages = match &session_store {
                    Some(session_store) => session_store.messages(&request.session_id)?,
                    None => Vec::new(),
                };
                // A terminal resume only restores existing history; a failure before the model is
                // initialized must not become the creation of an empty session.
                if persisted_messages.is_empty() {
                    return Err(RuntimeError::from(core_error(
                        CoreErrorType::SessionNotFound,
                        &format!("No transcript found for agent {}", request.agent_id),
                        None,
                    )));
                }
                let entries = match &session_store {
                    // `sessionEntries?.(..)`: an absent optional method gives no entries.
                    Some(session_store) => match session_store
                        .session_entries(&request.session_id, Some(SESSION_ENTRY_MODEL_SELECTION))
                    {
                        Err(zc_contracts::interfaces::session_port::PortError::Unsupported {
                            ..
                        }) => Vec::new(),
                        entries => entries?,
                    },
                    None => Vec::new(),
                };
                previous_selection = entries
                    .last()
                    .and_then(|entry| parse_model_selection_value(&entry.data));
                let resume_options = crate::runtime::types::ResumeSessionOptions {
                    abort_signal: None,
                    // The resume used to keep the mode the child was stored with; this run's
                    // mode, computed from the parent's current state, replaces it.
                    execution_state_override: Some(child_execution_state),
                    persisted_messages: Some(persisted_messages),
                    trace_context: Some(request.trace_context.clone()),
                    mode_override: None,
                };
                resume_from_store(&child_runtime, Some(resume_options))?;
                // The resume imports history only; this run's profile selection stays the
                // execution authority and updates the record a cold resume reads.
                persist_runtime_model_selection(&child_runtime, &child_selection)?;
            } else {
                // The parent used to publish SubagentSpawned before the child's first turn was
                // stored; persisting first closes that window for concurrent spawns.
                // `ensureSessionPersistedForExternalActivity(input, { traceContext })` is the
                // one-line delegation to `ensureSessionPersisted(input, traceContext)` that
                // methods/config.rs documents; the trace is given, so no root trace default.
                ensure_session_persisted(&child_runtime, &request.prompt, &request.trace_context)?;
            }
            notify_session_ready()?;
            if !resumes_existing_child
                || previous_selection
                    .as_ref()
                    .is_some_and(|previous| !same_model_selection(Some(previous), &child_selection))
            {
                // A resume on the same model inserts no second separator.
                record_pending_model_change(
                    &child_runtime,
                    crate::runtime::internal_turn_methods::PendingModelChangeInput {
                        from_model: previous_selection.clone(),
                        from_model_label: previous_selection.as_ref().map(|previous| {
                            format!("{}/{}", previous.provider_id, previous.model_id)
                        }),
                        to_model: child_selection.clone(),
                        to_model_label: format!(
                            "{}/{}",
                            child_selection.provider_id, child_selection.model_id
                        ),
                    },
                );
                emit_model_selected(
                    &child_runtime,
                    crate::runtime::internal_methods::EmitModelSelectedOptions {
                        model_selection: child_selection.clone(),
                        model: None,
                        effective_reasoning_level: child_model.options().reasoning_level.clone(),
                        previous_model_selection: Some(previous_selection.clone()),
                        origin: None,
                        supported_thought_levels: None,
                        trace_context: request.trace_context.clone(),
                    },
                )?;
            }
            if let Some(register_message_sink) = &request.register_message_sink {
                register_message_sink(
                    create_subagent_message_sink(
                        Arc::new(SteerableChildRuntime(child_runtime.clone())),
                        request.trace_context.clone(),
                    )
                    .0,
                );
            }
            let mut turn_options = crate::runtime::types::ExecuteTurnOptions {
                // The off-peak task id and model execution of a child binding: R-T5-21.
                off_peak_task_id: None,
                ..Default::default()
            };
            turn_options.abort_signal = Some(cancel.clone());
            // The child's first input comes from the parent Agent, not from a user: the source
            // is kept so that subagent turns are not counted as user turns.
            turn_options.input_source = Some(SyntheticUserMessageSource::Subagent);
            turn_options.input_presentation = Some(RuntimeInputPresentation::CoordinatorInput);
            turn_options.trace_context = Some(request.trace_context.clone());
            let outcome = execute_turn(&child_runtime, &request.prompt, None, Some(turn_options));
            let cancelled = cancel.is_cancelled();
            seal_background_task_notifications(
                &child_runtime,
                crate::runtime::types::SealBackgroundTaskNotificationsInput {
                    reason: if cancelled {
                        BackgroundTaskNotificationSealReason::SubagentCancelled
                    } else {
                        BackgroundTaskNotificationSealReason::SubagentTerminal
                    },
                    trace_context: Some(request.trace_context.clone()),
                },
            );
            let cleanup = (|| -> Result<(), RuntimeError> {
                if cancelled {
                    cancel_running_runtime_background_tasks(
                        &child_runtime,
                        crate::runtime::internal_turn_methods::CancelRunningRuntimeBackgroundTasksInput {
                            reason: crate::runtime::internal_turn_methods::CancelRunningBackgroundTasksReason::SubagentCancelled,
                            trace_context: Some(request.trace_context.clone()),
                        },
                    )?;
                }
                if let Some(port) = &child_browser_control_port
                    && let Err(error) = port.close_session(
                        &zc_contracts::interfaces::browser_control_port::BrowserControlListInput {
                            session_id: request.session_id.to_string(),
                            turn_id: None,
                            trace_context: Some(request.trace_context.clone()),
                        },
                        cancel,
                    )
                    // `closeSession?.(..)`: an absent optional method is no failure.
                    && !matches!(error, zc_contracts::interfaces::session_port::PortError::Unsupported { .. })
                    && let Some(logger) = &logger
                {
                    logger.warn(
                        "Subagent browser session cleanup failed",
                        Some(
                            &serde_json::from_value(json!({
                                "error": error.message(),
                                "event": "browser.session_cleanup.failed",
                            }))
                            .unwrap_or_default(),
                        ),
                    );
                }
                Ok(())
            })();
            let turn = outcome?;
            cleanup?;
            Ok(ExploreSubagentRuntimeResult {
                response: turn.response,
                trace_id: turn.trace_id,
                events: turn.events,
            })
        }
    }

    /// `resolveSubagentEmbeddedSearchEnabled()`.
    fn resolve_subagent_embedded_search_enabled() -> bool {
        let embedded_search_decision =
            resolve_embedded_search_branch_capability(ResolveEmbeddedSearchBranchCapabilityInput {
                bash_available: true,
                ..Default::default()
            });

        embedded_search_decision.use_embedded_search_branch
    }

    /// The reasoning level of a selection (`selection.options?.reasoningLevel`).
    fn reasoning_level(selection: &ModelSelection) -> Option<String> {
        selection
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.clone())
    }

    /// `createInheritedSubagentModelFactory(inheritedSelection, inheritedModel,
    /// fallbackFactory)`.
    pub fn create_inherited_subagent_model_factory(
        inherited_selection: ModelSelection,
        inherited_model: Arc<dyn Model>,
        fallback_factory: RuntimeModelFactory,
    ) -> RuntimeModelFactory {
        Arc::new(move |target: RuntimeModelFactoryInput| {
            if target.selection.provider_id == inherited_selection.provider_id
                && target.selection.model_id == inherited_selection.model_id
                && reasoning_level(&target.selection) == reasoning_level(&inherited_selection)
            {
                // The Selection keeps the sparse form of the explicit intent; comparing it with
                // the Active Model's full effective options would always fail.
                return Ok(inherited_model.clone());
            }
            fallback_factory(target)
        })
    }

    /// `modelSelectionFromActiveModel(model)`.
    pub fn model_selection_from_active_model(model: &dyn Model) -> ModelSelection {
        let reasoning_level = model.options().reasoning_level.clone();
        ModelSelection {
            provider_id: model.provider_id().to_string(),
            model_id: model.model_id().to_string(),
            options: reasoning_level.map(|reasoning_level| ModelSelectionOptions {
                reasoning_level: Some(reasoning_level),
            }),
        }
    }

    /// `createSubagentOverrideModelFactory(override, fallbackFactory)`.
    fn create_subagent_override_model_factory(
        model_override: SubagentModelOverride,
        fallback_factory: RuntimeModelFactory,
    ) -> RuntimeModelFactory {
        // The original spreads `target` first; both of its fields are replaced.
        Arc::new(move |_target: RuntimeModelFactoryInput| {
            let model = fallback_factory(RuntimeModelFactoryInput {
                selection: model_override.selection.clone(),
                request_dependencies: model_override.request_dependencies.clone(),
            })?;
            // The off-peak model binding's wrapper is not ported: R-T5-21.
            Ok(model)
        })
    }

    /// `resolveSubagentToolAllowlist(request, visibleMcpToolNames)`.
    fn resolve_subagent_tool_allowlist(
        runtime: &AgentRuntime,
        request: &ExploreSubagentRuntimeRequest,
        visible_mcp_tool_names: &[String],
    ) -> Result<Vec<String>, RuntimeError> {
        let (tool_disallowlist, tool_allowlist) = {
            let internal = runtime.lock();
            (
                internal
                    .config
                    .tool_disallowlist
                    .clone()
                    .unwrap_or_default(),
                internal.config.tool_allowlist.clone(),
            )
        };
        let mut disallowed = tool_disallowlist;
        disallowed.extend(request.disallowed_tools.clone().unwrap_or_default());
        let disallowed_rules = build_subagent_child_disallow_rules(Some(&disallowed));
        let inherits_available_tools = request.allowed_tools.is_empty()
            || request.allowed_tools.iter().any(|name| name == "*");
        if inherits_available_tools {
            let parent_allowed_mcp_tool_names = filter_mcp_tool_names_by_parent_allowlist(
                visible_mcp_tool_names,
                tool_allowlist.as_deref(),
            );
            let mut available_tool_names: Vec<String> = get_tools(runtime, None)?
                .into_iter()
                // The child's MCP uses the same descriptors as the parent's startup snapshot,
                // never another registry view.
                .filter(|tool| {
                    tool.permission
                        .as_ref()
                        .map(|permission| permission.permission.as_str())
                        != Some("mcp")
                })
                .map(|tool| tool.name.clone())
                .collect();
            available_tool_names.extend(parent_allowed_mcp_tool_names);
            let mut unique: Vec<String> = Vec::new();
            for name in available_tool_names {
                if !unique.contains(&name) {
                    unique.push(name);
                }
            }
            return Ok(append_coordinator_response_tool(
                unique
                    .into_iter()
                    .filter(|tool_name| !is_subagent_dispatch_tool_name(Some(tool_name)))
                    .filter(|tool_name| {
                        !filter_subagent_child_tool_names(
                            std::slice::from_ref(tool_name),
                            Some(&disallowed_rules),
                        )
                        .is_empty()
                    })
                    .collect(),
            ));
        }
        if !request.allowed_tools.is_empty() {
            return Ok(append_coordinator_response_tool(
                filter_subagent_child_tool_names(&request.allowed_tools, Some(&disallowed_rules)),
            ));
        }
        Ok(append_coordinator_response_tool(Vec::new()))
    }

    /// `filterMcpToolNamesByParentAllowlist(toolNames, parentAllowlist)`.
    fn filter_mcp_tool_names_by_parent_allowlist(
        tool_names: &[String],
        parent_allowlist: Option<&[String]>,
    ) -> Vec<String> {
        match parent_allowlist {
            None => tool_names.to_vec(),
            Some(allowed) => tool_names
                .iter()
                .filter(|tool_name| allowed.contains(tool_name))
                .cloned()
                .collect(),
        }
    }

    /// `isModelVisibleMcpToolName(toolName)`.
    fn is_model_visible_mcp_tool_name(tool_name: &str) -> bool {
        tool_name.starts_with("mcp__")
    }

    /// `appendCoordinatorResponseTool(toolNames)`: the screen's core.
    fn append_coordinator_response_tool(tool_names: Vec<String>) -> Vec<String> {
        super::append_coordinator_response_tool(tool_names)
    }

    /// `ResolvedSubagentMcpAccess`.
    #[derive(Clone, Default)]
    struct ResolvedSubagentMcpAccess {
        config: Option<crate::runtime::types::AgentRuntimeMcpConfig>,
        port: Option<Arc<dyn McpPort>>,
        parent_snapshot: Option<McpConnectionSnapshot>,
        snapshot: Option<McpConnectionSnapshot>,
    }

    /// `{ enabled }` as the child's MCP configuration.
    fn mcp_config_enabled(enabled: bool) -> crate::runtime::types::AgentRuntimeMcpConfig {
        crate::runtime::types::AgentRuntimeMcpConfig {
            enabled: Some(enabled),
            ..Default::default()
        }
    }

    /// `resolveSubagentMcpAccess(request, officialCuaServerNames)`.
    fn resolve_subagent_mcp_access(
        runtime: &AgentRuntime,
        request: &ExploreSubagentRuntimeRequest,
        official_cua_server_names: &BTreeSet<String>,
        cancel: &CancelToken,
    ) -> Result<ResolvedSubagentMcpAccess, RuntimeError> {
        if !should_borrow_parent_mcp(request) {
            return Ok(ResolvedSubagentMcpAccess::default());
        }

        let scoped_server_names = request
            .profile
            .mcp_servers
            .clone()
            .filter(|servers| !servers.is_empty());
        let (mcp_port, mcp_disabled, mcp_startup_promise) = {
            let internal = runtime.lock();
            (
                internal.mcp_port.clone(),
                internal.config.mcp.as_ref().and_then(|mcp| mcp.enabled) == Some(false),
                internal.mcp_startup_promise.clone(),
            )
        };
        let Some(mcp_port) = mcp_port.filter(|_| !mcp_disabled) else {
            if scoped_server_names.is_some() {
                return Err(RuntimeError::from(create_subagent_mcp_unavailable_error(
                    request,
                    &[],
                )));
            }
            return Ok(ResolvedSubagentMcpAccess {
                config: mcp_disabled.then(|| mcp_config_enabled(false)),
                ..ResolvedSubagentMcpAccess::default()
            });
        };

        // The child owns no connection lifetime; it reuses the startup snapshot the parent's
        // constructor created.
        let parent_startup_snapshot = match &mcp_startup_promise {
            Some(promise) => Some(promise.wait(cancel)?),
            None => None,
        };
        let Some(parent_startup_snapshot) = parent_startup_snapshot else {
            if scoped_server_names.is_some() {
                return Err(RuntimeError::from(create_subagent_mcp_unavailable_error(
                    request,
                    &[],
                )));
            }
            return Ok(ResolvedSubagentMcpAccess::default());
        };

        let unavailable_scoped_server_names: Vec<String> = scoped_server_names
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter(|server_name| {
                parent_startup_snapshot
                    .statuses
                    .get(server_name)
                    .map(|status| status.status)
                    != Some(zc_contracts::interfaces::mcp_port::McpServerStatusKind::Connected)
            })
            .collect();
        if !unavailable_scoped_server_names.is_empty() {
            return Err(RuntimeError::from(core_error(
                CoreErrorType::ConfigurationError,
                &format!(
                    "Required MCP server is not connected: {}",
                    unavailable_scoped_server_names.join(", ")
                ),
                Some(context_of(json!({
                    "agentType": request.agent_type,
                    "missingMcpServers": unavailable_scoped_server_names,
                }))),
            )));
        }

        let borrowed = create_borrowed_subagent_mcp_access(
            mcp_port,
            &parent_startup_snapshot,
            scoped_server_names.as_deref(),
            Some(official_cua_server_names),
        );
        Ok(ResolvedSubagentMcpAccess {
            config: Some(mcp_config_enabled(true)),
            parent_snapshot: Some(parent_startup_snapshot),
            port: Some(borrowed.port),
            snapshot: Some(borrowed.snapshot),
        })
    }

    /// A JSON object as a core error's context.
    fn context_of(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    /// `shouldBorrowParentMcp(request)`.
    fn should_borrow_parent_mcp(request: &ExploreSubagentRuntimeRequest) -> bool {
        if request
            .profile
            .mcp_servers
            .as_ref()
            .is_some_and(|servers| !servers.is_empty())
        {
            return true;
        }
        if request.allowed_tools.is_empty() || request.allowed_tools.iter().any(|name| name == "*")
        {
            return true;
        }
        request.allowed_tools.iter().any(|tool_name| {
            let normalized = tool_name.trim();
            is_concrete_mcp_tool_name(normalized) || is_mcp_server_selector(normalized)
        })
    }

    /// `validateSubagentMcpRequirements(request, effectiveAllowedTools, access)`.
    fn validate_subagent_mcp_requirements(
        request: &ExploreSubagentRuntimeRequest,
        effective_allowed_tools: &[String],
        access: &ResolvedSubagentMcpAccess,
    ) -> Result<(), RuntimeError> {
        let inherits_available_tools = request.allowed_tools.is_empty()
            || request.allowed_tools.iter().any(|name| name == "*");
        if inherits_available_tools {
            return Ok(());
        }

        let normalized_allowed_tools: Vec<String> = effective_allowed_tools
            .iter()
            .map(|tool_name| tool_name.trim().to_string())
            .collect();
        let required_tool_names: Vec<String> = normalized_allowed_tools
            .iter()
            .filter(|tool_name| is_concrete_mcp_tool_name(tool_name))
            .cloned()
            .collect();
        let selectors: Vec<String> = normalized_allowed_tools
            .iter()
            .filter(|tool_name| is_mcp_server_selector(tool_name))
            .cloned()
            .collect();
        let required_server_names = extract_required_mcp_server_names(&selectors);
        if required_tool_names.is_empty() && required_server_names.is_empty() {
            return Ok(());
        }
        let (Some(_), Some(snapshot)) = (&access.port, &access.snapshot) else {
            return Err(RuntimeError::from(create_subagent_mcp_unavailable_error(
                request,
                &required_tool_names,
            )));
        };

        let unavailable_server_names: Vec<String> = required_server_names
            .iter()
            .filter(|server_name| !matches_required_mcp_server(server_name, &snapshot.statuses))
            .cloned()
            .collect();
        if !unavailable_server_names.is_empty() {
            return Err(RuntimeError::from(core_error(
                CoreErrorType::ConfigurationError,
                &format!(
                    "Required MCP server is not connected: {}",
                    unavailable_server_names.join(", ")
                ),
                Some(context_of(json!({
                    "agentType": request.agent_type,
                    "missingMcpServers": unavailable_server_names,
                }))),
            )));
        }

        let visible_tool_names: Vec<String> = snapshot.tools.iter().map(to_mcp_tool_name).collect();
        let missing_tool_names: Vec<String> = required_tool_names
            .into_iter()
            .filter(|tool_name| !visible_tool_names.contains(tool_name))
            .collect();
        if missing_tool_names.is_empty() {
            return Ok(());
        }

        Err(RuntimeError::from(core_error(
            CoreErrorType::ConfigurationError,
            &format!(
                "Required MCP tool is not available in the parent startup snapshot: {}",
                missing_tool_names.join(", ")
            ),
            Some(context_of(json!({
                "agentType": request.agent_type,
                "missingMcpTools": missing_tool_names,
            }))),
        )))
    }

    /// `isConcreteMcpToolName(toolName)`.
    fn is_concrete_mcp_tool_name(tool_name: &str) -> bool {
        is_model_visible_mcp_tool_name(tool_name) && !is_mcp_server_selector(tool_name)
    }

    /// `isMcpServerSelector(toolName)`.
    fn is_mcp_server_selector(tool_name: &str) -> bool {
        tool_name == "mcp" || (tool_name.starts_with("mcp__") && tool_name.ends_with("__*"))
    }

    /// `createSubagentMcpUnavailableError(request, requiredToolNames = [])`.
    fn create_subagent_mcp_unavailable_error(
        request: &ExploreSubagentRuntimeRequest,
        required_tool_names: &[String],
    ) -> CoreError {
        core_error(
            CoreErrorType::ConfigurationError,
            "Subagent MCP is unavailable because the parent startup snapshot is unavailable",
            Some(context_of(json!({
                "agentType": request.agent_type,
                "requiredMcpTools": required_tool_names,
            }))),
        )
    }

    /// `resolveSubagentSkillPort(parentSkillPort, skillNames, cuaPolicy)`.
    fn resolve_subagent_skill_port(
        parent_skill_port: Option<Arc<dyn SkillPort>>,
        skill_names: Option<&[String]>,
        cua_policy: OfficialCuaPolicy,
    ) -> Option<Arc<dyn SkillPort>> {
        let parent_skill_port = parent_skill_port?;
        Some(Arc::new(FilteredSkillPort {
            parent: parent_skill_port,
            allowed_skills: skill_names
                .filter(|names| !names.is_empty())
                .map(<[String]>::to_vec),
            cua_policy,
        }))
    }

    /// `FilteredSkillPort` with its computer-use policy (the screen's port above has none).
    struct FilteredSkillPort {
        parent: Arc<dyn SkillPort>,
        /// A JavaScript `Set` in insertion order.
        allowed_skills: Option<Vec<String>>,
        cua_policy: OfficialCuaPolicy,
    }

    /// A core error as the port's error (`CoreError` by name).
    fn port_error(error: CoreError) -> PortError {
        PortError::named("CoreError", error.message)
    }

    impl FilteredSkillPort {
        /// `hasUniqueOfficialSkillMatch(request, options)`.
        fn has_unique_official_skill_match(
            &self,
            request: &SkillLoadRequest,
            options: &SkillOperationOptions,
            cancel: &CancelToken,
        ) -> Result<bool, PortError> {
            if request.name.contains(':') {
                return Ok(false);
            }
            let outcome = self.parent.discover_skills(
                &SkillDiscoverRequest {
                    working_directory: request.working_directory.clone(),
                    roots: request.roots.clone(),
                    trace: request.trace.clone(),
                },
                options,
                cancel,
            )?;
            Ok(is_unique_official_skill_request(
                &outcome.skills,
                &request.name,
                &self.cua_policy,
            ))
        }

        /// `isAllowedSkill(skill)`.
        fn is_allowed_skill(&self, skill: &SkillMetadata) -> bool {
            if self.cua_policy.is_official_skill(skill) {
                return false;
            }
            match &self.allowed_skills {
                None => true,
                Some(allowed) => {
                    allowed.contains(&skill.name)
                        || skill
                            .qualified_name
                            .as_ref()
                            .is_some_and(|qualified| allowed.contains(qualified))
                }
            }
        }

        /// `resolveAllowedSkillRequestName(request, options)`.
        fn resolve_allowed_skill_request_name(
            &self,
            request: &SkillLoadRequest,
            options: &SkillOperationOptions,
            cancel: &CancelToken,
        ) -> Result<Option<String>, PortError> {
            let outcome = self.discover_skills(
                &SkillDiscoverRequest {
                    working_directory: request.working_directory.clone(),
                    roots: request.roots.clone(),
                    trace: request.trace.clone(),
                },
                options,
                cancel,
            )?;
            let matches: Vec<&SkillMetadata> = outcome
                .skills
                .iter()
                .filter(|skill| matches_skill_request_name(skill, &request.name))
                .collect();
            if matches.is_empty() {
                return Ok(None);
            }
            if matches.len() > 1 {
                return Err(port_error(core_error(
                    CoreErrorType::ToolExecutionFailed,
                    "Skill name is ambiguous for subagent; use the fully qualified skill name",
                    Some(context_of(json!({
                        "allowedSkills": self.allowed_skills.clone().unwrap_or_default(),
                        "matchingSkills": matches
                            .iter()
                            .map(|skill| skill.qualified_name.clone().unwrap_or_else(|| skill.name.clone()))
                            .collect::<Vec<_>>(),
                        "skill": request.name,
                        "toolName": "Skill",
                    }))),
                )));
            }
            // The visible skill list shows a plugin skill by its qualified name and allows the
            // bare alias; the alias is bound back to the filtered metadata.
            Ok(matches.first().map(|skill| {
                skill
                    .qualified_name
                    .clone()
                    .unwrap_or_else(|| skill.name.clone())
            }))
        }
    }

    impl SkillPort for FilteredSkillPort {
        fn discover_skills(
            &self,
            request: &SkillDiscoverRequest,
            options: &SkillOperationOptions,
            cancel: &CancelToken,
        ) -> Result<SkillLoadOutcome, PortError> {
            let mut outcome = self.parent.discover_skills(request, options, cancel)?;
            outcome.skills.retain(|skill| self.is_allowed_skill(skill));
            outcome.total_discovered = outcome.skills.len() as i64;
            Ok(outcome)
        }

        fn load_skill(
            &self,
            request: &SkillLoadRequest,
            options: &SkillOperationOptions,
            cancel: &CancelToken,
        ) -> Result<SkillContent, PortError> {
            if self.cua_policy.is_official_skill_request(&request.name)
                || self.has_unique_official_skill_match(request, options, cancel)?
            {
                return Err(port_error(create_subagent_computer_use_unavailable_error(
                    &request.name,
                )));
            }
            let Some(resolved_name) =
                self.resolve_allowed_skill_request_name(request, options, cancel)?
            else {
                return Err(port_error(core_error(
                    CoreErrorType::ToolExecutionFailed,
                    "Skill is not allowed for subagent",
                    Some(context_of(json!({
                        "allowedSkills": self.allowed_skills.clone().unwrap_or_default(),
                        "skill": request.name,
                        "toolName": "Skill",
                    }))),
                )));
            };
            self.parent.load_skill(
                &SkillLoadRequest {
                    name: resolved_name,
                    ..request.clone()
                },
                options,
                cancel,
            )
        }
    }

    /// `validateSubagentComputerUseConfiguration(request, cuaPolicy, parentSkillPort)`.
    fn validate_subagent_computer_use_configuration(
        request: &ExploreSubagentRuntimeRequest,
        cua_policy: &OfficialCuaPolicy,
        parent_skill_port: Option<&Arc<dyn SkillPort>>,
        cancel: &CancelToken,
    ) -> Result<(), RuntimeError> {
        let explicit_server = request.profile.mcp_servers.as_ref().and_then(|servers| {
            servers
                .iter()
                .find(|server_name| cua_policy.server_names.contains(server_name.trim()))
                .cloned()
        });
        let explicit_tool = request
            .allowed_tools
            .iter()
            .find(|tool_name| {
                cua_policy.is_official_tool_request(tool_name)
                    || cua_policy.is_official_server_selector(tool_name)
            })
            .cloned();
        let mut explicit_skill = request.profile.skills.as_ref().and_then(|skills| {
            skills
                .iter()
                .find(|skill_name| cua_policy.is_official_skill_request(skill_name))
                .cloned()
        });
        if explicit_skill.is_none()
            && let Some(parent_skill_port) = parent_skill_port
            && let Some(skills) = request
                .profile
                .skills
                .as_ref()
                .filter(|skills| !skills.is_empty())
        {
            // Skill discovery remains lazy; a later Skill load will surface its own error.
            if let Ok(outcome) = parent_skill_port.discover_skills(
                &SkillDiscoverRequest {
                    working_directory: request.working_directory.clone(),
                    roots: None,
                    trace: Some(request.trace_context.clone()),
                },
                &SkillOperationOptions::default(),
                cancel,
            ) {
                explicit_skill = skills
                    .iter()
                    .find(|skill_name| {
                        is_unique_official_skill_request(&outcome.skills, skill_name, cua_policy)
                    })
                    .cloned();
            }
        }
        if explicit_server.is_none() && explicit_tool.is_none() && explicit_skill.is_none() {
            return Ok(());
        }

        let mut context = Map::new();
        context.insert("agentType".to_string(), json!(request.agent_type));
        context.insert(
            "code".to_string(),
            json!(SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE),
        );
        if let Some(server) = explicit_server {
            context.insert("mcpServer".to_string(), json!(server));
        }
        if let Some(tool) = explicit_tool {
            context.insert("mcpTool".to_string(), json!(tool));
        }
        if let Some(skill) = explicit_skill {
            context.insert("skill".to_string(), json!(skill));
        }
        Err(RuntimeError::from(core_error(
            CoreErrorType::ConfigurationError,
            SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE,
            Some(context),
        )))
    }

    /// `isUniqueOfficialSkillRequest(skills, requestName, cuaPolicy)`.
    pub fn is_unique_official_skill_request(
        skills: &[SkillMetadata],
        request_name: &str,
        cua_policy: &OfficialCuaPolicy,
    ) -> bool {
        if request_name.contains(':') {
            return false;
        }
        let matches: Vec<&SkillMetadata> = skills
            .iter()
            .filter(|skill| matches_skill_request_name(skill, request_name))
            .collect();
        matches!(matches.as_slice(), [only] if cua_policy.is_official_skill(only))
    }

    /// `createSubagentComputerUseUnavailableError(skillName)`.
    fn create_subagent_computer_use_unavailable_error(skill_name: &str) -> CoreError {
        core_error(
            CoreErrorType::ToolExecutionFailed,
            SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE,
            Some(context_of(json!({
                "code": SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE,
                "skill": skill_name,
                "toolName": "Skill",
            }))),
        )
    }

    /// `matchesSkillRequestName(skill, requestName)`.
    fn matches_skill_request_name(skill: &SkillMetadata, request_name: &str) -> bool {
        skill.name == request_name || skill.qualified_name.as_deref() == Some(request_name)
    }

    /// `traceStringAttribute(traceContext, key)`.
    fn trace_string_attribute(trace_context: &TraceContext, key: &str) -> Option<String> {
        trace_context
            .attributes
            .as_ref()
            .and_then(|attributes| attributes.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// Expected values: lanes/t3/profile_probe.ts (`C.<profile>.tools`, `P.shared.permissions`,
/// `C.planner.second.last`): the reviewer's list without its disallowed Grep and the plan tool,
/// an empty or missing list inheriting everything, a user profile's bypass deriving yolo, a
/// plan profile's child in plan mode.
#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_profile_changes_the_parents_mode_only_by_its_permission_mode() {
        use CollaborationMode::{Build, Edit, Guarded, Plan, Yolo};
        let bypass = Some(AgentPermissionMode::BypassPermissions);
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), None, false),
            Some(Build)
        );
        assert_eq!(resolve_subagent_permission_mode(None, None, false), None);
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), bypass, false),
            Some(Yolo)
        );
        assert_eq!(
            resolve_subagent_permission_mode(Some(Guarded), bypass, false),
            Some(Guarded)
        );
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), Some(AgentPermissionMode::Plan), false),
            Some(Plan)
        );
        assert_eq!(
            resolve_subagent_permission_mode(
                Some(Plan),
                Some(AgentPermissionMode::AcceptEdits),
                false
            ),
            Some(Edit)
        );
        // Restrict-only: never wider than the parent.
        assert_eq!(
            resolve_subagent_permission_mode(Some(Build), bypass, true),
            Some(Build)
        );
        assert_eq!(
            resolve_subagent_permission_mode(Some(Edit), Some(AgentPermissionMode::Plan), true),
            Some(Plan)
        );
        assert_eq!(
            resolve_subagent_execution_state(Some(Plan), Some(Edit)),
            (Edit, true)
        );
        assert_eq!(
            resolve_subagent_execution_state(Some(Plan), Some(Plan)),
            (Build, true)
        );
        assert_eq!(
            resolve_subagent_execution_state(Some(Yolo), Some(Build)),
            (Yolo, false)
        );
        assert_eq!(
            resolve_subagent_execution_state(None, Some(Edit)),
            (Build, false)
        );
    }

    #[test]
    fn the_allowlist_inherits_or_follows_the_profile() {
        let parent = names(&[
            "Agent",
            "Bash",
            "Edit",
            "Read",
            "Write",
            "ExitPlanMode",
            "Task",
        ]);
        // The reviewer of the probe: its list without Grep (disallowed) and ExitPlanMode.
        let allowed = names(&["Read", "Glob", "Bash", "ExitPlanMode", "Agent", "Write"]);
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &allowed, &names(&["Grep"])),
            names(&[
                "Read",
                "Glob",
                "Bash",
                "Agent",
                "Write",
                "RespondToCoordinator"
            ])
        );
        // An empty list and `*` inherit the parent's tools without the dispatch and plan tools.
        let inherited = names(&["Bash", "Edit", "Read", "Write", "RespondToCoordinator"]);
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &[], &[]),
            inherited
        );
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &names(&["*"]), &[]),
            inherited
        );
        assert_eq!(
            resolve_subagent_tool_allowlist(&parent, &[], &names(&["Edit"])),
            names(&["Bash", "Read", "Write", "RespondToCoordinator"])
        );
    }
}
