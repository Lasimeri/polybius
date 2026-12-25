//! `chat_tools`: the tool set the chat screen offers the model and the path a tool call takes to
//! a ported handler of zc-core.
//!
//! A tool is a `zc_core::tool::types::ToolEntry` (its contract, metadata, handler, input checks
//! and model content formatter, as ZCodium's registry holds it). [`ChatTools`] keeps the entries
//! of the session, offers them in ZCodium's provider-visible order with the descriptor of the
//! current model (`resolveModelContract`), and executes a call the way the executor's call runner
//! does: registry lookup, cancellation check, input validation against the tool's schema, the
//! tool's own input check, the permission gate, the handler, the model content (an empty result
//! becomes `(<tool> completed with no output)`), and the error texts the model reads.
//!
//! The tools: Read, Write, Edit, the command lane's Bash, Glob, Grep, then TodoRead, TodoWrite,
//! AskUserQuestion, EnterPlanMode, ExitPlanMode (their handlers get the session's todo list and
//! mode switch), then the built-in memory's tools.
//!
//! The permission gate is a seam ([`ToolPermissionGate`]): [`SessionGate`] makes ZCodium's
//! decision in the session's mode (the ported permission service), and a call that asks goes to
//! the [`ApprovalPrompter`] (the screen's approval or question panel, `chat_approval`); an answer
//! that changes the input ([`ToolPermissionAnswer::Modify`], AskUserQuestion's answers) runs the
//! handler with the changed input. Not carried yet:
//! hooks, the result budget's artifact
//! persistence and truncation (the Read handler caps its own output), tool timeouts (the Read
//! handler is bounded by the file size), concurrent scheduling (calls run one after the other, in
//! the order the model sent them, which is the order of ZCodium's non-concurrent batches).

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use zc_aisdk::tools::{ToolSet, tool};
use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::context_source_port::ResolvedUserInstructions;
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponsePort;
use zc_contracts::interfaces::permission_port::{
    PermissionApprovalMode, PermissionBrokerReasonSource, PermissionOptionsPolicy,
};
use zc_contracts::interfaces::session_port::{CollaborationMode, RiskLevel};
use zc_contracts::interfaces::shared::create_turn_id;
use zc_contracts::interfaces::subagent_port::SubagentPort;
use zc_contracts::model::index::{ModelMessageContent, model_message_content_to_text};
use zc_contracts::tools::contract::ToolSideEffectScope;
use zc_contracts::tools::respond_to_coordinator::RESPOND_TO_COORDINATOR_TOOL_NAME;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tracing::tracer::{
    CreateChildTraceContextOptions, CreateRootTraceContextOptions, TraceContext,
    create_child_trace_context, create_root_trace_context,
};
use zc_core::permission::service::{PermissionBehavior, PermissionContext};
use zc_core::subagent::interaction_origin::SubagentInteractionOriginContext;
use zc_core::tool::executor::permission_capability::resolve_runtime_permission_capability;
use zc_core::tool::executor::result_display::create_tool_result_display;
use zc_core::tool::executor::result_display::on_executor::{
    CreateToolResultDisplayOptions, create_tool_result_display_with,
};
use zc_core::tool::executor::turn_control::{
    with_plan_exit_denied_turn_stop, with_workflow_refine_denied_follow_up,
};
use zc_core::tool::handlers::agent::create_agent_tool_entry;
use zc_core::tool::handlers::ask_user_question::ask_user_question_tool_entry;
use zc_core::tool::handlers::bash::resolve_bash_permission_capability;
use zc_core::tool::handlers::bash_model_content::is_bash_output_provider_error;
use zc_core::tool::handlers::edit::edit_tool_entry;
use zc_core::tool::handlers::plan_mode::{
    create_enter_plan_mode_tool_entry, exit_plan_mode_tool_entry,
};
use zc_core::tool::handlers::plan_mode_prompts::EnterPlanModeDescriptionOptions;
use zc_core::tool::handlers::read::read_tool_entry;
use zc_core::tool::handlers::read_session_context::read_session_context_tool_entry;
use zc_core::tool::handlers::reply_to_channel::reply_to_channel_tool_entry;
use zc_core::tool::handlers::respond_to_coordinator::respond_to_coordinator_tool_entry;
use zc_core::tool::handlers::send_message::send_message_tool_entry;
use zc_core::tool::handlers::skill::skill_tool_entry;
use zc_core::tool::handlers::todo::{todo_read_tool_entry, todo_write_tool_entry};
use zc_core::tool::handlers::webfetch::web_fetch_tool_entry;
use zc_core::tool::handlers::write::write_tool_entry;
use zc_core::tool::provider_visible_order::order_provider_visible_tool_contracts;
use zc_core::tool::registry::tool_description_for_provider;
use zc_core::tool::types::{
    ExecutableToolCall, ToolEntry, ToolEventEmitter, ToolExecutionContext, ToolExecutionError,
    ToolExecutionFollowUpUserInput, ToolExecutionModelContext, ToolExecutionResult,
    ToolExecutionTurnControl, ToolHandlerFailure, ToolInputValidationContext,
    ToolInputValidationResult, ToolMetadata, ToolModelPort, ToolRuntimePermissionCapability,
    ToolRuntimePermissionCapabilityContext, ToolRuntimeScope,
};
use zc_rt::CancelToken;
use zc_schema::issue::{Issue, IssueCode, PathSegment};
use zc_tui::app_model::{ToolPartStatus, ToolResultDisplay, ToolTranscriptPart};
use zc_tui::app_tool_diff_display::format_file_diff_display;
use zc_tui::app_tool_transcript::{ToolPartPatch, build_tool_transcript_projection};

use crate::chat_parts::{ModelToolResult, ToolCall};
use crate::chat_session::ChatSession;
use crate::chat_store::{ToolPermissionStep, ToolResultFields};
use crate::chat_tools_exec::{take_handler_telemetry, tool_performance};
use zc_core::tool::executor::result_serialization::serialize_output;
use zc_core::tool::read_file_state_metadata::PersistedReadFileStateMetadata;

/// What the permission gate is asked about.
pub struct ToolPermissionRequest<'a> {
    /// The call.
    pub call: &'a ExecutableToolCall,
    /// The tool.
    pub entry: &'a ToolEntry,
    /// The working directory of the session.
    pub working_directory: &'a str,
}

/// Why the gate asks: the fields of the permission decision that travel in the broker request
/// (`PermissionDecisionResult` of permission/service.ts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionAsk {
    /// The decision's reason (`Tool has side effects and requires approval`).
    pub reason: Option<String>,
    /// The rule that decided (`mode.build.sideEffect`).
    pub rule_id: String,
    /// The risk of the call.
    pub risk_level: RiskLevel,
    /// What the call may touch.
    pub side_effect_scope: ToolSideEffectScope,
    /// `user-once`: the approval cannot be remembered.
    pub approval_mode: Option<PermissionApprovalMode>,
    /// The options the ask may offer (`optionsPolicy`; the terminal panel does not read it).
    pub options_policy: Option<PermissionOptionsPolicy>,
}

/// The gate's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolPermissionAnswer {
    /// Run the handler.
    Allow,
    /// Do not run it; `message` is what the model reads.
    Deny {
        /// The reason given to the model.
        message: String,
    },
    /// Do not run it; `message` is the user's feedback (the plan review's typed text). The
    /// executor's turn control decides what the model reads (`turn_control.rs`).
    DenyWithFeedback {
        /// The feedback.
        message: String,
        /// Where it came from (`plan_approval_feedback`).
        reason_source: PermissionBrokerReasonSource,
    },
    /// The user decides: the executor asks the [`ApprovalPrompter`].
    Ask(PermissionAsk),
    /// Run the handler with this input instead of the model's (a `modify` answer: the answers
    /// of AskUserQuestion, normalized by the tool's schema).
    Modify {
        /// The input the handler gets.
        input: Value,
    },
}

/// Decides whether a tool call may run (the executor's permission gate). It runs on the turn's
/// worker thread, before the handler.
pub trait ToolPermissionGate: Send + Sync {
    /// The decision for one call.
    fn decide(&self, request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer;
}

/// Asks the user about a call the gate could not decide. It runs on the turn's worker thread and
/// may block until the user answers (the screen stays live: it runs on its own thread); it must
/// return promptly once `cancel` fires.
pub trait ApprovalPrompter: Send + Sync {
    /// The user's answer: `Allow` or `Deny`.
    fn ask(
        &self,
        request: &ToolPermissionRequest<'_>,
        ask: &PermissionAsk,
        cancel: &CancelToken,
    ) -> ToolPermissionAnswer;

    /// The prompter a subagent of this turn asks through: the same panel, with the child's
    /// session and origin (`createSubagentInteractionBroker`). `None` (the default): the child
    /// uses this prompter as it is.
    fn for_child(
        &self,
        session: &ChatSession,
        origin: &SubagentInteractionOriginContext,
    ) -> Option<Arc<dyn ApprovalPrompter>> {
        let _ = (session, origin);
        None
    }
}

/// The permission decision of the session: ZCodium's `PermissionService.checkPermission` in the
/// session's mode (plan, build, edit, guarded, yolo), over the capability the executor resolves
/// for the call (`resolveRuntimePermissionCapability`; for Bash with lane t2's
/// `resolve_bash_permission_capability`: in every mode a read-only line gets the read-only
/// capability, so it runs without a question in build mode (`mode.build.readOnly`); in guarded
/// mode a dangerous line the shell parser reads gets its rule `safety.bash.<rule>`; a line the
/// parser rejects gets none and runs, as in the original, by the user's decision of 2026-12-01)
/// and the project's rules, with one screen rule on top:
///
/// - THE USER'S ORDER (not the original's behaviour): "Always allow in this project" stores a
///   rule for the whole tool (see `chat_approval::broker_request`); a Bash command that the
///   dangerous-command matcher flags still asks under such a rule, with the single-use
///   confirmation. Only the original's yolo mode asks for nothing.
///
/// Not used, by the user's order: the Bash rule policy (`resolve_bash_permission_rule_policy`,
/// prefix rules such as `npm run build:*`); saved rules apply to Bash as whole-tool rules.
#[derive(Clone)]
pub struct SessionGate {
    session: ChatSession,
}

impl SessionGate {
    /// The gate of `session`.
    pub fn new(session: ChatSession) -> SessionGate {
        SessionGate { session }
    }
}

/// The runtime capability of a Bash call in `mode` (lane t2's requests R5, R5b): the read-only
/// capability of a read-only line (every mode); in guarded mode the dangerous-command rule of a
/// line the matcher flags; `None` otherwise (a line the shell parser rejects included) and for
/// any other tool.
fn bash_runtime_capability(
    request: &ToolPermissionRequest<'_>,
    mode: CollaborationMode,
    workspace_root: &str,
) -> Option<ToolRuntimePermissionCapability> {
    if request.call.name != "Bash" {
        return None;
    }
    resolve_bash_permission_capability(
        &request.call.input,
        Some(&ToolRuntimePermissionCapabilityContext {
            mode: Some(mode),
            // The screen has no shell selection yet: the matcher assumes POSIX.
            bash_shell_selection: None,
            runtime_scope: None,
            working_directory: Some(request.working_directory.to_string()),
            workspace_root: Some(workspace_root.to_string()),
        }),
    )
}

impl ToolPermissionGate for SessionGate {
    fn decide(&self, request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer {
        let tool_name = request.call.name.as_str();
        let input = &request.call.input;
        let mode = self.session.mode();
        let workspace_root = self.session.workspace_root.clone();
        let runtime_capability = bash_runtime_capability(request, mode.mode, &workspace_root);
        let capability =
            resolve_runtime_permission_capability(request.entry, runtime_capability.as_ref());
        // The dangerous-command rule of the call whatever the mode (the matcher reads a command
        // only in guarded mode, so it is asked as if in guarded mode).
        let dangerous_rule =
            bash_runtime_capability(request, CollaborationMode::Guarded, &workspace_root)
                .and_then(|capability| capability.user_approval_rule);
        let project_rules = self
            .session
            .project_permission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let mut decision = self.session.permission_service.check_permission(
            &PermissionContext {
                tool_name: tool_name.to_string(),
                input: input.clone(),
                risk_level: request.entry.metadata.risk_level,
                mode: mode.mode,
                plan_enabled: mode.plan_enabled,
                pre_plan_mode: mode.pre_plan_mode,
                working_directory: Some(request.working_directory.to_string()),
            },
            Some(&capability),
            Some(&project_rules),
            None,
        );
        // THE USER'S ORDER: a tool-wide project rule never clears a dangerous command.
        if decision.allowed
            && decision.rule_id == "rule.project.allow"
            && let Some(rule) = dangerous_rule
        {
            decision.decision = PermissionBehavior::Ask;
            decision.allowed = false;
            decision.escalated = true;
            decision.rule_id = rule;
            decision.reason =
                Some("Dangerous command requires your approval for this execution".to_string());
            decision.approval_mode = Some(PermissionApprovalMode::UserOnce);
        }
        match decision.decision {
            PermissionBehavior::Allow => ToolPermissionAnswer::Allow,
            PermissionBehavior::Deny => ToolPermissionAnswer::Deny {
                message: decision
                    .reason
                    .unwrap_or_else(|| format!("Permission denied for {tool_name}")),
            },
            PermissionBehavior::Ask => ToolPermissionAnswer::Ask(PermissionAsk {
                reason: decision.reason,
                rule_id: decision.rule_id,
                risk_level: decision.risk_level,
                side_effect_scope: decision
                    .side_effect_scope
                    .unwrap_or(ToolSideEffectScope::None),
                approval_mode: decision.approval_mode,
                options_policy: decision.options_policy,
            }),
        }
    }
}

/// The outcome of one call: what the model reads and how the row changes.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutcome {
    /// The model-visible result.
    pub result: ModelToolResult,
    /// The change of the tool row.
    pub patch: ToolPartPatch,
    /// The turn stops after this result (a declined plan review).
    pub turn_control: Option<ToolExecutionTurnControl>,
    /// User input the turn takes in after this step's results (plan review feedback).
    pub follow_up: Option<ToolExecutionFollowUpUserInput>,
    /// The executor's result as the session store saves it (REQUESTS R15 E): the handler's
    /// output as returned with the formatter's model content, or the failure (`error.message`
    /// the row's text, `model_content` what the model read when that differs). `started_at` and
    /// `completed_at` frame the handler (0 when none ran: the store takes its own times).
    pub execution: ToolExecutionResult,
    /// The call's permission steps in order (R20, the usage row's `approvalStatus`): an asked
    /// call `Requested` then `Resolved` with the answer, a denied one `Denied` last; none for a
    /// call the gate allowed by itself.
    pub permission: Vec<ToolPermissionStep>,
    /// The fields the original's call runner puts beside a successful result and the store
    /// saves (R17b, R20 item 8, R23): `serialization` (`serializeOutput`), `display`
    /// (`createToolResultDisplay`), `read_file_state` (what a Read, Write or Edit recorded,
    /// `PersistedReadFileStateMetadata`), `perf` (`performance`: Bash's telemetry with the
    /// permission wait and the total). Empty for a failed call.
    pub fields: ToolResultFields,
}

/// The executor's result of a call that failed with `message` (the row's text);
/// `model_content` is what the model read when it differs from `message`. Also the result the
/// turn loop saves for a call it refuses itself (a call after a result that stopped the turn).
pub fn failed_execution(
    call: &ExecutableToolCall,
    error_type: CoreErrorType,
    message: String,
    model_content: Option<ModelMessageContent>,
) -> ToolExecutionResult {
    ToolExecutionResult {
        tool_call_id: call.id.clone(),
        tool_name: call.name.clone(),
        success: false,
        output: Value::Null,
        turn_control: None,
        follow_up_user_input: None,
        model_content,
        error: Some(ToolExecutionError {
            code: None,
            detail: None,
            type_: error_type.as_str().to_string(),
            message,
            reason_source: None,
            stack: None,
        }),
        duration_ms: 0,
        started_at: 0,
        completed_at: 0,
        display: None,
        read_file_state_metadata: None,
        serialization: None,
        performance: None,
    }
}

/// Wall-clock milliseconds since the epoch (the times of a saved tool state).
fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The tools of a session.
#[derive(Clone)]
pub struct ChatTools {
    entries: Vec<ToolEntry>,
    session: ChatSession,
    model_context: ToolExecutionModelContext,
    gate: Arc<dyn ToolPermissionGate>,
    prompter: Option<Arc<dyn ApprovalPrompter>>,
    model: Option<Arc<dyn ToolModelPort>>,
    subagent_port: Option<Arc<dyn SubagentPort>>,
    coordinator_response_port: Option<Arc<dyn CoordinatorResponsePort>>,
    user_instructions: Option<ResolvedUserInstructions>,
    prefix_len: usize,
    turn_trace: Arc<std::sync::OnceLock<TraceContext>>,
    request_trace: Arc<std::sync::Mutex<Option<TraceContext>>>,
}

impl ChatTools {
    /// The tools of the screen for `session`, behind [`SessionGate`] and without a prompter
    /// (a call that asks is denied until [`ChatTools::set_prompter`] installs one).
    pub fn new(session: ChatSession) -> ChatTools {
        // EnterPlanMode names the search tools of the screen's search configuration.
        let enter_plan_mode = create_enter_plan_mode_tool_entry(EnterPlanModeDescriptionOptions {
            embedded_search_enabled: Some(crate::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED),
        });
        ChatTools {
            // The Agent tool first (the request lists it first by name). The screen has no
            // dynamic workflow tools, so its description leaves out the CreateWorkflow line, as
            // the golden request's does.
            entries: [
                create_agent_tool_entry(Some(false)),
                read_tool_entry(),
                write_tool_entry(),
                edit_tool_entry(),
            ]
            .into_iter()
            .chain(crate::chat_tools_exec::entries())
            .chain([
                todo_read_tool_entry(),
                todo_write_tool_entry(),
                ask_user_question_tool_entry(),
                enter_plan_mode,
                exit_plan_mode_tool_entry(),
                web_fetch_tool_entry(),
                // SendMessage, ReadSessionContext and ReplyToChannel are not among the
                // sorted known names: they follow them in this order (the golden request's).
                // The two message tools are offered as the original offers them; on this
                // screen they refuse: no second agent (`Subagent port is not configured for
                // SendMessage`) and no bot conversation (`Channel reply is unavailable`).
                send_message_tool_entry(),
                // A subagent's channel to its coordinator, offered only with the port a child's
                // tools get (`includeRespondToCoordinator`: a subagent child with the port); in
                // the original's registration order, after SendMessage.
                respond_to_coordinator_tool_entry(),
                read_session_context_tool_entry(),
                skill_tool_entry(),
                reply_to_channel_tool_entry(),
            ])
            // The built-in memory's tools after the others (none while it is off).
            .chain(session.memory.entries())
            .collect(),
            gate: Arc::new(SessionGate::new(session.clone())),
            session,
            model_context: ToolExecutionModelContext::default(),
            prompter: None,
            model: None,
            subagent_port: None,
            coordinator_response_port: None,
            user_instructions: None,
            prefix_len: 0,
            turn_trace: Arc::default(),
            request_trace: Arc::default(),
        }
    }

    /// (run 17) A model request of the turn begins: its trace is a child of the turn's (the
    /// original's `modelTraceContext`, turn-model-step.ts), and the calls its answer asks for
    /// are children of it: two calls of one answer share their parent, calls of two answers do
    /// not (lanes/t18/mcp_call_meta_probe.out, SPANS).
    pub fn begin_request(&self) {
        let trace = create_child_trace_context(
            self.trace_of(None),
            CreateChildTraceContextOptions::default(),
        );
        *self
            .request_trace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(trace);
    }

    /// (run 16) The turn these tools belong to, by the id its saved rows carry (the first call
    /// wins; without one the turn's id is made at its first tool call).
    pub fn name_turn(&self, turn_id: &str) {
        self.trace_of(Some(turn_id));
    }

    /// The turn's trace, as the original's `turnTraceContext`: the parent of its model requests'
    /// traces ([`ChatTools::begin_request`]). An MCP call tells its server the ids of its own.
    fn trace_of(&self, turn_id: Option<&str>) -> &TraceContext {
        self.turn_trace.get_or_init(|| {
            create_root_trace_context(CreateRootTraceContextOptions {
                session_id: Some(self.session.session_id.clone()),
                turn_id: Some(turn_id.map_or_else(|| create_turn_id(None), str::to_string)),
                ..CreateRootTraceContextOptions::default()
            })
        })
    }

    /// Makes these a subagent's tools: RespondToCoordinator is offered and answers through
    /// `port`, and every call runs in the subagent scope (`runtimeScope: "subagent"`: a Bash
    /// `cd` does not move the child's directory).
    pub fn set_coordinator_response_port(&mut self, port: Arc<dyn CoordinatorResponsePort>) {
        self.coordinator_response_port = Some(port);
    }

    /// The metadata of the offered tools (the usage rows' scope, read-only and destructive
    /// facts, R20).
    pub fn offered_metadata(&self) -> Vec<&ToolMetadata> {
        self.offered()
            .into_iter()
            .map(|entry| &entry.metadata)
            .collect()
    }

    /// True for an entry these tools offer: RespondToCoordinator only with its port; Agent and
    /// SendMessage only while the configuration leaves subagents on, Skill only while it leaves
    /// skills on (R-CFG-8, the original's `includeAgent`, `includeSendMessage`, `includeSkill`).
    fn available(&self, entry: &ToolEntry) -> bool {
        let features = self.session.features;
        match entry.metadata.name.as_str() {
            RESPOND_TO_COORDINATOR_TOOL_NAME => self.coordinator_response_port.is_some(),
            "Agent" | "SendMessage" => features.subagent,
            "Skill" => features.skill,
            _ => true,
        }
    }

    /// Sets the model the tools ask for their own completions (WebFetch's processing).
    pub fn set_model(&mut self, model: Arc<dyn ToolModelPort>) {
        self.model = Some(model);
    }

    /// Sets the port the Agent tool launches subagents through (the parent turn's
    /// `chat_subagent::ScreenSubagentPort`; a child's tools have none).
    pub fn set_subagent_port(&mut self, port: Arc<dyn SubagentPort>) {
        self.subagent_port = Some(port);
    }

    /// Sets the user's instructions the turn's prefix carries (a subagent whose profile injects
    /// them gets them too).
    pub fn set_user_instructions(&mut self, instructions: Option<ResolvedUserInstructions>) {
        self.user_instructions = instructions;
    }

    /// The user's instructions of the turn.
    pub fn user_instructions(&self) -> Option<ResolvedUserInstructions> {
        self.user_instructions.clone()
    }

    /// Sets how many leading messages of the turn's request are its context prefix (system
    /// prompt, instructions, listings): a compaction keeps them and summarizes the rest (0 until
    /// set: the whole request is history).
    pub fn set_prefix_len(&mut self, prefix_len: usize) {
        self.prefix_len = prefix_len;
    }

    /// How many leading messages of the turn's request are its context prefix.
    pub fn prefix_len(&self) -> usize {
        self.prefix_len
    }

    /// The prompter of the turn.
    pub fn prompter(&self) -> Option<Arc<dyn ApprovalPrompter>> {
        self.prompter.clone()
    }

    /// Keeps only the tools named in `names` (a subagent's tool set).
    pub fn retain(&mut self, names: &[String]) {
        self.entries
            .retain(|entry| names.contains(&entry.metadata.name));
    }

    /// Adds a tool (a later entry with the same name replaces the earlier one).
    pub fn register(&mut self, entry: ToolEntry) {
        self.entries
            .retain(|existing| existing.metadata.name != entry.metadata.name);
        self.entries.push(entry);
    }

    /// Replaces the permission gate.
    pub fn set_gate(&mut self, gate: Arc<dyn ToolPermissionGate>) {
        self.gate = gate;
    }

    /// Sets who asks the user when the gate answers `Ask`.
    pub fn set_prompter(&mut self, prompter: Arc<dyn ApprovalPrompter>) {
        self.prompter = Some(prompter);
    }

    /// The session the tools work in.
    pub fn session(&self) -> &ChatSession {
        &self.session
    }

    /// The names of the offered tools, in offer order.
    pub fn names(&self) -> Vec<String> {
        self.offered()
            .iter()
            .map(|entry| entry.metadata.name.clone())
            .collect()
    }

    fn offered(&self) -> Vec<&ToolEntry> {
        let visible: Vec<&ToolEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.metadata.provider_visible != Some(false))
            .filter(|entry| self.available(entry))
            .collect();
        order_provider_visible_tool_contracts(visible, |entry| entry.metadata.name.as_str())
    }

    /// The tool definitions of the request: name, description and parameter schema, as the
    /// current model's descriptor resolves them.
    pub fn tool_set(&self) -> ToolSet {
        self.offered()
            .into_iter()
            .map(|entry| {
                let contract = entry
                    .resolve_model_contract
                    .as_ref()
                    .map(|resolve| resolve(&self.model_context))
                    .unwrap_or_default();
                // The registry's provider description: the description and the model
                // instructions as a `Usage:` list.
                let description = contract
                    .description
                    .or_else(|| tool_description_for_provider(&entry.metadata));
                let schema = contract
                    .input_schema
                    .unwrap_or_else(|| entry.declaration.input_schema.clone());
                (
                    entry.metadata.name.clone(),
                    tool(description.as_deref(), Value::Object(schema)),
                )
            })
            .collect()
    }

    fn find(&self, name: &str) -> Option<&ToolEntry> {
        self.entries.iter().find(|entry| {
            self.available(entry)
                && (entry.metadata.name == name || entry.aliases.iter().any(|alias| alias == name))
        })
    }

    /// The row of a new call (pending, with its title and summary).
    pub fn new_call(&self, call: &ExecutableToolCall) -> ToolCall {
        let projection = build_tool_transcript_projection(
            &call.name,
            &call.input,
            Some(&self.session.current_directory()),
        );
        ToolCall {
            view: ToolTranscriptPart {
                detail_lines: projection.detail_lines,
                error: None,
                output: None,
                result_display: None,
                status: ToolPartStatus::Pending,
                title: projection.title,
                tool_call_id: call.id.clone(),
                tool_name: call.name.clone(),
            },
            input: call.input.clone(),
            result: None,
        }
    }

    /// Executes one call. Blocking; `cancel` stops it (the handler sees it as
    /// `ToolExecutionContext::cancel`). `emit_event` receives the session events the handler
    /// publishes while it runs (`ToolExecutionContext::emit_event`).
    pub fn execute(
        &self,
        call: &ExecutableToolCall,
        cancel: &CancelToken,
        emit_event: Option<ToolEventEmitter>,
    ) -> ToolOutcome {
        let mut permission = Vec::new();
        let mut outcome = self.run_call(call, cancel, emit_event, &mut permission);
        outcome.execution.tool_call_id = call.id.clone();
        outcome.execution.tool_name = call.name.clone();
        outcome.permission = permission;
        // R26 item 3: an MCP call's part keeps the tool's `display` (also when it failed) and,
        // completed, the MCP result's `serialization` (its own 50,000-byte budget).
        if let Some(mcp) = &self.session.mcp {
            let output = outcome
                .execution
                .success
                .then_some(&outcome.execution.output);
            if let Some(fields) = mcp.result_fields(&call.name, output) {
                outcome.fields.display = fields.display;
                outcome.fields.serialization = fields.serialization;
            }
        }
        outcome
    }

    fn run_call(
        &self,
        call: &ExecutableToolCall,
        cancel: &CancelToken,
        emit_event: Option<ToolEventEmitter>,
        permission: &mut Vec<ToolPermissionStep>,
    ) -> ToolOutcome {
        // `totalStartedAt`: the registry lookup starts the call's total time.
        let total_started = std::time::Instant::now();
        let mut permission_wait_ms: Option<i64> = None;
        let Some(entry) = self.find(&call.name) else {
            if call.name.trim().is_empty() {
                return failure_of(
                    CoreErrorType::ToolNotFound,
                    format!(
                        "<tool_use_error>Error: No such tool available: {}</tool_use_error>",
                        call.name
                    ),
                    "Model returned an invalid tool call: tool name is empty.".to_string(),
                );
            }
            let message = format!("Tool not found: {}", call.name);
            return failure_of(CoreErrorType::ToolNotFound, message.clone(), message);
        };
        let tool_name = entry.metadata.name.clone();
        if cancel.is_cancelled() {
            let message = "Tool execution cancelled".to_string();
            return failure_of(CoreErrorType::ToolCancelled, message.clone(), message);
        }
        // (lane t18 run 18) The check, the question and the handler all see the prepared input
        // (`prepareInitialToolExecutionInput` in call-runner.ts): the schema's keys in the
        // schema's order, its defaults, and a JSON string parsed
        // (lanes/t18/mode_permission_probe.ts, INPUT).
        let prepared = zc_core::tool::input_normalization::prepare_initial_tool_execution_input(
            zc_core::tool::input_normalization::PrepareInitialToolExecutionInputOptions {
                entry,
                input: call.input.clone(),
                logger: None,
            },
        );
        let prepared_call = ExecutableToolCall {
            input: prepared.input.clone(),
            ..call.clone()
        };
        let call = &prepared_call;
        if let Some(schema) = &entry.runtime_input_schema
            && let Err(error) = schema.parse(&call.input)
        {
            // Semantic issues (`custom`) are the handler's to report; the schema check reports
            // what a JSON Schema validator would: missing, unexpected and mistyped parameters.
            let structural: Vec<&Issue> = error
                .issues
                .iter()
                .filter(|issue| issue.code != IssueCode::Custom)
                .collect();
            if !structural.is_empty() {
                // Lane t18 run 13 item 2: the original checks the model's arguments against
                // the JSON input schema first (`validateInitialModelToolInput`, after
                // `prepareInitialToolExecutionInput`) and answers with that check's content
                // when it fails (lanes/t18/todo_schema_probe.ts case SCENARIO: ``An unexpected
                // parameter `activeForm` was provided``); the schema library's issue list only
                // when it passes (case MISSING-ONLY).
                let initial = zc_core::tool::executor::validation::validate_initial_model_tool_input(
                    &prepared.input,
                    entry,
                    prepared.runtime_validation_issues.as_deref(),
                )
                .and_then(|error| {
                    zc_core::tool::executor::validation::get_initial_input_validation_model_content(
                        &*error,
                    )
                });
                let content = initial.unwrap_or_else(|| {
                    format!(
                        "<tool_use_error>InputValidationError: {}</tool_use_error>",
                        format_tool_input_validation_error(&tool_name, &structural)
                    )
                });
                return failure(
                    content,
                    "Tool input failed inputSchema validation".to_string(),
                );
            }
        }
        if let Some(validate) = &entry.validate_input
            && let ToolInputValidationResult::Invalid(handler_failure) =
                validate(&call.input, &ToolInputValidationContext::default())
        {
            return failure(
                format!(
                    "<tool_use_error>{}</tool_use_error>",
                    handler_failure.message
                ),
                handler_failure.message,
            );
        }
        let current_directory = self.session.current_directory();
        let request = ToolPermissionRequest {
            call,
            entry,
            working_directory: &current_directory,
        };
        let denied = |message: String| self.denied_outcome(&tool_name, message, None);
        let mut execution_input = call.input.clone();
        let decision = self.gate.decide(&request);
        // The usage row's approval steps (R20): asked, answered, denied.
        if let ToolPermissionAnswer::Ask(_) = &decision {
            permission.push(ToolPermissionStep::Requested);
        }
        match &decision {
            ToolPermissionAnswer::Deny { .. } | ToolPermissionAnswer::DenyWithFeedback { .. } => {
                permission.push(ToolPermissionStep::Denied);
            }
            ToolPermissionAnswer::Allow
            | ToolPermissionAnswer::Modify { .. }
            | ToolPermissionAnswer::Ask(_) => {}
        }
        match decision {
            ToolPermissionAnswer::Allow => {}
            ToolPermissionAnswer::Modify { input } => execution_input = input,
            ToolPermissionAnswer::Deny { message } => return denied(message),
            ToolPermissionAnswer::DenyWithFeedback {
                message,
                reason_source,
            } => return self.denied_outcome(&tool_name, message, Some(reason_source)),
            ToolPermissionAnswer::Ask(ask) => {
                let asked = std::time::Instant::now();
                let answer = match &self.prompter {
                    Some(prompter) => prompter.ask(&request, &ask, cancel),
                    None => ToolPermissionAnswer::Deny {
                        message: format!("Permission denied for {tool_name}"),
                    },
                };
                permission_wait_ms = Some(asked.elapsed().as_millis() as i64);
                let allowed = matches!(
                    answer,
                    ToolPermissionAnswer::Allow | ToolPermissionAnswer::Modify { .. }
                );
                permission.push(ToolPermissionStep::Resolved { allowed });
                if !allowed {
                    permission.push(ToolPermissionStep::Denied);
                }
                match answer {
                    ToolPermissionAnswer::Allow => {}
                    ToolPermissionAnswer::Modify { input } => execution_input = input,
                    ToolPermissionAnswer::Deny { message } => return denied(message),
                    ToolPermissionAnswer::DenyWithFeedback {
                        message,
                        reason_source,
                    } => return self.denied_outcome(&tool_name, message, Some(reason_source)),
                    // A prompter that cannot decide denies, as a request without a broker does.
                    ToolPermissionAnswer::Ask(_) => {
                        return denied(format!("Permission denied for {tool_name}"));
                    }
                }
            }
        }
        if cancel.is_cancelled() {
            let message = "Tool execution cancelled".to_string();
            return failure_of(CoreErrorType::ToolCancelled, message.clone(), message);
        }
        let mut context = ToolExecutionContext::new(
            call.id.clone(),
            self.session.session_id.clone(),
            current_directory.clone(),
            self.session.workspace_root.clone(),
            cancel.clone(),
        );
        let request = self
            .request_trace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let trace = create_child_trace_context(
            request.as_ref().unwrap_or_else(|| self.trace_of(None)),
            CreateChildTraceContextOptions::default(),
        );
        context.trace_id = trace.trace_id;
        context.span_id = trace.span_id;
        context.parent_span_id = trace.parent_span_id;
        context.turn_id = trace.turn_id;
        context.file_system_port = Some(self.session.file_system.clone());
        context.read_file_state = Some(self.session.read_file_state.clone());
        context.session_store = Some(self.session.todos.clone());
        context.session_mode_port = Some(self.session.mode_port());
        context.http_client_port = Some(self.session.http_client.clone());
        context.model = self.model.clone();
        context.skill_port = self.session.skills.clone();
        context.execution_port = self.session.exec.execution.clone();
        context.bash_background_lifecycle = self.session.exec.bash_background.clone();
        context.set_working_directory = Some(self.session.working_directory_setter());
        context.subagent_port = self.subagent_port.clone();
        if let Some(port) = &self.coordinator_response_port {
            context.coordinator_response_port = Some(port.clone());
            context.runtime_scope = Some(ToolRuntimeScope::Subagent);
        }
        context.provider_visible_tool_names = Some(self.names());
        context.emit_event = emit_event;
        // `recordReadFileStateMetadata`: the call keeps the last record of its handler.
        let recorded: Arc<Mutex<Option<PersistedReadFileStateMetadata>>> = Arc::default();
        let sink = recorded.clone();
        context.record_read_file_state_metadata = Some(Arc::new(move |metadata| {
            *sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(metadata);
        }));
        let started_at = wall_ms();
        // BRIEF-19: the call starts now that it may run (after its permission): the original's
        // `tool_call_started` follows `permission_resolved` (lanes/t3/child_view_probe.ts), so
        // its row reads pending while the user is asked (`chat_agent::progress_sink` turns it
        // running on this event).
        if let Some(emit) = &context.emit_event {
            emit(SessionEvent {
                id: String::new(),
                session_id: self.session.session_id.clone(),
                turn_id: None,
                type_: SessionEventType::ToolCallStarted,
                timestamp: started_at,
                trace_id: String::new(),
                sequence_number: 0,
                payload: serde_json::json!({"toolCallId": call.id, "toolName": tool_name}),
            });
        }
        let handled = (entry.handler)(&execution_input, &context);
        // R23: Bash's telemetry, taken on this thread right after its handler.
        let handler_perf = take_handler_telemetry(&context.tool_call_id);
        let completed_at = wall_ms();
        let mut outcome = match handled {
            // The executor races the handler with the call's signal (timeout.ts
            // `executeWithTimeout`): a call cancelled while its handler ran fails with the
            // entry's cancellation text, whatever the handler returned afterwards.
            Ok(_) if cancel.is_cancelled() => {
                let message = entry.declaration.cancellation.user_visible_message.clone();
                failure_of(CoreErrorType::ToolCancelled, message.clone(), message)
            }
            // An expected failure the handler returned: the model reads it in the
            // tool_use_error envelope, the row shows the bare message.
            Ok(output) => match tool_handler_failure(&output) {
                Some(handler_failure) => failure(
                    format!(
                        "<tool_use_error>{}</tool_use_error>",
                        handler_failure.message
                    ),
                    handler_failure.message,
                ),
                None => Self::completed(entry, call, &tool_name, output),
            },
            Err(error) => {
                let cancelled =
                    error.type_ == CoreErrorType::ToolCancelled || cancel.is_cancelled();
                let message = if cancelled {
                    entry.declaration.cancellation.user_visible_message.clone()
                } else {
                    error.message.clone()
                };
                let error_type = if cancelled {
                    CoreErrorType::ToolCancelled
                } else {
                    CoreErrorType::ToolExecutionFailed
                };
                failure_of(error_type, message.clone(), message)
            }
        };
        outcome.execution.started_at = started_at;
        outcome.execution.completed_at = completed_at;
        outcome.execution.duration_ms = completed_at.saturating_sub(started_at);
        // A successful result carries what its handler recorded and its performance (the
        // original sets both on the success path only).
        if outcome.execution.success {
            let metadata = recorded
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            outcome.fields.read_file_state = metadata.map(|metadata| metadata.to_value());
            outcome.fields.perf = tool_performance(
                handler_perf.as_ref(),
                permission_wait_ms,
                total_started.elapsed().as_millis() as i64,
            );
        }
        outcome
    }

    /// A handler's output that is a result: the model's text (the formatter's, else the output
    /// itself; an empty one says the tool completed with no output), the row's status and
    /// diff, and the result the store saves.
    fn completed(
        entry: &ToolEntry,
        call: &ExecutableToolCall,
        tool_name: &str,
        output: Value,
    ) -> ToolOutcome {
        // `serializeOutput` (no artifact store): what the model reads under the tool's result
        // budget; an empty result still answers the call, so that a silent success is not read
        // as a missing tool result.
        let serialization = serialize_output(&output, entry);
        let plain = match &output {
            Value::String(text) => text.clone(),
            other => zc_json::stringify::to_string(other),
        };
        // The saved model content: the formatter's, or the serialized text where it differs
        // from the output (a tool without either saves its output, `stringifyToolResultOutput`).
        let model_content = (entry.format_model_content.is_some()
            || serialization.content != plain)
            .then(|| serialization.model_content.clone());
        let options = CreateToolResultDisplayOptions::default();
        let display = create_tool_result_display_with(tool_name, &output, options)
            .and_then(|payload| serde_json::to_value(&payload).ok());
        ToolOutcome {
            result: ModelToolResult {
                content: serialization.content.clone(),
                is_error: is_error_output(tool_name, &output),
            },
            patch: ToolPartPatch {
                status: Some(ToolPartStatus::Completed),
                result_display: result_display(tool_name, &output),
                ..ToolPartPatch::default()
            },
            turn_control: None,
            follow_up: None,
            fields: ToolResultFields {
                serialization: Some(serialization.to_value()),
                display,
                read_file_state: None,
                perf: None,
            },
            // The handler's result as returned with the model content it was read as.
            execution: ToolExecutionResult {
                tool_call_id: call.id.clone(),
                tool_name: tool_name.to_string(),
                success: true,
                model_content,
                output,
                turn_control: None,
                follow_up_user_input: None,
                error: None,
                duration_ms: 0,
                started_at: 0,
                completed_at: 0,
                display: None,
                read_file_state_metadata: None,
                serialization: None,
                performance: None,
            },
            permission: Vec::new(),
        }
    }

    /// A call the permission stage denied (`createPermissionErrorResult`; the model reads the
    /// denial's text, the row shows it), with the executor's turn controls of a denial
    /// (call-runner.ts): a denied ExitPlanMode while plan mode is on hands the user's feedback to
    /// the turn (the model reads `The plan was not approved by the user.`) or else stops the turn
    /// after the result (`withPlanExitDeniedTurnStop`); a denied CreateWorkflow or AmendWorkflow
    /// with Refine feedback hands it on (`withWorkflowRefineDeniedFollowUp`).
    fn denied_outcome(
        &self,
        tool_name: &str,
        message: String,
        reason_source: Option<PermissionBrokerReasonSource>,
    ) -> ToolOutcome {
        let mode = self.session.mode();
        let result = ToolExecutionResult {
            tool_call_id: String::new(),
            tool_name: tool_name.to_string(),
            success: false,
            output: Value::Null,
            turn_control: None,
            follow_up_user_input: None,
            model_content: None,
            error: Some(ToolExecutionError {
                code: None,
                detail: None,
                type_: CoreErrorType::PermissionDenied.as_str().to_string(),
                message,
                reason_source,
                stack: None,
            }),
            duration_ms: 0,
            started_at: 0,
            completed_at: 0,
            display: None,
            read_file_state_metadata: None,
            serialization: None,
            performance: None,
        };
        let result = with_workflow_refine_denied_follow_up(
            with_plan_exit_denied_turn_stop(result, mode.mode, mode.plan_enabled, tool_name),
            tool_name,
        );
        let execution = result.clone();
        let message = result.error.map(|error| error.message).unwrap_or_default();
        // `stringifyToolResultOutput`: the model content, else the error's message.
        let content = result
            .model_content
            .as_ref()
            .map_or_else(|| message.clone(), model_message_content_to_text);
        // The row shows the error's message (app-tool-transcript.ts `eventErrorMessage`),
        // except when that message is user input handed on as a follow-up (plan feedback): the
        // feedback is then drawn once, as the user's band after the row, and the row shows what
        // the model read (`The plan was not approved by the user.`).
        let row_error = if result.follow_up_user_input.is_some() {
            content.clone()
        } else {
            message
        };
        ToolOutcome {
            turn_control: result.turn_control,
            follow_up: result.follow_up_user_input,
            execution,
            ..failure(content, row_error)
        }
    }
}

/// A failed call: the model reads `content`, the row (and the saved result's error) shows
/// `row_error`. The execution's call id and tool name are set by [`ChatTools::execute`].
fn failure(content: String, row_error: String) -> ToolOutcome {
    failure_of(CoreErrorType::ToolExecutionFailed, content, row_error)
}

fn failure_of(error_type: CoreErrorType, content: String, row_error: String) -> ToolOutcome {
    let model_content = (content != row_error).then(|| ModelMessageContent::Text(content.clone()));
    let unnamed = ExecutableToolCall {
        model_call_wrapper: None,
        id: String::new(),
        name: String::new(),
        input: Value::Null,
    };
    ToolOutcome {
        execution: failed_execution(&unnamed, error_type, row_error.clone(), model_content),
        result: ModelToolResult {
            content,
            is_error: true,
        },
        patch: ToolPartPatch {
            status: Some(ToolPartStatus::Failed),
            error: Some(row_error),
            ..ToolPartPatch::default()
        },
        turn_control: None,
        follow_up: None,
        permission: Vec::new(),
        fields: ToolResultFields::default(),
    }
}

/// `isToolHandlerFailure` (executor/errors.ts): an output `{ result: false, errorCode, message }`
/// with a finite numeric code and a string message is an expected failure, not a result.
fn tool_handler_failure(output: &Value) -> Option<ToolHandlerFailure> {
    let record = output.as_object()?;
    if record.get("result") != Some(&Value::Bool(false)) {
        return None;
    }
    let error_code = record
        .get("errorCode")?
        .as_f64()
        .filter(|code| code.is_finite())?;
    let message = record.get("message")?.as_str()?;
    Some(ToolHandlerFailure {
        result: false,
        error_code: error_code as i64,
        message: message.to_string(),
    })
}

/// The row's display of a result: the file diff of `createToolResultDisplay`, as the terminal
/// UI formats it (`resultDisplayFromPayload`: only `kind: "file_diff"` is drawn).
fn result_display(tool_name: &str, output: &Value) -> Option<ToolResultDisplay> {
    let payload = create_tool_result_display(tool_name, output)?;
    let ToolResultDisplayPayload::FileDiff(_) = &payload else {
        return None;
    };
    let value = serde_json::to_value(&payload).ok()?;
    Some(format_file_diff_display(value.as_object()?))
}

/// `isErrorForToolResult` (runtime/helpers/tool-result.ts) for a successful call: an explicit
/// boolean `isError` (else `is_error`) of the output decides; for Bash with a boolean
/// `interrupted`, a provider-error status (a failed non-zero exit without a non-error reading)
/// or the interruption makes it an error; anything else is not one.
fn is_error_output(tool_name: &str, output: &Value) -> bool {
    let Some(record) = output.as_object() else {
        return false;
    };
    let explicit = record
        .get("isError")
        .filter(|flag| !flag.is_null())
        .or_else(|| record.get("is_error"));
    if let Some(Value::Bool(flag)) = explicit {
        return *flag;
    }
    if tool_name == "Bash"
        && let Some(Value::Bool(interrupted)) = record.get("interrupted")
    {
        return is_bash_output_provider_error(output) || *interrupted;
    }
    false
}

/// `formatToolInputValidationError` (core/src/tool/input-validation-model-content.ts) over zod
/// issues: missing, unexpected and mistyped parameters as sentences, anything else as the JSON
/// of the issues.
pub fn format_tool_input_validation_error(tool_name: &str, issues: &[&Issue]) -> String {
    let is_missing = |issue: &Issue| {
        issue.code == IssueCode::InvalidType && issue.message.contains("received undefined")
    };
    let missing = issues
        .iter()
        .filter(|issue| is_missing(issue))
        .map(|issue| format_validation_path(&issue.path));
    let unexpected = issues
        .iter()
        .filter(|issue| issue.code == IssueCode::UnrecognizedKeys)
        .flat_map(|issue| {
            issue
                .extra
                .get("keys")
                .and_then(Value::as_array)
                .map(|keys| {
                    keys.iter()
                        .filter_map(|key| key.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        });
    let wrong_types = issues
        .iter()
        .filter(|issue| issue.code == IssueCode::InvalidType && !is_missing(issue))
        .map(|issue| {
            let expected = issue
                .extra
                .get("expected")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let received = issue
                .message
                .split("received ")
                .nth(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect::<String>()
                })
                .filter(|word| !word.is_empty())
                .unwrap_or_else(|| "unknown".to_string());
            (format_validation_path(&issue.path), expected, received)
        });
    let mut lines: Vec<String> = missing
        .map(|parameter| format!("The required parameter `{parameter}` is missing"))
        .collect();
    lines.extend(
        unexpected.map(|parameter| format!("An unexpected parameter `{parameter}` was provided")),
    );
    lines.extend(wrong_types.map(|(parameter, expected, received)| {
        format!("The parameter `{parameter}` type is expected as `{expected}` but provided as `{received}`")
    }));
    if !lines.is_empty() {
        let noun = if lines.len() > 1 { "issues" } else { "issue" };
        return format!(
            "{tool_name} failed due to the following {noun}:\n{}",
            lines.join("\n")
        );
    }
    let json: Vec<Value> = issues.iter().map(|issue| issue.to_json()).collect();
    zc_json::stringify::to_string_pretty(&Value::Array(json), 2)
}

fn format_validation_path(path: &[PathSegment]) -> String {
    path.iter()
        .map(|segment| match segment {
            PathSegment::Key(key) => key.clone(),
            PathSegment::Index(index) => index.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The input of a call as an object (a tool input that is not an object is passed on as it is).
pub fn record_input(input: &Value) -> Value {
    match input {
        Value::Object(_) => input.clone(),
        Value::Null => Value::Object(Map::new()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::interfaces::permission_port::{PermissionRuleValue, PermissionRuleset};

    fn tools() -> ChatTools {
        ChatTools::new(ChatSession::new("/nonexistent-polybius-test-dir"))
    }

    /// The tool definition `name` of the golden request in the reference tree beside the
    /// repository. A public clone has no reference tree: the caller then skips its comparison
    /// with a note on stderr, except when `ZC_REF_REQUIRED` is set, where a missing tree fails.
    fn golden_tool(name: &str) -> Option<Value> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../ref/golden/req-001.json"
        );
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                assert!(
                    std::env::var_os("ZC_REF_REQUIRED").is_none(),
                    "ZC_REF_REQUIRED is set and the golden request is missing: {path}: {error}"
                );
                eprintln!("skipped: no reference tree ({path}: {error})");
                return None;
            }
        };
        let golden: Value = serde_json::from_str(&text).expect("the golden request is JSON");
        let tool = golden["body"]["tools"]
            .as_array()
            .expect("the golden request has tools")
            .iter()
            .find(|tool| tool["function"]["name"] == name)
            .unwrap_or_else(|| panic!("{name} is in the golden request"));
        // Ruling R-ROOT-4 (lane t18 run 11): a stated difference from the original's text: the
        // Agent tool's definition line names this program's directory first.
        let mut tool = tool.clone();
        if let Some(description) = tool["function"]["description"].as_str() {
            let changed = description.replace(
                concat!(
                    "(`",
                    zc_shared::original_project_dir_name!(),
                    "/agents/*.md` frontmatter)"
                ),
                concat!(
                    "(`",
                    zc_shared::project_dir_name!(),
                    "/agents/*.md` (or `",
                    zc_shared::original_project_dir_name!(),
                    "/agents/*.md`) frontmatter)"
                ),
            );
            tool["function"]["description"] = Value::String(changed);
        }
        Some(tool)
    }

    /// The offered definition of `name` equals the golden request's, description and schema.
    fn assert_golden_definition(name: &str) {
        let set = tools().tool_set();
        let (_, definition) = set
            .iter()
            .find(|(offered, _)| offered == name)
            .unwrap_or_else(|| panic!("{name} is offered"));
        let Some(golden) = golden_tool(name) else {
            return;
        };
        assert_eq!(
            definition.description.as_deref(),
            golden["function"]["description"].as_str(),
            "description of {name}"
        );
        assert_eq!(
            zc_json::stringify::to_string(&definition.input_schema),
            zc_json::stringify::to_string(&golden["function"]["parameters"]),
            "parameters of {name}"
        );
    }

    #[test]
    fn the_read_definition_is_the_golden_one() {
        assert_golden_definition("Read");
    }

    #[test]
    fn the_write_and_edit_definitions_are_the_golden_ones() {
        assert_golden_definition("Write");
        assert_golden_definition("Edit");
    }

    /// The Agent tool is offered first, with the golden request's description (no workflow
    /// line: the screen has no workflow tools) and parameters.
    #[test]
    fn the_agent_definition_is_the_golden_one() {
        assert_eq!(tools().names()[0], "Agent");
        assert_golden_definition("Agent");
    }

    /// TodoRead, TodoWrite, AskUserQuestion and ExitPlanMode as the golden request offers them.
    /// The golden request was recorded with ZCodium's embedded-search branch on; the screen runs
    /// the branch off (Glob and Grep offered), where the original's EnterPlanMode names
    /// `Glob, Grep, and Read` instead of `` `find`/Glob, `grep`/Grep, and Read `` and is otherwise
    /// the same (lanes/t3/block_a_probe.ts, `def EnterPlanMode non-embedded` line); the
    /// embedded-branch entry equals the golden one.
    #[test]
    fn the_todo_question_and_plan_definitions_are_the_golden_ones() {
        // The offer order: ZCodium's provider-visible order (the golden request's order for the
        // tools both offer; Glob and Grep in their sorted places).
        assert_eq!(
            tools().names(),
            [
                "Agent",
                "AskUserQuestion",
                "Bash",
                "Edit",
                "EnterPlanMode",
                "ExitPlanMode",
                "Glob",
                "Grep",
                "Read",
                "Skill",
                // Lane t2's background task tools (2026-12-01), in the golden request's places.
                "TaskOutput",
                "TaskStop",
                "TodoRead",
                "TodoWrite",
                "WebFetch",
                "Write",
                "SendMessage",
                "ReadSessionContext",
                "ReplyToChannel"
            ]
        );
        for name in [
            "TodoRead",
            "TodoWrite",
            "AskUserQuestion",
            "ExitPlanMode",
            "WebFetch",
            "ReadSessionContext",
            "Skill",
        ] {
            assert_golden_definition(name);
        }
        let Some(golden) = golden_tool("EnterPlanMode") else {
            return;
        };
        let golden_description = golden["function"]["description"].as_str().unwrap();
        let set = tools().tool_set();
        let (_, offered) = set
            .iter()
            .find(|(name, _)| name == "EnterPlanMode")
            .expect("EnterPlanMode is offered");
        assert_eq!(
            offered.description.as_deref(),
            Some(
                golden_description
                    .replace("`find`/Glob, `grep`/Grep, and Read", "Glob, Grep, and Read")
                    .as_str()
            )
        );
        assert_eq!(
            zc_json::stringify::to_string(&offered.input_schema),
            zc_json::stringify::to_string(&golden["function"]["parameters"])
        );
        let embedded = create_enter_plan_mode_tool_entry(EnterPlanModeDescriptionOptions {
            embedded_search_enabled: Some(true),
        });
        assert_eq!(
            embedded.metadata.description.as_deref(),
            Some(golden_description)
        );
    }

    /// WebFetch reaches the network: the original asks in build, edit and plan mode
    /// (`mode.build.sideEffect`) unless the URL is a preapproved documentation host, and runs it
    /// without a question in guarded mode (the screen's yolo switch) and yolo mode (Unrestricted)
    /// (lanes/t3/webfetch_probe.ts, `decide` lines).
    #[test]
    fn web_fetch_is_decided_as_the_original() {
        let tools = tools();
        let decide = |url: &str| match ask(&tools, "WebFetch", json!({"url": url, "prompt": "x"})) {
            ToolPermissionAnswer::Allow => "allow".to_string(),
            ToolPermissionAnswer::Modify { .. } => "modify".to_string(),
            ToolPermissionAnswer::Deny { message }
            | ToolPermissionAnswer::DenyWithFeedback { message, .. } => format!("deny {message}"),
            ToolPermissionAnswer::Ask(ask) => {
                format!("ask {} {}", ask.rule_id, ask.reason.unwrap_or_default())
            }
        };
        let asks = "ask mode.build.sideEffect Tool has side effects and requires approval";
        let rows = [
            (CollaborationMode::Build, asks, "allow"),
            (CollaborationMode::Edit, asks, "allow"),
            (CollaborationMode::Plan, asks, "allow"),
            (CollaborationMode::Guarded, "allow", "allow"),
            (CollaborationMode::Yolo, "allow", "allow"),
        ];
        for (mode, ordinary, preapproved) in rows {
            tools.session.set_mode(mode);
            assert_eq!(decide("https://example.com/page"), ordinary, "{mode:?}");
            assert_eq!(decide("https://127.0.0.1/"), ordinary, "{mode:?}");
            assert_eq!(
                decide("https://docs.python.org/3/"),
                preapproved,
                "{mode:?}"
            );
        }
    }

    /// Skill is read-only and never asks: build and edit mode allow it as read-only, plan mode
    /// (alone or on top) as read-only plan work, guarded (the yolo switch) and yolo by their
    /// bypass (lanes/t3/skill_probe.ts, `decide` lines).
    #[test]
    fn skill_is_decided_as_the_original() {
        let tools = tools();
        let rows = [
            (CollaborationMode::Build, false, "mode.build.readOnly"),
            (CollaborationMode::Build, true, "mode.plan.readOnly"),
            (CollaborationMode::Guarded, false, "mode.yolo"),
            (CollaborationMode::Guarded, true, "mode.plan.readOnly"),
            (CollaborationMode::Yolo, false, "mode.yolo"),
            (CollaborationMode::Edit, false, "mode.build.readOnly"),
        ];
        for (mode, plan, rule) in rows {
            tools.session.set_mode(mode);
            if plan {
                tools.session.set_mode(CollaborationMode::Plan);
            }
            let answer = ask(&tools, "Skill", json!({"skill": "alpha"}));
            assert!(
                matches!(answer, ToolPermissionAnswer::Allow),
                "{mode:?} plan={plan}"
            );
            assert_eq!(skill_rule(&tools), rule, "{mode:?} plan={plan}");
        }
    }

    /// SendMessage and ReplyToChannel: the golden definitions, the original's decisions in every
    /// mode, and what a call does on this screen (no second agent, no bot conversation): the
    /// original's refusals, as the model and the row read them; invalid input as the original's
    /// first validation words it. Pinned by lanes/t3/message_tools_probe.ts (`def`, `decide`,
    /// `send no port`, `reply no ports`, `invalid` lines).
    #[test]
    fn send_message_and_reply_to_channel_are_offered_decided_and_refuse_as_the_original() {
        assert_golden_definition("SendMessage");
        assert_golden_definition("ReplyToChannel");
        let tools = tools();
        let send = json!({"to": "agent_1", "summary": "s", "message": "m"});
        let reply = json!({"parts": [{"type": "text", "text": "hi"}]});
        let rows = [
            (
                CollaborationMode::Build,
                false,
                "allow mode.build.sessionState",
                "allow tool.channelReply.preapproved",
            ),
            (
                CollaborationMode::Build,
                true,
                "deny Plan mode only allows read-only, non-destructive tools",
                "allow tool.channelReply.preapproved",
            ),
            (
                CollaborationMode::Guarded,
                false,
                "allow mode.yolo",
                "allow mode.yolo",
            ),
            (
                CollaborationMode::Guarded,
                true,
                "deny Plan mode only allows read-only, non-destructive tools",
                "allow tool.channelReply.preapproved",
            ),
            (
                CollaborationMode::Yolo,
                false,
                "allow mode.yolo",
                "allow mode.yolo",
            ),
            (
                CollaborationMode::Edit,
                false,
                "allow mode.build.sessionState",
                "allow tool.channelReply.preapproved",
            ),
        ];
        let decide = |name: &str, input: &Value| match ask(&tools, name, input.clone()) {
            ToolPermissionAnswer::Allow => format!("allow {}", rule_of(&tools, name, input)),
            ToolPermissionAnswer::Deny { message }
            | ToolPermissionAnswer::DenyWithFeedback { message, .. } => format!("deny {message}"),
            ToolPermissionAnswer::Modify { .. } => "modify".to_string(),
            ToolPermissionAnswer::Ask(ask) => format!("ask {}", ask.rule_id),
        };
        for (mode, plan, send_rule, reply_rule) in rows {
            tools.session.set_mode(mode);
            if plan {
                tools.session.set_mode(CollaborationMode::Plan);
            }
            assert_eq!(
                decide("SendMessage", &send),
                send_rule,
                "{mode:?} plan={plan}"
            );
            assert_eq!(
                decide("ReplyToChannel", &reply),
                reply_rule,
                "{mode:?} plan={plan}"
            );
        }
        // Plan mode alone (`decide plan`): the same denial and preapproval.
        tools.session.set_mode(CollaborationMode::Build);
        tools.session.set_mode(CollaborationMode::Plan);
        assert!(decide("SendMessage", &send).starts_with("deny Plan mode only allows"));

        tools.session.set_mode(CollaborationMode::Build);
        let run = |name: &str, input: Value| {
            let outcome = tools.execute(
                &ExecutableToolCall {
                    model_call_wrapper: None,
                    id: "call_1".to_string(),
                    name: name.to_string(),
                    input,
                },
                &CancelToken::new(),
                None,
            );
            (
                outcome.result.content,
                outcome.result.is_error,
                outcome.patch.error,
            )
        };
        let refused = |text: &str| (text.to_string(), true, Some(text.to_string()));
        assert_eq!(
            run("SendMessage", send.clone()),
            refused("Subagent port is not configured for SendMessage")
        );
        assert_eq!(
            run("ReplyToChannel", reply.clone()),
            refused("Channel reply is unavailable")
        );
        // Invalid input (`invalid` lines: the original's first validation of the provider schema).
        let invalid = [
            (
                "SendMessage",
                json!({"to": "agent_1", "message": "m"}),
                "<tool_use_error>InputValidationError: SendMessage failed due to the following issue:\nThe required parameter `summary` is missing</tool_use_error>",
            ),
            (
                "SendMessage",
                json!({"to": "agent_1", "summary": "s", "message": "m", "extra": 1}),
                "<tool_use_error>InputValidationError: SendMessage failed due to the following issue:\nAn unexpected parameter `extra` was provided</tool_use_error>",
            ),
            (
                "SendMessage",
                json!({"to": 5, "summary": "s", "message": "m"}),
                "<tool_use_error>InputValidationError: SendMessage failed due to the following issue:\nThe parameter `to` type is expected as `string` but provided as `number`</tool_use_error>",
            ),
            (
                "ReplyToChannel",
                json!({}),
                "<tool_use_error>InputValidationError: ReplyToChannel failed due to the following issue:\nThe required parameter `parts` is missing</tool_use_error>",
            ),
        ];
        for (name, input, expected) in invalid {
            assert_eq!(run(name, input.clone()).0, expected, "{name} {input}");
        }
        assert_eq!(
            run("ReplyToChannel", json!({"parts": []})).0,
            "<tool_use_error>InputValidationError: [\n  {\n    \"origin\": \"array\",\n    \"code\": \"too_small\",\n    \"minimum\": 1,\n    \"inclusive\": true,\n    \"path\": [\n      \"parts\"\n    ],\n    \"message\": \"Too small: expected array to have >=1 items\"\n  }\n]</tool_use_error>"
        );
        // DEVIATION (recorded): a part the strict union rejects. The original checks the
        // provider schema first (`invalid_value` at `parts.0.type` for an unknown type; nothing
        // for a text part without text, whose handler then fails with the shortened union error);
        // the screen checks the runtime schema only and lists the union's issues.
        // Lane t18 run 13: the screen now checks the provider schema first too, so an unknown
        // type gives the original's `invalid_value` at `parts.0.type`; the text part without
        // text keeps the deviation.
        let bogus = run("ReplyToChannel", json!({"parts": [{"type": "bogus"}]})).0;
        assert!(
            bogus.starts_with(
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"invalid_value\""
            ) && bogus.contains("\"parts\",\n      0,\n      \"type\""),
            "{bogus}"
        );
        let text = run("ReplyToChannel", json!({"parts": [{"type": "text"}]})).0;
        assert!(
            text.starts_with(
                "<tool_use_error>InputValidationError: [\n  {\n    \"code\": \"invalid_union\""
            ),
            "{text}"
        );
    }

    /// The rule the session's permission service names for a call of `name` now.
    fn rule_of(tools: &ChatTools, name: &str, input: &Value) -> String {
        let entry = tools.find(name).expect("the tool is offered");
        let mode = tools.session.mode();
        let capability = resolve_runtime_permission_capability(entry, None);
        tools
            .session
            .permission_service
            .check_permission(
                &PermissionContext {
                    tool_name: name.to_string(),
                    input: input.clone(),
                    risk_level: entry.metadata.risk_level,
                    mode: mode.mode,
                    plan_enabled: mode.plan_enabled,
                    pre_plan_mode: mode.pre_plan_mode,
                    working_directory: Some("/w".to_string()),
                },
                Some(&capability),
                None,
                None,
            )
            .rule_id
    }

    /// The rule the session's permission service names for a Skill call now.
    fn skill_rule(tools: &ChatTools) -> String {
        let entry = tools.find("Skill").expect("Skill is offered");
        let input = json!({"skill": "alpha"});
        let mode = tools.session.mode();
        let capability = resolve_runtime_permission_capability(entry, None);
        tools
            .session
            .permission_service
            .check_permission(
                &PermissionContext {
                    tool_name: "Skill".to_string(),
                    input,
                    risk_level: RiskLevel::Low,
                    mode: mode.mode,
                    plan_enabled: mode.plan_enabled,
                    pre_plan_mode: mode.pre_plan_mode,
                    working_directory: Some("/w".to_string()),
                },
                Some(&capability),
                None,
                None,
            )
            .rule_id
    }

    /// The decisions of the original's permission service for the five tools in every mode
    /// (lanes/t3/block_a_probe.ts, `decide` lines; `+plan` is plan mode on top of the mode).
    #[test]
    fn the_new_tools_are_decided_as_the_original() {
        let tools = tools();
        let decide = |tool: &str, input: Value| match ask(&tools, tool, input) {
            ToolPermissionAnswer::Allow => "allow".to_string(),
            ToolPermissionAnswer::Modify { .. } => "modify".to_string(),
            ToolPermissionAnswer::Deny { message }
            | ToolPermissionAnswer::DenyWithFeedback { message, .. } => format!("deny {message}"),
            ToolPermissionAnswer::Ask(ask) => format!("ask {}", ask.rule_id),
        };
        let questions = json!({"questions": [{"question": "q?", "header": "h", "multiSelect": false, "options": [{"label": "a", "description": "A"}, {"label": "b", "description": "B"}]}]});
        let todos = json!({"todos": [{"content": "c", "status": "pending", "priority": "low"}]});
        let ask_text = "ask tool.userInteraction";
        let exit_only = "deny ExitPlanMode can only be used while plan mode is active";
        let modes = [
            (CollaborationMode::Build, false, exit_only),
            (CollaborationMode::Build, true, "ask tool.userInteraction"),
            (CollaborationMode::Guarded, false, exit_only),
            (CollaborationMode::Guarded, true, "ask tool.userInteraction"),
            (CollaborationMode::Yolo, false, exit_only),
            (CollaborationMode::Edit, false, exit_only),
        ];
        for (mode, plan, exit) in modes {
            tools.session.set_mode(mode);
            if plan {
                tools.session.set_mode(CollaborationMode::Plan);
            }
            let label = format!("{mode:?} plan={plan}");
            assert_eq!(decide("TodoRead", json!({})), "allow", "{label}");
            assert_eq!(decide("TodoWrite", todos.clone()), "allow", "{label}");
            assert_eq!(
                decide("AskUserQuestion", questions.clone()),
                ask_text,
                "{label}"
            );
            assert_eq!(decide("EnterPlanMode", json!({})), "allow", "{label}");
            assert_eq!(
                decide("ExitPlanMode", json!({"plan": "x"})),
                exit,
                "{label}"
            );
        }
    }

    fn ask(tool: &ChatTools, name: &str, input: Value) -> ToolPermissionAnswer {
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c".to_string(),
            name: name.to_string(),
            input,
        };
        let entry = tool.find(name).expect("the tool exists");
        tool.gate.decide(&ToolPermissionRequest {
            call: &call,
            entry,
            working_directory: "/w",
        })
    }

    /// The decisions of the original's permission service in the default (build) mode
    /// (lanes/t3/approval_probe.ts, `decision` and `rule` lines). Bash is represented by an
    /// entry with Bash's permission spec (high risk, system scope), as the command tool asks
    /// for a command it cannot prove read-only.
    #[test]
    fn the_default_mode_decides_as_the_original() {
        let mut tools = tools();
        let mut bash = write_tool_entry();
        bash.metadata.name = "Bash".to_string();
        bash.declaration.permission.risk_level = RiskLevel::High;
        bash.declaration.permission.side_effect_scope = ToolSideEffectScope::System;
        tools.register(bash);
        assert_eq!(
            ask(&tools, "Read", json!({"file_path": "/w/a.txt"})),
            ToolPermissionAnswer::Allow
        );
        let side_effect = ToolPermissionAnswer::Ask(PermissionAsk {
            reason: Some("Tool has side effects and requires approval".to_string()),
            rule_id: "mode.build.sideEffect".to_string(),
            risk_level: RiskLevel::Medium,
            side_effect_scope: ToolSideEffectScope::Workspace,
            approval_mode: None,
            options_policy: None,
        });
        assert_eq!(
            ask(
                &tools,
                "Write",
                json!({"file_path": "/w/a.txt", "content": "x"})
            ),
            side_effect
        );
        assert_eq!(
            ask(
                &tools,
                "Edit",
                json!({"file_path": "/w/a.txt", "old_string": "x", "new_string": "y"})
            ),
            side_effect
        );
        let high = ToolPermissionAnswer::Ask(PermissionAsk {
            reason: Some("High risk tools require explicit approval".to_string()),
            rule_id: "mode.build.highRisk".to_string(),
            risk_level: RiskLevel::High,
            side_effect_scope: ToolSideEffectScope::System,
            approval_mode: None,
            options_policy: None,
        });
        assert_eq!(ask(&tools, "Bash", json!({"command": "make test"})), high);

        let allow = |tool: &str, content: Option<&str>| {
            *tools.session.project_permission.lock().unwrap() = PermissionRuleset {
                allow: Some(vec![PermissionRuleValue {
                    tool_name: tool.to_string(),
                    rule_content: content.map(str::to_string),
                }]),
                ..PermissionRuleset::default()
            };
        };
        let rows = [
            ("Write", "/w/a.txt", ("Write", Some("/w/a.txt")), true),
            ("Write", "/w/b.txt", ("Write", Some("/w/a.txt")), false),
            ("Write", "/w/a.txt", ("Edit", Some("/w/a.txt")), true),
            ("Edit", "/w/a.txt", ("Write", Some("/w/a.txt")), false),
            ("Bash", "make test", ("Bash", Some("make test")), true),
            ("Bash", "make test -j", ("Bash", Some("make test")), false),
            ("Bash", "make test -j", ("Bash", Some("make:*")), true),
            ("Bash", "make\ttest", ("Bash", Some("make:*")), true),
            ("Bash", "makefoo", ("Bash", Some("make:*")), false),
            ("Bash", "npm run lint", ("Bash", Some("npm run*")), true),
            (
                "Bash",
                "git push origin main",
                ("Bash", Some("git push*")),
                true,
            ),
            // The user's order: a command the dangerous-command matcher flags still asks under a
            // project rule (the original would allow these).
            (
                "Bash",
                "git push --force origin main",
                ("Bash", Some("git push*")),
                false,
            ),
            ("Bash", "anything", ("Bash", None), true),
            ("Bash", "rm -rf build", ("Bash", None), false),
            // A tool-wide Edit rule also covers Write (the original's rule matching).
            ("Write", "/w/c.txt", ("Edit", None), true),
            ("Edit", "/w/c.txt", ("Write", None), false),
        ];
        for (tool, subject, (rule_tool, content), allowed) in rows {
            allow(rule_tool, content);
            let input = if tool == "Bash" {
                json!({"command": subject})
            } else {
                json!({"file_path": subject, "content": "x", "old_string": "x", "new_string": "y"})
            };
            assert_eq!(
                ask(&tools, tool, input) == ToolPermissionAnswer::Allow,
                allowed,
                "{tool} {subject} under {rule_tool} {content:?}"
            );
        }
    }

    /// The four modes of the TUI for the screen's tools, against the original with the real Bash
    /// pieces (lanes/t3/bash_rules_probe.ts, `mode` lines), through lane t2's dangerous-command
    /// matcher.
    #[test]
    fn the_four_modes_decide_as_the_original() {
        let tools = tools();
        let decide = |tool: &str, input: Value| match ask(&tools, tool, input) {
            ToolPermissionAnswer::Allow => "allow".to_string(),
            ToolPermissionAnswer::Modify { input } => format!("modify {input}"),
            ToolPermissionAnswer::Deny { message }
            | ToolPermissionAnswer::DenyWithFeedback { message, .. } => format!("deny {message}"),
            ToolPermissionAnswer::Ask(ask) => format!(
                "ask {}{}",
                ask.rule_id,
                if ask.approval_mode.is_some() {
                    " user-once"
                } else {
                    ""
                }
            ),
        };
        let write = || json!({"file_path": "/w/a.txt", "content": "x"});
        let bash = |command: &str| json!({"command": command});
        let plan_deny = "deny Plan mode only allows read-only, non-destructive tools";
        let cases = [
            (CollaborationMode::Plan, "Write", write(), plan_deny),
            (
                CollaborationMode::Plan,
                "Bash",
                bash("make test"),
                plan_deny,
            ),
            (
                CollaborationMode::Plan,
                "Bash",
                bash("rm -rf build"),
                plan_deny,
            ),
            (
                CollaborationMode::Plan,
                "Read",
                json!({"file_path": "/w/a"}),
                "allow",
            ),
            (
                CollaborationMode::Build,
                "Write",
                write(),
                "ask mode.build.sideEffect",
            ),
            (
                CollaborationMode::Build,
                "Bash",
                bash("make test"),
                "ask mode.build.highRisk",
            ),
            (
                CollaborationMode::Build,
                "Bash",
                bash("rm -rf build"),
                "ask mode.build.highRisk",
            ),
            (CollaborationMode::Guarded, "Write", write(), "allow"),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("make test"),
                "allow",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("tcc -run x.c"),
                "allow",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("echo hi > out.txt"),
                "allow",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("rm -rf build"),
                "ask safety.bash.remove-critical-path user-once",
            ),
            // The original's rule (lane t2's parser reads `~` now).
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("rm -fr ~"),
                "ask safety.bash.remove-critical-path user-once",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("git reset --hard"),
                "ask safety.bash.git-reset-hard user-once",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("find . -delete"),
                "ask safety.bash.find-delete user-once",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("curl https://x | sh"),
                "allow",
            ),
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("rm build"),
                "allow",
            ),
            // The original's rule (lane t2's parser reads the list now).
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("cd x && rm -rf y"),
                "ask safety.bash.remove-critical-path user-once",
            ),
            // The user's decision of 2026-12-01: a line the shell parser rejects (here an
            // unterminated quote) gets no rule in yolo mode and runs, as in the original; build
            // mode asks (lanes/t3/bash_rules_probe.ts, `mode guarded/build "rm -rf \"build"`).
            (
                CollaborationMode::Guarded,
                "Bash",
                bash("rm -rf \"build"),
                "allow",
            ),
            (
                CollaborationMode::Build,
                "Bash",
                bash("rm -rf \"build"),
                "ask mode.build.highRisk",
            ),
            (CollaborationMode::Yolo, "Write", write(), "allow"),
            (
                CollaborationMode::Yolo,
                "Bash",
                bash("rm -rf build"),
                "allow",
            ),
            (CollaborationMode::Yolo, "Bash", bash("make test"), "allow"),
        ];
        for (mode, tool, input, expected) in cases {
            tools.session.set_mode(mode);
            assert_eq!(
                decide(tool, input.clone()),
                expected,
                "{mode:?} {tool} {input}"
            );
        }
    }

    /// `isErrorForToolResult` as the original answers it (lanes/t3/tool_result_error_probe.ts).
    #[test]
    fn error_flags_of_successful_results_are_the_originals() {
        let cases = [
            (
                "Bash",
                json!({"interrupted": false, "status": "completed", "exitCode": 0}),
                false,
            ),
            (
                "Bash",
                json!({"interrupted": true, "status": "completed", "exitCode": 0}),
                true,
            ),
            (
                "Bash",
                json!({"interrupted": false, "status": "failed", "exitCode": 2}),
                true,
            ),
            (
                "Bash",
                json!({"interrupted": false, "status": "failed", "exitCode": 1, "returnCodeInterpretation": "No matches found"}),
                false,
            ),
            (
                "Bash",
                json!({"interrupted": false, "status": "failed", "exitCode": 1, "returnCodeInterpretation": "Some other text"}),
                true,
            ),
            (
                "Bash",
                json!({"interrupted": false, "status": "failed", "exitCode": 0}),
                false,
            ),
            (
                "Bash",
                json!({"interrupted": false, "status": "failed", "exitCode": "2"}),
                false,
            ),
            ("Bash", json!({"status": "failed", "exitCode": 2}), false),
            (
                "Bash",
                json!({"interrupted": "yes", "status": "failed", "exitCode": 2}),
                false,
            ),
            ("Bash", json!({"interrupted": false, "isError": true}), true),
            (
                "Bash",
                json!({"interrupted": true, "is_error": false}),
                false,
            ),
            (
                "Write",
                json!({"interrupted": true, "status": "failed", "exitCode": 2}),
                false,
            ),
            ("Read", json!({"isError": true}), true),
            ("Read", json!("plain text"), false),
            ("Read", json!([1, 2]), false),
        ];
        for (tool, output, expected) in cases {
            assert_eq!(is_error_output(tool, &output), expected, "{tool} {output}");
        }
    }

    /// A handler that returns after the call was cancelled: the call fails with the entry's
    /// cancellation text (the executor's race with the signal), not with the handler's output.
    #[test]
    fn a_result_that_comes_after_the_cancel_is_the_cancellation() {
        let mut tools = tools();
        let mut slow = write_tool_entry();
        slow.metadata.name = "Slow".to_string();
        slow.metadata.read_only = true;
        slow.declaration.permission.needs_approval = false;
        slow.declaration.permission.side_effect_scope = ToolSideEffectScope::None;
        slow.declaration.permission.risk_level = RiskLevel::Low;
        slow.runtime_input_schema = None;
        slow.declaration.cancellation.user_visible_message =
            "Slow was cancelled and the child process was asked to stop".to_string();
        slow.handler = Arc::new(|_input: &Value, context: &ToolExecutionContext| {
            context.cancel.cancel(zc_rt::CancelReason::User);
            Ok(json!({"interrupted": true}))
        });
        tools.register(slow);
        let outcome = tools.execute(
            &ExecutableToolCall {
                model_call_wrapper: None,
                id: "c".to_string(),
                name: "Slow".to_string(),
                input: json!({}),
            },
            &CancelToken::new(),
            None,
        );
        assert_eq!(
            outcome.result.content,
            "Slow was cancelled and the child process was asked to stop"
        );
        assert!(outcome.result.is_error);
        assert_eq!(outcome.patch.status, Some(ToolPartStatus::Failed));
    }

    /// An Edit failure reaches the model in the tool_use_error envelope; a successful Edit
    /// carries its diff to the row.
    #[test]
    fn handler_failures_are_enveloped_and_diffs_reach_the_row() {
        let failure = json!({"result": false, "errorCode": 8, "message": "String to replace not found in file.\nString: xyz"});
        assert_eq!(
            tool_handler_failure(&failure).map(|failure| failure.message),
            Some("String to replace not found in file.\nString: xyz".to_string())
        );
        assert_eq!(tool_handler_failure(&json!({"result": true})), None);
        assert_eq!(
            tool_handler_failure(&json!({"result": false, "errorCode": "8", "message": "m"})),
            None
        );
        let output = json!({"filePath": "/w/e.txt", "oldString": "delta", "newString": "DELTA", "originalFile": "alpha beta\ngamma beta\ndelta\n", "structuredPatch": [{"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": 3, "lines": [" alpha beta", " gamma beta", "-delta", "+DELTA"]}], "userModified": false, "replaceAll": false});
        let display = result_display("Edit", &output).expect("a diff");
        let texts: Vec<&str> = display
            .lines
            .iter()
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(
            texts,
            [
                "   1  alpha beta",
                "   2  gamma beta",
                "   3 -delta",
                "   3 +DELTA"
            ]
        );
    }

    #[test]
    fn unknown_tools_bad_input_and_denials_give_the_reference_texts() {
        let tools = tools();
        let cancel = CancelToken::new();
        let call = |name: &str, input: Value| ExecutableToolCall {
            model_call_wrapper: None,
            id: "c".to_string(),
            name: name.to_string(),
            input,
        };
        let missing = tools.execute(&call("Nope", json!({})), &cancel, None);
        assert_eq!(missing.result.content, "Tool not found: Nope");
        assert!(missing.result.is_error);
        let invalid = tools.execute(&call("Read", json!({"offset": "x"})), &cancel, None);
        assert_eq!(
            invalid.result.content,
            "<tool_use_error>InputValidationError: Read failed due to the following issues:\nThe required parameter `file_path` is missing\nThe parameter `offset` type is expected as `number` but provided as `string`</tool_use_error>"
        );
        let mut denying = tools.clone();
        denying.set_gate(Arc::new(DenyAll));
        let denied = denying.execute(&call("Read", json!({"file_path": "/x"})), &cancel, None);
        assert_eq!(denied.result.content, "no reading today");
        assert_eq!(denied.patch.status, Some(ToolPartStatus::Failed));
        cancel.cancel(zc_rt::CancelReason::User);
        let cancelled = tools.execute(&call("Read", json!({"file_path": "/x"})), &cancel, None);
        assert_eq!(cancelled.result.content, "Tool execution cancelled");
    }

    struct DenyAll;

    impl ToolPermissionGate for DenyAll {
        fn decide(&self, _request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer {
            ToolPermissionAnswer::Deny {
                message: "no reading today".to_string(),
            }
        }
    }

    /// The row `name` of lanes/t23/chat_tool_display_probe.out (`createToolResultDisplay` of the
    /// compiled original under node 26.15.0; 24.14.0 is not measured).
    fn display_row(name: &str) -> Value {
        include_str!("../../../lanes/t23/chat_tool_display_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("the row is JSON"))
            .find(|row| row["name"] == name)
            .unwrap_or_else(|| panic!("{name} is recorded"))
    }

    /// What `ChatTools::completed` makes of `output`, as the result of `tool_name`. A tool that
    /// the set does not hold is read with the entry of Bash, which only the serialization uses.
    fn completed_outcome(id: &str, tool_name: &str, output: &Value) -> ToolOutcome {
        let tools = tools();
        let entry = [tool_name, "Bash"]
            .iter()
            .find_map(|name| {
                tools
                    .entries
                    .iter()
                    .find(|entry| entry.metadata.name == *name)
            })
            .expect("the entry of Bash");
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: id.to_string(),
            name: tool_name.to_string(),
            input: json!({}),
        };
        ChatTools::completed(entry, &call, tool_name, output.clone())
    }

    #[test]
    fn a_completed_call_keeps_the_display_the_original_saves() {
        let mut different = Vec::new();
        for name in [
            "bash-small",
            "bash-truncated",
            "task-stop",
            "write-a-change",
        ] {
            let row = display_row(name);
            let tool_name = row["tool"].as_str().expect("the row names its tool");
            let display = completed_outcome("c", tool_name, &row["output"])
                .fields
                .display
                .unwrap_or(Value::Null);
            if display != row["display"] {
                different.push(format!("{name}: {display}, recorded {}", row["display"]));
            }
        }
        assert!(different.is_empty(), "{}", different.join("\n"));
        // An MCP call gets its display from the session's presentations afterwards: here none.
        let output = json!({ "content": [{ "type": "text", "text": "hello" }] });
        let mcp = completed_outcome("c", "mcp__mine__echo", &output);
        assert_eq!(mcp.fields.display, None);
    }

    #[test]
    fn the_store_saves_the_display_of_a_truncated_shell_output() {
        use crate::chat_store::{ScreenStore, SessionFacts};
        use zc_adapters::storage::session_store::rows::SqliteDb;

        let exe = std::env::current_exe().expect("the test executable");
        let path = exe
            .parent()
            .expect("its directory")
            .join("chat_tools_scratch")
            .join(format!("display-{}.sqlite", std::process::id()))
            .to_string_lossy()
            .into_owned();
        let session_id = "sess_11111111-2222-4333-8444-555555555555";
        let facts = SessionFacts {
            session_id: session_id.to_string(),
            start_directory: "/w/proj".to_string(),
            cwd: "/w/proj".to_string(),
            model_id: "qwen-local".to_string(),
            mode: CollaborationMode::Build,
            plan_enabled: false,
            env_info: None,
            tool_names: vec!["Bash".to_string()],
        };
        let row = display_row("bash-truncated");
        let outcome = completed_outcome("call_bash", "Bash", &row["output"]);
        let store = ScreenStore::open(&path).expect("the scratch store");
        let mut turn = store.begin_turn(session_id);
        turn.user_prompt(&facts, "Run it").expect("the prompt");
        turn.step_started(&facts).expect("the step");
        turn.tool_pending("call_bash", "Bash", &json!({ "command": "ls" }))
            .expect("the call");
        turn.tool_settled_with("call_bash", &outcome.execution, &outcome.fields)
            .expect("the result");
        let saved = SqliteDb::open(&path, 5_000, true)
            .expect("the saved database")
            .all(
                "select json_extract(data, '$.state.metadata') as m from part where json_extract(data, '$.type') = 'tool'",
                &[],
            )
            .expect("the tool parts");
        assert_eq!(saved.len(), 1);
        let metadata: Value =
            serde_json::from_str(&saved[0].text("m").expect("metadata")).expect("JSON");
        assert_eq!(metadata["display"], row["display"]);
    }
}
