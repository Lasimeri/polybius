//! Port of `apps/zcode-cli/packages/cli/src/run.ts` (660 lines): the options of the command line
//! and the way to the command.
//!
//! PARTIAL: ported are every check of the options, `--help`, `--version`, `--prompt`, `--target`
//! `help`, `version`, `doctor`, `hooks`, `commands`, `skills` and `plugins`. The other commands
//! (tui, app-server, agent-server, the storage migration, the internal search, the plugin host and
//! the workflow child) say that they are not available in this build yet; `login` and `logout` are
//! banned by the owner and say that they are not available.
//!
//! Difference from the TypeScript: the version is this program's.

use serde_json::json;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::tools::tool_search::ToolSearchMode;
use zc_core::context::types::PresentationSurface;
use zc_core::environment::get_runtime_info;
use zc_core::output::{color, format_json};
use zc_i18n::index::get_zcode_copy;
use zc_json::number::is_js_whitespace;
use zc_shared_types::index::{
    BrowserUse, GlobalDetectedLocale, GlobalLocale, GlobalOptions, GlobalOutputFormat,
};

use crate::arguments::{ParsedGlobalArgs, extract_disallowed_tools_args, parse_global_args};
use crate::cli_types::{
    CliContext, CliPermissionMode, CliResumeRequest, CliTargetRequest, RunDependencies,
};
use crate::commands_command::run_commands_command;
use crate::cwd::{ResolveCliCwdOptions, resolve_cli_cwd};
use crate::env::prepare_cli_runtime_env;
use crate::help::format_cli_help;
use crate::hooks_trust_command::run_hooks_command;
use crate::locale::detect_cli_locale;
use crate::plugins_command::run_plugins_command;
use crate::plugins_command_shared::PluginsCommandFlags;
use crate::process_name::{CLI_COMMAND_NAME, CLI_PROCESS_NAME};
use crate::prompt_command::{NOT_PORTED, RunPromptInput, run_prompt};
use crate::skills_command::run_skills_command;
use crate::workflow_mode::{
    DEFAULT_CLI_WORKFLOW_MODE, WORKFLOW_MODE_SCOPE_ERROR, normalize_workflow_mode_option,
};

/// `version` (`__CLI_VERSION__`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const EMPTY_TARGET_ERROR: &str = "--target requires non-empty text.";
const DEFAULT_HEADLESS_PROMPT_MODE: CliPermissionMode = CollaborationMode::Yolo;
const FORCE_MCS_SCOPE_ERROR: &str = "--force-mcs can only be used with --prompt, --target, or tui.";
const TOOLSEARCH_MODE_SCOPE_ERROR: &str =
    "--toolsearch-mode can only be used with --prompt, --target, or tui.";
const TARGET_REPLACE_REQUIRES_TARGET_ERROR: &str = "--target-replace requires --target.";
const TARGET_CONFLICTS_WITH_PROMPT_ERROR: &str = "--target cannot be used with --prompt. Use either --target <objective> or --prompt \"/goal <objective>\".";
const BROWSER_EXECUTABLE_REQUIRES_HEADLESS_ERROR: &str =
    "--browser-executable requires --browser-use=headless.";
const BROWSER_USE_SCOPE_ERROR: &str =
    "--browser-use=headless can only be used with --prompt, --target, or tui.";
const SURFACE_SCOPE_ERROR: &str =
    "--surface can only be used with --prompt, --target, app-server, or agent-server.";
const MEMORY_BENCH_SCOPE_ERROR: &str = "--memory-bench can only be used with -p/--prompt.";
const RESUME_CONFLICT_ERROR: &str = "--resume and --continue cannot be used together.";
const TOOLSEARCH_MODE_ERROR: &str = "--toolsearch-mode must be one of auto, native, local, off.";

/// `pluginsCommandFlags(values)`.
fn plugins_command_flags(parsed: &ParsedGlobalArgs) -> PluginsCommandFlags {
    PluginsCommandFlags {
        all: parsed.flag("all"),
        available: parsed.flag("available"),
        keep_data: parsed.flag("keep-data"),
        scope: parsed.text("scope").map(str::to_string),
        sparse: parsed.texts("sparse").unwrap_or_default().to_vec(),
    }
}

/// `commandName(positionals)`.
fn command_name(parsed: &ParsedGlobalArgs) -> &str {
    parsed.positionals.first().map_or("tui", String::as_str)
}

fn normalize_output_format(value: Option<&str>) -> Result<Option<GlobalOutputFormat>, String> {
    match value {
        None => Ok(None),
        Some("text") => Ok(Some(GlobalOutputFormat::Text)),
        Some("json") => Ok(Some(GlobalOutputFormat::Json)),
        Some("stream-json") => Ok(Some(GlobalOutputFormat::StreamJson)),
        // A misspelled value must not give plain text back to a caller that parses JSON.
        Some(value) => Err(format!(
            "--output-format must be one of text, json, stream-json (received: {value})."
        )),
    }
}

fn normalize_locale_option(value: Option<&str>) -> Result<Option<GlobalLocale>, String> {
    match value {
        None => Ok(None),
        Some("auto") => Ok(Some(GlobalLocale::Auto)),
        Some("en-US") => Ok(Some(GlobalLocale::EnUs)),
        Some("zh-CN") => Ok(Some(GlobalLocale::ZhCn)),
        Some("fa-IR") => Ok(Some(GlobalLocale::FaIr)),
        Some(value) => Err((get_zcode_copy(None, None).cli.errors.locale_unsupported)(
            value,
        )),
    }
}

fn normalize_prompt_mode(value: Option<&str>) -> Result<Option<CliPermissionMode>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value.to_lowercase().as_str() {
        "build" => Ok(Some(CollaborationMode::Build)),
        "plan" => Ok(Some(CollaborationMode::Plan)),
        "edit" => Ok(Some(CollaborationMode::Edit)),
        "yolo" => Ok(Some(CollaborationMode::Yolo)),
        "guarded" => Ok(Some(CollaborationMode::Guarded)),
        _ => Err(format!(
            "Unsupported --mode value: {value}. Supported modes: build, edit, plan, yolo, guarded."
        )),
    }
}

fn normalize_browser_use(value: Option<&str>) -> Result<Option<BrowserUse>, String> {
    match value {
        None => Ok(None),
        Some(value) if value.to_lowercase() == "headless" => Ok(Some(BrowserUse::Headless)),
        Some(value) => Err(format!(
            "Unsupported --browser-use value: {value}. Supported value: headless."
        )),
    }
}

fn normalize_presentation_surface(value: Option<&str>) -> Result<PresentationSurface, String> {
    let Some(value) = value else {
        return Ok(PresentationSurface::Terminal);
    };
    match value.to_lowercase().as_str() {
        "terminal" => Ok(PresentationSurface::Terminal),
        "desktop" => Ok(PresentationSurface::ZcodeDesktop),
        _ => Err(format!(
            "Unsupported --surface value: {value}. Supported surfaces: terminal, desktop."
        )),
    }
}

fn normalize_tool_search_mode(value: Option<&str>) -> Result<ToolSearchMode, String> {
    match value.unwrap_or("off") {
        "auto" => Ok(ToolSearchMode::Auto),
        "native" => Ok(ToolSearchMode::Native),
        "local" => Ok(ToolSearchMode::Local),
        "off" => Ok(ToolSearchMode::Off),
        _ => Err(TOOLSEARCH_MODE_ERROR.to_string()),
    }
}

fn normalize_target_request(parsed: &ParsedGlobalArgs) -> Result<Option<CliTargetRequest>, String> {
    let replace_existing = parsed.flag("target-replace");
    let Some(target) = parsed.text("target") else {
        return if replace_existing {
            Err(TARGET_REPLACE_REQUIRES_TARGET_ERROR.to_string())
        } else {
            Ok(None)
        };
    };
    let objective = target.trim_matches(is_js_whitespace);
    if objective.is_empty() {
        return Err(EMPTY_TARGET_ERROR.to_string());
    }
    Ok(Some(CliTargetRequest {
        objective: objective.to_string(),
        replace_existing,
    }))
}

fn build_headless_target_command(request: &CliTargetRequest) -> String {
    if request.replace_existing {
        format!("/goal replace {}", request.objective)
    } else {
        format!("/goal {}", request.objective)
    }
}

fn run_doctor(ctx: &CliContext, options: &GlobalOptions, working_directory: &str) -> i32 {
    let runtime = get_runtime_info();
    if options.json {
        (ctx.stdout)(&format_json(&json!({
            "cli": {
                "name": CLI_COMMAND_NAME,
                "processName": CLI_PROCESS_NAME,
                "version": VERSION,
            },
            "runtime": {
                "arch": runtime.arch,
                "cwd": working_directory,
                "execPath": runtime.exec_path,
                "node": runtime.node,
                "platform": runtime.platform,
                "processTitle": CLI_PROCESS_NAME,
                "sea": runtime.sea,
            },
            "packaging": { "default": "node-bundle", "sea": "optional" },
        })));
        return 0;
    }
    let colors = ctx.stdout_is_tty && !options.no_color;
    let mut lines = vec![
        color::bold(&format!("{CLI_COMMAND_NAME} doctor"), colors),
        format!("version: {VERSION}"),
        format!("process: {CLI_PROCESS_NAME}"),
        format!("node: {}", runtime.node),
        format!("platform: {}/{}", runtime.platform, runtime.arch),
        format!("sea: {} (optional)", if runtime.sea { "yes" } else { "no" }),
        "default artifact: node-bundle".to_string(),
    ];
    if options.verbose {
        lines.push(format!("execPath: {}", runtime.exec_path));
        lines.push(format!("cwd: {working_directory}"));
    }
    (ctx.stdout)(&format!("{}\n", lines.join("\n")));
    0
}

/// `run(ctx, deps)`: the exit status.
pub fn run(ctx: &CliContext, deps: &RunDependencies) -> i32 {
    match route(ctx, deps) {
        Ok(status) => status,
        Err(message) => {
            (ctx.stderr)(&format!("{message}\n"));
            1
        }
    }
}

/// The body of `run`: an error is a line on standard error and status 1.
fn route(ctx: &CliContext, deps: &RunDependencies) -> Result<i32, String> {
    if ctx.argv.first().is_some_and(|command| command == "hooks") {
        return Ok(run_hooks_command(ctx, deps, VERSION));
    }
    let extracted = extract_disallowed_tools_args(&ctx.argv).and_then(|extracted| {
        parse_global_args(&extracted.args).map(|parsed| (parsed, extracted.tool_disallowlist))
    });
    let (parsed, tool_disallowlist) = match extracted {
        Ok(extracted) => extracted,
        Err(message) => {
            (ctx.stderr)(&format!("{message}\n\n"));
            (ctx.stderr)(&format_cli_help(VERSION, None, None));
            return Ok(1);
        }
    };
    let help = |locale: Option<GlobalLocale>, detected: Option<GlobalDetectedLocale>| {
        format_cli_help(VERSION, locale, detected)
    };

    let locale = normalize_locale_option(parsed.text("locale"))?;
    let mode = normalize_prompt_mode(parsed.text("mode"))?;
    let workflow_mode_option = normalize_workflow_mode_option(parsed.text("workflow-mode"))?;
    let browser_use = normalize_browser_use(parsed.text("browser-use"))?;
    let presentation_surface = normalize_presentation_surface(parsed.text("surface"))?;
    let browser_executable = parsed.text("browser-executable").map(str::to_string);
    if browser_executable.is_some() && browser_use.is_none() {
        return Err(BROWSER_EXECUTABLE_REQUIRES_HEADLESS_ERROR.to_string());
    }
    let resume_request = CliResumeRequest {
        continue_session: parsed.flag("continue"),
        resume_session_id: parsed.text("resume").map(str::to_string),
    };
    if resume_request.continue_session
        && resume_request
            .resume_session_id
            .as_ref()
            .is_some_and(|id| !id.is_empty())
    {
        return Err(RESUME_CONFLICT_ERROR.to_string());
    }

    let env = prepare_cli_runtime_env(&deps.env, &deps.process_argv, &deps.home);
    let options = GlobalOptions {
        browser_executable,
        browser_use,
        detected_locale: detect_cli_locale(&env),
        force: parsed.flag("force"),
        json: parsed.flag("json"),
        locale,
        memory_bench: parsed.flag("memory-bench").then_some(true),
        no_color: parsed.flag("no-color"),
        output_format: normalize_output_format(parsed.text("output-format"))?,
        verbose: parsed.flag("verbose"),
    };
    let toolsearch_mode = normalize_tool_search_mode(parsed.text("toolsearch-mode"))?;
    let force_mcs = parsed.flag("force-mcs");
    let target_request = normalize_target_request(&parsed)?;
    let prompt = parsed.text("prompt");
    if target_request.is_some() && prompt.is_some() {
        return Err(TARGET_CONFLICTS_WITH_PROMPT_ERROR.to_string());
    }
    let command = command_name(&parsed);
    let is_headless = prompt.is_some() || target_request.is_some();
    let is_session_command = is_headless || command == "tui";
    if parsed.has("surface") && !is_headless && !matches!(command, "app-server" | "agent-server") {
        return Err(SURFACE_SCOPE_ERROR.to_string());
    }
    if parsed.flag("help") {
        (ctx.stdout)(&help(options.locale, options.detected_locale));
        return Ok(0);
    }
    if parsed.flag("version") {
        (ctx.stdout)(&format!("{VERSION}\n"));
        return Ok(0);
    }
    if options.memory_bench.is_some() && (prompt.is_none() || !parsed.positionals.is_empty()) {
        return Err(MEMORY_BENCH_SCOPE_ERROR.to_string());
    }
    if browser_use.is_some() && !is_session_command {
        return Err(BROWSER_USE_SCOPE_ERROR.to_string());
    }
    if workflow_mode_option.is_some() && !is_session_command {
        return Err(WORKFLOW_MODE_SCOPE_ERROR.to_string());
    }
    if (force_mcs || parsed.has("toolsearch-mode")) && !is_session_command {
        return Err(if parsed.has("toolsearch-mode") {
            TOOLSEARCH_MODE_SCOPE_ERROR.to_string()
        } else {
            FORCE_MCS_SCOPE_ERROR.to_string()
        });
    }
    let working_directory = resolve_cli_cwd(&ResolveCliCwdOptions {
        cwd: &|| deps.working_directory(),
        requested_cwd: parsed.text("cwd"),
    })?;
    let command_deps = RunDependencies {
        cwd: Some(working_directory.clone()),
        env,
        ..deps.clone()
    };

    let target_command = target_request.as_ref().map(build_headless_target_command);
    let (text, attachment_paths, mode) = match (prompt, &target_command) {
        (Some(prompt), _) => (
            prompt,
            parsed.texts("attach").unwrap_or_default(),
            Some(mode.unwrap_or(DEFAULT_HEADLESS_PROMPT_MODE)),
        ),
        (None, Some(command)) => (command.as_str(), &[][..], mode),
        (None, None) => {
            return match command {
                "help" => {
                    (ctx.stdout)(&help(options.locale, options.detected_locale));
                    Ok(0)
                }
                "version" => {
                    (ctx.stdout)(&format!("{VERSION}\n"));
                    Ok(0)
                }
                "doctor" => Ok(run_doctor(ctx, &options, &working_directory)),
                "commands" => Ok(run_commands_command(
                    ctx,
                    &options,
                    &command_deps,
                    &parsed.positionals[1..],
                )),
                "skills" => Ok(run_skills_command(
                    ctx,
                    &options,
                    &command_deps,
                    &parsed.positionals[1..],
                )),
                "plugin" | "plugins" => Ok(run_plugins_command(
                    ctx,
                    &options,
                    &command_deps,
                    &parsed.positionals[1..],
                    &plugins_command_flags(&parsed),
                )),
                "tui" | "app-server" | "agent-server" | "login" | "logout" => {
                    Err(format!("The command {command} {NOT_PORTED}"))
                }
                _ => {
                    (ctx.stderr)(&format!("Unknown command: {command}\n\n"));
                    (ctx.stderr)(&help(options.locale, options.detected_locale));
                    Ok(1)
                }
            };
        }
    };
    Ok(run_prompt(
        ctx,
        &RunPromptInput {
            prompt: text,
            attachment_paths,
            options: &options,
            deps: &command_deps,
            version: VERSION,
            mode,
            resume_request,
            tool_disallowlist,
            force_mcs,
            toolsearch_mode,
            presentation_surface,
            workflow_mode: workflow_mode_option.unwrap_or(DEFAULT_CLI_WORKFLOW_MODE),
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::sync::Arc;

    use zc_tui::{TuiOptions, run_tui};

    /// The entry of the ported interface is reached from this crate by the name its package gives
    /// it. Plain files stand in the place of the streams, so no terminal is opened: the entry says
    /// so on stderr, answers 1 and never asks for a renderer.
    #[test]
    fn the_entry_of_the_interface_refuses_streams_that_are_no_terminal() {
        let dir = std::env::current_exe()
            .expect("the test executable")
            .parent()
            .expect("its directory")
            .join(format!("t23-run-{}-entry", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let stream = |name: &str| Arc::new(File::create(dir.join(name)).expect("a stream"));
        let options = TuiOptions {
            load_startup_options: None,
            initial_mode: None,
            initial_model: None,
            initial_result: None,
            initial_thought_level: None,
            login_required: None,
            locale: None,
            theme: None,
            initial_theme_mode: None,
            developer_mode: None,
            version: None,
            workspace_directory: None,
            workspace_git_branch: None,
            no_color: true,
            stderr: stream("stderr"),
            stdin: stream("stdin"),
            stdout: stream("stdout"),
            cancel_background_task: None,
            read_subagents: None,
            read_subagent_transcript: None,
            list_workspace_path_suggestions: None,
            list_mcp_servers: None,
            list_workflow_runs: None,
            replay_workflow_runs: None,
            get_main_session_id: None,
            read_clipboard_image: None,
            recall_previous_input: None,
            send_input: None,
            set_mode: None,
            effort_options: None,
            model_options: None,
            list_model_options: None,
            slash_commands: None,
            submit_prompt: Arc::new(|_, _| Err("no prompt is sent here".to_string())),
            subscribe_session_events: None,
            subscribe_theme_mode: None,
            set_terminal_background_color: None,
            write_clipboard_text: None,
        };
        let mut asked = false;
        let code = run_tui(options, |_| {
            asked = true;
            Err("no renderer is made here".to_string())
        });
        let told = std::fs::read_to_string(dir.join("stderr")).expect("what stderr got");
        std::fs::remove_dir_all(&dir).expect("the scratch directory goes");

        let copy = zc_i18n::get_zcode_copy(None, None);
        let line = format!("{}\n", copy.tui.terminal.requires_interactive);
        let mut wrong = Vec::new();
        if code != Ok(1) {
            wrong.push("the exit code");
        }
        if told != line {
            wrong.push("the line on stderr");
        }
        if asked {
            wrong.push("a renderer was asked for");
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}
