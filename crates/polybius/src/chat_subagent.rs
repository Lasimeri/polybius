//! `chat_subagent`: the screen's subagents, what the Agent tool starts. Stages 1 to 4 of the
//! Agent design (lanes/t3/STATUS.md): foreground and background subagents of the two built-in
//! profiles and of the user's and the project's Markdown profiles.
//!
//! The screen has no ported `AgentRuntime`, so a child is one more run of the screen's turn loop
//! (`chat_agent::run_child_turn`) over a child session ([`ChatSession::child`]) and a child tool
//! set, as ZCodium's `createDefaultSubagentPort` runs a child runtime (runtime/methods/
//! subagent.ts) and its runner registers and finishes the task (subagent/runner.ts):
//! - The profile: the request's type resolved among the active profiles (exact name, else the
//!   name without case, white space, dashes and underscores; ambiguous and unknown names fail
//!   with the original's texts).
//! - The child's own session (`sess_subagent_<agentId>`), history, todos, plan flag and command
//!   ports; the parent's mode at the launch, the parent's permission service and project rules
//!   (grants apply to the child), memory off (the coordinator's D4).
//! - The child's tools: the parent's offered tools without Agent and SendMessage (a child has no
//!   subagents of its own) and without the plan tools (`filterSubagentChildToolNames`); Explore
//!   keeps only its allowed tools; a profile's `tools` list narrows the set.
//! - The child's request: the subagent context (`SubagentContextBuilder`: CLI prefix, the
//!   profile's prompt, the notes, the environment, then the skill listing and the context prefix
//!   with the instructions when the profile injects them), then the prompt.
//! - Approvals: the parent turn's prompter with the child's origin (the panel names the child,
//!   the coordinator's D1), under the parent's session.
//! - The registry task of type `local_agent` in the parent session's task registry: running,
//!   then completed (output and usage) or failed (the error).
//! - The child's model request runs under the Agent call's cancel token: Escape aborts it, the
//!   Agent call fails with the tool's cancellation text and the parent turn stops.
//! - The result: `AgentOutput::Completed` with the child's final answer, the tool calls it made,
//!   the tokens the endpoint reported and the run's duration.
//! - Every child's command ports are sealed when its run ends (`sealBackgroundTaskNotifications`:
//!   `subagent_cancelled` after a cancel, else `subagent_terminal`), so its background commands
//!   queue no notice nobody reads; a cancelled child stops them, an ended one hands them to the
//!   parent session (Escape and exit stop them there).
//!
//! Background (`run_in_background: true`, or a profile with `background: true`; the runner's
//! `start`): the registry entry is a backgrounded `local_agent` task with its output file
//! `<agents root>/<parent session id>/<agent id>/output.txt` (the CLI's root is
//! `<storage>/cli/agents`, [`ChatSession::agent_output_root`]); the Agent call answers
//! `AgentOutput::AsyncLaunched` at once (zc-core's formatter gives the launch text) and the child
//! runs on its own thread under its own cancel token, detached from the turn
//! (`taskAbort.detachParent`). Its end goes to the parent session's ports (lane t2's
//! `complete_background_agent` / `fail_background_agent`: output files, registry entry, the
//! notice once, the screen's wake). TaskStop on its id and the screen's Escape and exit stop it
//! through the session's [`SubagentTaskStop`] ([`BackgroundAgents`]), which cancels the child's
//! token (its model request is aborted). Its questions go to the approval panel of whichever
//! parent turn runs at that moment (the CLI broker's `activeRequestPermission`); with no turn
//! running they are denied with the CLI's text `No interactive approval handler configured for
//! <tool>` (the coordinator's D2; lanes/t3/background_agent_probe.ts).
//!
//! The child's events never reach the screen's main transcript (ZCodium keeps child events out of
//! the main session's view); the screen sees [`SubagentChange`]s for its sidebar section
//! `Subagents (n)` (a background child counts as running until it ends) and, for the read-only
//! child view (BRIEF-19), every run's prompt ([`SubagentChange::Prompt`]) and every event of the
//! child's turn ([`SubagentChange::Event`], forwarded by the run's relay thread [`RELAY_THREAD`]
//! while the turn runs, joined right after it), which the screen keeps per child
//! (`Conversation::child_transcripts`).
//!
//! SendMessage (stage 3, the runner's `sendMessageToLocalAgent`): a running child's task carries
//! its message sink ([`CoordinatorInbox`] behind zc-core's `createSubagentMessageSink`), so the
//! message is steered into its running turn and its next request carries it as a user reminder
//! (`coordinator_steer`; a text-only answer does not end the turn while one waits); a refused
//! sink queues it on the task. An ended child (foreground or background, kept as
//! [`EndedChild`] for the run of the screen) is resumed in the background: its conversation, the
//! message as a plain user message, a new running task under the SendMessage call, the output
//! file of its first run. Unknown targets, a cancelled call and an unavailable profile answer
//! with the original's texts (zc-core `subagent::runner`).
//!
//! Profiles (stage 4, BRIEF-17): the session's agent types are the built-ins and the Markdown
//! profiles its last load found ([`ChatSession::agent_definitions`]; zc-core's
//! `load_zcode_agent_profiles` over `<storage>/agents` and `<cwd>/.zcode/agents`, loaded at the
//! start and at `/new`, `/clear`, `/resume`, `/fork`). A profile decides its child's prompt (its
//! body), tools (`resolveAllowedTools` + `resolveSubagentToolAllowlist`: no list, an empty list
//! or `*` inherit), permission mode (`resolveSubagentPermissionMode`), skills (the filtered skill
//! port and listing), instructions (`injectAgentsMd`), background launch and model (without
//! providers in the configuration: the profile's model id on the screen's endpoint, its level not
//! sent). A child's first reminders follow its prompt
//! (`TurnInput::CoordinatorInput`). R-CFG-12 (BRIEF-22): when the loaded configuration declares
//! providers, a profile's `provider/model` and `thoughtLevel` are checked against its registry as
//! the original command line program checks them (it passes no selection resolver: the model
//! factory's `validateSelection`, [`registry_selection_endpoint`]) and the child runs on that
//! model's endpoint; a refused selection of a foreground child fails the Agent call with the
//! original's text before any task, sidebar row, child session or request exists (BRIEF-23,
//! `lanes/t3/resume_selection_probe.ts` case `agents`); a background child's refusal (not
//! pinned) still fails its turn and ends its row Failed. Not ported: plugin agents (no plugins), added directories (no
//! `--add-dir`), persistent agent memory (`memory`), a profile's MCP server list (`mcpServers`:
//! the child borrows every parent MCP tool its tools allow), `maxTurns` (no reader in the
//! original).
//!
//! Not built (named, with the reason): a resumed child from a saved session (the screen keeps
//! ended children only for its run, until lane t2's child-session API is wired); the idle
//! watchdog (600 s without model activity); the
//! `metadata.json` file beside the output file and a foreground child's output files (no reader
//! on this screen); moving a running foreground child to the background (`backgroundTask`: the
//! CLI never sets `autoBackgroundMs` and the screen has no key for it).
//!
//! Differences: a child that fails reports the child's own error text to the parent's model
//! (the original wraps it as `Explore subagent failed` with the error as its cause, which the
//! executor shows as the summary); the profile name match does not apply Unicode NFKC
//! normalization (no ported normalizer; the built-in names are ASCII); Escape and the screen's
//! exit stop background children (the coordinator's D3; the original leaves them running). A
//! coordinator message taken by a child turn that then ends by Escape or a failure is dropped
//! (the original moves it to the child runtime's queue, which no one drains for an ended child);
//! a message queued on a running task reaches the child only if its sink is registered again
//! (as in the original, a resume registers a new task and the queue is not carried over).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use zc_aisdk::fetch::SharedFetch;
use zc_aisdk::prompt::ModelMessage;
use zc_contracts::interfaces::context_source_port::ResolvedUserInstructions;
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponsePort;
use zc_contracts::interfaces::session_port::{
    CollaborationMode, PortError, TurnSteerRejectReason, TurnSteerResult,
};
use zc_contracts::interfaces::shared::create_session_id;
use zc_contracts::interfaces::subagent_port::{
    SubagentLaunchOptions, SubagentLaunchRequest, SubagentOptionalMethod, SubagentPort,
    SubagentRunOptions, SubagentRunRequest, SubagentSendMessageDelivery,
    SubagentSendMessageOptions, SubagentSendMessageRequest, SubagentSendMessageResult,
    SubagentTaskStatus,
};
use zc_contracts::tools::agent::{AgentOutput, AgentTextContentBlock};
use zc_contracts::tools::respond_to_coordinator::RESPOND_TO_COORDINATOR_TOOL_NAME;
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::context::types::ContextModel;
use zc_core::runtime::helpers::subagent_selection::{
    SubagentSelectionInput, resolve_subagent_selection,
};
use zc_core::runtime::methods::subagent::{
    FilteredSkillPort, resolve_subagent_execution_state, resolve_subagent_permission_mode,
    resolve_subagent_tool_allowlist,
};
use zc_core::runtime::methods::subagent_messages::{SubagentMessageText, format_subagent_message};
use zc_core::runtime_task::registry::{
    RuntimeTaskPendingMessage, RuntimeTaskRegistry, RuntimeTaskSnapshot, RuntimeTaskType,
    RuntimeTaskUsageSnapshot, is_terminal_runtime_task,
};
use zc_core::subagent::context_builder::{
    SubagentContextBuilderConfig, create_subagent_context_builder,
};
use zc_core::subagent::coordinator_response::{
    CreateCoordinatorResponsePortOptions, create_coordinator_response_port,
};
use zc_core::subagent::definitions::GetAgentDefinitions;
use zc_core::subagent::explore::{ExploreAgentPromptOptions, build_explore_agent_prompt};
use zc_core::subagent::explore_tools::build_explore_allowed_tools;
use zc_core::subagent::interaction_origin::SubagentInteractionOriginContext;
use zc_core::subagent::message_steering::{
    SteerableRuntime, SubagentSteerInput, create_subagent_message_sink,
};
use zc_core::subagent::profile::{AgentProfile, is_built_in_explore_agent_profile};
use zc_core::subagent::runner::resolve_allowed_tools;
use zc_core::subagent::runner::{
    create_runtime_task_pending_message, create_send_message_failure, create_send_message_success,
    missing_child_session_text, no_local_agent_task_text, profile_unavailable_text,
    send_message_aborted_text,
};
use zc_core::system_reminder::incoming_message::format_incoming_message;
use zc_core::system_reminder::source::sanitize_system_reminder_body;
use zc_core::tool::compat::AGENT_TOOL_NAME;
use zc_provider::config::provider_config::ProviderApiType;
use zc_provider::registry::{ModelSelectionValidation, validate_model_selection_options};
use zc_rt::registry::Handle;
use zc_rt::{CancelReason, CancelToken, Mailbox, Sender, mailbox};
use zc_shared::model_selection::ModelSelection;

use crate::chat_agent::{TurnSpec, run_child_turn};
use crate::chat_approval::{ScreenPrompter, wall_ms};
use crate::chat_client::{Delta, Endpoint, NetEvent, Sampling, TurnEnd};
use crate::chat_config::{ScreenConfig, ScreenEndpoint};
use crate::chat_parts::{PartKind, PartList};
use crate::chat_session::{ChatSession, PROVIDER_ID, prefix_messages, user_message};
use crate::chat_state::Conversation;
use crate::chat_store::{LoadedSession, SubagentMessageIds};
use crate::chat_tools::{
    ApprovalPrompter, ChatTools, PermissionAsk, ToolPermissionAnswer, ToolPermissionRequest,
};
use crate::chat_tools_exec::{
    BackgroundControl, EMBEDDED_SEARCH_BRANCH_ENABLED, ExecPorts, NoticeSealReason,
    SubagentTaskStop, background_agent_stopped_reason,
};
use zc_contracts::interfaces::session_store_port::{MessageInfo, SessionLastOutcome};

/// The answer to a background launch in a session without command ports (no task registry to
/// hold the task; the screen's sessions always have one, a test's bare session may not).
pub const BACKGROUND_WITHOUT_REGISTRY: &str =
    "Background agents need the session's task registry, which this session does not have.";

/// The error a child's run ends with when Escape stopped it (the runtime's `Turn was cancelled.`
/// of lanes/t3/agent_probe.ts `B.error`).
pub const CHILD_TURN_CANCELLED: &str = "Turn was cancelled.";

/// The tools a child never gets besides the plan tools: no subagents of its own
/// (`subagents.enabled: false` in the child's runtime), so neither Agent nor SendMessage.
pub const CHILD_WITHOUT_SUBAGENT_TOOLS: [&str; 2] = [AGENT_TOOL_NAME, "SendMessage"];

/// The state of a subagent on the sidebar (the original's statuses in its copy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubagentRowStatus {
    /// Running.
    Running,
    /// Answered.
    Completed,
    /// Its run failed.
    Failed,
    /// Escape stopped it.
    Cancelled,
    /// A saved child whose run left no outcome (the screen ended while it ran).
    Lost,
}

/// One subagent as the sidebar lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentRow {
    /// The agent id.
    pub agent_id: String,
    /// The profile (`general-purpose`, `Explore`).
    pub agent_type: String,
    /// The Agent call's description.
    pub description: String,
    /// The state.
    pub status: SubagentRowStatus,
}

/// What the screen hears of its subagents.
#[derive(Clone, Debug, PartialEq)]
pub enum SubagentChange {
    /// A child started.
    Started(SubagentRow),
    /// A child ended.
    Ended {
        /// The agent id.
        agent_id: String,
        /// How.
        status: SubagentRowStatus,
    },
    /// A run of a child begins (a fresh launch and a resume alike): its prompt opens a turn of
    /// the child's transcript on the screen (`Conversation::child_transcripts`, the child view).
    Prompt {
        /// The agent id.
        agent_id: String,
        /// The run's prompt (a resume's: the coordinator's message).
        prompt: String,
    },
    /// One event of a child's turn as its turn loop posted it, forwarded by the run's relay
    /// thread ([`RELAY_THREAD`]); the screen applies it to the child's transcript.
    Event {
        /// The agent id.
        agent_id: String,
        /// The child's event (its turn number is the parent's; the screen renumbers it).
        event: Box<NetEvent>,
    },
}

/// The name of a child run's relay thread (followed by a space and the agent id): it forwards
/// every event of the child's turn to the screen as [`SubagentChange::Event`] and sums the
/// usage the endpoint reported per request. It ends right after the child's turn returns.
pub const RELAY_THREAD: &str = "polybius-subagent-relay";

/// The relay of one child run (see [`RELAY_THREAD`]).
struct Relay {
    stop: CancelToken,
    handle: Handle<Option<i64>>,
}

impl Relay {
    /// Starts the relay of `agent_id` over the child turn's mailbox `rx`.
    fn start(host: &SubagentHost, agent_id: &str, rx: Mailbox<NetEvent>) -> Relay {
        let stop = CancelToken::new();
        let token = stop.clone();
        let screen = host.tx.clone();
        let turn = host.turn;
        let agent_id = agent_id.to_string();
        let name = format!("{RELAY_THREAD} {agent_id}");
        let handle = zc_rt::registry::spawn(&name, move || {
            let mut total_tokens: Option<i64> = None;
            // Queued events come before the stop's `Cancelled`: nothing of the turn is lost.
            while let Ok(event) = rx.recv(&token) {
                if let NetEvent::Delta {
                    delta:
                        Delta::Usage {
                            prompt_tokens,
                            completion_tokens,
                        },
                    ..
                } = &event
                {
                    let tokens =
                        i64::try_from(prompt_tokens + completion_tokens).unwrap_or(i64::MAX);
                    total_tokens = Some(total_tokens.unwrap_or(0).saturating_add(tokens));
                }
                let _ = screen.send(NetEvent::Subagent {
                    turn,
                    change: SubagentChange::Event {
                        agent_id: agent_id.clone(),
                        event: Box::new(event),
                    },
                });
            }
            total_tokens
        });
        Relay { stop, handle }
    }

    /// Ends the relay once the child's turn has returned (every event it posted is forwarded
    /// first) and returns the tokens it summed (`aggregateModelUsage`).
    fn finish(self) -> Option<i64> {
        self.stop.cancel(CancelReason::Shutdown);
        self.handle.join().unwrap_or(None)
    }
}

/// What a launch needs from the parent's turn.
#[derive(Clone)]
pub struct SubagentHost {
    /// The parent's session.
    pub session: ChatSession,
    /// The parent's offered tools, in offer order.
    pub tool_names: Vec<String>,
    /// The user's instructions the parent's prefix carries (sent to a child whose profile
    /// injects them).
    pub instructions: Option<ResolvedUserInstructions>,
    /// The parent turn's prompter (the screen's approval panel).
    pub prompter: Option<Arc<dyn ApprovalPrompter>>,
    /// Where requests go.
    pub endpoint: Endpoint,
    /// The model (a child inherits the parent's).
    pub model: String,
    /// The sampling settings.
    pub sampling: Sampling,
    /// Ask a llama.cpp server for live statistics.
    pub live_stats: bool,
    /// The transport (`None` is the network).
    pub fetch: Option<SharedFetch>,
    /// The parent's turn (the approval events carry it).
    pub turn: u64,
    /// The screen's events.
    pub tx: Sender<NetEvent>,
}

/// The background subagents of one session (`ChatSession::background_agents`; the runner's
/// `abortControllers`, kept for the session because the screen makes a port per turn): the
/// cancel token of every running background child, their threads, and the prompter of the
/// parent's running turn (the CLI broker's `activeRequestPermission`).
#[derive(Default)]
pub struct BackgroundAgents {
    /// Agent id -> the child run's own token (never the turn's).
    runs: Mutex<HashMap<String, CancelToken>>,
    /// The children's threads (finished ones are joined as new ones start).
    threads: Mutex<Vec<Handle<()>>>,
    /// The session's [`SubagentTaskStop`] is registered on its command ports.
    stop_registered: AtomicBool,
    /// The running turn's prompter and its generation.
    turn: Mutex<Option<(u64, Arc<dyn ApprovalPrompter>)>>,
    /// The last generation handed out.
    turns: AtomicU64,
    /// Every ended child of the session (foreground and background), by agent id.
    ended: Mutex<HashMap<String, EndedChild>>,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl BackgroundAgents {
    /// A turn of the parent starts with `prompter` (the screen's approval panel); until the
    /// returned guard drops, a background child's questions go to it.
    pub fn enter_turn(self: &Arc<Self>, prompter: Arc<dyn ApprovalPrompter>) -> TurnPrompterGuard {
        let generation = self.turns.fetch_add(1, Ordering::SeqCst) + 1;
        *guard(&self.turn) = Some((generation, prompter));
        TurnPrompterGuard {
            agents: self.clone(),
            generation,
        }
    }

    /// The prompter of the parent's running turn (`None`: no turn runs).
    pub fn turn_prompter(&self) -> Option<Arc<dyn ApprovalPrompter>> {
        guard(&self.turn)
            .as_ref()
            .map(|(_, prompter)| prompter.clone())
    }

    /// The ids of the background children whose run has not ended.
    pub fn running(&self) -> Vec<String> {
        let mut ids: Vec<String> = guard(&self.runs).keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Waits up to `timeout` for every child thread to end and joins them; `true` when none is
    /// left running.
    pub fn wait_for_threads(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let finished: Vec<Handle<()>> = {
                let mut threads = guard(&self.threads);
                let (done, live): (Vec<_>, Vec<_>) =
                    threads.drain(..).partition(Handle::is_finished);
                *threads = live;
                done
            };
            for handle in finished {
                // A panicked child has nothing left to report.
                let _ = handle.join();
            }
            if guard(&self.threads).is_empty() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Registers the session's stop on its command ports, once (R19 step 1).
    fn register_stop(self: &Arc<Self>, control: &Arc<dyn BackgroundControl>) {
        if self
            .stop_registered
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            control.set_subagent_task_stop(Arc::new(BackgroundAgentStop {
                control: Arc::downgrade(control),
                agents: Arc::downgrade(self),
            }));
        }
    }

    fn track(&self, agent_id: &str, token: CancelToken) {
        guard(&self.runs).insert(agent_id.to_string(), token);
    }

    fn forget(&self, agent_id: &str) {
        guard(&self.runs).remove(agent_id);
    }

    fn token(&self, agent_id: &str) -> Option<CancelToken> {
        guard(&self.runs).get(agent_id).cloned()
    }

    fn keep_thread(&self, handle: Handle<()>) {
        let mut threads = guard(&self.threads);
        threads.retain(|thread| !thread.is_finished());
        threads.push(handle);
    }

    /// Keeps an ended child for a later resume (replacing its earlier run).
    fn keep_ended(&self, agent_id: &str, child: EndedChild) {
        guard(&self.ended).insert(agent_id.to_string(), child);
    }

    /// The ended child `agent_id`. A background child that TaskStop has just ended may still be
    /// unwinding on its thread: its conversation is waited for while its run is tracked (or until
    /// `cancel`). `None`: no run of this id ended in this screen run.
    fn ended_child(&self, agent_id: &str, cancel: &CancelToken) -> Option<EndedChild> {
        loop {
            if let Some(child) = guard(&self.ended).get(agent_id) {
                return Some(child.clone());
            }
            if self.token(agent_id).is_none() || cancel.is_cancelled() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Ends a turn's hold on [`BackgroundAgents`]'s prompter slot (only its own: a later turn that
/// started meanwhile keeps the slot).
pub struct TurnPrompterGuard {
    agents: Arc<BackgroundAgents>,
    generation: u64,
}

impl Drop for TurnPrompterGuard {
    fn drop(&mut self) {
        let mut turn = guard(&self.agents.turn);
        if turn
            .as_ref()
            .is_some_and(|(generation, _)| *generation == self.generation)
        {
            *turn = None;
        }
    }
}

/// The session's stop of background subagents (ZCodium's `SubagentPort.stopTask`, R19 step 1):
/// lane t2's `stop_background_agent` on the parent's ports with the child's own token as the
/// abort. Weak links: the ports hold this stop.
struct BackgroundAgentStop {
    control: Weak<dyn BackgroundControl>,
    agents: Weak<BackgroundAgents>,
}

impl SubagentTaskStop for BackgroundAgentStop {
    fn stop_task(&self, task_id: &str) -> Result<Option<RuntimeTaskSnapshot>, PortError> {
        let Some(control) = self.control.upgrade() else {
            return Ok(None);
        };
        let ports = ExecPorts {
            background_control: Some(control),
            ..ExecPorts::default()
        };
        let token = self
            .agents
            .upgrade()
            .and_then(|agents| agents.token(task_id));
        Ok(ports.stop_background_agent(task_id, &|| {
            if let Some(token) = &token {
                token.cancel(background_agent_stopped_reason(task_id));
            }
        }))
    }
}

/// A background child's prompter: the CLI's broker hands every request to the approval handler
/// of the turn that runs when it comes, whichever turn launched the child; with none running it
/// denies (`No interactive approval handler configured for <tool>`, the coordinator's D2).
struct TurnRoutedPrompter {
    agents: Arc<BackgroundAgents>,
    child: ChatSession,
    origin: SubagentInteractionOriginContext,
}

impl ApprovalPrompter for TurnRoutedPrompter {
    fn ask(
        &self,
        request: &ToolPermissionRequest<'_>,
        ask: &PermissionAsk,
        cancel: &CancelToken,
    ) -> ToolPermissionAnswer {
        match self.agents.turn_prompter() {
            Some(prompter) => prompter
                .for_child(&self.child, &self.origin)
                .unwrap_or(prompter)
                .ask(request, ask, cancel),
            None => ScreenPrompter::without_handler(self.child.clone(), Some(self.origin.clone()))
                .ask(request, ask, cancel),
        }
    }
}

/// A subagent's inbox for its coordinator's messages (`ChatSession::coordinator_inbox`; the
/// child runtime's active-turn steering that `steerTurn` with delivery `guide` reaches). Open
/// while the child's turn runs: a message is kept, worded as the model reads it
/// (`formatIncomingMessage` with `coordinator_steer`, nested reminder tags neutralized), until
/// the turn loop takes it into its next request. Closed, it refuses with `no_active_turn` (the
/// sink tries again for 200 ms, then the port queues the message on the task).
#[derive(Default)]
pub struct CoordinatorInbox {
    state: Mutex<InboxState>,
}

#[derive(Default)]
struct InboxState {
    open: bool,
    pending: Vec<String>,
}

impl CoordinatorInbox {
    /// The child's turn starts: messages are taken from now on.
    pub fn open(&self) {
        let mut state = guard(&self.state);
        state.open = true;
        state.pending.clear();
    }

    /// The child's turn ended: later messages are refused. Returns how many taken messages no
    /// request carried (a turn that ended by Escape or a failure drops them).
    pub fn close(&self) -> usize {
        let mut state = guard(&self.state);
        state.open = false;
        std::mem::take(&mut state.pending).len()
    }

    /// The messages taken since the last call, oldest first, as reminder bodies.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut guard(&self.state).pending)
    }

    /// At a text-only answer: `true` when a message waits (the turn goes on with it), else the
    /// inbox closes in the same step, so that no message slips between the check and the end.
    pub fn hold_open_for_pending(&self) -> bool {
        let mut state = guard(&self.state);
        if state.open && !state.pending.is_empty() {
            return true;
        }
        state.open = false;
        false
    }
}

impl SteerableRuntime for CoordinatorInbox {
    fn steer_turn(&self, input: &SubagentSteerInput) -> TurnSteerResult {
        let mut state = guard(&self.state);
        if !state.open {
            return TurnSteerResult::Rejected {
                active_turn_id: None,
                reason: TurnSteerRejectReason::NoActiveTurn,
            };
        }
        state
            .pending
            .push(sanitize_system_reminder_body(&format_incoming_message(
                &input.input,
                input.input_presentation,
            )));
        TurnSteerResult::Queued {
            pending_input_id: input.input_id.clone(),
            queue_length: i64::try_from(state.pending.len()).unwrap_or(i64::MAX),
            turn_id: String::new(),
        }
    }
}

/// A wake the screen installs (`chat::install_notice_wake`).
type Wake = Arc<dyn Fn() + Send + Sync>;

/// The responses of a session's subagents to it (`ChatSession::subagent_messages`; ZCodium's
/// `subagent-message` runtime commands, `enqueueSubagentMessage`): each one the
/// `<subagent-message>` block of `format_subagent_message`, oldest first. The session's running
/// turn takes all of them before its next request (`take_all`, presentation
/// `subagent_reply_steer`); while no turn runs, each starts a turn of its own (`take_first`,
/// presentation `subagent_reply`), after the wake told the screen. A response is handed out once.
/// Each response keeps the ids the session store saves beside it (R21: lane t2's
/// `TurnRecorder::subagent_message`).
#[derive(Default)]
pub struct SubagentMessages {
    state: Mutex<MessagesState>,
}

/// One queued response: its `<subagent-message>` block (what the store saves; the model reads
/// it through `format_incoming_message`) and the ids of the `subagent-message` runtime command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentResponse {
    /// `format_subagent_message` of the response.
    pub block: String,
    /// `responseId`, `agentId`, `agentType`, `childSessionId`, `childToolCallId`,
    /// `parentToolCallId`.
    pub ids: SubagentMessageIds,
}

#[derive(Default)]
struct MessagesState {
    pending: Vec<SubagentResponse>,
    /// The response the last `take_first` handed to an idle turn, until that turn's saver takes
    /// it (`take_delivered`).
    delivered: Option<SubagentResponse>,
    wake: Option<Wake>,
}

impl SubagentMessages {
    /// Queues one response and wakes the screen (outside the lock).
    pub fn push(&self, response: SubagentResponse) {
        let wake = {
            let mut state = guard(&self.state);
            state.pending.push(response);
            state.wake.clone()
        };
        if let Some(wake) = wake {
            wake();
        }
    }

    /// Every queued response, oldest first (the running turn's next request).
    pub fn take_all(&self) -> Vec<SubagentResponse> {
        std::mem::take(&mut guard(&self.state).pending)
    }

    /// The oldest queued response's block (the idle delivery: one turn per response); the
    /// response is kept for the idle turn's saver (`take_delivered`).
    pub fn take_first(&self) -> Option<String> {
        let mut state = guard(&self.state);
        if state.pending.is_empty() {
            return None;
        }
        let response = state.pending.remove(0);
        let block = response.block.clone();
        state.delivered = Some(response);
        Some(block)
    }

    /// The response the last `take_first` handed out, once (the idle turn's input row).
    pub fn take_delivered(&self) -> Option<SubagentResponse> {
        guard(&self.state).delivered.take()
    }

    /// How many responses wait.
    pub fn len(&self) -> usize {
        guard(&self.state).pending.len()
    }

    /// True when no response waits.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Calls `wake` after each response is queued (from the child's thread).
    pub fn set_wake(&self, wake: Wake) {
        guard(&self.state).wake = Some(wake);
    }
}

/// The port a child's RespondToCoordinator answers through: bound to the child's agent id and
/// type, its session and the parent's Agent call; a response goes into the parent session's
/// [`SubagentMessages`] as its `<subagent-message>` block (the original's `enqueueSubagentMessage`
/// on the parent runtime; there is no stale branch to drop on this screen).
fn coordinator_response_port(
    parent: &ChatSession,
    agent_id: &str,
    agent_type: &str,
    child_session_id: &str,
    parent_tool_call_id: &str,
) -> Arc<dyn CoordinatorResponsePort> {
    let queue = parent.subagent_messages.clone();
    create_coordinator_response_port(CreateCoordinatorResponsePortOptions {
        agent_id: agent_id.to_string(),
        agent_type: agent_type.to_string(),
        child_session_id: child_session_id.to_string(),
        parent_tool_call_id: Some(parent_tool_call_id.to_string()),
        create_response_id: None,
        enqueue: Arc::new(move |input| {
            queue.push(SubagentResponse {
                block: format_subagent_message(&SubagentMessageText {
                    agent_id: &input.agent_id,
                    agent_type: &input.agent_type,
                    summary: &input.summary,
                    message: &input.message,
                }),
                ids: SubagentMessageIds {
                    response_id: input.response_id.clone(),
                    agent_id: input.agent_id.clone(),
                    agent_type: input.agent_type.clone(),
                    child_session_id: input.child_session_id.clone(),
                    child_tool_call_id: input.child_tool_call_id.clone(),
                    parent_tool_call_id: input.parent_tool_call_id.clone(),
                },
            });
            Ok(())
        }),
    })
}

/// An ended child, kept for the run of the screen so that SendMessage can resume it: its
/// session (todos, read state, reminder history) and its whole conversation up to its last
/// answer (ZCodium resumes it from the session store's persisted messages).
#[derive(Clone)]
pub struct EndedChild {
    session: ChatSession,
    conversation: Vec<ModelMessage>,
}

/// The conversation a child's run leaves: its first request with the first step's reminders in
/// front of the prompt (as `turn_loop` sends them), then every step's messages.
fn conversation_after(messages: &[ModelMessage], record: &PartList) -> Vec<ModelMessage> {
    let mut conversation = messages.to_vec();
    let prompt_at = conversation.len().saturating_sub(1);
    conversation.splice(prompt_at..prompt_at, record.lead_messages());
    conversation.extend(record.model_messages());
    conversation
}

/// The task registry behind a session's command ports (lane t2's).
fn session_registry(session: &ChatSession) -> Option<Arc<dyn RuntimeTaskRegistry>> {
    session
        .exec
        .bash_background
        .as_ref()
        .and_then(|port| port.runtime_task_ports())
        .map(|ports| ports.registry)
}

/// Registers the child's message sink on its task and hands it what was queued on the task
/// before (`createMessageSinkRegistration` + `flushPendingMessages`; a message the sink refuses
/// goes back to the task with the ones after it).
fn register_message_sink(
    registry: &dyn RuntimeTaskRegistry,
    agent_id: &str,
    inbox: &Arc<CoordinatorInbox>,
    trace: &TraceContext,
) {
    let runtime: Arc<dyn SteerableRuntime> = inbox.clone();
    let sink = create_subagent_message_sink(runtime, trace.clone());
    registry.update(agent_id, &mut |task| RuntimeTaskSnapshot {
        message_sink: Some(sink.clone()),
        ..task.clone()
    });
    let pending = registry.drain_messages(agent_id);
    for (index, message) in pending.iter().enumerate() {
        if sink.0.send(message).is_err() {
            for undelivered in &pending[index..] {
                registry.queue_message(agent_id, undelivered.clone());
            }
            return;
        }
    }
}

/// The output file of a background child (`createSubagentLifecycle`).
pub fn agent_output_file(root: &str, parent_session_id: &str, agent_id: &str) -> String {
    Path::new(root)
        .join(parent_session_id)
        .join(agent_id)
        .join("output.txt")
        .to_string_lossy()
        .into_owned()
}

/// Which child [`run_child`] runs and how.
struct ChildLaunch<'a> {
    /// The agent id and the child's session id.
    ids: (&'a str, &'a str),
    /// The session's background agents for a background child (its questions go to whichever
    /// parent turn runs), `None` for a foreground one.
    background: Option<&'a Arc<BackgroundAgents>>,
    /// The ended run this one resumes.
    earlier: Option<&'a EndedChild>,
    /// When the run (or the launch) started.
    started: Instant,
}

/// One child's run to its end.
struct ChildRun {
    end: TurnEnd,
    record: PartList,
    total_tokens: Option<i64>,
    total_duration_ms: i64,
}

/// Runs the child of `profile` on this thread (the runtime's `runExploreAgent`), then seals its
/// command ports: a cancelled child stops its background commands, an ended one hands them to
/// the parent session. `background`: the session's background agents (the child asks through
/// the running turn's panel), else the launching turn's prompter. While the child's turn runs
/// its task carries the child's message sink (SendMessage steers into the turn); at its end the
/// child is kept for a resume ([`BackgroundAgents::keep_ended`]).
fn run_child(
    host: &SubagentHost,
    profile: &AgentProfile,
    request: &SubagentRunRequest,
    launch: ChildLaunch<'_>,
    cancel: &CancelToken,
) -> ChildRun {
    let ChildLaunch {
        ids: (agent_id, child_session_id),
        background,
        earlier,
        started,
    } = launch;
    let mut child = host
        .session
        .child(child_session_id, &request.working_directory);
    if let Some(earlier) = earlier {
        // A resumed child goes on with what its earlier run left (ZCodium restores the child
        // session from its store); mode, directory and command ports are new.
        child.todos = earlier.session.todos.clone();
        child.read_file_state = earlier.session.read_file_state.clone();
        child.reminder_history = earlier.session.reminder_history.clone();
    }
    // BRIEF-17: what the profile decides for a new and a resumed child alike: its permission
    // mode, its skills, its model.
    apply_profile_mode(&host.session, &child, profile);
    restrict_child_skills(&mut child, profile);
    let target = child_target(host, profile);
    let model = target.model.clone();
    let mut tools = ChatTools::new(child.clone());
    // R26: the parent's MCP tools, borrowed (`resolveSubagentToolAllowlist`: a profile that
    // inherits the available tools gets them all, a profile with its own list only those it
    // names, built-in Explore none); `host.tool_names` holds the ones the parent's turn offers.
    if let Some(mcp) = &child.mcp {
        for entry in mcp.tool_entries() {
            tools.register(entry);
        }
    }
    tools.retain(&child_tool_names(&host.tool_names, profile));
    // BRIEF-11 (R20 item 6): the child of a saved session is saved: its session row
    // (`subagent_child` under the parent, agent `zcode-<type>`; a resumed child keeps its row),
    // then its turns through the turn loop's recorder like any session's. A failed write is
    // the parent's store notice.
    if let Some(store) = &child.store {
        let facts = child.facts(&model, tools.names());
        if let Err(text) = store.begin_child_session(
            &facts,
            &request.session_id,
            &format!("zcode-{}", request.agent_type),
            &request.prompt,
        ) {
            host.session.keep_store_notice(text);
        }
    }
    // The child's channel to this session (RespondToCoordinator; its calls run in the subagent
    // scope).
    tools.set_coordinator_response_port(coordinator_response_port(
        &host.session,
        agent_id,
        &request.agent_type,
        child_session_id,
        &request.parent_tool_call_id,
    ));
    let origin = SubagentInteractionOriginContext {
        agent_id: agent_id.to_string(),
        agent_type: request.agent_type.clone(),
        child_session_id: child_session_id.to_string(),
        description: request.description.clone(),
        parent_session_id: request.session_id.clone(),
        parent_tool_call_id: Some(request.parent_tool_call_id.clone()),
        parent_turn_id: request.turn_id.clone(),
    };
    match background {
        Some(agents) => tools.set_prompter(Arc::new(TurnRoutedPrompter {
            agents: agents.clone(),
            child: child.clone(),
            origin,
        })),
        None => {
            if let Some(prompter) = &host.prompter {
                tools.set_prompter(
                    prompter
                        .for_child(&child, &origin)
                        .unwrap_or_else(|| prompter.clone()),
                );
            }
        }
    }
    let resumed = earlier.is_some();
    let messages = match earlier {
        // The resumed run's prompt is the coordinator's message as a plain user message
        // (`coordinator_input`) after the earlier conversation (lanes/t3/send_message_probe.ts
        // `R.child.2.shape`).
        Some(earlier) => {
            let mut messages = earlier.conversation.clone();
            messages.push(user_message(&request.prompt));
            messages
        }
        None => child_request(
            &child,
            profile,
            &model,
            host.instructions.as_ref(),
            &request.prompt,
        ),
    };
    child.coordinator_inbox.open();
    if let Some(registry) = session_registry(&host.session) {
        register_message_sink(
            registry.as_ref(),
            agent_id,
            &child.coordinator_inbox,
            &request.trace,
        );
    }
    // The context prefix a compaction keeps: a fresh child's request is its prefix and its
    // prompt; a resumed one keeps its leading system messages (its earlier conversation does not
    // record where its prefix ended).
    let prefix_len = if resumed {
        messages
            .iter()
            .take_while(|message| matches!(message, ModelMessage::System { .. }))
            .count()
    } else {
        messages.len().saturating_sub(1)
    };
    tools.set_prefix_len(prefix_len);
    // BRIEF-19: the run's prompt opens a turn of the child's transcript on the screen, then the
    // relay forwards the turn's events to it while the turn runs.
    post_change(
        host,
        SubagentChange::Prompt {
            agent_id: agent_id.to_string(),
            prompt: request.prompt.clone(),
        },
    );
    let (tx, rx) = mailbox();
    let relay = Relay::start(host, agent_id, rx);
    let (end, record) = run_child_turn(TurnSpec {
        turn: host.turn,
        endpoint: target.endpoint,
        model,
        sampling: host.sampling.clone(),
        live_stats: target.live_stats,
        messages: messages.clone(),
        tools,
        fetch: host.fetch.clone(),
        cancel: cancel.clone(),
        tx,
    });
    // The child's usage is what the endpoint reported per request.
    let total_tokens = relay.finish();
    // A message taken after the last request (Escape, a failure) reaches no request.
    child.coordinator_inbox.close();
    // Kept before the task is marked ended, so that a SendMessage that sees the end finds it.
    host.session.background_agents.keep_ended(
        agent_id,
        EndedChild {
            session: child.clone(),
            conversation: conversation_after(&messages, &record),
        },
    );
    let total_duration_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    if end == TurnEnd::Stopped {
        child
            .exec
            .seal_background_task_notifications(NoticeSealReason::SubagentCancelled);
        // A cancelled child cancels its own background tasks.
        let _ = child.shut_down();
    } else {
        child
            .exec
            .seal_background_task_notifications(NoticeSealReason::SubagentTerminal);
        // An ended child's background commands keep running, as in the original; Escape and
        // the screen's exit stop them with the parent's.
        host.session.adopt_child_commands(child.exec.clone());
    }
    ChildRun {
        end,
        record,
        total_tokens,
        total_duration_ms,
    }
}

/// The completed record of a child's run (`AgentCompletedOutput`).
fn completed_output(agent_id: &str, request: &SubagentRunRequest, run: &ChildRun) -> AgentOutput {
    AgentOutput::Completed {
        agent_id: agent_id.to_string(),
        agent_type: request.agent_type.clone(),
        description: request.description.clone(),
        prompt: request.prompt.clone(),
        content: vec![AgentTextContentBlock {
            type_: Default::default(),
            text: final_response(&run.record),
        }],
        total_tool_use_count: tool_use_count(&run.record),
        total_duration_ms: run.total_duration_ms,
        total_tokens: run.total_tokens,
        usage: None,
    }
}

fn post_change(host: &SubagentHost, change: SubagentChange) {
    let _ = host.tx.send(NetEvent::Subagent {
        turn: host.turn,
        change,
    });
}

/// The screen's `SubagentPort` (the parent's tools get it as `ToolExecutionContext::
/// subagent_port`).
pub struct ScreenSubagentPort {
    host: SubagentHost,
    definitions: GetAgentDefinitions,
}

impl ScreenSubagentPort {
    /// The port of one parent turn, with the session's agent types (the built-ins and the
    /// profiles its last load found, BRIEF-17).
    pub fn new(host: SubagentHost) -> ScreenSubagentPort {
        let snapshot = host.session.agent_definitions();
        ScreenSubagentPort {
            host,
            definitions: Arc::new(move || snapshot.clone()),
        }
    }

    /// The parent session's task registry (lane t2's, behind the command ports).
    fn registry(&self) -> Option<Arc<dyn RuntimeTaskRegistry>> {
        session_registry(&self.host.session)
    }

    fn post(&self, change: SubagentChange) {
        post_change(&self.host, change);
    }

    fn started_row(&self, agent_id: &str, request: &SubagentRunRequest) {
        self.post(SubagentChange::Started(SubagentRow {
            agent_id: agent_id.to_string(),
            agent_type: request.agent_type.clone(),
            description: request.description.clone(),
            status: SubagentRowStatus::Running,
        }));
    }

    /// Runs the child of `profile` to its end (the runner's foreground `run`).
    fn run_profile(
        &self,
        profile: &AgentProfile,
        request: &SubagentRunRequest,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        // BRIEF-23 (`lanes/t3/resume_selection_probe.ts` case `agents`, R1): a selection the
        // registry refuses fails the call with the original's text before any task, sidebar row
        // or child session exists (the original's subagent directory stays empty).
        if let Some(text) = child_target(&self.host, profile).endpoint.refusal {
            return Err(PortError::named("CoreError", text));
        }
        let started = Instant::now();
        let agent_id = format!("agent_{}", zc_libs::ids::uuid_v4());
        let child_session_id = create_session_id(Some(&format!("subagent_{agent_id}")));
        let registry = self.registry();
        if let Some(registry) = &registry {
            registry.register(running_task(&agent_id, &child_session_id, request, false));
        }
        self.started_row(&agent_id, request);
        let run = run_child(
            &self.host,
            profile,
            request,
            ChildLaunch {
                ids: (&agent_id, &child_session_id),
                background: None,
                earlier: None,
                started,
            },
            cancel,
        );
        let total_duration_ms = run.total_duration_ms;
        match &run.end {
            TurnEnd::Complete => {
                let output = completed_output(&agent_id, request, &run);
                let total_tokens = run.total_tokens;
                let tool_uses = tool_use_count(&run.record);
                if let Some(registry) = &registry {
                    registry.update(&agent_id, &mut |task| RuntimeTaskSnapshot {
                        status: SubagentTaskStatus::Completed,
                        completed_at: Some(wall_ms()),
                        output: Some(output.clone()),
                        usage: Some(RuntimeTaskUsageSnapshot {
                            duration_ms: Some(total_duration_ms as f64),
                            model_usage: None,
                            tool_use_count: Some(tool_uses as f64),
                            total_tokens: total_tokens.map(|tokens| tokens as f64),
                        }),
                        message_sink: None,
                        pending_messages: None,
                        ..task.clone()
                    });
                }
                self.post(SubagentChange::Ended {
                    agent_id,
                    status: SubagentRowStatus::Completed,
                });
                Ok(output)
            }
            TurnEnd::Stopped => {
                self.fail_task(
                    registry.as_deref(),
                    &agent_id,
                    CHILD_TURN_CANCELLED,
                    total_duration_ms,
                );
                self.post(SubagentChange::Ended {
                    agent_id,
                    status: SubagentRowStatus::Cancelled,
                });
                Err(PortError::Cancelled(
                    cancel.reason().unwrap_or(CancelReason::User),
                ))
            }
            TurnEnd::Failed(message) => {
                self.fail_task(registry.as_deref(), &agent_id, message, total_duration_ms);
                self.post(SubagentChange::Ended {
                    agent_id,
                    status: SubagentRowStatus::Failed,
                });
                Err(PortError::named("CoreError", message.clone()))
            }
        }
    }

    /// Starts the child of `profile` in the background (the runner's `start`): registers the
    /// backgrounded task, runs the child on its own thread under its own token and answers the
    /// launch at once. The child's end goes to the parent session's ports.
    fn start_background(
        &self,
        profile: &AgentProfile,
        request: &SubagentRunRequest,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        // A launch whose call was already cancelled does not start (`taskAbort.abort` before the
        // run: the session never becomes ready, the registry entry is removed, `start` throws).
        if cancel.is_cancelled() {
            return Err(PortError::Cancelled(
                cancel.reason().unwrap_or(CancelReason::User),
            ));
        }
        let Some(control) = self.host.session.exec.background_control.clone() else {
            return Err(PortError::named("CoreError", BACKGROUND_WITHOUT_REGISTRY));
        };
        let agents = self.host.session.background_agents.clone();
        agents.register_stop(&control);
        let started = Instant::now();
        let agent_id = format!("agent_{}", zc_libs::ids::uuid_v4());
        let child_session_id = create_session_id(Some(&format!("subagent_{agent_id}")));
        let output_file = agent_output_file(
            &self.host.session.agent_output_root,
            &request.session_id,
            &agent_id,
        );
        let mut task = running_task(&agent_id, &child_session_id, request, true);
        task.output_file = Some(output_file.clone());
        control.task_registry().register(task);
        let output = AgentOutput::AsyncLaunched {
            is_async: zc_contracts::True,
            agent_id: agent_id.clone(),
            agent_type: request.agent_type.clone(),
            description: request.description.clone(),
            prompt: request.prompt.clone(),
            child_session_id: child_session_id.clone(),
            background_task_id: agent_id.clone(),
            output_file,
            can_read_output_file: request.caller_can_read_output_file == Some(true),
        };
        self.run_in_background(
            profile,
            request,
            (agent_id, child_session_id),
            started,
            None,
        );
        Ok(output)
    }

    /// Runs a registered background child on its own thread under its own token (detached from
    /// the turn); its end goes to the parent session's ports and the sidebar.
    fn run_in_background(
        &self,
        profile: &AgentProfile,
        request: &SubagentRunRequest,
        ids: (String, String),
        started: Instant,
        earlier: Option<EndedChild>,
    ) {
        let (agent_id, child_session_id) = ids;
        let agents = self.host.session.background_agents.clone();
        let token = CancelToken::new();
        agents.track(&agent_id, token.clone());
        self.started_row(&agent_id, request);
        let host = self.host.clone();
        let profile = profile.clone();
        let request = request.clone();
        let thread_agents = agents.clone();
        let handle = zc_rt::registry::spawn("polybius-subagent", move || {
            let run = run_child(
                &host,
                &profile,
                &request,
                ChildLaunch {
                    ids: (&agent_id, &child_session_id),
                    background: Some(&thread_agents),
                    earlier: earlier.as_ref(),
                    started,
                },
                &token,
            );
            let exec = &host.session.exec;
            let status = match &run.end {
                TurnEnd::Complete => {
                    exec.complete_background_agent(
                        &agent_id,
                        &completed_output(&agent_id, &request, &run),
                    );
                    SubagentRowStatus::Completed
                }
                // The stop already ended the task (killed, its notice queued or claimed).
                TurnEnd::Stopped => SubagentRowStatus::Cancelled,
                TurnEnd::Failed(message) => {
                    exec.fail_background_agent(&agent_id, message);
                    SubagentRowStatus::Failed
                }
            };
            thread_agents.forget(&agent_id);
            post_change(&host, SubagentChange::Ended { agent_id, status });
        });
        agents.keep_thread(handle);
    }

    /// SendMessage to a child that has not ended (`deliverMessageToRunningAgent`): through its
    /// sink into its running turn (`steered`); without a sink, or when the sink refuses (its turn
    /// has just ended), queued on the task (`queued`).
    fn deliver_to_running(
        registry: &dyn RuntimeTaskRegistry,
        task: &RuntimeTaskSnapshot,
        message: RuntimeTaskPendingMessage,
    ) -> SubagentSendMessageResult {
        let steered = task
            .message_sink
            .as_ref()
            .is_some_and(|sink| sink.0.send(&message).is_ok());
        let delivery = if steered {
            SubagentSendMessageDelivery::Steered
        } else {
            registry.queue_message(&task.task_id, message.clone());
            SubagentSendMessageDelivery::Queued
        };
        create_send_message_success(task, &message.id, delivery)
    }

    /// SendMessage to an ended child (`resumeTerminalAgentInBackground`): the child runs again in
    /// the background with its earlier conversation and the message as its prompt, under a new
    /// running task (the SendMessage call as its parent call, the summary as its description);
    /// the answer names the old status and the output file, which stays where the first run's
    /// was. A child of this screen run whose conversation is gone (none ended under this id)
    /// starts from a fresh request, as an empty store would.
    fn resume_in_background(
        &self,
        task: &RuntimeTaskSnapshot,
        request: &SubagentSendMessageRequest,
        message: &RuntimeTaskPendingMessage,
        cancel: &CancelToken,
    ) -> Result<SubagentSendMessageResult, PortError> {
        let profiles = (self.definitions)().active_agents;
        let Some(profile) = profiles
            .iter()
            .find(|profile| profile.name == task.agent_type)
        else {
            return Ok(create_send_message_failure(
                &request.to,
                &profile_unavailable_text(&task.agent_id, &task.agent_type),
            ));
        };
        let Some(child_session_id) = task.child_session_id.clone() else {
            return Ok(create_send_message_failure(
                &request.to,
                &missing_child_session_text(&task.agent_id),
            ));
        };
        let Some(control) = self.host.session.exec.background_control.clone() else {
            return Err(PortError::named("CoreError", BACKGROUND_WITHOUT_REGISTRY));
        };
        let agents = self.host.session.background_agents.clone();
        agents.register_stop(&control);
        let earlier = agents.ended_child(&task.agent_id, cancel);
        let resume = SubagentRunRequest {
            session_id: request.session_id.clone(),
            turn_id: request.turn_id.clone(),
            parent_tool_call_id: request.parent_tool_call_id.clone(),
            agent_type: task.agent_type.clone(),
            // `request.summary || task.description`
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
        let output_file = match task.output_file.as_deref().map(Path::new) {
            Some(file) => file
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join("output.txt")
                .to_string_lossy()
                .into_owned(),
            None => agent_output_file(
                &self.host.session.agent_output_root,
                &request.session_id,
                &task.agent_id,
            ),
        };
        let started = Instant::now();
        let mut running = running_task(&task.agent_id, &child_session_id, &resume, true);
        running.output_file = Some(output_file.clone());
        control.task_registry().register(running);
        self.run_in_background(
            profile,
            &resume,
            (task.agent_id.clone(), child_session_id),
            started,
            earlier,
        );
        let answered = RuntimeTaskSnapshot {
            output_file: Some(output_file),
            ..task.clone()
        };
        Ok(create_send_message_success(
            &answered,
            &message.id,
            SubagentSendMessageDelivery::ResumedBackground,
        ))
    }

    /// SendMessage to an agent this run's task registry does not know (BRIEF-11, the
    /// coordinator's order; the original's registry lives as long as its runtime, so a reopened
    /// parent answers `No active local_agent task found`): when the parent is saved and the
    /// store holds an ended child of that id under this parent (`ScreenStore::load_child`), the
    /// child runs again in the background with its saved conversation and the message as its
    /// prompt, under a new running task, as an ended child of this run is resumed
    /// (`resume_in_background`). Its agent type is the saved agent name without `zcode-`; its
    /// description the summary, else the child session's title; its old status the session's
    /// last outcome. Otherwise the original's failure.
    fn resume_saved_child(
        &self,
        request: &SubagentSendMessageRequest,
    ) -> Result<SubagentSendMessageResult, PortError> {
        let unknown = || {
            Ok(create_send_message_failure(
                &request.to,
                &no_local_agent_task_text(&request.to),
            ))
        };
        let Some(store) = self.host.session.store.clone() else {
            return unknown();
        };
        let Ok(loaded) = store.load_child(&request.session_id, &request.to) else {
            return unknown();
        };
        let child_session_id = loaded.info.id.clone();
        let agent = store
            .session_port()
            .messages(&child_session_id)
            .ok()
            .and_then(|messages| {
                messages.iter().find_map(|message| match &message.info {
                    MessageInfo::User(user) => Some(user.agent.clone()),
                    _ => None,
                })
            })
            .unwrap_or_default();
        let agent_type = agent.strip_prefix("zcode-").unwrap_or(&agent).to_string();
        let profiles = (self.definitions)().active_agents;
        let Some(profile) = profiles.iter().find(|profile| profile.name == agent_type) else {
            return Ok(create_send_message_failure(
                &request.to,
                &profile_unavailable_text(&request.to, &agent_type),
            ));
        };
        let Some(control) = self.host.session.exec.background_control.clone() else {
            return Err(PortError::named("CoreError", BACKGROUND_WITHOUT_REGISTRY));
        };
        self.host.session.background_agents.register_stop(&control);
        let resume = SubagentRunRequest {
            session_id: request.session_id.clone(),
            turn_id: request.turn_id.clone(),
            parent_tool_call_id: request.parent_tool_call_id.clone(),
            agent_type: agent_type.clone(),
            description: if request.summary.is_empty() {
                loaded.info.title.clone()
            } else {
                request.summary.clone()
            },
            prompt: request.message.clone(),
            caller_can_read_output_file: None,
            working_directory: request.working_directory.clone(),
            workspace_root: request.workspace_root.clone(),
            trace: request.trace.clone(),
        };
        let earlier = self.saved_child(&loaded, profile, &resume);
        let output_file = agent_output_file(
            &self.host.session.agent_output_root,
            &request.session_id,
            &request.to,
        );
        let mut running = running_task(&request.to, &child_session_id, &resume, true);
        running.output_file = Some(output_file);
        control.task_registry().register(running.clone());
        let message = create_runtime_task_pending_message(request, wall_ms());
        self.run_in_background(
            profile,
            &resume,
            (request.to.clone(), child_session_id),
            Instant::now(),
            Some(earlier),
        );
        let answered = RuntimeTaskSnapshot {
            status: match loaded.info.last_outcome {
                Some(SessionLastOutcome::Error) => SubagentTaskStatus::Failed,
                Some(SessionLastOutcome::Interrupted) => SubagentTaskStatus::Cancelled,
                _ => SubagentTaskStatus::Completed,
            },
            ..running
        };
        Ok(create_send_message_success(
            &answered,
            &message.id,
            SubagentSendMessageDelivery::ResumedBackground,
        ))
    }

    /// An ended child as the store kept it: its session (todos through the store, the reminder
    /// history its saved turns make) and its conversation (the child's request prefix of
    /// `profile`, then the saved turns as the screen sends a reopened session's history).
    fn saved_child(
        &self,
        loaded: &LoadedSession,
        profile: &AgentProfile,
        request: &SubagentRunRequest,
    ) -> EndedChild {
        let session = self
            .host
            .session
            .child(&loaded.info.id, &request.working_directory);
        let tools = ChatTools::new(session.clone());
        let mut chat = Conversation::new(Some(self.host.model.clone()), None);
        chat.restore(&loaded.items, &loaded.compactions, |call| {
            tools.new_call(call)
        });
        session.extend_reminder_history(chat.reminder_entries());
        let mut conversation = child_request(
            &session,
            profile,
            &self.host.model,
            self.host.instructions.as_ref(),
            "",
        );
        conversation.pop();
        conversation.extend(chat.history_messages());
        EndedChild {
            session,
            conversation,
        }
    }

    fn fail_task(
        &self,
        registry: Option<&dyn RuntimeTaskRegistry>,
        agent_id: &str,
        error: &str,
        total_duration_ms: i64,
    ) {
        let Some(registry) = registry else {
            return;
        };
        registry.update(agent_id, &mut |task| RuntimeTaskSnapshot {
            status: SubagentTaskStatus::Failed,
            completed_at: Some(wall_ms()),
            error: Some(error.to_string()),
            usage: Some(RuntimeTaskUsageSnapshot {
                duration_ms: Some(total_duration_ms as f64),
                ..RuntimeTaskUsageSnapshot::default()
            }),
            message_sink: None,
            pending_messages: None,
            ..task.clone()
        });
    }
}

impl SubagentPort for ScreenSubagentPort {
    fn implements(&self, method: SubagentOptionalMethod) -> bool {
        method == SubagentOptionalMethod::SendMessage
    }

    /// `sendMessageToLocalAgent`: refused when the call was already cancelled or `to` is no
    /// local agent task of this session; a running child gets the message in its turn, an
    /// ended one is resumed.
    fn send_message(
        &self,
        request: &SubagentSendMessageRequest,
        _options: &SubagentSendMessageOptions,
        cancel: &CancelToken,
    ) -> Result<SubagentSendMessageResult, PortError> {
        if cancel.is_cancelled() {
            return Ok(create_send_message_failure(
                &request.to,
                &send_message_aborted_text(&request.to),
            ));
        }
        let registry = self.registry();
        let Some((registry, task)) = registry.and_then(|registry| {
            registry
                .get(&request.to)
                .filter(|task| task.type_ == RuntimeTaskType::LocalAgent)
                .map(|task| (registry, task))
        }) else {
            return self.resume_saved_child(request);
        };
        let message = create_runtime_task_pending_message(request, wall_ms());
        if !is_terminal_runtime_task(task.status) {
            return Ok(Self::deliver_to_running(registry.as_ref(), &task, message));
        }
        self.resume_in_background(&task, request, &message, cancel)
    }

    fn launch(
        &self,
        request: &SubagentLaunchRequest,
        _options: &SubagentLaunchOptions,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        let profiles = (self.definitions)().active_agents;
        let (profile, run) = resolve_agent_profile_for_request(&profiles, &request.run)?;
        if request.run_in_background == Some(true) || profile.background == Some(true) {
            return self.start_background(&profile, &run, cancel);
        }
        self.run_profile(&profile, &run, cancel)
    }

    fn run(
        &self,
        request: &SubagentRunRequest,
        _options: &SubagentRunOptions,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        let profiles = (self.definitions)().active_agents;
        let (profile, run) = resolve_agent_profile_for_request(&profiles, request)?;
        self.run_profile(&profile, &run, cancel)
    }
}

/// The registry entry of a starting child (`createRuntimeTaskSnapshot`; the caller adds a
/// background child's output file).
fn running_task(
    agent_id: &str,
    child_session_id: &str,
    request: &SubagentRunRequest,
    background: bool,
) -> RuntimeTaskSnapshot {
    let mut task = RuntimeTaskSnapshot::new(agent_id, RuntimeTaskType::LocalAgent, wall_ms());
    task.agent_id = agent_id.to_string();
    task.agent_type = request.agent_type.clone();
    task.child_session_id = Some(child_session_id.to_string());
    task.description = request.description.clone();
    task.is_backgrounded = Some(background);
    task.parent_tool_call_id = Some(request.parent_tool_call_id.clone());
    task.parent_session_id = Some(request.session_id.clone());
    task.prompt = Some(request.prompt.clone());
    task.status = SubagentTaskStatus::Running;
    task.task_type = Some(RuntimeTaskType::LocalAgent);
    task.turn_id = request.turn_id.clone();
    task
}

/// `resolveAgentProfileForRequest`: the profile of the requested type, with the request's type
/// set to the profile's name when it matched only after normalization.
pub fn resolve_agent_profile_for_request(
    profiles: &[AgentProfile],
    request: &SubagentRunRequest,
) -> Result<(AgentProfile, SubagentRunRequest), PortError> {
    let requested = &request.agent_type;
    if let Some(exact) = profiles.iter().find(|profile| &profile.name == requested) {
        return Ok((exact.clone(), request.clone()));
    }
    let available: Vec<&str> = profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    let matches: Vec<&AgentProfile> = match normalize_agent_type_for_match(requested) {
        Some(wanted) => profiles
            .iter()
            .filter(|profile| {
                normalize_agent_type_for_match(&profile.name).as_ref() == Some(&wanted)
            })
            .collect(),
        None => Vec::new(),
    };
    match matches.as_slice() {
        [profile] => {
            let mut canonical = request.clone();
            canonical.agent_type = profile.name.clone();
            Ok(((*profile).clone(), canonical))
        }
        [] => Err(PortError::named(
            "CoreError",
            format!(
                "Agent type '{requested}' not found. Available agents: {}",
                available.join(", ")
            ),
        )),
        several => {
            let names: Vec<&str> = several
                .iter()
                .map(|profile| profile.name.as_str())
                .collect();
            Err(PortError::named(
                "CoreError",
                [
                    format!("Agent type '{requested}' is ambiguous"),
                    format!("matches {}", names.join(", ")),
                    format!("Use the exact name: {}", names.join(" or ")),
                ]
                .join(" \u{2014} "),
            ))
        }
    }
}

/// `normalizeAgentTypeForMatch` without NFKC: trimmed, lower case, without white space, dash
/// punctuation and underscores; `None` when nothing is left.
fn normalize_agent_type_for_match(agent_type: &str) -> Option<String> {
    let dash = |character: char| {
        matches!(
            character,
            '-' | '\u{058a}' | '\u{05be}' | '\u{1400}' | '\u{1806}' | '\u{2010}'
                ..='\u{2015}'
                    | '\u{2e17}'
                    | '\u{2e1a}'
                    | '\u{2e3a}'
                    | '\u{2e3b}'
                    | '\u{2e40}'
                    | '\u{2e5d}'
                    | '\u{301c}'
                    | '\u{3030}'
                    | '\u{30a0}'
                    | '\u{fe31}'
                    | '\u{fe32}'
                    | '\u{fe58}'
                    | '\u{fe63}'
                    | '\u{ff0d}'
                    | '\u{10ead}'
        )
    };
    let normalized: String = agent_type
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase()
        .chars()
        .filter(|character| !character.is_whitespace() && !dash(*character) && *character != '_')
        .collect();
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// The tools a child of `profile` is offered: the parent's, without the subagent tools, Explore's
/// allowed tools for the built-in Explore, the profile's list when it names one, and never the
/// plan tools or the profile's disallowed tools.
///
/// The runner's `resolveAllowedTools` then the runtime's `resolveSubagentToolAllowlist`: no list,
/// an empty list (`tools: []`) or `*` inherit every parent tool; a list keeps the parent's tools
/// it names, in the parent's offer order (lanes/t3/profile_probe.ts `C.reviewer.tools`); a
/// profile with skills also gets `Skill`.
pub fn child_tool_names(parent_tool_names: &[String], profile: &AgentProfile) -> Vec<String> {
    let available: Vec<String> = parent_tool_names
        .iter()
        .filter(|name| !CHILD_WITHOUT_SUBAGENT_TOOLS.contains(&name.as_str()))
        .cloned()
        .collect();
    let allowed = resolve_allowed_tools(
        profile,
        build_explore_allowed_tools(Some(EMBEDDED_SEARCH_BRANCH_ENABLED)),
    );
    let allowlist = resolve_subagent_tool_allowlist(
        &available,
        &allowed,
        profile.disallowed_tools.as_deref().unwrap_or_default(),
    );
    let mut names: Vec<String> = available
        .into_iter()
        .filter(|name| allowlist.contains(name))
        .collect();
    // The child's control tool, whatever the profile allows (`appendChildControlTool`,
    // `appendCoordinatorResponseTool`).
    if !names
        .iter()
        .any(|name| name == RESPOND_TO_COORDINATOR_TOOL_NAME)
    {
        names.push(RESPOND_TO_COORDINATOR_TOOL_NAME.to_string());
    }
    names
}

/// The child's permission mode when its profile declares one (`resolveSubagentPermissionMode`
/// over the parent's mode, `plan` while the parent's plan mode is on; a plan child keeps the
/// parent's base mode with plan mode on). Without a declaration the child keeps the copy of
/// the parent's mode it was made with (the same state). A project profile's declaration was
/// removed by the parser.
fn apply_profile_mode(parent: &ChatSession, child: &ChatSession, profile: &AgentProfile) {
    if profile.permission_mode.is_none() {
        return;
    }
    let mode = parent.mode();
    let parent_mode = if mode.plan_on() {
        CollaborationMode::Plan
    } else {
        mode.mode
    };
    let child_mode = resolve_subagent_permission_mode(
        Some(parent_mode),
        profile.permission_mode,
        profile.permission_mode_restrict_only == Some(true),
    );
    let (base, plan) = resolve_subagent_execution_state(child_mode, Some(mode.mode));
    child.restore_mode(base, plan);
}

/// A profile that names skills (`resolveSubagentSkillPort`): the child's skill port and its
/// listing keep only those skills.
fn restrict_child_skills(child: &mut ChatSession, profile: &AgentProfile) {
    let Some(names) = profile.skills.as_deref().filter(|names| !names.is_empty()) else {
        return;
    };
    let Some(skills) = child.skills.clone() else {
        return;
    };
    let filtered = FilteredSkillPort::new(skills, Some(names));
    if let Some(outcome) = &mut child.skill_outcome {
        outcome
            .skills
            .retain(|skill| filtered.is_allowed_skill(skill));
        outcome.total_discovered = outcome.skills.len() as i64;
    }
    child.skills = Some(Arc::new(filtered));
}

/// Where a child's requests go and with which model.
struct ChildTarget {
    /// The endpoint (a refused one fails the child's turn before any request).
    endpoint: Endpoint,
    /// The model id the requests name.
    model: String,
    /// Ask a llama.cpp server for live statistics (the parent's server only).
    live_stats: bool,
}

/// The endpoint and model of a child (`resolveSubagentSelection` as the original command line
/// program calls it, without a selection resolver, then its model factory): a profile without a
/// model inherits the parent's endpoint and model (with the parent's level). R-CFG-12: when the
/// session's configuration declares providers, a profile's `provider/model` (with its
/// `thoughtLevel`) is checked by [`registry_selection_endpoint`] and the child runs on that
/// model's endpoint with the parent's network settings, or fails before any request with the
/// original's text. Without declared providers its model id goes to the screen's endpoint, as
/// before the configuration was read.
fn child_target(host: &SubagentHost, profile: &AgentProfile) -> ChildTarget {
    let inherited = ChildTarget {
        endpoint: host.endpoint.clone(),
        model: host.model.clone(),
        live_stats: host.live_stats,
    };
    let parent = ModelSelection {
        provider_id: host.endpoint.provider_id.clone(),
        model_id: host.model.clone(),
        options: None,
    };
    // Without a resolver a selection is always found (the parent's model is always set).
    let Ok(chosen) = resolve_subagent_selection(SubagentSelectionInput {
        profile_selection: profile.model_selection.as_ref(),
        parent_selection: Some(&parent),
        ..SubagentSelectionInput::default()
    }) else {
        return inherited;
    };
    if !chosen.has_concrete_model {
        return inherited;
    }
    let configured = host
        .session
        .config
        .as_ref()
        .filter(|config| !config.registry_models().is_empty());
    let Some(config) = configured else {
        return ChildTarget {
            model: chosen.selection.model_id,
            ..inherited
        };
    };
    let selection = &chosen.selection;
    match registry_selection_endpoint(config, selection) {
        Ok(endpoint) if endpoint.provider_id == PROVIDER_ID => ChildTarget {
            model: selection.model_id.clone(),
            ..inherited
        },
        Ok(endpoint) => ChildTarget {
            endpoint: Endpoint {
                network: host.endpoint.network.clone(),
                ..Endpoint::configured(&endpoint)
            },
            model: selection.model_id.clone(),
            live_stats: false,
        },
        Err(text) => ChildTarget {
            endpoint: Endpoint {
                network: host.endpoint.network.clone(),
                ..Endpoint::refused(&text)
            },
            model: selection.model_id.clone(),
            live_stats: false,
        },
    }
}

/// The endpoint of `selection` in the configuration's registry, checked as the original command
/// line program checks a model before it makes it (`registry.validateSelection` and
/// `createRegistrySelectionProtocolError`, bootstrap/src/app/provider-registry-selection.ts;
/// pinned by lanes/t3/subagent_provider_probe.ts): the provider, the model, then the reasoning
/// level against the levels the model publishes. The provider `polybius` is the screen's own
/// endpoint when no registry provider has that id (any model id, no level). A model of an API
/// format the screen does not speak (it speaks chat completions only) fails with the screen's
/// own notice text.
pub fn registry_selection_endpoint(
    config: &ScreenConfig,
    selection: &ModelSelection,
) -> Result<ScreenEndpoint, String> {
    let (provider, model) = (&selection.provider_id, &selection.model_id);
    let missing = "Provider Registry \u{4e2d}\u{4e0d}\u{5b58}\u{5728}";
    let registry = config.registry_models();
    let Some((_, models)) = registry.iter().find(|(id, _)| id == provider) else {
        if provider == PROVIDER_ID
            && let Some(own) = config.endpoint_for(selection)
        {
            return Ok(own);
        }
        return Err(format!("{missing} Provider: {provider}"));
    };
    let endpoint = models
        .contains(model)
        .then(|| config.endpoint_for(selection))
        .flatten()
        .ok_or_else(|| format!("{missing} Model: {provider}/{model}"))?;
    let levels = endpoint
        .reasoning
        .as_ref()
        .map(|rule| rule.levels.clone())
        .unwrap_or_default();
    match validate_model_selection_options(&levels, selection) {
        ModelSelectionValidation::ReasoningLevelMissing { .. } => Err(format!(
            "Reasoning level is required for {provider}/{model}"
        )),
        ModelSelectionValidation::ReasoningLevelNotSupported {
            reasoning_level, ..
        } => Err(format!(
            "Reasoning effort \"{reasoning_level}\" is not supported by {provider}/{model}"
        )),
        _ if endpoint.api_type != ProviderApiType::OpenaiChatCompletions => Err(format!(
            "{provider}: {} is not spoken by this screen yet",
            serde_json::to_value(endpoint.api_type)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default()
        )),
        _ => Ok(endpoint),
    }
}

/// The child's first request: the subagent context of `profile` in `child`, then the prompt.
pub fn child_request(
    child: &ChatSession,
    profile: &AgentProfile,
    model: &str,
    instructions: Option<&ResolvedUserInstructions>,
    prompt: &str,
) -> Vec<ModelMessage> {
    let trimmed = profile
        .system_prompt
        .trim_matches(zc_json::number::is_js_whitespace);
    let agent_prompt = if is_built_in_explore_agent_profile(profile) && trimmed.is_empty() {
        build_explore_agent_prompt(ExploreAgentPromptOptions {
            embedded_search_enabled: Some(EMBEDDED_SEARCH_BRANCH_ENABLED),
        })
    } else {
        trimmed.to_string()
    };
    let config = SubagentContextBuilderConfig {
        agent_prompt,
        current_date: Some(child.current_date.clone()),
        env_info: child.env_info.clone(),
        model: Some(ContextModel {
            provider_id: PROVIDER_ID.to_string(),
            model_id: model.to_string(),
        }),
        skill_metadata_budget: None,
        skills: child.skill_outcome.clone(),
        user_instructions: if profile.inject_agents_md == Some(false) {
            None
        } else {
            instructions.cloned()
        },
    };
    let mut messages = prefix_messages(&create_subagent_context_builder(config).build());
    messages.push(user_message(prompt));
    messages
}

/// The child's answer: the text of its last model step (`childResult.response`).
fn final_response(record: &PartList) -> String {
    let last = record.parts.iter().map(|part| part.step).max().unwrap_or(0);
    record
        .parts
        .iter()
        .filter(|part| part.step == last)
        .filter_map(|part| match &part.kind {
            PartKind::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect()
}

/// The tool calls the child made.
fn tool_use_count(record: &PartList) -> i64 {
    record
        .parts
        .iter()
        .filter(|part| matches!(part.kind, PartKind::Tool(_)))
        .count() as i64
}

#[cfg(test)]
mod tests {
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_core::subagent::profile::{
        create_built_in_explore_agent_profile, create_built_in_general_purpose_agent_profile,
        normalize_agent_profiles,
    };

    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    /// The screen's offered tools (`ChatTools::names` with the memory off).
    fn parent_tools() -> Vec<String> {
        names(&[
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
            "TaskOutput",
            "TaskStop",
            "TodoRead",
            "TodoWrite",
            "WebFetch",
            "Write",
            "SendMessage",
            "ReadSessionContext",
            "ReplyToChannel",
        ])
    }

    #[test]
    fn a_childs_tools_drop_the_subagent_and_plan_tools() {
        // lanes/t3/agent_probe.ts `A.child.tools` (the original's child of general-purpose:
        // the parent's tools without Agent, SendMessage, EnterPlanMode and ExitPlanMode; the
        // workflow tools are not on this screen), then the child's control tool
        // RespondToCoordinator whatever the profile allows (respond_probe.ts `F.child.toolNames`;
        // `appendChildControlTool`; the offered order comes from `ChatTools`).
        assert_eq!(
            child_tool_names(
                &parent_tools(),
                &create_built_in_general_purpose_agent_profile(None)
            ),
            names(&[
                "AskUserQuestion",
                "Bash",
                "Edit",
                "Glob",
                "Grep",
                "Read",
                "Skill",
                "TaskOutput",
                "TaskStop",
                "TodoRead",
                "TodoWrite",
                "WebFetch",
                "Write",
                "ReadSessionContext",
                "ReplyToChannel",
                "RespondToCoordinator",
            ])
        );
        // respond_texts_probe.ts `allow.explore`, `allow.narrow`: also an Explore child and a
        // narrowed one get it.
        assert_eq!(
            child_tool_names(
                &parent_tools(),
                &create_built_in_explore_agent_profile(None)
            ),
            names(&[
                "Bash",
                "Glob",
                "Grep",
                "Read",
                "TodoWrite",
                "WebFetch",
                "RespondToCoordinator"
            ])
        );
        let mut narrow = create_built_in_general_purpose_agent_profile(None);
        narrow.tools = Some(names(&["Read", "ExitPlanMode", "Agent"]));
        narrow.disallowed_tools = Some(names(&["Bash"]));
        assert_eq!(
            child_tool_names(&parent_tools(), &narrow),
            names(&["Read", "RespondToCoordinator"])
        );
    }

    fn request(agent_type: &str) -> SubagentRunRequest {
        SubagentRunRequest {
            session_id: "sess_p".to_string(),
            turn_id: None,
            parent_tool_call_id: "call_d".to_string(),
            agent_type: agent_type.to_string(),
            description: "x".to_string(),
            prompt: "y".to_string(),
            caller_can_read_output_file: None,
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
        }
    }

    #[test]
    fn agent_types_resolve_as_the_original_resolves_them() {
        let profiles = normalize_agent_profiles(&[], None);
        // lanes/t3/agent_probe.ts scenario D: an unknown type, a loosely written one.
        let unknown = resolve_agent_profile_for_request(&profiles, &request("nope"));
        assert!(matches!(
            unknown,
            Err(PortError::Failed { message, .. })
                if message == "Agent type 'nope' not found. Available agents: general-purpose, Explore"
        ));
        let (profile, canonical) =
            resolve_agent_profile_for_request(&profiles, &request("GENERAL_purpose"))
                .expect("matched after normalization");
        assert_eq!(profile.name, "general-purpose");
        assert_eq!(canonical.agent_type, "general-purpose");
        let mut one = create_built_in_general_purpose_agent_profile(None);
        one.name = "code-review".to_string();
        let mut two = one.clone();
        two.name = "code_review".to_string();
        let ambiguous = resolve_agent_profile_for_request(&[one, two], &request("Code Review"));
        assert!(matches!(
            ambiguous,
            Err(PortError::Failed { message, .. })
                if message == "Agent type 'Code Review' is ambiguous \u{2014} matches code-review, code_review \u{2014} Use the exact name: code-review or code_review"
        ));
    }
}
