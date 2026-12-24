//! Port of `apps/zcode-cli/packages/cli/src/command-center/create.ts` (402 lines): which slash
//! command goes where.
//!
//! LEFT OUT, banned by the owner (the vendor's account service): the bodies of `/login` and
//! `/logout` with their helpers in login-flow.ts, and the question `isLoginRequired` in front of
//! a prompt. The original answers false to that question when the client gives it no
//! `hasSelectableModels`, which is the state here. `/logout` says what the original says in a
//! client without a logout; `/login` says the same about the login.

use std::sync::Arc;

use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_tui::types::{TuiPromptInput, TuiSubmitPrompt, TuiSubmitPromptResult};

use crate::command_center::formatters::{format_new_session_result, format_resume_result};
use crate::command_center::handlers::custom::handle_custom_command;
use crate::command_center::handlers::dwf::handle_dwf_command;
use crate::command_center::handlers::effort::handle_effort_command;
use crate::command_center::handlers::expert::handle_expert_command;
use crate::command_center::handlers::goal::handle_target_command;
use crate::command_center::handlers::locale::handle_locale_command;
use crate::command_center::handlers::mcp::handle_mcp_command;
use crate::command_center::handlers::mode::handle_mode_command;
use crate::command_center::handlers::model::handle_model_command;
use crate::command_center::handlers::plugins::handle_plugins_command;
use crate::command_center::handlers::skill::handle_skill_list_command;
use crate::command_center::history::record_slash_command_in_history;
use crate::command_center::metadata::{
    attach_current_session_metadata, normalize_tui_prompt_input,
};
use crate::command_center::selections::{
    CheckpointAction, build_checkpoint_selection, build_session_selection,
};
use crate::command_center::slash_command_types::{KnownSlashCommand, SlashCommand};
use crate::command_center::slash_commands::{
    SlashCommandSurfaceOptions, build_manual_skill_prompt, format_slash_command_help,
    list_available_command_names, parse_slash_command,
};
use crate::command_center::types::{CommandCenterDeps, CommandCenterRunOptions, TuiSubmitOptions};
use crate::command_center_custom::{
    CommandCenterCustomCommandListOutcome, format_available_command_names,
    list_custom_commands_for_help,
};
use crate::workflow_mode::{WORKFLOW_DISABLED_NOTICE, is_workflow_mode_enabled};

/// The number of checkpoints `/rewind` and `/fork` offer.
const CHECKPOINT_LIMIT: i64 = 50;

/// `createCommandCenter(deps)`.
pub fn create_command_center(deps: CommandCenterDeps) -> TuiSubmitPrompt {
    Arc::new(move |input, options| submit(&deps, input, options))
}

fn submit(
    deps: &CommandCenterDeps,
    input: &TuiPromptInput,
    options: &TuiSubmitOptions,
) -> Result<TuiSubmitPromptResult, String> {
    let prompt = normalize_tui_prompt_input(input);
    let Some(command) = parse_slash_command(&prompt.text) else {
        let app = (deps.get_app)()?;
        let result = (app.submit_prompt)(input, options)?;
        return Ok(attach_current_session_metadata(result, deps, &app));
    };
    if prompt
        .attachments
        .as_ref()
        .is_some_and(|attachments| !attachments.is_empty())
    {
        return Ok(deps.respond("Image attachments are only supported for normal prompts."));
    }
    let Some(name) = &command.name else {
        let custom = handle_custom_command(&command.raw_name, &command.args, deps, options)?;
        if let Some(result) = custom {
            record_slash_command_in_history(deps, &prompt.text, &command);
            return Ok(result);
        }
        let names = format_available_command_names(
            &list_available_command_names(surface(deps)),
            custom_commands(deps).as_ref(),
        );
        return Ok(deps.respond(format!(
            "Unknown command: /{}. Available commands: {names}.",
            command.raw_name
        )));
    };
    let result = match name {
        KnownSlashCommand::Model => {
            handle_model_command(&command.args, deps, prompt.model_selection.as_ref())?
        }
        name => run(name, &command, deps, options)?,
    };
    record_slash_command_in_history(deps, &prompt.text, &command);
    Ok(result)
}

fn surface(deps: &CommandCenterDeps) -> SlashCommandSurfaceOptions {
    SlashCommandSurfaceOptions {
        workflow_mode: deps.workflow_mode,
    }
}

fn custom_commands(deps: &CommandCenterDeps) -> Option<CommandCenterCustomCommandListOutcome> {
    let list = deps.list_custom_commands.as_deref();
    list_custom_commands_for_help(list.map(|list| list as _))
}

/// The known commands but `/model`, whose handler also takes the selection of the input.
fn run(
    name: &KnownSlashCommand,
    command: &SlashCommand,
    deps: &CommandCenterDeps,
    options: &TuiSubmitOptions,
) -> Result<TuiSubmitPromptResult, String> {
    let args = command.args.as_str();
    // The command as a prompt: the application expands it (`/compact`, `/init`, ...).
    let forward = |prompt: String| {
        let app = (deps.get_app)()?;
        let result = (app.submit_prompt)(&TuiPromptInput::Text(prompt), options)?;
        Ok(attach_current_session_metadata(result, deps, &app))
    };
    let with_args = || {
        if args.is_empty() {
            format!("/{}", name.as_str())
        } else {
            format!("/{} {args}", name.as_str())
        }
    };
    match name {
        KnownSlashCommand::Help => Ok(deps.respond(format_slash_command_help(
            args,
            custom_commands(deps).as_ref(),
            surface(deps),
        ))),
        KnownSlashCommand::Login => Ok(deps.respond("Login is not available in this client.")),
        KnownSlashCommand::Logout => Ok(deps.respond("Logout is not available in this client.")),
        // A command without a branch of its own would fall through to `/resume` at the end of the
        // original's list; `/init` is an ordinary prompt command, which the application expands.
        KnownSlashCommand::Compact | KnownSlashCommand::Init => forward(with_args()),
        // Disabled workflows do not expand `/workflow`, and the text would go to the model as an
        // ordinary prompt: it stops here, without an application and without a model.
        KnownSlashCommand::Workflow if !is_workflow_mode_enabled(deps.workflow_mode) => {
            Ok(deps.respond(WORKFLOW_DISABLED_NOTICE))
        }
        KnownSlashCommand::Workflow => forward(with_args()),
        KnownSlashCommand::Expert => handle_expert_command(args, deps, options),
        KnownSlashCommand::Effort => handle_effort_command(args, deps),
        KnownSlashCommand::Dwf => handle_dwf_command(args, deps),
        KnownSlashCommand::Rewind => match checkpoints(CheckpointAction::Rewind, args, deps)? {
            Some(offer) => Ok(offer),
            None => forward(with_args()),
        },
        KnownSlashCommand::Fork => {
            if let Some(offer) = checkpoints(CheckpointAction::Fork, args, deps)? {
                return Ok(offer);
            }
            let target = parse_fork_target(args);
            match &deps.fork_app {
                Some(fork_app) => {
                    let result = fork_app(target.map(str::to_string))?;
                    Ok(deps.respond(result.response))
                }
                None => forward(format!("/fork {}", target.unwrap_or("latest"))),
            }
        }
        KnownSlashCommand::Mode => handle_mode_command(args, deps),
        KnownSlashCommand::Locale => handle_locale_command(args, deps),
        KnownSlashCommand::Mcp => handle_mcp_command(args, deps),
        KnownSlashCommand::Plugins => handle_plugins_command(args, deps),
        KnownSlashCommand::Model => handle_model_command(args, deps, None),
        KnownSlashCommand::Goal => handle_target_command(args, deps, options),
        KnownSlashCommand::New => new_session(args, deps),
        KnownSlashCommand::Skill { skill_name, .. } if skill_name.is_empty() => {
            Ok(handle_skill_list_command(deps))
        }
        KnownSlashCommand::Skill { skill_name, task } => {
            forward(build_manual_skill_prompt(skill_name, task))
        }
        KnownSlashCommand::Resume => resume_session(command, deps, options),
    }
}

/// The list of checkpoints for a command without an argument, when the application has one.
fn checkpoints(
    action: CheckpointAction,
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<Option<TuiSubmitPromptResult>, String> {
    if !args.is_empty() {
        return Ok(None);
    }
    let app = (deps.get_app)()?;
    let Some(list) = &app.list_checkpoints else {
        return Ok(None);
    };
    let checkpoints = list(Some(CHECKPOINT_LIMIT))?;
    Ok(Some(TuiSubmitPromptResult {
        selection: Some(build_checkpoint_selection(action, &checkpoints)),
        ..deps.respond(match action {
            CheckpointAction::Fork => "Select a checkpoint to fork.",
            CheckpointAction::Rewind => "Select a checkpoint to rewind.",
        })
    }))
}

fn new_session(args: &str, deps: &CommandCenterDeps) -> Result<TuiSubmitPromptResult, String> {
    if !args.is_empty() {
        return Ok(deps.respond("Usage: /new"));
    }
    let Some(new_app) = &deps.new_app else {
        return Ok(deps.respond("Creating a new session is not available in this client."));
    };
    let app = new_app()?;
    Ok(TuiSubmitPromptResult {
        locale: app.locale(),
        model: app.model(),
        theme: app.theme(),
        reset_session_projection: Some(true),
        session_id: Some(app.session_id.clone()),
        thought_level: Maybe::from_nullable(app.thought_level()),
        trace_id: Some(app.trace_id.clone()),
        ..deps.respond(format_new_session_result(&app.session_id))
    })
}

fn resume_session(
    command: &SlashCommand,
    deps: &CommandCenterDeps,
    options: &TuiSubmitOptions,
) -> Result<TuiSubmitPromptResult, String> {
    if command.args.is_empty()
        && command.raw_name == "resume"
        && let Some(list_sessions) = &deps.list_sessions
    {
        return Ok(TuiSubmitPromptResult {
            selection: Some(build_session_selection(&list_sessions()?)),
            ..deps.respond("Select a session to resume.")
        });
    }
    let session = (!command.args.is_empty()).then(|| command.args.clone());
    let app = (deps.resume_app)(session)?;
    let result = (app.resume)(CommandCenterRunOptions {
        on_event: options.on_event.clone(),
        ..CommandCenterRunOptions::default()
    })?;
    let restored_messages = match &app.load_session_transcript {
        Some(load) => Some(load()?),
        None => None,
    };
    Ok(TuiSubmitPromptResult {
        locale: app.locale(),
        model: app.model(),
        theme: app.theme(),
        reset_session_projection: restored_messages.is_some().then_some(true),
        restored_messages,
        thought_level: Maybe::from_nullable(app.thought_level()),
        trace_id: Some(
            result
                .trace_id
                .clone()
                .unwrap_or_else(|| app.trace_id.clone()),
        ),
        ..deps.respond(format_resume_result(&app.session_id, &result))
    })
}

fn parse_fork_target(args: &str) -> Option<&str> {
    let trimmed = args.trim_matches(is_js_whitespace);
    (!trimmed.is_empty() && trimmed != "latest").then_some(trimmed)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde::de::DeserializeOwned;
    use serde_json::{Map, Value, json};
    use zc_contracts::plugins::index::{PluginLoadOutcome, PluginMetadata};
    use zc_json::Maybe;
    use zc_libs::tz::Tz;
    use zc_rt::CancelToken;
    use zc_tui::types::{TuiSelection, TuiSelectionPlacement};

    use super::*;
    use crate::command_center::handlers::dwf::format_updated_at;
    use crate::command_center::types::*;
    use crate::command_center_custom::CommandCenterCustomCommandContent;

    /// The original's record: the default values, 186 commands, 7 rows of the history filter.
    const RECORD: &str = include_str!("../../../../lanes/t23/command_center_probe.out");

    /// The fixed application of the probe.
    struct Fake {
        values: Map<String, Value>,
        mode: Mutex<Value>,
        calls: Mutex<Vec<Value>>,
    }

    fn parse<T: DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone())
            .unwrap_or_else(|error| panic!("{error} in the record's {value}"))
    }

    fn text(value: &Value) -> String {
        value.as_str().unwrap_or_default().to_string()
    }

    fn optional(value: &Value) -> Option<String> {
        value.as_str().map(str::to_string)
    }

    /// The record without the members that are `undefined` in the original.
    fn present(value: &Value) -> Value {
        match value {
            Value::Object(fields) => fields
                .iter()
                .filter(|(_, value)| *value != "<absent>")
                .map(|(key, value)| (key.clone(), present(value)))
                .collect(),
            Value::Array(items) => items.iter().map(present).collect(),
            other => other.clone(),
        }
    }

    impl Fake {
        fn value(&self, name: &str) -> &Value {
            self.values.get(name).unwrap_or(&Value::Null)
        }

        /// One call: logged, then the error of the row or the answer.
        fn call<T>(
            &self,
            name: &str,
            arguments: Vec<Value>,
            answer: impl FnOnce() -> T,
        ) -> Result<T, String> {
            let mut entry = vec![json!(name)];
            entry.extend(arguments);
            self.calls.lock().unwrap().push(Value::Array(entry));
            let fail = text(self.value("fail"));
            let (failing, message) = fail.split_once(':').unwrap_or((&fail, "failed"));
            if failing == name {
                return Err(format!("{name} {message}"));
            }
            Ok(answer())
        }
    }

    fn goal(value: &Value) -> Option<CommandCenterTarget> {
        value.as_object().map(|_| CommandCenterTarget {
            objective: text(&value["objective"]),
            session_id: text(&value["sessionID"]),
            status: parse(&value["status"]),
            summary_title: Maybe::Null,
            target_id: text(&value["targetID"]),
            token_budget: match value.get("tokenBudget") {
                None => Maybe::Absent,
                Some(Value::Null) => Maybe::Null,
                Some(budget) => Maybe::Value(budget.as_i64().expect("a budget")),
            },
            tokens_used: value["tokensUsed"].as_i64(),
            time_used_seconds: value["timeUsedSeconds"].as_i64(),
            created: 1,
            updated: 2,
        })
    }

    fn model(value: &Value) -> CommandCenterModelOption {
        let mut value = value.clone();
        value["properties"] = json!({
            "inputFormat": {
                "supportsText": true, "supportsImage": false, "supportsVideo": false,
                "supportsAudio": false, "supportsPdf": false
            },
            "outputFormat": { "supportsText": true }
        });
        parse(&value)
    }

    fn mcp(value: &Value) -> CommandCenterMcpStatus {
        CommandCenterMcpStatus {
            error: optional(&value["error"]),
            status: text(&value["status"]),
            tool_count: value["toolCount"].as_i64().unwrap_or(0),
            transport: text(&value["transport"]),
            updated_at: text(&value["updatedAt"]),
        }
    }

    fn time(value: &Value) -> CommandCenterTime {
        match value.as_i64() {
            Some(ms) => CommandCenterTime::Ms(ms),
            None => CommandCenterTime::Text(text(value)),
        }
    }

    fn submitted(value: &Value) -> TuiSubmitPromptResult {
        TuiSubmitPromptResult {
            response: text(&value["response"]),
            mode: value.get("mode").map(parse),
            model: optional(&value["model"]),
            trace_id: optional(&value["traceId"]),
            turn_id: optional(&value["turnId"]),
            ..TuiSubmitPromptResult::default()
        }
    }

    fn run_options(options: &CommandCenterRunOptions) -> Value {
        let mut fields = Map::new();
        if options.abort_signal.is_some() {
            fields.insert("abortSignal".into(), json!(true));
        }
        if options.on_event.is_some() {
            fields.insert("onEvent".into(), json!(true));
        }
        if let Some(run_id) = &options.run_id {
            fields.insert("runId".into(), json!(run_id));
        }
        Value::Object(fields)
    }

    fn items<T>(value: &Value, item: impl Fn(&Value) -> T) -> Vec<T> {
        value
            .as_array()
            .map(|values| values.iter().map(item).collect())
            .unwrap_or_default()
    }

    fn plugins(fake: &Fake) -> PluginLoadOutcome {
        PluginLoadOutcome {
            command_roots: Vec::new(),
            diagnostics: Vec::new(),
            hooks: Default::default(),
            mcp_servers: Default::default(),
            plugin_listings_by_id: None,
            plugins: items(fake.value("plugins"), parse::<PluginMetadata>),
            skill_roots: Vec::new(),
        }
    }

    fn expert(fake: &Fake) -> CommandCenterExpertWorkflowResult {
        CommandCenterExpertWorkflowResult {
            response: text(&fake.value("expert")["response"]),
            trace_id: optional(&fake.value("expert")["traceId"]),
            ..Default::default()
        }
    }

    fn locale_result(fake: &Fake) -> CommandCenterLocaleResult {
        let value = fake.value("localeResult");
        CommandCenterLocaleResult {
            config_path: optional(&value["configPath"]),
            locale: parse(&value["locale"]),
            previous_locale: None,
            requested_locale: parse(&value["requestedLocale"]),
        }
    }

    /// `$name: |argument| [logged arguments] => answer` as an optional member.
    macro_rules! method {
        ($fake:ident, $name:literal, |$argument:pat_param| $logged:expr, $answer:expr) => {{
            let $fake = $fake.clone();
            Some(Arc::new(move |$argument: _| {
                $fake.call($name, $logged, || $answer)
            }))
        }};
        ($fake:ident, $name:literal, $answer:expr) => {{
            let $fake = $fake.clone();
            Some(Arc::new(move || $fake.call($name, vec![], || $answer)))
        }};
    }

    /// A getter that is there and may answer nothing.
    macro_rules! getter {
        ($fake:ident, $value:expr) => {{
            let $fake = $fake.clone();
            Some(Arc::new(move || $value))
        }};
    }

    fn application(fake: &Arc<Fake>, input: &Value) -> CommandCenterApp {
        let submit = fake.clone();
        let resume = fake.clone();
        let line = input.as_str().unwrap_or_default().to_string();
        let mut app = CommandCenterApp::new(
            "sess-1".to_string(),
            "trace-app".to_string(),
            Arc::new(move |input, options| {
                let options = run_options(&CommandCenterRunOptions {
                    abort_signal: Some(options.abort_signal.clone()),
                    on_event: options.on_event.clone(),
                    run_id: None,
                });
                submit.call("submitPrompt", vec![json!(input), options], || {
                    submitted(submit.value("submitted"))
                })
            }),
            Arc::new(move |options| {
                resume.call("resume", vec![run_options(&options)], || {
                    let value = resume.value("resumed");
                    let count = |name: &str| value[name].as_i64().unwrap_or(0);
                    CommandCenterResumeResult {
                        applied_message_count: count("appliedMessageCount"),
                        directory: text(&value["directory"]),
                        interrupted_tool_count: count("interruptedToolCount"),
                        message_count: count("messageCount"),
                        part_count: count("partCount"),
                        trace_id: optional(&value["traceId"]),
                    }
                })
            }),
        );
        app.get_mode = getter!(fake, parse(fake.value("appMode")));
        app.get_model = getter!(fake, optional(fake.value("model")));
        app.get_current_model_option = getter!(
            fake,
            Some(fake.value("currentModel"))
                .filter(|option| !option.is_null())
                .map(model)
        );
        app.get_locale = getter!(fake, parse(fake.value("appLocale")));
        app.get_theme = getter!(fake, parse(fake.value("theme")));
        app.get_thought_level = getter!(fake, optional(fake.value("level")));
        app.load_session_transcript = method!(
            fake,
            "loadSessionTranscript",
            parse(fake.value("transcript"))
        );
        app.read_target = method!(fake, "readTarget", goal(fake.value("target")));
        // The probe's `setTarget` answers the default goal whatever the row says.
        app.set_target = method!(
            fake,
            "setTarget",
            |input| vec![json!({ "objective": input.objective, "status": input.status })],
            goal(fake.value("defaultGoal")).expect("the default goal")
        );
        app.update_target_status = method!(
            fake,
            "updateTargetStatus",
            |status| vec![json!(status)],
            goal(fake.value("statusTarget"))
        );
        app.clear_target = method!(fake, "clearTarget", fake.value("cleared") == true);
        app.continue_active_target = method!(
            fake,
            "continueActiveTarget",
            |options| vec![run_options(&options)],
            Some(fake.value("continuation"))
                .filter(|value| !value.is_null())
                .map(submitted)
        );
        app.list_models = method!(fake, "listModels", items(fake.value("models"), model));
        app.list_thought_levels = method!(fake, "listThoughtLevels", parse(fake.value("levels")));
        app.list_plugins = method!(fake, "listPlugins", plugins(&fake));
        app.set_plugin_enabled = method!(
            fake,
            "setPluginEnabled",
            |(plugin, enabled)| vec![json!(plugin), json!(enabled)],
            CommandCenterPluginSetResult {
                enabled: line.contains("enable"),
                path: "/cfg".to_string(),
                plugin: plugins(&fake)
                    .plugins
                    .into_iter()
                    .find(|plugin| line.contains(&plugin.id))
                    .expect("a plugin of the record"),
            }
        );
        app.uninstall_plugin = method!(
            fake,
            "uninstallPlugin",
            |plugin| vec![json!(plugin)],
            CommandCenterPluginUninstallResult {
                removed: fake.value("removed").as_object().map(|removed| {
                    CommandCenterRemovedPlugin {
                        id: text(&removed["id"]),
                        name: text(&removed["name"]),
                    }
                }),
            }
        );
        app.list_mcp_servers = method!(
            fake,
            "listMcpServers",
            fake.value("mcp")
                .as_object()
                .expect("a record of servers")
                .iter()
                .map(|(name, status)| (name.clone(), mcp(status)))
                .collect()
        );
        app.connect_mcp_server = method!(
            fake,
            "connectMcpServer",
            |name| vec![json!(name)],
            mcp(fake.value("mcpOne"))
        );
        app.disconnect_mcp_server = method!(
            fake,
            "disconnectMcpServer",
            |name| vec![json!(name)],
            Some(fake.value("mcpOne"))
                .filter(|value| !value.is_null())
                .map(mcp)
        );
        app.list_checkpoints = method!(
            fake,
            "listCheckpoints",
            |limit| vec![json!({ "limit": limit })],
            items(fake.value("checkpoints"), |value| CommandCenterCheckpoint {
                checkpoint_id: text(&value["checkpointId"]),
                compact_boundary_id: optional(&value["compactBoundaryId"]),
                covered_by_compact: value["coveredByCompact"].as_bool(),
                created_at: time(&value["createdAt"]),
                file_count: value["fileCount"].as_i64(),
                message_id: text(&value["messageId"]),
                preview: optional(&value["preview"]),
                scope: text(&value["scope"]),
            })
        );
        app.expert_workflow_status = method!(
            fake,
            "expertWorkflowStatus",
            |options| vec![run_options(&options)],
            expert(&fake)
        );
        app.stop_expert_workflow = method!(
            fake,
            "stopExpertWorkflow",
            |options| vec![run_options(&options)],
            expert(&fake)
        );
        app.resume_expert_workflow = method!(
            fake,
            "resumeExpertWorkflow",
            |options| vec![run_options(&options)],
            expert(&fake)
        );
        app.run_expert_workflow = method!(
            fake,
            "runExpertWorkflow",
            |(task, options)| vec![json!({ "task": task }), run_options(&options)],
            expert(&fake)
        );
        app.list_dynamic_workflow_runs = method!(
            fake,
            "listDynamicWorkflowRuns",
            |limit| vec![json!({ "limit": limit })],
            parse(&present(fake.value("runs")))
        );
        app.cancel_background_task = method!(
            fake,
            "cancelBackgroundTask",
            |task| vec![json!(task)],
            parse(fake.value("cancel"))
        );
        app.resume_workflow_run = method!(
            fake,
            "resumeWorkflowRun",
            |run| vec![json!({ "workId": run })],
            parse(fake.value("resumeRun"))
        );
        app.set_model = method!(
            fake,
            "setModel",
            |selection| vec![json!(selection)],
            CommandCenterSetModelResult {
                model: text(&fake.value("setModelResult")["model"]),
                previous_model: None,
                thought_level: optional(&fake.value("setModelResult")["thoughtLevel"]),
            }
        );
        app.set_thought_level = method!(
            fake,
            "setThoughtLevel",
            |level| vec![json!(level)],
            CommandCenterSetThoughtLevelResult {
                previous_thought_level: None,
                thought_level: text(&fake.value("setLevelResult")["thoughtLevel"]),
            }
        );
        app.set_locale = method!(
            fake,
            "setLocale",
            |locale| vec![json!(locale)],
            locale_result(&fake)
        );
        app
    }

    fn dependencies(fake: &Arc<Fake>, app: Arc<CommandCenterApp>) -> CommandCenterDeps {
        let (first, resumed, created) = (app.clone(), app.clone(), app);
        let resume = fake.clone();
        let mut deps = CommandCenterDeps::new(
            Arc::new(move || Ok(first.clone())),
            Arc::new(move |session: Option<String>| {
                resume.call("resumeApp", vec![json!(session)], || resumed.clone())
            }),
        );
        deps.get_mode = getter!(fake, parse(&fake.mode.lock().unwrap()));
        deps.get_locale = getter!(fake, parse(fake.value("locale")));
        deps.workflow_mode = parse(fake.value("workflowMode"));
        deps.fork_app = method!(
            fake,
            "forkApp",
            |target| vec![target.map_or(json!("<absent>"), |target| json!(target))],
            CommandCenterForkResult {
                forked_session_id: "sess-2".to_string(),
                response: "Forked.".to_string(),
                ..Default::default()
            }
        );
        deps.list_sessions = method!(
            fake,
            "listSessions",
            items(fake.value("sessions"), |value| CommandCenterSession {
                directory: text(&value["directory"]),
                id: text(&value["id"]),
                parent_id: optional(&value["parentId"]),
                title: text(&value["title"]),
                updated_at: time(&value["updatedAt"]),
            })
        );
        deps.list_custom_commands = method!(
            fake,
            "listCustomCommands",
            CommandCenterCustomCommandListOutcome {
                commands: parse(fake.value("commands")),
                diagnostics: Vec::new(),
                total_discovered: 1,
            }
        );
        deps.list_skills = method!(
            fake,
            "listSkills",
            CommandCenterSkillListOutcome {
                skills: items(fake.value("skills"), |value| CommandCenterSkill {
                    description: text(&value["description"]),
                    name: text(&value["name"]),
                    path: text(&value["path"]),
                    plugin_name: None,
                    qualified_name: optional(&value["qualifiedName"]),
                    scope: text(&value["scope"]),
                    source: text(&value["source"]),
                    when_to_use: optional(&value["whenToUse"]),
                }),
                total_discovered: 2,
            }
        );
        let load = fake.clone();
        deps.load_custom_command = Some(Arc::new(move |name| {
            load.call("loadCustomCommand", vec![json!(name)], || {
                CommandCenterCustomCommandContent {
                    bytes_read: None,
                    content: text(load.value("commandContent")),
                    metadata: parse(&load.value("commands")[0]),
                    size_bytes: None,
                    truncated: None,
                }
            })
        }));
        deps.new_app = method!(fake, "newApp", created.clone());
        deps.record_input_history = method!(
            fake,
            "recordInputHistory",
            |input| vec![json!(input), json!("slash_command")],
            ()
        );
        deps.save_default_model_selection = method!(
            fake,
            "saveDefaultModelSelection",
            |selection| vec![json!(selection)],
            ()
        );
        deps.set_locale = method!(
            fake,
            "setLocale",
            |locale| vec![json!(locale)],
            locale_result(&fake)
        );
        deps.set_mode = method!(fake, "setMode", |mode| vec![json!(mode)], {
            *fake.mode.lock().unwrap() = json!(mode);
            mode
        });
        deps
    }

    fn remove(app: &mut CommandCenterApp, deps: &mut CommandCenterDeps, name: &str) {
        match name {
            "app.getMode" => app.get_mode = None,
            "app.getModel" => app.get_model = None,
            "app.getLocale" => app.get_locale = None,
            "app.getThoughtLevel" => app.get_thought_level = None,
            "app.loadSessionTranscript" => app.load_session_transcript = None,
            "app.readTarget" => app.read_target = None,
            "app.clearTarget" => app.clear_target = None,
            "app.continueActiveTarget" => app.continue_active_target = None,
            "app.listThoughtLevels" => app.list_thought_levels = None,
            "app.listPlugins" => app.list_plugins = None,
            "app.setPluginEnabled" => app.set_plugin_enabled = None,
            "app.uninstallPlugin" => app.uninstall_plugin = None,
            "app.listMcpServers" => app.list_mcp_servers = None,
            "app.connectMcpServer" => app.connect_mcp_server = None,
            "app.disconnectMcpServer" => app.disconnect_mcp_server = None,
            "app.listCheckpoints" => app.list_checkpoints = None,
            "app.expertWorkflowStatus" => app.expert_workflow_status = None,
            "app.stopExpertWorkflow" => app.stop_expert_workflow = None,
            "app.resumeExpertWorkflow" => app.resume_expert_workflow = None,
            "app.runExpertWorkflow" => app.run_expert_workflow = None,
            "app.listDynamicWorkflowRuns" => app.list_dynamic_workflow_runs = None,
            "app.cancelBackgroundTask" => app.cancel_background_task = None,
            "app.resumeWorkflowRun" => app.resume_workflow_run = None,
            "app.setModel" => app.set_model = None,
            "app.setThoughtLevel" => app.set_thought_level = None,
            "app.setLocale" => app.set_locale = None,
            "deps.getMode" => deps.get_mode = None,
            "deps.setMode" => deps.set_mode = None,
            "deps.setLocale" => deps.set_locale = None,
            "deps.forkApp" => deps.fork_app = None,
            "deps.newApp" => deps.new_app = None,
            "deps.listSessions" => deps.list_sessions = None,
            "deps.listSkills" => deps.list_skills = None,
            "deps.listCustomCommands" => deps.list_custom_commands = None,
            "deps.loadCustomCommand" => deps.load_custom_command = None,
            "deps.recordInputHistory" => deps.record_input_history = None,
            "deps.saveDefaultModelSelection" => deps.save_default_model_selection = None,
            other => panic!("a member the test does not know: {other}"),
        }
    }

    fn object(fields: Vec<(&str, Option<Value>)>) -> Value {
        fields
            .into_iter()
            .filter_map(|(name, value)| value.map(|value| (name.to_string(), value)))
            .collect()
    }

    fn selection_json(selection: &TuiSelection) -> Value {
        let items: Vec<Value> = selection
            .items
            .iter()
            .map(|item| {
                object(vec![
                    ("command", Some(json!(item.command))),
                    (
                        "disabledReason",
                        item.disabled_reason.as_ref().map(|v| json!(v)),
                    ),
                    ("id", Some(json!(item.id))),
                    ("input", item.input.as_ref().map(|v| json!(v))),
                    ("keywords", Some(json!(item.keywords))),
                    ("meta", item.meta.as_ref().map(|v| json!(v))),
                    ("pending", item.pending.as_ref().map(|v| json!(v))),
                    ("primary", Some(json!(item.primary))),
                    ("secondary", item.secondary.as_ref().map(|v| json!(v))),
                ])
            })
            .collect();
        object(vec![
            ("emptyMessage", Some(json!(selection.empty_message))),
            ("filterable", selection.filterable.map(|v| json!(v))),
            ("help", selection.help.as_ref().map(|v| json!(v))),
            ("items", Some(json!(items))),
            (
                "placement",
                selection.placement.map(|placement| match placement {
                    TuiSelectionPlacement::Action => json!("action"),
                    TuiSelectionPlacement::Composer => json!("composer"),
                }),
            ),
            ("prompt", Some(json!(selection.prompt))),
            ("selectedIndex", selection.selected_index.map(|v| json!(v))),
            ("title", Some(json!(selection.title))),
        ])
    }

    fn result_json(result: &TuiSubmitPromptResult) -> Value {
        object(vec![
            (
                "effortOptions",
                result.effort_options.as_ref().map(|v| json!(v)),
            ),
            (
                "modelOptions",
                result.model_options.as_ref().map(|v| json!(v)),
            ),
            ("locale", result.locale.map(|v| json!(v))),
            ("loginRequired", result.login_required.map(|v| json!(v))),
            ("mode", result.mode.map(|v| json!(v))),
            ("model", result.model.as_ref().map(|v| json!(v))),
            ("theme", result.theme.as_ref().map(|v| json!(v))),
            ("response", Some(json!(result.response))),
            (
                "resetSessionProjection",
                result.reset_session_projection.map(|v| json!(v)),
            ),
            (
                "restoredMessages",
                result.restored_messages.as_ref().map(|v| json!(v)),
            ),
            ("selection", result.selection.as_ref().map(selection_json)),
            ("sessionId", result.session_id.as_ref().map(|v| json!(v))),
            (
                "thoughtLevel",
                result.thought_level.value_ref().map(|v| json!(v)),
            ),
            ("traceId", result.trace_id.as_ref().map(|v| json!(v))),
            ("turnId", result.turn_id.as_ref().map(|v| json!(v))),
        ])
    }

    /// The models of an answer without their properties, which the probe leaves empty.
    fn without_properties(mut result: Value) -> Value {
        if let Some(models) = result.get_mut("modelOptions").and_then(Value::as_array_mut) {
            for model in models {
                model.as_object_mut().expect("a model").remove("properties");
            }
        }
        result
    }

    #[test]
    fn every_recorded_command_answers_and_calls_as_in_the_original() {
        let mut lines = RECORD.lines();
        let mut defaults: Map<String, Value> =
            serde_json::from_str(lines.next().expect("the defaults")).expect("JSON");
        defaults.insert("defaultGoal".to_string(), defaults["target"].clone());
        // The probe ran in UTC, `/dwf` writes the time of this machine (the lists of sessions and
        // checkpoints write UTC everywhere).
        const UPDATED_AT: i64 = 1_766_390_400_000;
        let updated = |zone: &Tz| format!("updated {}", format_updated_at(UPDATED_AT, zone));
        let (utc, local) = (updated(&Tz::utc()), updated(&Tz::local()));
        assert!(RECORD.contains(&utc), "{utc}");

        let mut commands = 0;
        let mut different = Vec::new();
        for line in lines {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row.get("input").is_none() {
                continue;
            }
            commands += 1;
            let mut values = defaults.clone();
            values.extend(present(&row["set"]).as_object().expect("values").clone());
            let fake = Arc::new(Fake {
                mode: Mutex::new(values["mode"].clone()),
                values,
                calls: Mutex::default(),
            });
            let mut app = application(&fake, &row["input"]);
            let mut deps = dependencies(&fake, Arc::new(app.clone()));
            for name in row["absent"].as_array().expect("names") {
                remove(&mut app, &mut deps, name.as_str().expect("a name"));
            }
            let app = Arc::new(app);
            let (first, created) = (app.clone(), app.clone());
            deps.get_app = Arc::new(move || Ok(first.clone()));
            if deps.new_app.is_some() {
                deps.new_app = method!(fake, "newApp", created.clone());
            }
            let resume = fake.clone();
            deps.resume_app = Arc::new(move |session| {
                resume.call("resumeApp", vec![json!(session)], || app.clone())
            });
            let answer = create_command_center(deps)(
                &parse(&row["input"]),
                &TuiSubmitOptions {
                    abort_signal: CancelToken::new(),
                    on_event: Some(Arc::new(|_| {})),
                    request_permission: None,
                },
            );
            let actual = match &answer {
                Ok(result) => json!({ "result": without_properties(result_json(result)) }),
                Err(message) => json!({ "error": message }),
            };
            let expected = match row.get("error") {
                Some(error) => json!({ "error": error }),
                None => json!({ "result": without_properties(present(&row["result"])) }),
            };
            let expected: Value =
                serde_json::from_str(&expected.to_string().replace(&utc, &local)).expect("JSON");
            let calls = fake.calls.lock().unwrap().clone();
            if actual != expected {
                different.push(format!(
                    "{}\n  port     {actual}\n  original {expected}",
                    row["input"]
                ));
            }
            if Value::Array(calls.clone()) != present(&row["calls"]) {
                different.push(format!(
                    "{}\n  port calls     {}\n  original calls {}",
                    row["input"],
                    json!(calls),
                    row["calls"]
                ));
            }
        }
        assert!(
            different.is_empty(),
            "{} differences, the first ones:\n{}",
            different.len(),
            different[..different.len().min(8)].join("\n")
        );
        assert_eq!(commands, 186);
    }

    #[test]
    fn a_login_with_a_key_is_never_in_the_history() {
        let mut rows = 0;
        for line in RECORD.lines().skip(1) {
            let row: Value = serde_json::from_str(line).expect("a row");
            let Some(args) = row.get("history").and_then(Value::as_str) else {
                continue;
            };
            rows += 1;
            let fake = Arc::new(Fake {
                values: Map::new(),
                mode: Mutex::default(),
                calls: Mutex::default(),
            });
            let app = Arc::new(application(&fake, &Value::Null));
            record_slash_command_in_history(
                &dependencies(&fake, app),
                &format!("/login {args}"),
                &SlashCommand {
                    args: args.to_string(),
                    name: Some(KnownSlashCommand::Login),
                    raw_name: "login".to_string(),
                },
            );
            let recorded = !fake.calls.lock().unwrap().is_empty();
            assert_eq!(json!(recorded), row["recorded"], "{args}");
        }
        assert_eq!(rows, 7);
    }
}
