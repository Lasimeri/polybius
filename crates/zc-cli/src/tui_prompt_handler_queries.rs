//! Port of `apps/zcode-cli/packages/cli/src/tui-prompt-handler-queries.ts` (78 lines): the questions
//! of the interface that take the app of the moment and hand its answer on. The original keeps them
//! out of `tui-prompt-handler.ts` for the length of that file alone.
//!
//! Differences from the TypeScript:
//! - RECORDED DEVIATION, by the owner's decision against account features: `loginRequired` is always
//!   false. The original sets it where no model of the list can be used, and so tells the user in
//!   this place that none is usable; here the list alone says it.
//! - The original hands on whole objects. Here four of them change their type: the state of an MCP
//!   server has the five members that `CommandCenterMcpStatus` declares in both programs, and the
//!   other four of the interface's type (the kind of a failure, the request of the server, the
//!   protocol's era, the authorization) are none; the summary of a workflow run and its replayed
//!   progress lose what the interface's type does not declare; so does a recalled input its model.
//! - A state or a transport of an MCP server is a text in `CommandCenterMcpStatus`. One that the
//!   interface does not know is an error, which the original cannot meet.
//!
//! Nothing in the program calls this file until `tui_prompt_handler.rs` is ported.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::Value;
use zc_contracts::events::session_events::DynamicWorkflowRunProgressPayload;
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunLifecycleStatus, DynamicWorkflowRunSessionSummary,
    DynamicWorkflowRunStopReason,
};
use zc_contracts::interfaces::mcp_port::McpServerStatus;
use zc_shared::zcode_protocol::index::{ZCodeSessionEndedSubagents, ZCodeSessionSubagentsResult};
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;
use zc_tui::types::{
    TuiRecalledInput, TuiSessionMetadata, TuiWorkflowRunSummary, TuiWorkflowRunSummaryStatus,
    TuiWorkflowRunSummaryStopReason,
};

use crate::command_center::effort_options::list_app_effort_options;
use crate::command_center::types::{
    Ask, CommandCenterApp, CommandCenterMcpStatus, CommandCenterModelOption,
};
use crate::tui_command_state::TuiPromptHandler;

/// `readTuiSessionMetadata`.
pub fn read_tui_session_metadata(app: &CommandCenterApp) -> Result<TuiSessionMetadata, String> {
    let model_options = models_of(app)?;
    Ok(TuiSessionMetadata {
        locale: app.locale(),
        model: app.model(),
        theme: app.theme(),
        thought_level: app.thought_level(),
        model_options: Some(model_options),
        effort_options: Some(list_app_effort_options(app)?.unwrap_or_default()),
        login_required: Some(false),
    })
}

/// `attachTuiAppQueries`: gives `submit_prompt` its nine questions. Each asks `get_app` anew.
pub fn attach_tui_app_queries(
    submit_prompt: &mut TuiPromptHandler,
    get_app: Ask<CommandCenterApp>,
) {
    let app = Arc::clone(&get_app);
    submit_prompt.read_subagents = Some(Arc::new(move |input| match &app()?.read_subagents {
        Some(read) => read(input),
        None => Ok(ZCodeSessionSubagentsResult {
            revision: 0,
            child_session_ids: Vec::new(),
            running: Vec::new(),
            ended: ZCodeSessionEndedSubagents {
                total: 0,
                items: Vec::new(),
                next_cursor: None,
            },
        }),
    }));
    let app = Arc::clone(&get_app);
    submit_prompt.read_subagent_transcript = Some(Arc::new(move |child_session_id| {
        match &app()?.read_subagent_transcript {
            Some(read) => read(child_session_id),
            None => Err("Subagent transcript is unavailable.".to_owned()),
        }
    }));
    let app = Arc::clone(&get_app);
    submit_prompt.recall_previous_input = Some(Arc::new(move |skip| {
        let app = app()?;
        let Some(recall) = &app.recall_previous_input_history else {
            return Ok(None);
        };
        let skip = skip.map(|skip| i64::try_from(skip).unwrap_or(i64::MAX));
        Ok(recall(skip)?.map(|input| TuiRecalledInput {
            attachments: input.attachments,
            text: input.text,
        }))
    }));

    let app = Arc::clone(&get_app);
    submit_prompt.get_session_metadata = Some(Arc::new(move || read_tui_session_metadata(&app()?)));

    let app = Arc::clone(&get_app);
    submit_prompt.list_model_options = Some(Arc::new(move || models_of(&app()?)));

    let app = Arc::clone(&get_app);
    submit_prompt.list_effort_options = Some(Arc::new(move || {
        Ok(list_app_effort_options(&app()?)?.unwrap_or_default())
    }));

    let app = Arc::clone(&get_app);
    submit_prompt.list_mcp_servers = Some(Arc::new(move || {
        let servers = match &app()?.list_mcp_servers {
            Some(list) => list()?,
            None => Vec::new(),
        };
        let shown = servers
            .into_iter()
            .map(|(name, status)| Ok((name, mcp_server_status(status)?)));
        shown.collect()
    }));

    let app = Arc::clone(&get_app);
    submit_prompt.list_workflow_runs = Some(Arc::new(move || {
        // The summaries of the session. The server gives them with the last changed first; the
        // reader does not sort them again.
        let runs = match &app()?.list_dynamic_workflow_runs {
            Some(list) => list(None)?,
            None => Vec::new(),
        };
        Ok(runs.into_iter().map(workflow_run_summary).collect())
    }));

    submit_prompt.replay_workflow_runs = Some(Arc::new(move |exclude_run_ids| {
        // The same chain as the cold start of protocol v4: the journal, then the payload of the
        // live progress, then the mirror's shared reducer.
        let events = match &get_app()?.replay_dynamic_workflow_runs {
            Some(replay) => replay(exclude_run_ids.clone())?,
            None => Vec::new(),
        };
        Ok(events.into_iter().map(progress_envelope).collect())
    }));
}

/// `(await app.listModels?.()) ?? []`.
fn models_of(app: &CommandCenterApp) -> Result<Vec<CommandCenterModelOption>, String> {
    app.list_models
        .as_ref()
        .map_or(Ok(Vec::new()), |list| list())
}

/// The five members that both types have.
fn mcp_server_status(status: CommandCenterMcpStatus) -> Result<McpServerStatus, String> {
    fn known<T: DeserializeOwned>(text: String) -> Result<T, String> {
        serde_json::from_value(Value::String(text)).map_err(|error| error.to_string())
    }
    Ok(McpServerStatus {
        status: known(status.status)?,
        transport: known(status.transport)?,
        tool_count: status.tool_count,
        updated_at: status.updated_at,
        error: status.error,
        failure_kind: None,
        server_request_id: None,
        protocol_era: None,
        authorization: None,
    })
}

fn workflow_run_summary(run: DynamicWorkflowRunSessionSummary) -> TuiWorkflowRunSummary {
    TuiWorkflowRunSummary {
        run_id: run.run_id,
        tool_call_id: run.tool_call_id,
        status: match run.status {
            DynamicWorkflowRunLifecycleStatus::Completed => TuiWorkflowRunSummaryStatus::Completed,
            DynamicWorkflowRunLifecycleStatus::Errored => TuiWorkflowRunSummaryStatus::Errored,
            DynamicWorkflowRunLifecycleStatus::Pending => TuiWorkflowRunSummaryStatus::Pending,
            DynamicWorkflowRunLifecycleStatus::Running => TuiWorkflowRunSummaryStatus::Running,
            DynamicWorkflowRunLifecycleStatus::Stopped => TuiWorkflowRunSummaryStatus::Stopped,
        },
        stop_reason: run.stop_reason.map(|reason| match reason {
            DynamicWorkflowRunStopReason::User => TuiWorkflowRunSummaryStopReason::User,
            DynamicWorkflowRunStopReason::Model => TuiWorkflowRunSummaryStopReason::Model,
            DynamicWorkflowRunStopReason::Provider => TuiWorkflowRunSummaryStopReason::Provider,
            DynamicWorkflowRunStopReason::Interrupted => {
                TuiWorkflowRunSummaryStopReason::Interrupted
            }
            DynamicWorkflowRunStopReason::Superseded => TuiWorkflowRunSummaryStopReason::Superseded,
        }),
        label: run.label,
        updated_at: run.updated_at.map(|at| at as f64),
        resumable: Some(run.resumable),
    }
}

fn progress_envelope(event: DynamicWorkflowRunProgressPayload) -> WorkflowRunProgressEnvelope {
    WorkflowRunProgressEnvelope {
        run_id: Some(event.run_id),
        tool_call_id: event.tool_call_id,
        sequence: Some(event.sequence as f64),
        event_type: Some(event.event_type),
        payload: Some(Value::Object(event.payload)),
        actor_session_id: event.actor_session_id,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fmt::Debug;
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::config::index::{SupportedLocale, UiThemePreference};
    use zc_contracts::events::session_events::DynamicWorkflowRunProgressPayload;
    use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSessionSummary;
    use zc_shared::zcode_protocol::index::ZCodeSessionSubagentsResult;
    use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;
    use zc_tui::types::{
        TuiEffortOption, TuiPrompt, TuiReadSubagentsInput, TuiRecalledInput,
        TuiSubagentTranscriptSnapshot, TuiWorkflowRunSummary,
    };

    use super::*;
    use crate::command_center::types::{CommandCenterMcpStatus, CommandCenterModelOption};

    /// The app of the moment; `None` is an app that cannot be had.
    type Moment = Arc<Mutex<Option<CommandCenterApp>>>;

    fn parse<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("a fixture of the type")
    }

    fn bare_app() -> CommandCenterApp {
        CommandCenterApp::new(
            "session".to_owned(),
            "trace".to_owned(),
            Arc::new(|_, _| Err("not asked".to_owned())),
            Arc::new(|_| Err("not asked".to_owned())),
        )
    }

    fn handler(moment: &Moment) -> TuiPromptHandler {
        let mut handler = TuiPromptHandler {
            submit: Arc::new(|_, _| Err("not asked".to_owned())),
            close: None,
            get_session_metadata: None,
            list_effort_options: None,
            list_mcp_servers: None,
            read_subagents: None,
            read_subagent_transcript: None,
            list_workflow_runs: None,
            replay_workflow_runs: None,
            get_main_session_id: None,
            list_model_options: None,
            recall_previous_input: None,
            send_input: None,
            set_mode: None,
            subscribe_session_events: None,
        };
        let moment = Arc::clone(moment);
        let get_app = move || {
            let app = moment.lock().unwrap_or_else(|p| p.into_inner());
            app.clone().ok_or_else(|| "no app".to_owned())
        };
        attach_tui_app_queries(&mut handler, Arc::new(get_app));
        handler
    }

    /// Every model of it carries a reason why it cannot be used.
    fn model() -> CommandCenterModelOption {
        parse(json!({
            "ref": { "providerId": "p", "modelId": "m" },
            "label": "M",
            "disabledReason": "no key",
            "properties": {
                "inputFormat": {
                    "supportsText": true, "supportsImage": false, "supportsVideo": false,
                    "supportsAudio": false, "supportsPdf": false
                },
                "outputFormat": { "supportsText": true }
            }
        }))
    }

    fn subagents(revision: u64) -> ZCodeSessionSubagentsResult {
        parse(json!({
            "revision": revision, "childSessionIds": [], "running": [],
            "ended": { "total": 0, "items": [] }
        }))
    }

    fn transcript() -> TuiSubagentTranscriptSnapshot {
        parse(json!({
            "sessionId": "child", "sequenceNumber": 3, "messages": [], "events": [],
            "replayMessageIds": ["one"]
        }))
    }

    fn mcp(status: &str) -> CommandCenterMcpStatus {
        CommandCenterMcpStatus {
            error: Some("refused".to_owned()),
            status: status.to_owned(),
            tool_count: 4,
            transport: "sse".to_owned(),
            updated_at: "then".to_owned(),
        }
    }

    /// One run for each state, with the reason of the same place; the first has neither the
    /// optional members nor a reason.
    fn runs() -> Vec<Value> {
        let states = ["pending", "completed", "errored", "running", "stopped"];
        let reasons = ["user", "model", "provider", "interrupted", "superseded"];
        let mut runs = vec![json!({ "runId": "bare", "status": "running", "resumable": false })];
        for (status, reason) in states.into_iter().zip(reasons) {
            runs.push(json!({
                "runId": status, "toolCallId": "call", "label": "L", "updatedAt": 5,
                "status": status, "stopReason": reason, "resumable": true
            }));
        }
        runs
    }

    fn progress() -> Value {
        json!({
            "runId": "run", "toolCallId": "call", "sequence": 7, "eventType": "node-settled",
            "payload": { "b": 1, "a": [2] }, "actorSessionId": "actor"
        })
    }

    /// An app that has every member; what its functions are given goes into `asked`.
    fn full_app(asked: &Arc<Mutex<Vec<String>>>) -> CommandCenterApp {
        let mut app = bare_app();
        let tell = {
            let asked = Arc::clone(asked);
            move |line: String| asked.lock().unwrap_or_else(|p| p.into_inner()).push(line)
        };
        app.get_locale = Some(Arc::new(|| Some(SupportedLocale::EnUs)));
        app.get_model = Some(Arc::new(|| Some("p/m".to_owned())));
        app.get_theme = Some(Arc::new(|| Some(UiThemePreference::Light)));
        app.get_thought_level = Some(Arc::new(|| Some("high".to_owned())));
        app.list_models = Some(Arc::new(|| Ok(vec![model()])));
        app.list_thought_levels = Some(Arc::new(|| Ok(vec!["high".to_owned()])));
        let told = tell.clone();
        app.read_subagents = Some(Arc::new(move |input| {
            told(format!("{:?} {:?}", input.ended_cursor, input.ended_limit));
            Ok(subagents(9))
        }));
        let told = tell.clone();
        app.read_subagent_transcript = Some(Arc::new(move |child| {
            told(child.to_owned());
            Ok(transcript())
        }));
        let told = tell.clone();
        app.recall_previous_input_history = Some(Arc::new(move |skip| {
            told(format!("{skip:?}"));
            Ok(Some(TuiPrompt {
                text: "earlier".to_owned(),
                attachments: Some(vec![parse(json!({ "type": "file", "path": "a" }))]),
                model_selection: Some(model().ref_),
            }))
        }));
        app.list_mcp_servers = Some(Arc::new(|| {
            Ok(vec![
                ("z".to_owned(), mcp("untrusted")),
                ("a".to_owned(), mcp("failed")),
            ])
        }));
        let told = tell.clone();
        app.list_dynamic_workflow_runs = Some(Arc::new(move |limit| {
            told(format!("{limit:?}"));
            let mut runs = runs();
            runs[1]["resumedFrom"] = json!("older");
            runs[1]["failureMessage"] = json!("text");
            Ok(runs
                .into_iter()
                .map(parse)
                .collect::<Vec<DynamicWorkflowRunSessionSummary>>())
        }));
        app.replay_dynamic_workflow_runs = Some(Arc::new(move |held: HashSet<String>| {
            tell(format!("{held:?}"));
            let mut payload = progress();
            payload["truncated"] = json!(true);
            payload["launchInputId"] = json!("input");
            Ok(vec![parse::<DynamicWorkflowRunProgressPayload>(payload)])
        }));
        app
    }

    /// What the nine questions answer, each as a text of its value or `not attached`.
    fn answers(handler: &TuiPromptHandler) -> Vec<(&'static str, String)> {
        fn text<T: Debug>(answer: Option<Result<T, String>>) -> String {
            answer.map_or_else(|| "not attached".to_owned(), |answer| format!("{answer:?}"))
        }
        let page = TuiReadSubagentsInput {
            ended_cursor: Some("cursor".to_owned()),
            ended_limit: Some(2),
        };
        let held = HashSet::from(["held".to_owned()]);
        let servers = handler.list_mcp_servers.as_ref().map(|ask| {
            ask().and_then(|servers| {
                let servers: Vec<_> = servers.into_iter().collect();
                serde_json::to_value(servers).map_err(|error| error.to_string())
            })
        });
        let subagents = handler.read_subagents.as_ref().map(|ask| ask(&page));
        let child = handler
            .read_subagent_transcript
            .as_ref()
            .map(|ask| ask("child"));
        let recalled = handler
            .recall_previous_input
            .as_ref()
            .map(|ask| ask(Some(6)));
        let metadata = handler.get_session_metadata.as_ref().map(|ask| ask());
        let models = handler.list_model_options.as_ref().map(|ask| ask());
        let efforts = handler.list_effort_options.as_ref().map(|ask| ask());
        let runs = handler.list_workflow_runs.as_ref().map(|ask| ask());
        let replay = handler.replay_workflow_runs.as_ref().map(|ask| ask(&held));
        vec![
            ("subagents", text(subagents)),
            ("transcript", text(child)),
            ("recalled", text(recalled)),
            ("metadata", text(metadata)),
            ("models", text(models)),
            ("efforts", text(efforts)),
            ("servers", text(servers)),
            ("runs", text(runs)),
            ("replay", text(replay)),
        ]
    }

    fn ok<T: Debug>(value: T) -> String {
        format!("{:?}", Ok::<T, String>(value))
    }

    /// The nine questions over one handler while the app of the moment changes: no app, an app
    /// without a member, an app with all of them, and one whose answers cannot be handed on.
    #[test]
    fn the_questions_go_to_the_app_of_the_moment() {
        let moment = Moment::default();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let handler = handler(&moment);
        let set = |app| *moment.lock().unwrap_or_else(|p| p.into_inner()) = app;
        let mut wrong = Vec::new();
        let mut compare = |case: &str, owed: &[(&str, String)]| {
            let shown = answers(&handler);
            for (name, owed) in owed {
                let answer = shown.iter().find(|(shown, _)| shown == name);
                if answer.map(|(_, answer)| answer) != Some(owed) {
                    wrong.push(format!("{case}: {name}"));
                }
            }
        };

        let lost = answers(&handler).into_iter().map(|(name, _)| name);
        let lost: Vec<_> = lost
            .map(|name| (name, "Err(\"no app\")".to_owned()))
            .collect();
        compare("no app", &lost);

        set(Some(bare_app()));
        let nothing = TuiSessionMetadata {
            model_options: Some(Vec::new()),
            effort_options: Some(Vec::new()),
            login_required: Some(false),
            ..TuiSessionMetadata::default()
        };
        let unavailable = Err::<(), _>("Subagent transcript is unavailable.".to_owned());
        let empty = [
            ("subagents", ok(subagents(0))),
            ("transcript", format!("{unavailable:?}")),
            ("recalled", ok(None::<TuiRecalledInput>)),
            ("metadata", ok(nothing)),
            ("models", ok(Vec::<CommandCenterModelOption>::new())),
            ("efforts", ok(Vec::<TuiEffortOption>::new())),
            ("servers", ok(json!([]))),
            ("runs", ok(Vec::<TuiWorkflowRunSummary>::new())),
            ("replay", ok(Vec::<WorkflowRunProgressEnvelope>::new())),
        ];
        compare("an app without a member", &empty);

        set(Some(full_app(&asked)));
        let high = TuiEffortOption {
            id: "high".to_owned(),
            label: "high".to_owned(),
            description: None,
        };
        let metadata = TuiSessionMetadata {
            locale: Some(SupportedLocale::EnUs),
            model: Some("p/m".to_owned()),
            theme: Some(UiThemePreference::Light),
            thought_level: Some("high".to_owned()),
            model_options: Some(vec![model()]),
            effort_options: Some(vec![high.clone()]),
            login_required: Some(false),
        };
        let recalled = TuiRecalledInput {
            text: "earlier".to_owned(),
            attachments: Some(vec![parse(json!({ "type": "file", "path": "a" }))]),
        };
        let server = |status: &str| {
            json!({
                "status": status, "transport": "sse", "toolCount": 4, "updatedAt": "then",
                "error": "refused"
            })
        };
        let runs: Vec<TuiWorkflowRunSummary> = runs().into_iter().map(parse).collect();
        let whole = [
            ("subagents", ok(subagents(9))),
            ("transcript", ok(transcript())),
            ("recalled", ok(Some(recalled))),
            ("metadata", ok(metadata)),
            ("models", ok(vec![model()])),
            ("efforts", ok(vec![high])),
            (
                "servers",
                ok(json!([["z", server("untrusted")], ["a", server("failed")]])),
            ),
            ("runs", ok(runs)),
            (
                "replay",
                ok(vec![parse::<WorkflowRunProgressEnvelope>(progress())]),
            ),
        ];
        compare("an app with all members", &whole);
        let given = [
            "Some(\"cursor\") Some(2)",
            "child",
            "Some(6)",
            "None",
            "{\"held\"}",
        ];
        let mut told = asked.lock().unwrap_or_else(|p| p.into_inner()).clone();
        told.sort();
        let mut given = given.map(str::to_owned).to_vec();
        given.sort();
        let given_on = told == given;

        let mut broken = bare_app();
        broken.list_models = Some(Arc::new(|| Err("models".to_owned())));
        broken.list_mcp_servers = Some(Arc::new(|| Ok(vec![("a".to_owned(), mcp("resting"))])));
        set(Some(broken));
        let failed = "Err(\"models\")".to_owned();
        compare(
            "a list that fails",
            &[("metadata", failed.clone()), ("models", failed)],
        );
        let servers = answers(&handler).swap_remove(6).1;
        if !servers.starts_with("Err(\"unknown variant") {
            wrong.push("a state that nobody knows".to_owned());
        }
        if !given_on {
            wrong.push("what the app was given".to_owned());
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }
}
