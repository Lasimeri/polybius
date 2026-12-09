//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/context.ts` (368 lines): the
//! runtime's context initialization (context sources, skills, project memory, the context
//! builder and the message history prefix), the skill catalog, the config-only snapshot, the
//! memory index, and two small model helpers.
//!
//! The whole file compiles (eleventh run). The builder the runtime holds is
//! `RuntimeContextBuilder` (runtime/types.rs), the enum over the two builder types the original
//! joins by inheritance. A tool call of `extractToolCallsFromResult` reads a missing
//! string as empty and a missing input as `null` (Rust has no `undefined`). Tests WAIT ON
//! `AgentRuntime::new` (every function takes a runtime).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`, one lock per
//! synchronous stretch, released before every port call and every call of another runtime
//! method. `{ signal: undefined }` is a never-firing cancel token. `join` is node:path's
//! (deps.rs). `extractToolCallsFromResult(result: any)` reads a JSON value. A failed
//! `ContextBuilder.build()` (the original throws) is `Err`.

use std::sync::Arc;

use zc_contracts::interfaces::context_source_port::{
    ContextSourceRequest, ContextSourceResolveOptions, ContextSourceSnapshot, EnvInfo,
};
use zc_contracts::interfaces::file_system_port::{
    FileSystemOperationOptions, FileSystemReadTextRequest,
};
use zc_contracts::model::index::ModelToolCall;
use zc_contracts::model::model::Model;
use zc_contracts::skills::index::{
    SkillDiagnostic, SkillDiagnosticCode, SkillDiagnosticSeverity, SkillDiscoverRequest,
    SkillLoadOutcome, SkillOperationOptions,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::{Map, Value, json};
use zc_rt::CancelToken;

use crate::context::builder::create_context_builder;
use crate::context::types::{ContextBuilderConfig, ContextModel};
use crate::memory::directory::ensure_memory_directory_exists;
use crate::memory::index_content::format_project_memory_index_content;
use crate::memory::project_memory_retrieval_branch::{
    ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH, ProjectMemoryRetrievalBranch,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{join, trace_log_context};
use crate::runtime::helpers::gen_ui_output::{
    ensure_gen_ui_output_directory, resolve_gen_ui_output_directory,
};
use crate::runtime::helpers::project_memory::resolve_enabled_project_memory_root;
use crate::runtime::internal_methods::ContextBuilderFromSnapshotOptions;
use crate::runtime::methods::config::on_runtime::get_tools;
use crate::runtime::methods::context_history_entries::build_context_history_entries;
use crate::runtime::methods::embedded_search_branch::resolve_runtime_embedded_search_enabled;
use crate::runtime::methods::mcp::start_mcp_startup;
use crate::runtime::methods::session_shell_environment::get_context_source_shell_display_name;
use crate::runtime::types::{ModelStreamingMode, RuntimeContextBuilder, RuntimeError};
use crate::subagent::context_builder::{
    SubagentContextBuilderConfig, create_subagent_context_builder,
};
use crate::tool::read_file_state::{
    create_read_file_state_key, normalize_read_file_state_mtime_ms,
};
use crate::tool::types::ReadFileStateEntry;

/// `ensureContextInitialized(traceContext, model?)`.
pub fn ensure_context_initialized(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
    model: Option<&Arc<dyn Model>>,
) -> Result<(), RuntimeError> {
    if runtime.lock().context_initialized {
        return Ok(());
    }

    let shell_display_name = get_context_source_shell_display_name(runtime);
    let (context_source_port, working_directory, request) = {
        let internal = runtime.lock();
        let working_directory = internal.working_directory.clone();
        let request = ContextSourceRequest {
            working_directory: working_directory.clone(),
            current_date: internal.config.current_date.clone(),
            effective_shell_display_name: shell_display_name,
            env_info: internal.config.env_info.clone(),
            // `workingDirectory ?? this.workingDirectory`: the field is a required string
            // in the contract (TS and Rust), so the fallback never applies.
            user_instructions: internal.config.user_instructions.clone(),
            project_context: internal.config.project_context.clone(),
            trace: Some(trace_context.clone()),
        };
        (
            internal.context_source_port.clone(),
            working_directory,
            request,
        )
    };
    let snapshot = match context_source_port {
        Some(port) => port.resolve_context_sources(
            &request,
            &ContextSourceResolveOptions::default(),
            &CancelToken::new(),
        )?,
        None => create_config_only_context_snapshot(runtime, &working_directory),
    };

    {
        let mut internal = runtime.lock();
        internal.working_directory = snapshot.working_directory.clone();
        // After a Bash cd the working directory changes, but workspaceRoot still marks the
        // session's initial workspace boundary.
        internal.workspace_root = snapshot.working_directory.clone();
        internal.context_source_snapshot = Some(snapshot.clone());
    }
    start_mcp_startup(runtime, trace_context);
    let skill_load_outcome = discover_skills_for_context(runtime, trace_context)?;
    runtime.lock().skill_load_outcome = skill_load_outcome;
    let memory_root = load_project_memory_root(runtime, trace_context)?;
    runtime.lock().memory_root = memory_root.clone();
    let memory_index_content = load_project_memory_index_content(
        runtime,
        memory_root.as_deref(),
        ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH,
    );
    runtime.lock().memory_index_content = memory_index_content.clone();
    ensure_gen_ui_output_directory(runtime)?;
    let context_builder = create_context_builder_from_snapshot(
        runtime,
        &snapshot,
        memory_root.as_deref(),
        Some(ContextBuilderFromSnapshotOptions {
            memory_index_content,
            model: model.cloned(),
            persist_env_info: None,
        }),
    )?;
    // Root cause of a bug: a turn whose model creation failed admits and persists the user
    // input before the context can first be initialized. init replaces the whole in-memory
    // history, so those authoritative runtime entries are kept first and appended after the
    // newly built context prefix.
    let pre_context_entries = {
        let mut internal = runtime.lock();
        internal.context_builder = Some(context_builder.clone());
        internal
            .message_history
            .borrow_read_only_runtime_entries()
            .to_vec()
    };
    initialize_message_history_from_context(runtime, &context_builder, trace_context)?;
    let mut internal = runtime.lock();
    internal.message_history.add_entries(&pre_context_entries);
    internal.context_initialized = true;
    Ok(())
}

/// `getSkillCatalog(traceContext)`.
pub fn get_skill_catalog(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<SkillLoadOutcome, RuntimeError> {
    // The composer used to scan the disk on its own, so a running session saw new skills the
    // AgentRuntime had not loaded. The runtime's one context initialization gate runs first,
    // then a defensive copy is returned, so the UI shows the same snapshot of skills this
    // session can really use; a new runtime discovers anew.
    ensure_context_initialized(runtime, trace_context, None)?;
    let outcome = runtime.lock().skill_load_outcome.clone();
    Ok(outcome.unwrap_or(SkillLoadOutcome {
        skills: Vec::new(),
        diagnostics: Vec::new(),
        total_discovered: 0,
    }))
}

/// `createContextBuilderFromSnapshot(snapshot, memoryRoot?, options = {})`. `Err` is what
/// `getTools` / `resolveGenUiOutputDirectory` throw (the trait method answers the builder
/// alone: a signature mismatch listed in lanes/t5/STATUS.md for methods/index.rs).
pub fn create_context_builder_from_snapshot(
    runtime: &AgentRuntime,
    snapshot: &ContextSourceSnapshot,
    memory_root: Option<&str>,
    options: Option<ContextBuilderFromSnapshotOptions>,
) -> Result<RuntimeContextBuilder, RuntimeError> {
    let options = options.unwrap_or_default();
    let env_info = snapshot.env_info.clone();
    let context_model = options.model.as_ref().map(|model| ContextModel {
        provider_id: model.provider_id().clone(),
        model_id: model.model_id().clone(),
    });
    // The synchronous preview / config-only fallback builds an unknown envInfo. Such a
    // temporary value must not be written back to the config, or the first real context
    // source would take it for an explicit envInfo and skip the Node env / git probes.
    let (subagent_context, skill_metadata_budget, skill_load_outcome) = {
        let mut internal = runtime.lock();
        if options.persist_env_info != Some(false) {
            // The executing model belongs to the model step and is not written back to the
            // reusable context source.
            internal.config.env_info = Some(env_info.clone());
        }
        (
            internal.config.subagent_context.clone(),
            internal.config.skill_metadata_budget,
            internal.skill_load_outcome.clone(),
        )
    };
    if let Some(subagent_context) = subagent_context {
        return Ok(
            create_subagent_context_builder(SubagentContextBuilderConfig {
                agent_prompt: subagent_context.agent_prompt,
                current_date: snapshot.current_date.clone(),
                env_info,
                model: context_model,
                skill_metadata_budget: skill_metadata_budget.map(|budget| budget as usize),
                skills: skill_load_outcome,
                user_instructions: subagent_context.user_instructions,
            })
            .into(),
        );
    }

    let gen_ui_output_directory = resolve_gen_ui_output_directory(runtime)?;
    let embedded_search_enabled = resolve_runtime_embedded_search_enabled(runtime);
    let guidance_tool_names = get_tools(runtime, options.model.as_ref())?
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<String>>();
    let (context_config, registry) = {
        let internal = runtime.lock();
        (
            ContextBuilderConfig {
                working_directory: snapshot.working_directory.clone(),
                additional_directories: internal
                    .config
                    .additional_directories
                    .clone()
                    .unwrap_or_default(),
                env_info,
                model: context_model,
                presentation_surface: internal.config.presentation_surface,
                gen_ui_output_directory,
                current_date: snapshot.current_date.clone(),
                user_instructions: snapshot.user_instructions.clone(),
                project_context: snapshot.project_context.clone(),
                memory_index_content: options.memory_index_content.clone(),
                memory_root: memory_root.map(str::to_string),
                skills: internal.skill_load_outcome.clone(),
                agent_profiles: internal
                    .config
                    .subagents
                    .as_ref()
                    .and_then(|subagents| subagents.profiles.clone()),
                embedded_search_enabled: Some(embedded_search_enabled),
                skill_metadata_budget: internal
                    .config
                    .skill_metadata_budget
                    .map(|budget| budget as usize),
                custom_system_prompt: internal.config.system_prompt.clone(),
                workflow_actor: internal.config.workflow_actor.clone().map(Into::into),
                language: internal.config.language.clone(),
                output_style: internal.config.output_style.clone(),
                compact: internal.config.compact.clone(),
                guidance_tool_names: Some(guidance_tool_names),
            },
            internal.registry.clone(),
        )
    };

    let mut builder = RuntimeContextBuilder::from(create_context_builder(context_config));
    builder.set_tool_registry(registry);
    Ok(builder)
}

/// `loadProjectMemoryRoot(traceContext)`.
pub fn load_project_memory_root(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Option<String>, RuntimeError> {
    let (memory_root, task_type, file_system_port, logger) = {
        let internal = runtime.lock();
        (
            resolve_enabled_project_memory_root(&internal.config, &internal.workspace_root),
            internal.config.task_type,
            internal.file_system_port.clone(),
            internal.logger.clone(),
        )
    };
    let Some(memory_root) = memory_root else {
        let mut context = Map::new();
        context.insert(
            "taskType".to_string(),
            serde_json::to_value(task_type).unwrap_or(Value::Null),
        );
        log_memory_skipped(
            runtime,
            trace_context,
            "disabled_or_excluded",
            Some(&context),
        );
        return Ok(None);
    };
    let Some(file_system_port) = file_system_port else {
        let mut context = Map::new();
        context.insert("memoryRoot".to_string(), json!(memory_root));
        log_memory_skipped(
            runtime,
            trace_context,
            "missing_file_system_port",
            Some(&context),
        );
        return Ok(None);
    };
    ensure_memory_directory_exists(
        file_system_port.as_ref(),
        &memory_root,
        Some(trace_context),
        logger.as_deref(),
    );
    Ok(Some(memory_root))
}

/// `loadProjectMemoryIndexContent(runtime, memoryRoot, retrievalBranch)`: the default
/// memory branch takes a missing or unreadable index for "no such context source".
pub fn load_project_memory_index_content(
    runtime: &AgentRuntime,
    memory_root: Option<&str>,
    retrieval_branch: ProjectMemoryRetrievalBranch,
) -> Option<String> {
    if retrieval_branch != ProjectMemoryRetrievalBranch::DefaultIndex {
        return None;
    }
    let (file_system_port, read_file_state, now) = {
        let internal = runtime.lock();
        (
            internal.file_system_port.clone(),
            internal.read_file_state.clone(),
            internal.now.clone(),
        )
    };
    let file_system_port = file_system_port?;
    let memory_root = memory_root?;
    let index_path = join(&[memory_root, "MEMORY.md"]);
    let read = file_system_port
        .read_text_file(
            &FileSystemReadTextRequest {
                path: index_path.clone(),
                encoding: None,
                max_bytes: None,
                trace: None,
            },
            &FileSystemOperationOptions::default(),
            &CancelToken::new(),
        )
        .ok()?;
    let formatted_content = format_project_memory_index_content(&read.content);
    if formatted_content.is_empty() {
        return None;
    }
    read_file_state
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set(
            create_read_file_state_key(&index_path, None, None, Default::default()),
            ReadFileStateEntry {
                path: index_path.clone(),
                content: read.content.clone(),
                offset: None,
                limit: None,
                is_partial_view: formatted_content != read.content,
                read_at: now(),
                source_tool: None,
                revision_id: read.revision.as_ref().map(|revision| revision.id.clone()),
                mtime_ms: normalize_read_file_state_mtime_ms(
                    read.revision
                        .as_ref()
                        .and_then(|revision| revision.mtime_ms),
                ),
                size_bytes: Some(read.size_bytes),
            },
        );
    Some(read.content)
}

/// `logMemorySkipped(traceContext, reason, context = {})`.
pub fn log_memory_skipped(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
    reason: &str,
    context: Option<&Map<String, Value>>,
) {
    let logger = runtime.lock().logger.clone();
    let Some(logger) = logger else {
        return;
    };
    let mut fields = Map::new();
    fields.insert("event".to_string(), json!("memory.read.skipped"));
    fields.insert("module".to_string(), json!("core.runtime"));
    fields.insert("reason".to_string(), json!(reason));
    fields.insert("status".to_string(), json!("completed"));
    if let Some(context) = context {
        for (key, value) in context {
            fields.insert(key.clone(), value.clone());
        }
    }
    logger.debug(
        "Memory read skipped",
        Some(&trace_log_context(trace_context, Value::Object(fields))),
    );
}

/// `discoverSkillsForContext(traceContext)`.
pub fn discover_skills_for_context(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Option<SkillLoadOutcome>, RuntimeError> {
    let (skill_port, working_directory, logger) = {
        let internal = runtime.lock();
        (
            internal.skill_port.clone(),
            internal.working_directory.clone(),
            internal.logger.clone(),
        )
    };
    let Some(skill_port) = skill_port else {
        return Ok(None);
    };

    match skill_port.discover_skills(
        &SkillDiscoverRequest {
            working_directory,
            roots: None,
            trace: Some(trace_context.clone()),
        },
        &SkillOperationOptions::default(),
        &CancelToken::new(),
    ) {
        Ok(outcome) => {
            if let Some(logger) = &logger {
                logger.debug(
                    "Skills discovered",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "diagnosticCount": outcome.diagnostics.len(),
                            "module": "core.runtime",
                            "skillCount": outcome.skills.len(),
                            "totalDiscovered": outcome.total_discovered,
                        }),
                    )),
                );
            }
            Ok(Some(outcome))
        }
        Err(error) => {
            let message = RuntimeError::from(error).message();
            if let Some(logger) = &logger {
                logger.warn(
                    "Skill discovery failed",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "error": message,
                            "module": "core.runtime",
                        }),
                    )),
                );
            }
            Ok(Some(SkillLoadOutcome {
                skills: Vec::new(),
                diagnostics: vec![SkillDiagnostic {
                    code: SkillDiagnosticCode::SkillScanFailed,
                    severity: SkillDiagnosticSeverity::Warning,
                    message,
                    path: None,
                    skill_name: None,
                }],
                total_discovered: 0,
            }))
        }
    }
}

/// `createConfigOnlyContextSnapshot(workingDirectory)`.
pub fn create_config_only_context_snapshot(
    runtime: &AgentRuntime,
    working_directory: &str,
) -> ContextSourceSnapshot {
    let internal = runtime.lock();
    ContextSourceSnapshot {
        working_directory: working_directory.to_string(),
        env_info: internal.config.env_info.clone().unwrap_or_else(|| EnvInfo {
            cwd: working_directory.to_string(),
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
        }),
        current_date: internal.config.current_date.clone(),
        user_instructions: None,
        project_context: internal.config.project_context.clone(),
        diagnostics: Vec::new(),
    }
}

/// `initializeMessageHistoryFromContext(contextBuilder, traceContext)`.
pub fn initialize_message_history_from_context(
    runtime: &AgentRuntime,
    context_builder: &RuntimeContextBuilder,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let context_result = context_builder
        .build()
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    let logger = {
        let mut internal = runtime.lock();
        internal.latest_context_build_result = Some(context_result.clone());
        internal.message_history.init(Some(
            crate::agent::message_history::MessageHistoryInit::Messages(
                build_context_history_entries(&context_result)
                    .into_iter()
                    .map(|entry| {
                        crate::agent::message_history::MessageHistoryInput::Entry(Box::new(entry))
                    })
                    .collect(),
            ),
        ));
        internal.logger.clone()
    };

    if let Some(logger) = logger {
        let sections: Vec<Value> = context_result
            .sections
            .iter()
            .map(|section| {
                json!({
                    "name": section.name,
                    "source": section.source,
                    "chars": section.chars,
                    "tokens": section.tokens,
                    "tokenMethod": "estimated",
                    "confidence": "medium",
                    "tokenizer": "zcode.estimateTokens.v1",
                    "preview": section.preview,
                    "content": section.content,
                })
            })
            .collect();
        logger.debug(
            "Context built",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "context.built",
                    "module": "core.runtime",
                    "sectionCount": context_result.sections.len(),
                    "status": "completed",
                    "tokenMethod": "estimated",
                    "tokenizer": "zcode.estimateTokens.v1",
                    "totalChars": context_result.total_chars,
                    "totalTokens": context_result.total_tokens,
                    "sections": sections,
                }),
            )),
        );
    }
    Ok(())
}

/// One tool call of a model result, in the shape `extractToolCallsFromResult` builds
/// (`{ id, name: name ?? toolName, input, providerExecuted }`). A missing string reads as
/// empty and a missing input as `null`: the Rust call has no `undefined`.
fn tool_call_from_value(tool_call: &Value) -> ModelToolCall {
    let text = |key: &str| {
        tool_call
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    ModelToolCall {
        id: text("id").unwrap_or_default(),
        name: text("name")
            .or_else(|| text("toolName"))
            .unwrap_or_default(),
        input: tool_call.get("input").cloned().unwrap_or(Value::Null),
        provider_executed: tool_call.get("providerExecuted").and_then(Value::as_bool),
    }
}

/// `extractToolCallsFromResult(result)`: the tool calls of each response (or finish
/// reason), then the flat `toolCalls` whose id was not seen.
pub fn extract_tool_calls_from_result(
    _runtime: &AgentRuntime,
    result: &Value,
) -> Vec<ModelToolCall> {
    let mut tool_calls: Vec<ModelToolCall> = Vec::new();

    // Try different result formats.
    let responses = result
        .get("responses")
        .filter(|responses| !responses.is_null())
        .or_else(|| result.get("finishReasons"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    for response in &responses {
        if let Some(response_tool_calls) = response.get("toolCalls").and_then(Value::as_array) {
            for tool_call in response_tool_calls {
                tool_calls.push(tool_call_from_value(tool_call));
            }
        }
    }

    // Also check for a flat tool_calls array.
    if let Some(flat_tool_calls) = result.get("toolCalls").and_then(Value::as_array) {
        for tool_call in flat_tool_calls {
            let id = tool_call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !tool_calls.iter().any(|existing| existing.id == id) {
                tool_calls.push(tool_call_from_value(tool_call));
            }
        }
    }

    tool_calls
}

/// `shouldStreamModelText()`.
pub fn should_stream_model_text(runtime: &AgentRuntime) -> bool {
    runtime.lock().config.model_streaming == Some(ModelStreamingMode::On)
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `context.*`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn model_text_streams_only_when_streaming_is_on() {
        for (streaming, expected) in [
            (None, false),
            (Some(ModelStreamingMode::On), true),
            (Some(ModelStreamingMode::Off), false),
        ] {
            let runtime = test_runtime(AgentRuntimeConfig {
                model_streaming: streaming,
                ..AgentRuntimeConfig::default()
            });
            assert_eq!(
                should_stream_model_text(&runtime),
                expected,
                "{streaming:?}"
            );
        }
    }

    // Probe rows `context.ensure.*` (eleventh run): no context source port, no skill port, no
    // file system port, so the config-only snapshot is used and memory and skills stay absent.
    #[test]
    fn ensure_context_initialized_builds_the_prefix_from_the_config_only_snapshot() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        {
            let internal = runtime.lock();
            assert!(!internal.context_initialized);
            assert!(internal.context_builder.is_none());
        }
        ensure_context_initialized(&runtime, &test_trace(), None).expect("initializes");
        let internal = runtime.lock();
        assert!(internal.context_initialized);
        assert!(internal.context_builder.is_some());
        assert_eq!(internal.working_directory, "/work/probe");
        assert_eq!(internal.workspace_root, "/work/probe");
        let snapshot = internal
            .context_source_snapshot
            .as_ref()
            .expect("the snapshot is kept");
        assert_eq!(snapshot.working_directory, "/work/probe");
        assert_eq!(snapshot.current_date, None);
        assert_eq!(internal.memory_root, None);
        assert_eq!(internal.memory_index_content, None);
        assert_eq!(internal.skill_load_outcome, None);
        assert_eq!(
            internal
                .message_history
                .borrow_read_only_runtime_entries()
                .len(),
            3
        );
        assert_eq!(
            internal
                .config
                .env_info
                .as_ref()
                .map(|env_info| env_info.cwd.as_str()),
            Some("/work/probe")
        );
    }

    // Probe rows `context.get_skill_catalog*`.
    #[test]
    fn skill_catalog_initializes_the_context_and_answers_an_empty_outcome() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let outcome = get_skill_catalog(&runtime, &test_trace()).expect("answers");
        assert_eq!(
            zc_json::stringify::to_string(&json!(outcome)),
            r#"{"skills":[],"diagnostics":[],"totalDiscovered":0}"#
        );
        assert!(runtime.lock().context_initialized);
    }

    // Probe rows `context.create_builder.*`.
    #[test]
    fn context_builder_from_snapshot_takes_the_main_or_the_subagent_branch() {
        let snapshot = create_config_only_context_snapshot(
            &test_runtime(AgentRuntimeConfig::default()),
            "/work/probe",
        );
        let section_names = |builder: &RuntimeContextBuilder| {
            let built = builder.build().expect("builds");
            (
                built
                    .sections
                    .iter()
                    .map(|section| section.name.clone())
                    .collect::<Vec<String>>(),
                built.system_messages.len(),
            )
        };

        let runtime = test_runtime(AgentRuntimeConfig::default());
        let builder = create_context_builder_from_snapshot(
            &runtime,
            &snapshot,
            None,
            Some(ContextBuilderFromSnapshotOptions {
                persist_env_info: Some(false),
                ..ContextBuilderFromSnapshotOptions::default()
            }),
        )
        .expect("creates");
        assert!(matches!(builder, RuntimeContextBuilder::Main(_)));
        assert_eq!(
            section_names(&builder),
            (
                [
                    "CLI Prefix",
                    "Agent Identity",
                    "Dynamic Behavior",
                    "Environment Info",
                    "Context Management",
                ]
                .map(String::from)
                .to_vec(),
                3
            )
        );
        assert!(runtime.lock().config.env_info.is_none());

        let subagent = test_runtime(AgentRuntimeConfig {
            subagent_context: Some(crate::runtime::types::SubagentContextConfig {
                agent_prompt: "You are a probe.".to_string(),
                user_instructions: None,
            }),
            ..AgentRuntimeConfig::default()
        });
        let builder = create_context_builder_from_snapshot(&subagent, &snapshot, None, None)
            .expect("creates");
        assert!(matches!(builder, RuntimeContextBuilder::Subagent(_)));
        assert_eq!(
            section_names(&builder).0,
            [
                "CLI Prefix",
                "Subagent Agent Prompt",
                "Subagent Notes",
                "Subagent Environment",
            ]
            .map(String::from)
            .to_vec()
        );
        assert_eq!(
            subagent
                .lock()
                .config
                .env_info
                .as_ref()
                .map(|env_info| env_info.cwd.as_str()),
            Some("/work/probe")
        );
    }
}
