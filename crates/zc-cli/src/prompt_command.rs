//! Port of `apps/zcode-cli/packages/cli/src/prompt-command.ts` (662 lines): the headless prompt
//! mode (`-p`, `--prompt`): one prompt through the agent runtime, printed as text, as one JSON
//! document or as a stream of JSON events.
//!
//! Differences from the TypeScript:
//! - The parameters after `ctx` are the struct [`RunPromptInput`].
//! - The `.env` file is loaded into this command's copy of the environment, which is then
//!   sanitized (in the original, run.ts wraps `loadDotenv` with that step).
//! - The runtime always offers the event subscription (runtime_event_subscriber.rs), so the
//!   per-turn `onEvent` fallback has no case. There is one writer of events, as in the original.
//! - `error.stack` of `--verbose` has no counterpart.
//!
//! The rows of the custom commands, of `/help` and of `/skill` are in
//! lanes/t23/headless_custom_probe.out. Read, not probed: a list or a load of the custom commands
//! that fails for another reason than a missing command (a file nobody may read counts as
//! missing).
//!
//! LEFT OUT, each an error that says so ([`NOT_PORTED`]): `/login` and `/logout` (banned by the owner). The provider endpoint routing port is banned by the
//! owner (it carries the vendor's account token): the application gets none.

use std::path::Path;
use std::sync::{Arc, Mutex, Once};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use zc_bootstrap::app::process_provider_registry_runtime::{
    ProcessProviderRegistryRuntime, ProcessProviderRegistryRuntimeOptions,
    ProcessProviderRegistryStandaloneOptions, start_process_provider_registry_runtime,
};
use zc_bootstrap::app::session_facade::SetTargetOptions;
use zc_bootstrap::app::types::{PromptInput, SubmitPromptOptions, UserPromptInput};
use zc_bootstrap::app::workflow_methods::{WorkflowOptions, WorkflowStartInput};
use zc_bootstrap::custom_commands::{
    ListZCodeCustomCommandsOptions, list_zcode_custom_commands, load_zcode_custom_command,
};
use zc_bootstrap::plugins::ZCodePluginsHost;
use zc_bootstrap::slash_command_surface::is_reserved_zcode_slash_command_name;
use zc_bootstrap::workspace_hook_trust_cli::{
    WorkspaceHookTrustCliState, WorkspaceHookTrustCliStatus, WorkspaceHookTrustCliTarget,
    inspect_workspace_hook_trust,
};
use zc_contracts::config::index::UiLocale;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::input_history_port::InputHistoryKind;
use zc_contracts::tools::target::SessionGoal;
use zc_contracts::tools::tool_search::ToolSearchMode;
use zc_core::agent::turn_state::TurnAttachment;
use zc_core::context::types::PresentationSurface;
use zc_core::output::format_json;
use zc_core::runtime::helpers::project_memory_extraction::{
    drain_memory_extractions, is_project_memory_enabled,
};
use zc_core::runtime::types::{
    AgentRuntimeConfig, AgentRuntimeConfigToolSearch, MemoryRuntimeConfig,
    MidConversationSystemConfig, MidConversationSystemMode, ModelStreamingMode, RuntimeError,
    TurnResult,
};
use zc_core::workflow::expert::types::ExpertWorkflowCommandResult;
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::dynamic_workflow_feature::DynamicWorkflowMode;
use zc_shared::runtime_env::EnvRecord;
use zc_shared_types::index::{GlobalOptions, GlobalOutputFormat};
use zc_tui::types::{TuiPromptInput, TuiSubmitPromptOptions, TuiSubmitPromptResult};

use crate::bootstrap_loader::{CreateZCodeAppInput, ZCodeApp, create_zcode_app, map_session_event};
use crate::cli_types::{CliContext, CliPermissionMode, CliResumeRequest, RunDependencies};
use crate::command_center::create::create_command_center;
use crate::command_center::slash_command_types::{KnownSlashCommand, SlashCommand};
use crate::command_center::slash_commands::{
    SlashCommandSurfaceOptions, build_manual_skill_prompt, format_slash_command_help,
    parse_slash_command,
};
use crate::command_center::types::{
    Call, CommandCenterApp, CommandCenterDeps, CommandCenterExpertWorkflowResult,
    CommandCenterLocaleResult, CommandCenterRunOptions, CommandCenterTarget,
};
use crate::command_center_custom::{
    CommandCenterCustomCommandContent, CommandCenterCustomCommandListOutcome,
    is_custom_command_not_found,
};
use crate::env::{apply_cli_runtime_env_sanitization, load_cli_dotenv};
use crate::headless_browser::create_cli_headless_browser_runtime;
use crate::headless_workflow::{
    HeadlessSessionObserverInput, RuntimeFacts, create_headless_permission_broker,
    create_headless_session_observer, wait_for_headless_workflow_settle,
};
use crate::resume::resolve_resume_session;
use crate::runtime_event_subscriber::{DetachEvents, subscribe_runtime_events};
use crate::shutdown::{
    CliShutdownOptions, DEFAULT_CLI_CLEANUP_TIMEOUT_MS, register_cli_shutdown_handlers,
    run_cli_cleanup_with_timeout,
};
use crate::skills_command::run_skills_command;
use crate::workflow_mode::{
    WORKFLOW_DISABLED_NOTICE, is_workflow_mode_enabled, resolve_workflow_mode_runtime_config,
};

const TARGET_SELECTION_UNAVAILABLE_ERROR: &str = "Headless goal commands cannot open an interactive replacement picker. Re-run with --target-replace or use /goal replace <objective>.";
const EMPTY_PROMPT_ERROR: &str = "--prompt requires non-empty text.";
const MEMORY_BENCH_DISABLED_ERROR: &str = "--memory-bench requires Project Memory to be enabled (features.memory=true and memory.use=true).";
/// The end of the message of a part that is not ported yet.
pub const NOT_PORTED: &str = "is not available in this build yet.";

/// The parameters of `runPrompt` after `ctx`.
pub struct RunPromptInput<'a> {
    /// `prompt`.
    pub prompt: &'a str,
    /// `attachmentPaths`.
    pub attachment_paths: &'a [String],
    /// `options`.
    pub options: &'a GlobalOptions,
    /// `deps`.
    pub deps: &'a RunDependencies,
    /// `version`.
    pub version: &'a str,
    /// `mode`.
    pub mode: Option<CliPermissionMode>,
    /// `resumeRequest`.
    pub resume_request: CliResumeRequest,
    /// `toolDisallowlist`.
    pub tool_disallowlist: Option<Vec<String>>,
    /// `forceMcs`.
    pub force_mcs: bool,
    /// `toolsearchMode`.
    pub toolsearch_mode: ToolSearchMode,
    /// `presentationSurface`.
    pub presentation_surface: PresentationSurface,
    /// `workflowMode`.
    pub workflow_mode: DynamicWorkflowMode,
}

/// Does this run print a JSON summary at the end? An explicit `--output-format` wins over the
/// older `--json` flag, so that `--output-format text` can turn the summary off again.
fn wants_json_summary(options: &GlobalOptions) -> bool {
    match options.output_format {
        None => options.json,
        Some(format) => format != GlobalOutputFormat::Text,
    }
}

/// Does this run write each session event as it happens?
fn wants_event_stream(options: &GlobalOptions) -> bool {
    options.output_format == Some(GlobalOutputFormat::StreamJson)
}

/// What the main path and the signal thread close, once.
#[derive(Default)]
struct OpenApp {
    app: Mutex<Option<Arc<ZCodeApp>>>,
    registry: Mutex<Option<Arc<ProcessProviderRegistryRuntime>>>,
    closed: Once,
}

fn slot<T>(slot: &Mutex<Option<T>>) -> std::sync::MutexGuard<'_, Option<T>> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl OpenApp {
    /// `closeApp()`: a second caller waits for the first.
    fn close(&self, cleanup_timeout_ms: i64) {
        self.closed.call_once(|| {
            if let Some(app) = slot(&self.app).clone() {
                run_cli_cleanup_with_timeout(move || app.close(), cleanup_timeout_ms);
            }
            if let Some(registry) = slot(&self.registry).take() {
                registry.dispose();
            }
        });
    }
}

/// `runPrompt(ctx, prompt, ...)`: the exit status.
pub fn run_prompt(ctx: &CliContext, input: &RunPromptInput<'_>) -> i32 {
    let fail = |message: &str| {
        (ctx.stderr)(&format!("{message}\n"));
        1
    };
    if input.prompt.trim_matches(is_js_whitespace).is_empty() {
        return fail(EMPTY_PROMPT_ERROR);
    }
    let mut runtime_prompt = input.prompt.to_string();
    if let Some(command) = parse_slash_command(input.prompt) {
        match &command.name {
            Some(KnownSlashCommand::Help) => {
                let listed = match CustomCommands::new(input.deps, &input.deps.env).list() {
                    Ok(listed) => listed,
                    Err(message) => return fail(&message),
                };
                let help = format_slash_command_help(
                    &command.args,
                    Some(&listed),
                    SlashCommandSurfaceOptions {
                        workflow_mode: Some(input.workflow_mode),
                    },
                );
                (ctx.stdout)(&format!("{help}\n"));
                return 0;
            }
            // Disabled workflows do not expand `/workflow`: the text would go to the model as an
            // ordinary prompt and "succeed", which a script could not notice.
            Some(KnownSlashCommand::Workflow)
                if !is_workflow_mode_enabled(Some(input.workflow_mode)) =>
            {
                return fail(&format!("Error: {WORKFLOW_DISABLED_NOTICE}"));
            }
            Some(KnownSlashCommand::Skill { skill_name, task }) if !skill_name.is_empty() => {
                runtime_prompt = build_manual_skill_prompt(skill_name, task);
            }
            Some(KnownSlashCommand::Skill { .. }) => {
                return run_skills_command(ctx, input.options, input.deps, &[]);
            }
            Some(KnownSlashCommand::Login | KnownSlashCommand::Logout) => {
                return fail(&format!("Error: /{} {NOT_PORTED}", command.raw_name));
            }
            None | Some(_) => {}
        }
    }

    let cleanup_timeout_ms = input
        .deps
        .shutdown_cleanup_timeout_ms
        .unwrap_or(DEFAULT_CLI_CLEANUP_TIMEOUT_MS)
        .max(1);
    let cancel = CancelToken::new();
    let open = Arc::new(OpenApp::default());
    let (abort_token, open_app) = (cancel.clone(), open.clone());
    let handlers = register_cli_shutdown_handlers(CliShutdownOptions {
        abort: Some(Box::new(move |signal| {
            abort_token.cancel(CancelReason::Other(format!("CLI received {signal}")));
        })),
        cleanup: Arc::new(move || open_app.close(cleanup_timeout_ms)),
        cleanup_timeout_ms: input.deps.shutdown_cleanup_timeout_ms,
        exit_process: input.deps.exit_process.clone(),
        process: input.deps.shutdown_process.as_ref().and_then(|take| take()),
    });
    let mut trace_id: Option<String> = None;
    let mut detach: Option<DetachEvents> = None;
    let outcome = submit(
        ctx,
        input,
        &runtime_prompt,
        &cancel,
        &open,
        &mut trace_id,
        &mut detach,
    );
    let status = match outcome {
        Ok(()) => 0,
        Err(message) => {
            let trace = trace_id
                .filter(|trace_id| !trace_id.is_empty())
                .map(|trace_id| format!(" (traceId: {trace_id})"))
                .unwrap_or_default();
            fail(&format!("Error: {message}{trace}"))
        }
    };
    // No early end leaves a sink behind that still writes to standard output.
    if let Some(detach) = detach {
        detach();
    }
    handlers.unregister();
    open.close(cleanup_timeout_ms);
    status
}

/// The `try` block of `runPrompt`.
fn submit(
    ctx: &CliContext,
    input: &RunPromptInput<'_>,
    runtime_prompt: &str,
    cancel: &CancelToken,
    open: &OpenApp,
    trace_id: &mut Option<String>,
    detach: &mut Option<DetachEvents>,
) -> Result<(), String> {
    let (options, deps) = (input.options, input.deps);
    let mut env = deps.env.clone();
    let working_directory = deps.working_directory();
    let dotenv = load_cli_dotenv(&working_directory, &mut env);
    apply_cli_runtime_env_sanitization(&mut env, &deps.process_argv, &deps.home);
    if dotenv.error.is_some() {
        return Err(format!(
            "Failed to load environment file: {}",
            dotenv.path.unwrap_or_default()
        ));
    }

    let custom_commands = CustomCommands::new(deps, &env);
    let session_id = resolve_resume_session(&input.resume_request, &working_directory, &env, deps)?;
    let streams_events = wants_event_stream(options);
    let map_event = streams_events.then(map_session_event);
    let observer = Arc::new(create_headless_session_observer(
        HeadlessSessionObserverInput {
            options: options.clone(),
            stderr: ctx.stderr.clone(),
            stdout: ctx.stdout.clone(),
            map_session_event: map_event,
        },
    ));
    let standalone = (!deps.skip_user_config).then(|| ProcessProviderRegistryStandaloneOptions {
        legacy_cli_user_config_file_path: deps.user_config_path.clone(),
        home: deps.home.clone(),
    });
    let registry = Arc::new(start_process_provider_registry_runtime(
        &|name| env.get(name).cloned(),
        &ProcessProviderRegistryRuntimeOptions { standalone },
        cancel,
    )?);
    *slot(&open.registry) = Some(registry.clone());
    create_cli_headless_browser_runtime(options)?;
    let workflow = resolve_workflow_mode_runtime_config(input.workflow_mode);
    let memory_bench = options.memory_bench == Some(true);
    let app = Arc::new(create_zcode_app(CreateZCodeAppInput {
        env: &env,
        home: &deps.home,
        permission_broker: create_headless_permission_broker(),
        plugins_host: custom_commands.host.clone(),
        provider_registry: &registry,
        resume: session_id.is_some(),
        runtime_config: AgentRuntimeConfig {
            mode: input.mode,
            tool_disallowlist: input.tool_disallowlist.clone(),
            tool_search: Some(AgentRuntimeConfigToolSearch {
                mode: Some(input.toolsearch_mode),
            }),
            mid_conversation_system: input.force_mcs.then_some(MidConversationSystemConfig {
                mode: Some(MidConversationSystemMode::Force),
            }),
            dynamic_workflow_enabled: Some(workflow.dynamic_workflow_enabled),
            dynamic_workflow_tools_on_demand: Some(workflow.dynamic_workflow_tools_on_demand),
            memory: Some(MemoryRuntimeConfig {
                extraction_enabled: Some(memory_bench),
                ..MemoryRuntimeConfig::default()
            }),
            model_streaming: Some(ModelStreamingMode::On),
            presentation_surface: Some(input.presentation_surface),
            working_directory: Some(working_directory),
            ..AgentRuntimeConfig::default()
        },
        session_id,
        version: input.version.to_string(),
    })?);
    let aborted = || match cancel.reason() {
        Some(reason) => Err(reason.to_string()),
        None => Ok(()),
    };
    // A signal may have come while the application was built; its cleanup did not know the
    // application yet, so the late one is closed here and nothing is submitted.
    if let Err(reason) = aborted() {
        let late = app.clone();
        run_cli_cleanup_with_timeout(move || late.close(), DEFAULT_CLI_CLEANUP_TIMEOUT_MS);
        return Err(reason);
    }
    *slot(&open.app) = Some(app.clone());
    *trace_id = Some(app.trace_id.clone());
    if memory_bench && !is_project_memory_enabled(&app.runtime) {
        return Err(MEMORY_BENCH_DISABLED_ERROR.to_string());
    }
    // A custom command that resolves is submitted as it is written, so that it gets the event
    // subscription and the wait for its workflows; the input facade expands it.
    if let Some(command) = parse_slash_command(input.prompt)
        && routes_to_prompt_command_center(&command, &custom_commands)?
    {
        return run_prompt_command_center_command(
            ctx,
            input,
            &app,
            custom_commands,
            cancel,
            trace_id,
        );
    }

    // The one writer of events: the subscription outlives the turn, so the turns a completion
    // notice starts are in it as well.
    let sink = observer.clone();
    *detach = Some(subscribe_runtime_events(
        &app.runtime,
        Arc::new(move |event| sink.observe(event)),
    ));
    let prompt = if input.attachment_paths.is_empty() {
        PromptInput::Text(runtime_prompt.to_string())
    } else {
        PromptInput::User(UserPromptInput {
            text: runtime_prompt.to_string(),
            attachments: Some(attachments(input.attachment_paths)?),
        })
    };
    let result = app
        .facade()
        .submit_prompt(
            &prompt,
            Some(SubmitPromptOptions {
                abort_signal: Some(cancel.clone()),
                ..SubmitPromptOptions::default()
            }),
        )
        .map_err(|error| error.to_string())?;
    observer.begin_wait_phase(Some(result.turn_id.to_string()));
    *trace_id = Some(result.trace_id.to_string());
    // A workflow run in flight may not be orphaned by the end of the process.
    if observer.has_workflow_activity() {
        wait_for_headless_workflow_settle(&RuntimeFacts(app.runtime.clone()), cancel, None);
    }
    // The normal wait of the bench comes before the close, which would cancel the extraction.
    if memory_bench {
        drain_memory_extractions(&app.runtime, Some(None));
        aborted()?;
    }
    // Nothing follows the result line: it ends the stream.
    if let Some(detach) = detach.take() {
        detach();
    }
    // `response` is the text of the LAST turn: after a workflow, its summary is the answer.
    let mut turn_responses = vec![result.response.clone()];
    turn_responses.extend(observer.wait_phase_turn_responses());
    turn_responses.retain(|text| !text.trim_matches(is_js_whitespace).is_empty());
    let hook_trust = resolve_headless_workspace_hook_trust_diagnostic(
        &result.events,
        deps,
        &deps.working_directory(),
    )?;

    if wants_json_summary(options) {
        let summary = summary(
            &app.session_id,
            trace_id.as_deref(),
            &result,
            &turn_responses,
            // The closing line of the event stream has no such field.
            hook_trust.as_ref().filter(|_| !streams_events),
        )?;
        if streams_events {
            let mut line = Map::new();
            line.insert("type".to_string(), json!("result"));
            line.extend(summary);
            let line = zc_json::stringify::to_string(&Value::Object(line));
            (ctx.stdout)(&format!("{line}\n"));
        } else {
            (ctx.stdout)(&format_json(&Value::Object(summary)));
        }
        return Ok(());
    }
    if let Some(status) = &hook_trust {
        (ctx.stderr)(&format_headless_workspace_hook_trust_diagnostic(status));
    }
    (ctx.stdout)(&format!("{}\n", turn_responses.join("\n\n")));
    Ok(())
}

/// `HEADLESS_WORKSPACE_HOOK_BLOCK_REASONS`.
const HEADLESS_WORKSPACE_HOOK_BLOCK_REASONS: [&str; 3] = [
    "workspace_hooks_pending_trust",
    "workspace_hooks_require_trust_capable_host",
    "workspace_hooks_feature_disabled",
];

/// `listCustomCommandsForPrompt` and `loadCustomCommandForPrompt`: the custom commands of the
/// working directory, in the types of the command center.
#[derive(Clone)]
struct CustomCommands {
    options: ListZCodeCustomCommandsOptions,
    host: ZCodePluginsHost,
}

impl CustomCommands {
    /// `env` is the environment as it stands when the commands are asked for: the original reads
    /// the object its `.env` file was loaded into.
    fn new(deps: &RunDependencies, env: &EnvRecord) -> CustomCommands {
        let mut host = deps.plugins_host();
        host.marketplaces.env = env.clone();
        CustomCommands {
            options: ListZCodeCustomCommandsOptions {
                env: Some(env.clone()),
                working_directory: Some(deps.working_directory()),
                ..ListZCodeCustomCommandsOptions::default()
            },
            host,
        }
    }

    fn list(&self) -> Result<CommandCenterCustomCommandListOutcome, String> {
        let outcome = list_zcode_custom_commands(&self.options, &self.host);
        as_command_center_type(&outcome.map_err(|error| error.message())?)
    }

    fn load(&self, name: &str) -> Result<CommandCenterCustomCommandContent, String> {
        let command = load_zcode_custom_command(name, &self.options, &self.host);
        as_command_center_type(&command.map_err(|error| error.message())?)
    }
}

/// The command center declares the types of the custom commands again, with the same members.
fn as_command_center_type<T: DeserializeOwned>(value: &impl Serialize) -> Result<T, String> {
    serde_json::to_value(value)
        .and_then(serde_json::from_value)
        .map_err(|error| error.to_string())
}

/// `routesToPromptCommandCenter(slashCommand, deps)`: does the command center answer this command,
/// or is it a prompt?
fn routes_to_prompt_command_center(
    command: &SlashCommand,
    custom_commands: &CustomCommands,
) -> Result<bool, String> {
    match &command.name {
        Some(name) => Ok(matches!(
            name,
            KnownSlashCommand::Expert | KnownSlashCommand::Goal
        )),
        None => Ok(!is_resolvable_custom_command(
            custom_commands,
            &command.raw_name,
        )?),
    }
}

/// `isResolvableCustomCommand(deps, name)`. The reserved names are asked first, as the input facade
/// does: it does not expand them, so such a name would reach the model as its literal text. Only a
/// command that is not there is no command; every other error ends the run.
fn is_resolvable_custom_command(
    custom_commands: &CustomCommands,
    name: &str,
) -> Result<bool, String> {
    if is_reserved_zcode_slash_command_name(name) {
        return Ok(false);
    }
    match custom_commands.load(name) {
        Ok(_) => Ok(true),
        Err(message) if is_custom_command_not_found(&message) => Ok(false),
        Err(message) => Err(message),
    }
}

/// `runPromptCommandCenterCommand(...)`: a command the command center answers itself. An answer
/// that offers a choice is an error here: nobody can choose.
fn run_prompt_command_center_command(
    ctx: &CliContext,
    input: &RunPromptInput<'_>,
    app: &Arc<ZCodeApp>,
    custom_commands: CustomCommands,
    cancel: &CancelToken,
    trace_id: &mut Option<String>,
) -> Result<(), String> {
    let center = Arc::new(command_center_app(app));
    let resumed = center.clone();
    let mut deps = CommandCenterDeps::new(
        Arc::new(move || Ok(center.clone())),
        Arc::new(move |_| Ok(resumed.clone())),
    );
    let (listed, loaded) = (Arc::new(custom_commands.clone()), Arc::new(custom_commands));
    deps.list_custom_commands = Some(Arc::new(move || listed.list()));
    deps.load_custom_command = Some(Arc::new(move |name| loaded.load(name)));
    let session = app.session().clone();
    deps.get_mode = Some(Arc::new(move || session.get_mode()));
    let facade = app.facade().clone();
    deps.record_input_history = Some(Arc::new(move |text| {
        if let TuiPromptInput::Text(text) = text {
            facade.record_input_history(
                &PromptInput::Text(text),
                Some(InputHistoryKind::SlashCommand),
            );
        }
        Ok(())
    }));
    let session = app.session().clone();
    deps.set_mode = Some(Arc::new(move |mode| {
        let result = session.set_mode(mode).map_err(|error| error.to_string())?;
        Ok(result.mode)
    }));
    deps.set_locale = resolved_set_locale(app);
    deps.workflow_mode = Some(input.workflow_mode);
    let result = create_command_center(deps)(
        &TuiPromptInput::Text(input.prompt.to_string()),
        &TuiSubmitPromptOptions {
            abort_signal: cancel.clone(),
            on_event: None,
            request_permission: None,
        },
    )?;
    if let Some(next) = result.trace_id {
        *trace_id = Some(next);
    }
    if result.selection.is_some() {
        // The caller writes `Error: `, the trace id and the line break around this.
        return Err(format!(
            "{}\n{TARGET_SELECTION_UNAVAILABLE_ERROR}",
            result.response
        ));
    }
    if input.options.memory_bench == Some(true) {
        drain_memory_extractions(&app.runtime, Some(None));
        if let Some(reason) = cancel.reason() {
            return Err(reason.to_string());
        }
    }
    if !wants_json_summary(input.options) {
        (ctx.stdout)(&format!("{}\n", result.response));
        return Ok(());
    }
    let mut summary = Map::new();
    summary.insert("sessionId".into(), json!(app.session_id));
    if let Some(trace_id) = trace_id.as_ref().filter(|trace_id| !trace_id.is_empty()) {
        summary.insert("traceId".into(), json!(trace_id));
    }
    summary.insert("response".into(), json!(result.response));
    (ctx.stdout)(&format_json(&Value::Object(summary)));
    Ok(())
}

/// `setLocale` of the command center: the session's.
fn resolved_set_locale(app: &Arc<ZCodeApp>) -> Option<Call<UiLocale, CommandCenterLocaleResult>> {
    let session = app.session().clone();
    Some(Arc::new(move |locale| {
        let result = session
            .set_locale(locale)
            .map_err(|error| error.to_string())?;
        Ok(CommandCenterLocaleResult {
            config_path: Some(result.config_path),
            locale: result.locale,
            previous_locale: Some(result.previous_locale),
            requested_locale: result.requested_locale,
        })
    }))
}

/// The application as the command center sees it (`app as unknown as CommandCenterApp`): the
/// members the headless commands reach.
fn command_center_app(app: &Arc<ZCodeApp>) -> CommandCenterApp {
    fn goal(target: SessionGoal) -> CommandCenterTarget {
        CommandCenterTarget {
            objective: target.objective,
            session_id: target.session_id,
            status: target.status,
            summary_title: target.summary_title.map_or(Maybe::Null, Maybe::Value),
            target_id: target.target_id,
            token_budget: target.token_budget.map_or(Maybe::Null, Maybe::Value),
            tokens_used: Some(target.tokens_used),
            time_used_seconds: Some(target.time_used_seconds),
            created: target.time.created,
            updated: target.time.updated,
        }
    }
    fn answer(result: TurnResult) -> TuiSubmitPromptResult {
        TuiSubmitPromptResult {
            response: result.response,
            trace_id: Some(result.trace_id.to_string()),
            turn_id: Some(result.turn_id.to_string()),
            usage: result.usage,
            ..TuiSubmitPromptResult::default()
        }
    }
    let submit = app.facade().clone();
    let mut center = CommandCenterApp::new(
        app.session_id.clone(),
        app.trace_id.clone(),
        Arc::new(move |prompt, options| {
            let TuiPromptInput::Text(text) = prompt else {
                return Err("The headless command center sends plain prompts only".to_string());
            };
            submit
                .submit_prompt(
                    &PromptInput::Text(text.clone()),
                    Some(SubmitPromptOptions {
                        abort_signal: Some(options.abort_signal.clone()),
                        ..SubmitPromptOptions::default()
                    }),
                )
                .map(answer)
                .map_err(|error| error.to_string())
        }),
        // `/resume` is an option of the command line here, never a command.
        Arc::new(|_| Err("/resume is not a headless command".to_string())),
    );
    let session = app.session();
    let get = session.clone();
    center.get_mode = Some(Arc::new(move || get.get_mode()));
    let get = session.clone();
    center.get_model = Some(Arc::new(move || Some(get.get_model())));
    let get = session.clone();
    center.get_locale = Some(Arc::new(move || Some(get.get_locale())));
    let get = session.clone();
    center.get_theme = Some(Arc::new(move || Some(get.get_theme())));
    let get = session.clone();
    center.get_thought_level = Some(Arc::new(move || get.get_thought_level()));
    let read = session.clone();
    center.read_target = Some(Arc::new(move || {
        let target = read.read_target().map_err(|error| error.to_string())?;
        Ok(target.map(goal))
    }));
    let set = session.clone();
    center.set_target = Some(Arc::new(move |input| {
        set.set_target(SetTargetOptions {
            objective: input.objective,
            status: input.status,
            token_budget: input.token_budget,
            ..SetTargetOptions::default()
        })
        .map(goal)
        .map_err(|error| error.to_string())
    }));
    let update = session.clone();
    center.update_target_status = Some(Arc::new(move |status| {
        let target = update
            .update_target_status(status)
            .map_err(|error| error.to_string())?;
        Ok(target.map(goal))
    }));
    let clear = session.clone();
    center.clear_target = Some(Arc::new(move || {
        clear.clear_target().map_err(|error| error.to_string())
    }));
    let facade = app.facade().clone();
    center.continue_active_target = Some(Arc::new(move |options| {
        let result = facade
            .continue_active_target(Some(SubmitPromptOptions {
                abort_signal: options.abort_signal,
                ..SubmitPromptOptions::default()
            }))
            .map_err(|error| error.to_string())?;
        Ok(result.map(answer))
    }));
    fn lookup(options: CommandCenterRunOptions) -> WorkflowOptions {
        WorkflowOptions {
            abort_signal: options.abort_signal,
            on_event: options.on_event,
            run_id: options.run_id,
            ..WorkflowOptions::default()
        }
    }
    fn expert(
        result: Result<ExpertWorkflowCommandResult, RuntimeError>,
    ) -> Result<CommandCenterExpertWorkflowResult, String> {
        let result = result.map_err(|error| error.to_string())?;
        Ok(CommandCenterExpertWorkflowResult {
            report_path: result.report_path,
            response: result.response,
            run_id: result.run_id,
            snapshot: result.snapshot,
            status: result.status.map(|status| status.as_str().to_string()),
            trace_id: result.trace_id,
        })
    }
    let workflows = app.workflows();
    let status = workflows.clone();
    center.expert_workflow_status = Some(Arc::new(move |options| {
        expert(status.expert_workflow_status(&lookup(options)))
    }));
    let resume = workflows.clone();
    center.resume_expert_workflow = Some(Arc::new(move |options| {
        expert(resume.resume_expert_workflow(&lookup(options)))
    }));
    let stop = workflows.clone();
    center.stop_expert_workflow = Some(Arc::new(move |options| {
        expert(stop.stop_expert_workflow(&lookup(options)))
    }));
    let run = workflows.clone();
    center.run_expert_workflow = Some(Arc::new(move |(task, options)| {
        let input = WorkflowStartInput {
            task,
            ..WorkflowStartInput::default()
        };
        expert(run.run_expert_workflow(&input, &lookup(options)))
    }));
    center
}

/// The first of [`HEADLESS_WORKSPACE_HOOK_BLOCK_REASONS`] a project hook of the turn was blocked
/// for.
fn headless_workspace_hook_block_reason(events: &[SessionEvent]) -> Option<&str> {
    events
        .iter()
        .filter(|event| {
            event.type_ == SessionEventType::HookRunBlocked
                && event.payload.pointer("/descriptor/sourceKind") == Some(&json!("project"))
        })
        .filter_map(|event| event.payload.get("errorCode")?.as_str())
        .find(|code| HEADLESS_WORKSPACE_HOOK_BLOCK_REASONS.contains(code))
}

/// `resolveHeadlessWorkspaceHookTrustDiagnostic(input)`: the trust of the workspace's hooks with
/// the reason a project hook of the turn was blocked for; `None` when none was. No run of the
/// original's `-p` was seen to block one (lanes/t23/headless_probe.out, cases `hooks-*`): its
/// configuration keeps the hooks of an untrusted project out before the runner sees them.
fn resolve_headless_workspace_hook_trust_diagnostic(
    events: &[SessionEvent],
    deps: &RunDependencies,
    working_directory: &str,
) -> Result<Option<WorkspaceHookTrustCliStatus>, String> {
    let Some(reason) = headless_workspace_hook_block_reason(events) else {
        return Ok(None);
    };
    let status = inspect_workspace_hook_trust(&WorkspaceHookTrustCliTarget {
        workspace_path: working_directory.to_string(),
        workspace_identity: None,
        user_config_path: deps.user_config_path.clone(),
        home: deps.home.clone(),
    })?;
    Ok(Some(WorkspaceHookTrustCliStatus {
        reason_code: reason.to_string(),
        ..status
    }))
}

/// The text of `writeHeadlessWorkspaceHookTrustDiagnostic(ctx, status)`.
fn format_headless_workspace_hook_trust_diagnostic(status: &WorkspaceHookTrustCliStatus) -> String {
    let mut lines = vec![
        format!("Workspace Hooks skipped: {}", status.reason_code),
        format!("workspace: {}", status.workspace_identity),
        format!(
            "bundle: {}",
            status.bundle_digest.as_deref().unwrap_or("none")
        ),
    ];
    lines.extend(
        status
            .items
            .iter()
            .filter(|item| {
                item.configured_enabled
                    && item.trust_state != WorkspaceHookTrustCliState::TrustedPersistent
            })
            .map(|item| format!("pending digest: {}", item.hook_declaration_digest)),
    );
    lines.push(format!(
        "Review with: zcode hooks trust review --workspace {}",
        zc_json::stringify::quote(&status.workspace_identity)
    ));
    format!("{}\n", lines.join("\n"))
}

/// The fields of the closing summary, in the original's order.
fn summary(
    session_id: &str,
    trace_id: Option<&str>,
    result: &TurnResult,
    turn_responses: &[String],
    hook_trust: Option<&WorkspaceHookTrustCliStatus>,
) -> Result<Map<String, Value>, String> {
    let mut summary = Map::new();
    let mut set = |key: &str, value: Value| {
        summary.insert(key.to_string(), value);
    };
    set("sessionId", json!(session_id));
    if let Some(trace_id) = trace_id {
        set("traceId", json!(trace_id));
    }
    if !result.turn_id.to_string().is_empty() {
        set("turnId", json!(result.turn_id));
    }
    set(
        "response",
        json!(turn_responses.last().unwrap_or(&result.response)),
    );
    // Only a run of more than one turn has the list.
    if turn_responses.len() > 1 {
        set("turnResponses", json!(turn_responses));
    }
    if let Some(usage) = &result.usage {
        set(
            "usage",
            serde_json::to_value(usage).map_err(|error| error.to_string())?,
        );
    }
    set("eventCount", json!(result.events.len()));
    if let Some(status) = hook_trust {
        set("workspaceHookTrust", json!(status));
    }
    let projection = &result.projection;
    set(
        "projection",
        json!({
            "status": projection.status,
            "turnCount": projection.turn_count,
            "totalTokenCount": projection.total_token_count,
            "contextUsed": projection.context_used,
            "contextWindow": projection.context_window,
        }),
    );
    Ok(summary)
}

fn attachments(paths: &[String]) -> Result<Vec<TurnAttachment>, String> {
    paths
        .iter()
        .map(|path| {
            serde_json::from_value(json!({
                "type": infer_attachment_type_from_path(path),
                "path": path,
            }))
            .map_err(|error| error.to_string())
        })
        .collect()
}

/// `inferAttachmentTypeFromPath(path)`.
fn infer_attachment_type_from_path(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase());
    match extension.as_deref() {
        Some("gif" | "jpeg" | "jpg" | "png" | "webp") => "image",
        Some("mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi") => "video",
        Some("pdf") => "pdf",
        _ => "file",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row of lanes/t23/prompt_hooks_probe.out: which events lead to an inspection, the
    /// text on standard error and the field of the JSON document.
    #[test]
    fn blocked_project_hooks_are_reported_as_the_original_reports_them() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/prompt_hooks_probe.out").lines() {
            rows += 1;
            let row: Value = serde_json::from_str(line).expect("a row");
            let name = row["case"].as_str().expect("a name");
            let events: Vec<SessionEvent> = row["events"]
                .as_array()
                .expect("events")
                .iter()
                .map(|event| {
                    serde_json::from_value(json!({
                        "id": "e", "sessionId": "s", "traceId": "t", "sequenceNumber": 1,
                        "timestamp": "2026-12-22T00:00:00.000Z",
                        "type": event["type"], "payload": event["payload"],
                    }))
                    .expect("an event")
                })
                .collect();
            let reason = headless_workspace_hook_block_reason(&events);
            assert_eq!(reason.is_some(), !row["inspected"].is_null(), "{name}");
            let Some(reason) = reason else {
                assert_eq!(row["stderr"], "", "{name}");
                continue;
            };
            let status = WorkspaceHookTrustCliStatus {
                reason_code: reason.to_string(),
                ..serde_json::from_value(row["status"].clone()).expect("a status")
            };
            let stdout = row["stdout"].as_str().expect("standard output");
            match row["format"].as_str() {
                Some("text") => assert_eq!(
                    row["stderr"],
                    format_headless_workspace_hook_trust_diagnostic(&status),
                    "{name}"
                ),
                Some("json") => {
                    let document: Value = serde_json::from_str(stdout).expect("JSON");
                    assert_eq!(
                        document["workspaceHookTrust"].to_string(),
                        json!(status).to_string(),
                        "{name}"
                    );
                }
                _ => assert!(!stdout.contains("workspaceHookTrust"), "{name}"),
            }
        }
        assert_eq!(rows, 11);
    }

    /// Expected values read from the source, not probed.
    #[test]
    fn attachment_types_follow_the_extension() {
        for (path, expected) in [
            ("a.PNG", "image"),
            ("x/b.mov", "video"),
            ("c.pdf", "pdf"),
            ("d.tar.gz", "file"),
            (".png", "file"),
            ("e", "file"),
        ] {
            assert_eq!(infer_attachment_type_from_path(path), expected, "{path}");
        }
        assert_eq!(
            attachments(&["a.png".to_string()]).map(|list| list.len()),
            Ok(1)
        );
    }
}
