//! `chat_subagent`: the screen's subagents, what the Agent tool starts. Stage 1 of the Agent
//! design (lanes/t3/STATUS.md): foreground subagents of the two built-in profiles.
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
//!
//! The child's events never reach the screen's transcript (ZCodium keeps child events out of the
//! main session's view); the screen sees [`SubagentChange`]s for its sidebar section
//! `Subagents (n)`.
//!
//! Not built in stage 1 (named, with the reason): `run_in_background` (stage 2: the task
//! registry's background path, the notice and TaskOutput / TaskStop for agent tasks); the
//! answer is the plain text [`BACKGROUND_NOT_BUILT`] instead of the original's launch. A
//! profile with `background: true` is refused the same way. SendMessage delivery,
//! RespondToCoordinator and resuming an ended child (stage 3); the child's own view, Markdown
//! profiles from `.zcode/agents` and a per-profile model (stage 4); the idle watchdog (600 s
//! without model activity) and the output and metadata files under `~/.zcodium/cli/agents`.
//!
//! Differences: a child that fails reports the child's own error text to the parent's model
//! (the original wraps it as `Explore subagent failed` with the error as its cause, which the
//! executor shows as the summary); the profile name match does not apply Unicode NFKC
//! normalization (no ported normalizer; the built-in names are ASCII).

use std::sync::Arc;
use std::time::Instant;

use zc_aisdk::fetch::SharedFetch;
use zc_aisdk::prompt::ModelMessage;
use zc_contracts::interfaces::context_source_port::ResolvedUserInstructions;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::create_session_id;
use zc_contracts::interfaces::subagent_port::{
    SubagentLaunchOptions, SubagentLaunchRequest, SubagentPort, SubagentRunOptions,
    SubagentRunRequest, SubagentTaskStatus,
};
use zc_contracts::tools::agent::{AgentOutput, AgentTextContentBlock};
use zc_core::context::types::ContextModel;
use zc_core::runtime_task::registry::{
    RuntimeTaskRegistry, RuntimeTaskSnapshot, RuntimeTaskType, RuntimeTaskUsageSnapshot,
};
use zc_core::subagent::context_builder::{
    SubagentContextBuilderConfig, create_subagent_context_builder,
};
use zc_core::subagent::definitions::{GetAgentDefinitions, create_agent_definitions_reader};
use zc_core::subagent::explore::{ExploreAgentPromptOptions, build_explore_agent_prompt};
use zc_core::subagent::explore_tools::build_explore_allowed_tools;
use zc_core::subagent::interaction_origin::SubagentInteractionOriginContext;
use zc_core::subagent::profile::{AgentProfile, is_built_in_explore_agent_profile};
use zc_core::subagent::tool_policy::filter_subagent_child_tool_names;
use zc_core::tool::compat::AGENT_TOOL_NAME;
use zc_rt::{CancelReason, CancelToken, Sender, mailbox};

use crate::chat_agent::{TurnSpec, run_child_turn};
use crate::chat_approval::wall_ms;
use crate::chat_client::{Delta, Endpoint, NetEvent, Sampling, TurnEnd};
use crate::chat_parts::{PartKind, PartList};
use crate::chat_session::{ChatSession, PROVIDER_ID, prefix_messages, user_message};
use crate::chat_tools::{ApprovalPrompter, ChatTools};
use crate::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED;

/// The answer to `run_in_background: true` in stage 1 (a plain text: the original's only refusal
/// of a background launch speaks of idle-time tasks, a feature this screen does not have, and
/// would mislead the model about the cause).
pub const BACKGROUND_NOT_BUILT: &str = "Background agents are not available in this version of the chat screen yet. Run this agent in the foreground (without run_in_background).";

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
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// The screen's `SubagentPort` (the parent's tools get it as `ToolExecutionContext::
/// subagent_port`).
pub struct ScreenSubagentPort {
    host: SubagentHost,
    definitions: GetAgentDefinitions,
}

impl ScreenSubagentPort {
    /// The port of one parent turn, with the two built-in profiles.
    pub fn new(host: SubagentHost) -> ScreenSubagentPort {
        ScreenSubagentPort {
            host,
            definitions: create_agent_definitions_reader(&[], None),
        }
    }

    /// The parent session's task registry (lane t2's, behind the command ports).
    fn registry(&self) -> Option<Arc<dyn RuntimeTaskRegistry>> {
        self.host
            .session
            .exec
            .bash_background
            .as_ref()
            .and_then(|port| port.runtime_task_ports())
            .map(|ports| ports.registry)
    }

    fn post(&self, change: SubagentChange) {
        let _ = self.host.tx.send(NetEvent::Subagent {
            turn: self.host.turn,
            change,
        });
    }

    /// Runs the child of `profile` to its end (the runner's foreground `run`).
    fn run_profile(
        &self,
        profile: &AgentProfile,
        request: &SubagentRunRequest,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        let started = Instant::now();
        let agent_id = format!("agent_{}", zc_libs::ids::uuid_v4());
        let child_session_id = create_session_id(Some(&format!("subagent_{agent_id}")));
        let registry = self.registry();
        if let Some(registry) = &registry {
            registry.register(running_task(&agent_id, &child_session_id, request));
        }
        self.post(SubagentChange::Started(SubagentRow {
            agent_id: agent_id.clone(),
            agent_type: request.agent_type.clone(),
            description: request.description.clone(),
            status: SubagentRowStatus::Running,
        }));
        let child = self
            .host
            .session
            .child(&child_session_id, &request.working_directory);
        let mut tools = ChatTools::new(child.clone());
        tools.retain(&child_tool_names(&self.host.tool_names, profile));
        let origin = SubagentInteractionOriginContext {
            agent_id: agent_id.clone(),
            agent_type: request.agent_type.clone(),
            child_session_id: child_session_id.clone(),
            description: request.description.clone(),
            parent_session_id: request.session_id.clone(),
            parent_tool_call_id: Some(request.parent_tool_call_id.clone()),
            parent_turn_id: request.turn_id.clone(),
        };
        if let Some(prompter) = &self.host.prompter {
            tools.set_prompter(
                prompter
                    .for_child(&child, &origin)
                    .unwrap_or_else(|| prompter.clone()),
            );
        }
        let messages = child_request(
            &child,
            profile,
            &self.host.model,
            self.host.instructions.as_ref(),
            &request.prompt,
        );
        let (tx, rx) = mailbox();
        let (end, record) = run_child_turn(TurnSpec {
            turn: self.host.turn,
            endpoint: self.host.endpoint.clone(),
            model: self.host.model.clone(),
            sampling: self.host.sampling.clone(),
            live_stats: self.host.live_stats,
            messages,
            tools,
            fetch: self.host.fetch.clone(),
            cancel: cancel.clone(),
            tx,
        });
        // The child's events stay out of the transcript; its usage is what the endpoint
        // reported per request (`aggregateModelUsage`).
        let mut total_tokens: Option<i64> = None;
        while let Some(event) = rx.try_recv() {
            if let NetEvent::Delta {
                delta:
                    Delta::Usage {
                        prompt_tokens,
                        completion_tokens,
                    },
                ..
            } = event
            {
                let tokens = i64::try_from(prompt_tokens + completion_tokens).unwrap_or(i64::MAX);
                total_tokens = Some(total_tokens.unwrap_or(0).saturating_add(tokens));
            }
        }
        let total_duration_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
        match end {
            TurnEnd::Complete => {
                let output = AgentOutput::Completed {
                    agent_id: agent_id.clone(),
                    agent_type: request.agent_type.clone(),
                    description: request.description.clone(),
                    prompt: request.prompt.clone(),
                    content: vec![AgentTextContentBlock {
                        type_: Default::default(),
                        text: final_response(&record),
                    }],
                    total_tool_use_count: tool_use_count(&record),
                    total_duration_ms,
                    total_tokens,
                    usage: None,
                };
                if let Some(registry) = &registry {
                    registry.update(&agent_id, &mut |task| RuntimeTaskSnapshot {
                        status: SubagentTaskStatus::Completed,
                        completed_at: Some(wall_ms()),
                        output: Some(output.clone()),
                        usage: Some(RuntimeTaskUsageSnapshot {
                            duration_ms: Some(total_duration_ms as f64),
                            model_usage: None,
                            tool_use_count: Some(tool_use_count(&record) as f64),
                            total_tokens: total_tokens.map(|tokens| tokens as f64),
                        }),
                        message_sink: None,
                        pending_messages: None,
                        ..task.clone()
                    });
                }
                // The child's background commands keep running after its answer, as in the
                // original; Escape and the screen's exit stop them with the parent's.
                self.host.session.adopt_child_commands(child.exec.clone());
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
                // A cancelled child cancels its own background tasks.
                let _ = child.shut_down();
                self.post(SubagentChange::Ended {
                    agent_id,
                    status: SubagentRowStatus::Cancelled,
                });
                Err(PortError::Cancelled(
                    cancel.reason().unwrap_or(CancelReason::User),
                ))
            }
            TurnEnd::Failed(message) => {
                self.fail_task(registry.as_deref(), &agent_id, &message, total_duration_ms);
                self.host.session.adopt_child_commands(child.exec.clone());
                self.post(SubagentChange::Ended {
                    agent_id,
                    status: SubagentRowStatus::Failed,
                });
                Err(PortError::named("CoreError", message))
            }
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
    fn launch(
        &self,
        request: &SubagentLaunchRequest,
        _options: &SubagentLaunchOptions,
        cancel: &CancelToken,
    ) -> Result<AgentOutput, PortError> {
        let profiles = (self.definitions)().active_agents;
        let (profile, run) = resolve_agent_profile_for_request(&profiles, &request.run)?;
        if request.run_in_background == Some(true) || profile.background == Some(true) {
            return Err(PortError::named("CoreError", BACKGROUND_NOT_BUILT));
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

/// The registry entry of a starting foreground child (`createRuntimeTaskSnapshot`).
fn running_task(
    agent_id: &str,
    child_session_id: &str,
    request: &SubagentRunRequest,
) -> RuntimeTaskSnapshot {
    let mut task = RuntimeTaskSnapshot::new(agent_id, RuntimeTaskType::LocalAgent, wall_ms());
    task.agent_id = agent_id.to_string();
    task.agent_type = request.agent_type.clone();
    task.child_session_id = Some(child_session_id.to_string());
    task.description = request.description.clone();
    task.is_backgrounded = Some(false);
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
pub fn child_tool_names(parent_tool_names: &[String], profile: &AgentProfile) -> Vec<String> {
    let mut names: Vec<String> = parent_tool_names
        .iter()
        .filter(|name| !CHILD_WITHOUT_SUBAGENT_TOOLS.contains(&name.as_str()))
        .cloned()
        .collect();
    if is_built_in_explore_agent_profile(profile) {
        let allowed = build_explore_allowed_tools(Some(EMBEDDED_SEARCH_BRANCH_ENABLED));
        names.retain(|name| allowed.contains(&name.as_str()));
    } else if let Some(tools) = &profile.tools
        && !tools.iter().any(|tool| tool == "*")
    {
        names.retain(|name| tools.contains(name));
    }
    filter_subagent_child_tool_names(&names, profile.disallowed_tools.as_deref())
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
        // workflow tools and RespondToCoordinator are not on this screen).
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
            ])
        );
        assert_eq!(
            child_tool_names(
                &parent_tools(),
                &create_built_in_explore_agent_profile(None)
            ),
            names(&["Bash", "Glob", "Grep", "Read", "TodoWrite", "WebFetch"])
        );
        let mut narrow = create_built_in_general_purpose_agent_profile(None);
        narrow.tools = Some(names(&["Read", "ExitPlanMode", "Agent"]));
        narrow.disallowed_tools = Some(names(&["Bash"]));
        assert_eq!(child_tool_names(&parent_tools(), &narrow), names(&["Read"]));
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
