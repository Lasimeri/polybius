//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/plugin-reference.ts` (150 lines): the
//! turn-start injection of the `plugin_reference` reminder. Contract: parse the canonical text,
//! freeze the catalog, intersect with the live Skill / MCP / Subagent inventory, produce this
//! turn's model-only reminder. Failure semantics: the conversation fails open (no error blocks
//! the turn), the capability injection fails closed (nothing is injected on an error).
//!
//! Mapping: `this` is `runtime: &AgentRuntime` (ruling on R-T5-15); fields are copied out under
//! one lock and every port call runs with it released.
//!
pub use waiting::*;

mod waiting {
    use std::collections::{HashMap, HashSet};

    use serde_json::json;
    use zc_contracts::interfaces::session_store_port::SyntheticUserMessageSource;
    use zc_contracts::interfaces::shared::create_message_id;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::{CancelToken, Clock, SystemClock};

    use crate::mcp::name::to_mcp_tool_name;
    use crate::plugin_reference::{
        BuildPluginReferenceReminderInput, LivePluginMcpServer, LivePluginSkill,
        LivePluginSubagent, build_plugin_reference_reminder_body, extract_plugin_references,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::trace_log_context;
    use crate::runtime::internal_turn_methods::PersistSyntheticUserNoticeForSessionOptions;
    use crate::runtime::methods::config::on_runtime::get_tools;
    use crate::runtime::methods::mcp::initialize_mcp;
    use crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session;
    use crate::runtime::types::RuntimeError;
    use crate::system_reminder::source::SystemReminderSource;

    fn now_ms() -> i64 {
        SystemClock::new().wall_ms()
    }

    /// `collectLiveMcpServers(runtime, traceContext, toolDisallowlist)`.
    fn collect_live_mcp_servers(
        runtime: &AgentRuntime,
        trace_context: &TraceContext,
        tool_disallowlist: Option<&[String]>,
    ) -> Result<Vec<LivePluginMcpServer>, RuntimeError> {
        let Some(mcp_port) = runtime.lock().mcp_port.clone() else {
            return Ok(Vec::new());
        };
        // initializeMcp is idempotent; the turn loop awaits it before its first provider request
        // anyway. A reference never triggers connect / reconnect / OAuth: it reads the state.
        initialize_mcp(runtime, trace_context)?;
        let statuses = mcp_port.status().map_err(RuntimeError::from)?;
        let startup = runtime.lock().mcp_startup_promise.clone();
        let snapshot = match startup {
            Some(promise) => Some(
                promise
                    .wait(&CancelToken::new())
                    .map_err(RuntimeError::from)?,
            ),
            None => None,
        };
        let registered_tool_names: HashSet<String> = get_tools(runtime, None)?
            .into_iter()
            .map(|tool| tool.name)
            .collect();
        // The same "whole tool name" semantics as the turn loop's provider tool filter; a rule
        // with arguments does not remove the tool from the provider table.
        let turn_disallowed_tool_names: HashSet<&str> = tool_disallowlist
            .unwrap_or(&[])
            .iter()
            .map(String::as_str)
            .collect();
        let mut provider_visible_tool_counts: HashMap<String, i64> = HashMap::new();
        for descriptor in snapshot.iter().flat_map(|snapshot| snapshot.tools.iter()) {
            // provider-visible = the startup snapshot's tool passed the session's global
            // allow / disallow registration filter, then this turn's toolDisallowlist.
            let tool_name = to_mcp_tool_name(descriptor);
            if !registered_tool_names.contains(&tool_name) {
                continue;
            }
            if turn_disallowed_tool_names.contains(tool_name.as_str()) {
                continue;
            }
            *provider_visible_tool_counts
                .entry(descriptor.server_name.clone())
                .or_insert(0) += 1;
        }
        Ok(statuses
            .iter()
            .map(|(server_name, status)| LivePluginMcpServer {
                server_name: server_name.clone(),
                connected: status.status
                    == zc_contracts::interfaces::mcp_port::McpServerStatusKind::Connected,
                provider_visible_tool_count: provider_visible_tool_counts
                    .get(server_name)
                    .copied()
                    .unwrap_or(0),
            })
            .collect())
    }

    /// `collectLivePluginSkills(runtime)`.
    fn collect_live_plugin_skills(runtime: &AgentRuntime) -> Vec<LivePluginSkill> {
        let internal = runtime.lock();
        let mut skills = Vec::new();
        for skill in internal
            .skill_load_outcome
            .iter()
            .flat_map(|outcome| outcome.skills.iter())
        {
            if skill.source.as_str() != "plugin" {
                continue;
            }
            let (Some(plugin_name), Some(qualified_name)) = (
                skill.plugin_name.as_ref().filter(|name| !name.is_empty()),
                skill
                    .qualified_name
                    .as_ref()
                    .filter(|name| !name.is_empty()),
            ) else {
                continue;
            };
            skills.push(LivePluginSkill {
                qualified_name: qualified_name.clone(),
                plugin_name: plugin_name.clone(),
                root_path: skill.root_path.clone(),
                source: skill.source.as_str().to_string(),
            });
        }
        skills
    }

    /// `collectLivePluginSubagents(runtime)`: a profile without a path (built in or inline) has
    /// no provenance and is skipped (fail closed).
    fn collect_live_plugin_subagents(runtime: &AgentRuntime) -> Vec<LivePluginSubagent> {
        let get_agent_definitions = runtime.lock().get_agent_definitions.clone();
        let mut subagents = Vec::new();
        for profile in get_agent_definitions().active_agents {
            let name = profile.name.trim().to_string();
            let path = profile
                .path
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .to_string();
            if name.is_empty() || path.is_empty() {
                continue;
            }
            subagents.push(LivePluginSubagent { name, path });
        }
        subagents
    }

    /// `injectPluginReferenceReminderFromTurn(userInput, traceContext, toolDisallowlist?)`. Never
    /// fails the turn: every error is logged at debug and nothing is injected; the `Result` lets
    /// turn.rs call it with `?` and is always `Ok`.
    pub fn inject_plugin_reference_reminder_from_turn(
        runtime: &AgentRuntime,
        user_input: &str,
        trace_context: &TraceContext,
        tool_disallowlist: Option<&[String]>,
    ) -> Result<(), RuntimeError> {
        // No reference is the main path: MCP and skills are not touched.
        let extraction = extract_plugin_references(user_input);
        let logger = runtime.lock().logger.clone();
        if extraction.references.is_empty() {
            if extraction.invalid_count > 0
                && let Some(logger) = &logger
            {
                logger.debug(
                    "Plugin reference parse rejected invalid destinations",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "event": "plugin_reference.parse.invalid",
                            "invalidCount": extraction.invalid_count,
                            "module": "core.runtime",
                        }),
                    )),
                );
            }
            return Ok(());
        }

        let started_at = now_ms();
        let attempt = (|| -> Result<(), RuntimeError> {
            let live_mcp_servers =
                collect_live_mcp_servers(runtime, trace_context, tool_disallowlist)?;
            let live_skills = collect_live_plugin_skills(runtime);
            let live_subagents = collect_live_plugin_subagents(runtime);
            let catalog = runtime.lock().config.plugin_reference_catalog.clone();
            let result = build_plugin_reference_reminder_body(BuildPluginReferenceReminderInput {
                references: &extraction.references,
                catalog: catalog.as_ref(),
                live_skills: &live_skills,
                live_mcp_servers: &live_mcp_servers,
                live_subagents: Some(&live_subagents),
            });
            // Once per turn, as often as messages: debug only, controlled ids and counts only.
            if let Some(logger) = &logger {
                logger.debug(
                    "Plugin reference reminder resolved",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "durationMs": now_ms() - started_at,
                            "event": "plugin_reference.reminder.resolved",
                            "invalidCount": extraction.invalid_count,
                            "mcpServerCount": result.diagnostics.mcp_server_count,
                            "module": "core.runtime",
                            "referenceCount": extraction.references.len(),
                            "resolvedPluginIds": result.diagnostics.resolved_plugin_ids,
                            "skillCount": result.diagnostics.skill_count,
                            "subagentCount": result.diagnostics.subagent_count,
                            "skipped": result.diagnostics.skipped,
                            "truncated": result.diagnostics.truncated
                                || extraction.truncated_count > 0,
                        }),
                    )),
                );
            }
            let Some(body) = result.body.filter(|body| !body.is_empty()) else {
                return Ok(());
            };
            let session_id = {
                let mut internal = runtime.lock();
                internal
                    .message_history
                    .add_attachment(SystemReminderSource::PluginReference, body.clone());
                internal.session_id.clone()
            };
            // Root cause: an attachment written only into the runtime kept the reminder in a hot
            // session but lost it on a cold resume; it is persisted as a model-only notice, which
            // hydration turns back into the same attachment.
            persist_synthetic_user_notice_for_session(
                runtime,
                PersistSyntheticUserNoticeForSessionOptions {
                    message_id: create_message_id(None),
                    session_id,
                    source: SyntheticUserMessageSource::PluginReference,
                    text: body,
                    trace_context: trace_context.clone(),
                    metadata: None,
                    visibility: None,
                },
            )
        })();
        if let Err(error) = attempt
            && let Some(logger) = &logger
        {
            // Fail open for the conversation, fail closed for the capability: no fallback text.
            logger.debug(
                "Plugin reference reminder generation failed",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "durationMs": now_ms() - started_at,
                        "error": error.message(),
                        "event": "plugin_reference.reminder.failed",
                        "module": "core.runtime",
                        "referenceCount": extraction.references.len(),
                    }),
                )),
            );
        }
        Ok(())
    }
}
