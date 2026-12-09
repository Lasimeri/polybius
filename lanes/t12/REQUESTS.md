# Lane t12 requests

## R-T12-1 (lane t8): `subagent/completion_notification.rs`

The runner's three background finalizers (`finalizeBackgroundCompletion`,
`finalizeBackgroundFailure`, `finalizeBackgroundStopped`) call
`formatLocalAgentTaskNotification`. Every method of the port reaches one of them, so
`crate::subagent::runner::on_runtime::waiting::create_explore_subagent_port` cannot compile
until this exists. Wanted, by the name rules of the original `completion-notification.ts`:

- `pub enum LocalAgentTaskNotificationStatus { Completed, Failed, Stopped }` (Copy; a `const`
  of the runner holds `Stopped`);
- `pub struct LocalAgentTaskNotificationInput { agent_id: String, agent_type: String,
  description: String, error: Option<String>, output_file: String, parent_tool_call_id: String,
  result: Option<String>, status: LocalAgentTaskNotificationStatus, total_duration_ms:
  Option<i64>, total_tokens: Option<i64>, total_tool_use_count: Option<i64>, usage:
  Option<ModelUsage> }`;
- `pub fn format_local_agent_task_notification(input: &LocalAgentTaskNotificationInput) -> String`.

The screen already has a port of it (`polybius::chat_tools_exec::format_local_agent_task_notification`,
with `LocalAgentNoticeStatus`), which may serve as the reference.

## R-T12-2 (lane t8): the other skeletons `methods/subagent.ts` calls

`crate::runtime::methods::subagent::on_runtime` (wrapped) calls, by the name rules:
- `subagent::borrowed_mcp_port::create_borrowed_subagent_mcp_access(port: Arc<dyn McpPort>,
  parent: &McpConnectionSnapshot, scoped: Option<&[String]>, official_cua_server_names:
  &BTreeSet<String>) -> { port: Arc<dyn McpPort>, snapshot: McpConnectionSnapshot }`;
- `subagent::computer_use_policy::{OfficialCuaPolicy (fields server_names: BTreeSet<String>;
  methods is_official_skill(&SkillMetadata), is_official_skill_request(&str),
  is_official_tool_request(&str), is_official_server_selector(&str)),
  create_official_cua_policy(&BTreeSet<String>, &[McpToolDescriptor],
  Option<&PluginReferenceCatalog>) -> OfficialCuaPolicy, SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE,
  SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE}`;
- `subagent::mcp_config::{extract_required_mcp_server_names(&[String]) -> Vec<String>,
  matches_required_mcp_server(&str, &statuses) -> bool}`;
- `subagent::tool_event_mirror::{mirror_subagent_tool_event, MirrorSubagentToolEventContext}`.

## R-T12-3 (lane t5): `AgentRuntime::new`

`create_default_subagent_port`'s `runExploreAgent` builds a child with `AgentRuntime::new`
(gated) and calls the free functions `config::on_runtime::{get_tools,
ensure_session_persisted_for_external_activity}`, `resume::resume_from_store`,
`timeline_persistence::record_pending_model_change`, `steering::emit_model_selected`,
`turn::execute_turn`, `background::cancel_running_runtime_background_tasks`,
`background_notifications::{enqueue_background_task_notification,
seal_background_task_notifications}`, `events::{append_event, notify_event_sinks}`. The
signature the constructor calls is kept: `create_default_subagent_port(runtime: &AgentRuntime,
deps: &AgentRuntimeDeps) -> Option<Arc<dyn SubagentPort>>` (closures hold `runtime.weak()`).
