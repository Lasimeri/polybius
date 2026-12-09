//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/index.ts` (325 lines): the list of
//! built-in tool entries in the original's order and `registerBuiltInTools` with its filters.
//!
//! The direct branch keeps the Glob and Grep tools; on the embedded-search branch
//! `register_built_in_tools` hides Glob and Grep and Bash's `find` and `grep` take over search.
//!
//! An entry whose handler file has no entry function yet stands at its place in the order as a
//! `#[cfg(any())]` line with `WAITS ON: <handler file>`.

use std::collections::HashSet;

use zc_contracts::JsonSchema;
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::eval_workflow_snippet::EVAL_WORKFLOW_SNIPPET_TOOL_NAME;
use zc_contracts::tools::fill_workflow_hole::FILL_WORKFLOW_HOLE_TOOL_NAME;
use zc_contracts::tools::get_workflow_run::GET_WORKFLOW_RUN_TOOL_NAME;
use zc_contracts::tools::list_models::LIST_MODELS_TOOL_NAME;
use zc_contracts::tools::list_saved_workflows::LIST_SAVED_WORKFLOWS_TOOL_NAME;
use zc_contracts::tools::list_workflow_runs::LIST_WORKFLOW_RUNS_TOOL_NAME;
use zc_contracts::tools::resolve_workflow_question::RESOLVE_WORKFLOW_QUESTION_TOOL_NAME;
use zc_contracts::tools::resume_workflow_run::RESUME_WORKFLOW_RUN_TOOL_NAME;
use zc_contracts::tools::save_workflow::SAVE_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::submit_result::SUBMIT_RESULT_TOOL_NAME;

use crate::tool::bash_timeout_policy::BashTimeoutPolicy;
use crate::tool::compat::is_subagent_dispatch_tool_name;
use crate::tool::handlers::agent::{
    agent_tool_entry, create_agent_tool_entry, create_task_tool_entry, task_tool_entry,
};
use crate::tool::handlers::ask_user_question::ask_user_question_tool_entry;
use crate::tool::handlers::bash::{
    CreateBashToolEntryOptions, bash_tool_entry, create_bash_tool_entry,
};
use crate::tool::handlers::edit::edit_tool_entry;
use crate::tool::handlers::glob::glob_tool_entry;
use crate::tool::handlers::grep::grep_tool_entry;
use crate::tool::handlers::plan_mode::{
    create_enter_plan_mode_tool_entry, enter_plan_mode_tool_entry, exit_plan_mode_tool_entry,
};
use crate::tool::handlers::plan_mode_prompts::EnterPlanModeDescriptionOptions;
use crate::tool::handlers::read::read_tool_entry;
use crate::tool::handlers::read_session_context::read_session_context_tool_entry;
use crate::tool::handlers::reply_to_channel::reply_to_channel_tool_entry;
use crate::tool::handlers::respond_to_coordinator::respond_to_coordinator_tool_entry;
use crate::tool::handlers::send_message::send_message_tool_entry;
use crate::tool::handlers::skill::skill_tool_entry;
use crate::tool::handlers::task_output::task_output_tool_entry;
use crate::tool::handlers::task_stop::task_stop_tool_entry;
use crate::tool::handlers::todo::{todo_read_tool_entry, todo_write_tool_entry};
use crate::tool::handlers::webfetch::web_fetch_tool_entry;
use crate::tool::handlers::write::write_tool_entry;
use crate::tool::registry::{ToolRegistry, ToolRegistryRegisterOptions};
use crate::tool::tool_visibility::create_tool_rule_name_set;
use crate::tool::types::ToolEntry;

/// `builtInTools`: the built-in entries, in the original's order. A function because a
/// `ToolEntry` holds closures and is built on demand; every call builds the same list.
pub fn built_in_tools() -> Vec<ToolEntry> {
    let mut tools: Vec<ToolEntry> = Vec::new();
    tools.push(crate::tool::handlers::tool_search::tool_search_tool_entry());
    tools.push(crate::tool::handlers::deferred_tool_call::deferred_tool_call_entry());
    // `extend`, not `push`: the gated lines above vanish when compiled, and clippy would ask
    // for `vec![..]`, which cannot hold a gated element.
    tools.extend([read_tool_entry(), write_tool_entry(), edit_tool_entry()]);
    // applyPatchToolEntry is commented out in the original.
    tools.push(bash_tool_entry());
    tools.push(glob_tool_entry());
    tools.push(grep_tool_entry());
    tools.push(web_fetch_tool_entry());
    tools.push(crate::tool::handlers::websearch::web_search_tool_entry());
    tools.push(todo_read_tool_entry());
    tools.push(todo_write_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/cron.rs (`cron_create_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::cron::cron_create_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/cron.rs (`cron_list_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::cron::cron_list_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/cron.rs (`cron_update_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::cron::cron_update_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/cron.rs (`cron_delete_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::cron::cron_delete_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/off_peak.rs (`off_peak_create_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::off_peak::off_peak_create_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/off_peak.rs (`off_peak_list_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::off_peak::off_peak_list_tool_entry());
    tools.push(enter_plan_mode_tool_entry());
    tools.push(exit_plan_mode_tool_entry());
    tools.push(ask_user_question_tool_entry());
    tools.push(send_message_tool_entry());
    tools.push(respond_to_coordinator_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/submit_result.rs (`submit_result_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::submit_result::submit_result_tool_entry());
    // The actor's escalation channel, the same shape as submit_result: registered when its
    // port is present (includeEscalate).
    // WAITS ON: crates/zc-core/src/tool/handlers/escalate.rs (`escalate_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::escalate::escalate_tool_entry());
    tools.push(task_output_tool_entry());
    tools.push(task_stop_tool_entry());
    tools.push(read_session_context_tool_entry());
    tools.push(reply_to_channel_tool_entry());
    tools.push(agent_tool_entry());
    tools.push(task_tool_entry());
    tools.push(skill_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/node_repl.rs (`js_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::node_repl::js_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/create_workflow.rs (`create_workflow_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::create_workflow::create_workflow_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/amend_workflow.rs (`amend_workflow_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::amend_workflow::amend_workflow_tool_entry());
    // Saved definitions: the write side is gated like CreateWorkflow (alwaysAsk).
    // WAITS ON: crates/zc-core/src/tool/handlers/save_workflow.rs (`save_workflow_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::save_workflow::save_workflow_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/eval_workflow_snippet.rs
    // (`eval_workflow_snippet_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::eval_workflow_snippet::eval_workflow_snippet_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/list_workflow_runs.rs
    // (`list_workflow_runs_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::list_workflow_runs::list_workflow_runs_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/get_workflow_run.rs (`get_workflow_run_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::get_workflow_run::get_workflow_run_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/resume_workflow_run.rs
    // (`resume_workflow_run_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::resume_workflow_run::resume_workflow_run_tool_entry());
    tools.push(
        crate::tool::handlers::resolve_workflow_question::resolve_workflow_question_tool_entry(),
    );
    // WAITS ON: crates/zc-core/src/tool/handlers/fill_workflow_hole.rs
    // (`fill_workflow_hole_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::fill_workflow_hole::fill_workflow_hole_tool_entry());
    // WAITS ON: crates/zc-core/src/tool/handlers/list_saved_workflows.rs
    // (`list_saved_workflows_tool_entry`).
    #[cfg(any())]
    tools.push(crate::tool::handlers::list_saved_workflows::list_saved_workflows_tool_entry());
    tools.push(crate::tool::handlers::list_models::list_models_tool_entry());
    // workflowToolEntry is commented out in the original.
    tools
}

/// `DYNAMIC_WORKFLOW_TOOL_NAMES`: the eleven tools not registered when the dynamic-workflow
/// rollout gate is closed. The old `Workflow` tool is not in the list.
const DYNAMIC_WORKFLOW_TOOL_NAMES: [&str; 11] = [
    CREATE_WORKFLOW_TOOL_NAME,
    AMEND_WORKFLOW_TOOL_NAME,
    SAVE_WORKFLOW_TOOL_NAME,
    LIST_SAVED_WORKFLOWS_TOOL_NAME,
    LIST_MODELS_TOOL_NAME,
    EVAL_WORKFLOW_SNIPPET_TOOL_NAME,
    LIST_WORKFLOW_RUNS_TOOL_NAME,
    GET_WORKFLOW_RUN_TOOL_NAME,
    RESUME_WORKFLOW_RUN_TOOL_NAME,
    RESOLVE_WORKFLOW_QUESTION_TOOL_NAME,
    FILL_WORKFLOW_HOLE_TOOL_NAME,
];

/// `isDynamicWorkflowToolName`: one of the workflow tools behind the rollout gate.
pub fn is_dynamic_workflow_tool_name(tool_name: &str) -> bool {
    DYNAMIC_WORKFLOW_TOOL_NAMES.contains(&tool_name)
}

/// `RegisterBuiltInToolsOptions`. Every flag keeps the original's three states (absent,
/// `true`, `false`): some filters test `!== true`, others `=== false`.
#[derive(Debug, Clone, Default)]
pub struct RegisterBuiltInToolsOptions {
    /// `bashTimeoutPolicy`.
    pub bash_timeout_policy: Option<BashTimeoutPolicy>,
    /// `includeSkill`: only an explicit `false` drops Skill.
    pub include_skill: Option<bool>,
    /// `includeAgent`.
    pub include_agent: Option<bool>,
    /// `includeSendMessage`.
    pub include_send_message: Option<bool>,
    /// `includeRespondToCoordinator`.
    pub include_respond_to_coordinator: Option<bool>,
    /// `includeSubmitResult`.
    pub include_submit_result: Option<bool>,
    /// `submitResultSchema`: present, submit_result is registered with the typed declaration
    /// (`{ result: <schema> }`); meaningful only with `include_submit_result`.
    pub submit_result_schema: Option<JsonSchema>,
    /// `includeEscalate`: the actor's escalation channel.
    pub include_escalate: Option<bool>,
    /// `includeWorkflow`.
    pub include_workflow: Option<bool>,
    /// `includeAutomation`.
    pub include_automation: Option<bool>,
    /// `includeOffPeak`.
    pub include_off_peak: Option<bool>,
    /// `includeDynamicWorkflow`: only an explicit `false` drops the dynamic-workflow tools.
    pub include_dynamic_workflow: Option<bool>,
    /// `includeNodeRepl`: node_repl (`js`) is off by default.
    pub include_node_repl: Option<bool>,
    /// `includeBrowserUse`.
    pub include_browser_use: Option<bool>,
    /// `embeddedSearchEnabled`.
    pub embedded_search_enabled: Option<bool>,
    /// `allowedTools`.
    pub allowed_tools: Option<Vec<String>>,
    /// `disallowedTools`.
    pub disallowed_tools: Option<Vec<String>>,
    /// `silentDuplicateWarnings`.
    pub silent_duplicate_warnings: Option<bool>,
}

/// `registerBuiltInTools(registry, options)`.
pub fn register_built_in_tools(registry: &dyn ToolRegistry, options: RegisterBuiltInToolsOptions) {
    let allowed_tools: Option<HashSet<&str>> = options
        .allowed_tools
        .as_ref()
        .map(|tools| tools.iter().map(String::as_str).collect());
    let disallowed_tools = create_tool_rule_name_set(options.disallowed_tools.as_deref());

    for entry in built_in_tools() {
        let name = entry.metadata.name.as_str();
        if options.embedded_search_enabled == Some(true) && (name == "Glob" || name == "Grep") {
            continue;
        }
        if let Some(allowed_tools) = &allowed_tools
            && !allowed_tools.contains(name)
        {
            continue;
        }
        if disallowed_tools
            .as_ref()
            .is_some_and(|disallowed| disallowed.contains(name))
        {
            continue;
        }
        if is_subagent_dispatch_tool_name(Some(name)) && options.include_agent != Some(true) {
            continue;
        }
        if name == "Skill" && options.include_skill == Some(false) {
            continue;
        }
        if name == "SendMessage" && options.include_send_message != Some(true) {
            continue;
        }
        if name == "RespondToCoordinator" && options.include_respond_to_coordinator != Some(true) {
            continue;
        }
        if name == "submit_result" && options.include_submit_result != Some(true) {
            continue;
        }
        if name == "escalate" && options.include_escalate != Some(true) {
            continue;
        }
        if name == "Workflow" && options.include_workflow != Some(true) {
            continue;
        }
        if (name == "CronCreate"
            || name == "CronList"
            || name == "CronUpdate"
            || name == "CronDelete")
            && options.include_automation != Some(true)
        {
            continue;
        }
        if (name == "OffPeakCreate" || name == "OffPeakList")
            && options.include_off_peak != Some(true)
        {
            continue;
        }
        if options.include_dynamic_workflow == Some(false) && is_dynamic_workflow_tool_name(name) {
            continue;
        }
        if name == "js" && options.include_node_repl != Some(true) {
            continue;
        }
        registry.register(
            resolve_built_in_tool_entry_for_branch(entry, &options),
            ToolRegistryRegisterOptions {
                silent_duplicate_warning: options.silent_duplicate_warnings,
            },
        );
    }
}

/// `resolveBuiltInToolEntryForBranch`: the entries whose declaration or description depends
/// on the options are rebuilt for them.
fn resolve_built_in_tool_entry_for_branch(
    entry: ToolEntry,
    options: &RegisterBuiltInToolsOptions,
) -> ToolEntry {
    if entry.metadata.name == "Bash" {
        return create_bash_tool_entry(CreateBashToolEntryOptions {
            bash_timeout_policy: options.bash_timeout_policy,
            embedded_search_enabled: options.embedded_search_enabled,
        });
    }
    if entry.metadata.name == SUBMIT_RESULT_TOOL_NAME && options.submit_result_schema.is_some() {
        // WAITS ON: crates/zc-core/src/tool/handlers/submit_result.rs
        // (`create_submit_result_tool_entry`). No submit_result entry is in the list until that
        // file exists, so this branch is not reached before then.
        #[cfg(any())]
        return crate::tool::handlers::submit_result::create_submit_result_tool_entry(
            options.submit_result_schema.clone().unwrap_or_default(),
        );
    }
    // The rollout gate also governs the descriptions of Agent and Task (their text points
    // workflow requests at CreateWorkflow); the same option as the registration filter.
    if entry.metadata.name == "Agent" {
        return create_agent_tool_entry(Some(options.include_dynamic_workflow != Some(false)));
    }
    if entry.metadata.name == "Task" {
        return create_task_tool_entry(Some(options.include_dynamic_workflow != Some(false)));
    }
    if entry.metadata.name == "EnterPlanMode" {
        return create_enter_plan_mode_tool_entry(EnterPlanModeDescriptionOptions {
            embedded_search_enabled: options.embedded_search_enabled,
        });
    }
    if entry.metadata.name == "js" {
        // WAITS ON: crates/zc-core/src/tool/handlers/node_repl.rs (`create_js_tool_entry`).
        // No js entry is in the list until that file exists.
        #[cfg(any())]
        return crate::tool::handlers::node_repl::create_js_tool_entry(
            crate::tool::handlers::node_repl::CreateJsToolEntryOptions {
                browser_use_enabled: options.include_browser_use == Some(true),
            },
        );
    }
    entry
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use zc_contracts::model::index::ModelToolContract;

    use super::*;
    use crate::tool::types::ToolMetadata;

    /// Records what `register` receives, like the probe's fake registry.
    #[derive(Default)]
    struct RecordingRegistry {
        seen: Mutex<Vec<(String, Option<bool>)>>,
    }

    impl ToolRegistry for RecordingRegistry {
        fn register(&self, entry: ToolEntry, options: ToolRegistryRegisterOptions) {
            self.seen.lock().unwrap().push((
                entry.metadata.name.clone(),
                options.silent_duplicate_warning,
            ));
        }
        fn unregister(&self, _name: &str) {}
        fn get(&self, _name: &str) -> Option<Arc<ToolEntry>> {
            None
        }
        fn has(&self, _name: &str) -> bool {
            false
        }
        fn list(&self) -> Vec<String> {
            Vec::new()
        }
        fn get_metadata(&self, _name: &str) -> Option<ToolMetadata> {
            None
        }
        fn to_contracts(&self) -> Vec<ModelToolContract> {
            Vec::new()
        }
    }

    /// The entries of the original's list that are gated in `built_in_tools` (their handler
    /// files have no entry function yet). The expected lists below are the probe's output with
    /// these names removed.
    const GATED: [&str; 18] = [
        "CronCreate",
        "CronList",
        "CronUpdate",
        "CronDelete",
        "OffPeakCreate",
        "OffPeakList",
        "submit_result",
        "escalate",
        "js",
        "CreateWorkflow",
        "AmendWorkflow",
        "SaveWorkflow",
        "EvalWorkflowSnippet",
        "ListWorkflowRuns",
        "GetWorkflowRun",
        "ResumeWorkflowRun",
        "FillWorkflowHole",
        "ListSavedWorkflows",
    ];

    fn present(probe_line: &str) -> Vec<String> {
        probe_line
            .split(',')
            .filter(|name| !name.is_empty() && !GATED.contains(name))
            .map(str::to_string)
            .collect()
    }

    fn strings(list: &[&str]) -> Option<Vec<String>> {
        Some(list.iter().map(|item| item.to_string()).collect())
    }

    fn run(options: RegisterBuiltInToolsOptions) -> Vec<(String, Option<bool>)> {
        let registry = RecordingRegistry::default();
        register_built_in_tools(&registry, options);
        registry.seen.into_inner().unwrap()
    }

    fn names(options: RegisterBuiltInToolsOptions) -> Vec<String> {
        run(options).into_iter().map(|(name, _)| name).collect()
    }

    /// lanes/t7/index_probe.ts, line `all`: the list in the original's order.
    #[test]
    fn the_list_keeps_the_original_order() {
        let all = "ToolSearch,DeferredToolCall,Read,Write,Edit,Bash,Glob,Grep,WebFetch,WebSearch,\
TodoRead,TodoWrite,CronCreate,CronList,CronUpdate,CronDelete,OffPeakCreate,OffPeakList,\
EnterPlanMode,ExitPlanMode,AskUserQuestion,SendMessage,RespondToCoordinator,submit_result,\
escalate,TaskOutput,TaskStop,ReadSessionContext,ReplyToChannel,Agent,Task,Skill,js,\
CreateWorkflow,AmendWorkflow,SaveWorkflow,EvalWorkflowSnippet,ListWorkflowRuns,GetWorkflowRun,\
ResumeWorkflowRun,ResolveWorkflowQuestion,FillWorkflowHole,ListSavedWorkflows,ListModels";
        let got: Vec<String> = built_in_tools()
            .into_iter()
            .map(|entry| entry.metadata.name)
            .collect();
        assert_eq!(got, present(all));
        assert_eq!(got.len(), 26);
    }

    /// lanes/t7/index_probe.ts, lines `default` to `silent`: the names the registry receives.
    #[test]
    fn the_filters_pass_the_names_of_the_original() {
        let default = "ToolSearch,DeferredToolCall,Read,Write,Edit,Bash,Glob,Grep,WebFetch,\
WebSearch,TodoRead,TodoWrite,EnterPlanMode,ExitPlanMode,AskUserQuestion,TaskOutput,TaskStop,\
ReadSessionContext,ReplyToChannel,Skill,CreateWorkflow,AmendWorkflow,SaveWorkflow,\
EvalWorkflowSnippet,ListWorkflowRuns,GetWorkflowRun,ResumeWorkflowRun,ResolveWorkflowQuestion,\
FillWorkflowHole,ListSavedWorkflows,ListModels";
        assert_eq!(
            names(RegisterBuiltInToolsOptions::default()),
            present(default)
        );

        let everything = "ToolSearch,DeferredToolCall,Read,Write,Edit,Bash,Glob,Grep,WebFetch,\
WebSearch,TodoRead,TodoWrite,CronCreate,CronList,CronUpdate,CronDelete,OffPeakCreate,\
OffPeakList,EnterPlanMode,ExitPlanMode,AskUserQuestion,SendMessage,RespondToCoordinator,\
submit_result,escalate,TaskOutput,TaskStop,ReadSessionContext,ReplyToChannel,Agent,Task,Skill,\
js,CreateWorkflow,AmendWorkflow,SaveWorkflow,EvalWorkflowSnippet,ListWorkflowRuns,\
GetWorkflowRun,ResumeWorkflowRun,ResolveWorkflowQuestion,FillWorkflowHole,ListSavedWorkflows,\
ListModels";
        let all_on = RegisterBuiltInToolsOptions {
            include_agent: Some(true),
            include_send_message: Some(true),
            include_respond_to_coordinator: Some(true),
            include_submit_result: Some(true),
            include_escalate: Some(true),
            include_workflow: Some(true),
            include_automation: Some(true),
            include_off_peak: Some(true),
            include_node_repl: Some(true),
            ..Default::default()
        };
        assert_eq!(names(all_on), present(everything));

        let embedded = "ToolSearch,DeferredToolCall,Read,Write,Edit,Bash,WebFetch,WebSearch,\
TodoRead,TodoWrite,EnterPlanMode,ExitPlanMode,AskUserQuestion,TaskOutput,TaskStop,\
ReadSessionContext,ReplyToChannel,CreateWorkflow,AmendWorkflow,SaveWorkflow,\
EvalWorkflowSnippet,ListWorkflowRuns,GetWorkflowRun,ResumeWorkflowRun,ResolveWorkflowQuestion,\
FillWorkflowHole,ListSavedWorkflows,ListModels";
        let embedded_no_skill = RegisterBuiltInToolsOptions {
            embedded_search_enabled: Some(true),
            include_skill: Some(false),
            ..Default::default()
        };
        assert_eq!(names(embedded_no_skill), present(embedded));

        let allowed = RegisterBuiltInToolsOptions {
            allowed_tools: strings(&["Read", "Bash", "Agent", "Skill", "Grep", "Nope"]),
            include_agent: Some(true),
            ..Default::default()
        };
        assert_eq!(names(allowed), present("Read,Bash,Grep,Agent,Skill"));

        let disallowed = "ToolSearch,DeferredToolCall,Read,Glob,Grep,WebFetch,WebSearch,TodoRead,\
TodoWrite,EnterPlanMode,ExitPlanMode,AskUserQuestion,TaskOutput,TaskStop,ReadSessionContext,\
ReplyToChannel,Agent,Skill,CreateWorkflow,AmendWorkflow,SaveWorkflow,EvalWorkflowSnippet,\
ListWorkflowRuns,GetWorkflowRun,ResumeWorkflowRun,ResolveWorkflowQuestion,FillWorkflowHole,\
ListSavedWorkflows,ListModels";
        let rules = RegisterBuiltInToolsOptions {
            disallowed_tools: strings(&["Bash(git:*)", "Edit", " Write ", "Task"]),
            include_agent: Some(true),
            ..Default::default()
        };
        assert_eq!(names(rules), present(disallowed));

        let dwf_off = "ToolSearch,DeferredToolCall,Read,Write,Edit,Bash,Glob,Grep,WebFetch,\
WebSearch,TodoRead,TodoWrite,EnterPlanMode,ExitPlanMode,AskUserQuestion,SendMessage,TaskOutput,\
TaskStop,ReadSessionContext,ReplyToChannel,Agent,Task,Skill";
        let gate_closed = RegisterBuiltInToolsOptions {
            include_dynamic_workflow: Some(false),
            include_agent: Some(true),
            include_send_message: Some(true),
            ..Default::default()
        };
        assert_eq!(names(gate_closed), present(dwf_off));

        let empty_lists = RegisterBuiltInToolsOptions {
            allowed_tools: Some(Vec::new()),
            disallowed_tools: Some(Vec::new()),
            silent_duplicate_warnings: Some(true),
            ..Default::default()
        };
        assert!(run(empty_lists).is_empty());
    }

    /// lanes/t7/index_probe.ts, lines `default` (`undefined`) and `silent` (`true`): the
    /// registration option is the caller's flag as given.
    #[test]
    fn the_silent_flag_reaches_every_registration() {
        let silent = RegisterBuiltInToolsOptions {
            allowed_tools: strings(&["Read", "Edit"]),
            silent_duplicate_warnings: Some(true),
            ..Default::default()
        };
        assert_eq!(
            run(silent),
            vec![
                ("Read".to_string(), Some(true)),
                ("Edit".to_string(), Some(true))
            ]
        );
        assert!(
            run(RegisterBuiltInToolsOptions::default())
                .iter()
                .all(|(_, flag)| flag.is_none())
        );
    }

    /// lanes/t7/index_probe.ts, line `dyn`.
    #[test]
    fn the_dynamic_workflow_names() {
        let got: Vec<bool> = ["CreateWorkflow", "ListModels", "Workflow", "Agent"]
            .iter()
            .map(|name| is_dynamic_workflow_tool_name(name))
            .collect();
        assert_eq!(got, vec![true, true, false, false]);
    }
}
