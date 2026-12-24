# Lane t18 requests to other lanes

## R-T18-19: CARRIED OUT in run 21 (STATUS.md run 21 item 0)

## R-T18-18 (run 18; the owner of `crates/zc-core/src/runtime/methods/streaming_tool_coordinator.rs`)

Two read-only calls of one answer start in two free threads (`accept`, `std::thread::spawn`), and
the threads race to `emit_tool_scheduled_events`. The original's promises run up to that event in
the order of the calls (lanes/t18/mode_permission_probe.out, SCREEN plan-six-in-one: 5 before 6);
on path B the transcript rows stood the other way round in 2 of 10 runs of the scenario file.
Needed, in that file only:

1. `CoordinatorState` gets `last_scheduled: Option<Arc<zc_rt::latch::Latch>>` (starts `None`).
2. `accept`, in the block that pushes the handle: `let own = Arc::new(Latch::new());
   let before = coordinator.last_scheduled.replace(Arc::clone(&own));`; both move into the thread.
3. The thread waits for `before` ahead of `persist_pending_tool_part` in `execute_during_stream`,
   and sets `own` right after `emit_tool_scheduled_events` returned; a guard sets `own` on every
   other way out (error, abort, runtime gone, panic), so that a failed call never holds the next.

The tools themselves still run side by side.

## R-T18-17 and R-T18-16: CARRIED OUT in run 9 (STATUS.md run 9 items 2 and 3)

## R-T18-17 (run 8; the owner of `crates/zc-core/src/runtime/methods/subagent.rs`)

A child runtime on path B refuses `run_in_background`: its config is built with
`..AgentRuntimeConfig::default()` (subagent.rs near line 990), so the new
`AgentRuntimeConfig::bash_background_lifecycle` (run 8, R-T18-15) is `None` there. Needed, one line
beside `embedded_search_branch_enabled: config.embedded_search_branch_enabled,`:
`bash_background_lifecycle: config.bash_background_lifecycle.clone(),` (the original's child shares
the parent's execution port, so it has the lifecycle).

## R-T18-16 (run 8; the owner of `crates/polybius/src/chat_session.rs`)

`ChatSession::new` (chat_session.rs line 589) builds `chat_tools_exec::ports()` from the process
environment; that adapter's constructor starts `cleanup_stale_shell_init_snapshots` on
`$HOME/.zcodium/cli/exec/shell-snapshots` before a test can replace the ports with
`with_exec_options`. Needed, an addition: `pub fn new_with_exec_options(working_directory: &str,
options: impl Fn() -> NodeExecutionAdapterOptions + Send + Sync + 'static) -> ChatSession` that
builds the session's ports from `options` only (and sets `agent_output_root` beside the options'
output root), so that a test session never derives a path from HOME.

## R-T18-15: CARRIED OUT in run 8 (on `AgentRuntimeConfig`, see STATUS.md run 8 item 2)

## R-T18-14: CARRIED OUT in run 8 (`McpSession::adapter`, `ScreenMcpPort` in chat_runtime.rs)

## R-T18-15 (run 7; the owner of `crates/zc-core/src/tool/executor/call_runner.rs`)

Path B cannot run a Bash command in the background: every tool context the call runner builds
has `bash_background_lifecycle: None` (`call_runner.rs` line 933), so the runtime's Bash answers
`run_in_background` with "ExecutionPort does not support the Bash background lifecycle"
(`tool/handlers/bash.rs` line 296), although the screen's execution port supports it
(`chat_tools_exec::ExecPorts::bash_background`). The original decides from the execution port
itself: `supportsBashBackgroundLifecycle(executionPort)` (`core/src/tool/handlers/bash.ts` line
184; read, not probed). Needed, one of:
(a) `AgentRuntimeDeps` (`crates/zc-core/src/runtime/types.rs`) gets
`pub bash_background_lifecycle: Option<Arc<dyn BashBackgroundLifecycleExecutionPort>>`, and
call_runner.rs line 933 passes `deps.bash_background_lifecycle.clone()`; or
(b) `ExecutionPort` gets `fn as_bash_background_lifecycle(&self) -> Option<Arc<dyn
BashBackgroundLifecycleExecutionPort>> { None }` (the original's type guard), and line 933 asks
the execution port. With either, lane t18 passes the screen's `bash_background` port. Pinned
meanwhile by `a_background_command_ends_and_a_notice_turn_starts_on_both_paths`.

## R-T18-14 (run 7; the owner of `crates/polybius/src/chat_mcp.rs`)

The runtime's MCP port (item 2 of run 7) needs the screen's MCP client: `McpSession` keeps it
private (`adapter: Arc<McpAdapter>`, chat_mcp.rs line 336). Needed, a read-only accessor with no
other change: `pub fn adapter(&self) -> Arc<zc_adapters::mcp::McpAdapter> {
self.adapter.clone() }` (the type path as chat_mcp.rs line 47 imports it). With it lane t18
implements `McpPort` in its own files over that adapter (connect calls wait for the screen's
connects, so a project's server still waits for the user's word) and passes it as the runtime's
`mcp_port`, dropping the per-turn registration.

## R-T18-13 (run 6; the owner of `crates/zc-core/src/runtime/agent_runtime.rs`)

CLOSED in run 7 (no accessor needed): the runtime's dependencies carry the hook runner
(`AgentRuntimeDeps::hook_runner`, types.rs line 675; the original's `hookRunner?`, types.ts line
353). `chat_runtime::recall_hook_runner` passes an in-memory runner with one UserPromptSubmit
hook; scenario `the_recall_block_reaches_the_model_as_hook_context_on_the_runtime`.

The recall block (R-T18-9) could reach the model as the original sends hook context (a
`hook_context` system reminder from `UserPromptSubmit` additional contexts) if a host could
register an in-process callback hook. The runner exists (`hooks/runner.rs` line 104
`pub fn register(&self, hook: HookRegistration)`), but the runtime keeps it in
`internal.hook_runner` (`runtime/internal.rs` line 119) with no public accessor, and the
original has none either (`agent-runtime.ts` line 173 `private hookRunner`). Needed, a field the
original does not have, so a ruling first: in `crates/zc-core/src/runtime/agent_runtime.rs`,
`pub fn register_host_hook(&self, hook: crate::hooks::types::HookRegistration) -> bool`
(registers on the existing runner, `false` when the runtime has none), or
`CreateAgentRuntimeInput::host_hooks: Vec<HookRegistration>`. Until then path B prepends the
block to the prompt text and the reopened transcript strips it on display.

R-T18-1: GRANTED (run 2: `ScreenStore::sqlite`, the runtime saves through it).
R-T18-2: ANSWERED by lane t16 (`zc_tui::app_locale::TuiCopy`); run 2 calls
`SessionEventApplier::apply_event` directly.
R-T18-3: CLOSED in run 3 by probe (below): the original refuses a keyless personal provider
exactly as the port does.
R-T18-4: NOT NEEDED (run 3, item 2): the original drops a prompt queued during a turn
(lanes/t18/queue_probe.ts); the port does the same. No defect.
R-T18-5: NOT NEEDED (run 3, item 6): the model switch failed because the screen's selection had
no reasoning level; fixed in `chat_runtime.rs` (lane t18's own file).

## R-T18-12 (run 5; the owner of `crates/zc-core/src/tool/types.rs`)

Path A saves an MCP call's part with `display` (the tool's presentation) and `serialization`
(`chat_mcp::McpSession::result_fields`, `chat_tools.rs` line 627). On path B the screen
registers `McpSession::tool_entries()` in the runtime's registry; the runtime builds the
`ToolExecutionResult` (types.rs line 1114, fields `display`, `serialization`) from the handler,
whose type is `ToolHandler = Arc<dyn Fn(&Value, &ToolExecutionContext) -> Result<Value,
ToolError>>` (line 842): a host entry cannot return a display. Needed, one of: a `ToolEntry`
field `resolve_result_display: Option<Arc<dyn Fn(&Value /*input*/, &Value /*output*/) ->
Option<ToolResultDisplayPayload> + Send + Sync>>` read where the executor fills `display`, or
the runtime's own MCP port path used with the screen's session.

R-T18-10: ANSWERED by probe (run 5, lanes/t18/model_key_probe.ts): the original selects m1;
`registry_providers` added in chat_config.rs (returns `zc_provider::resolver::Provider`).
R-T18-8: SETTLED (run 5): no difference; B sends the listing as a system message.

## R-T18-9 (run 4; the owner of `crates/zc-bootstrap/src/app/types.rs` and `input_facade.rs`)

The screen's built-in memory gives the model the recalled block as its own meta user message
before the prompt (path A, `chat_agent.rs` line 414 to 417). The facade takes one prompt text
(`PromptInput::Text` / `UserPromptInput { text, attachments }`, types.rs line 343 to 357), so
path B prepends the `<system-reminder>` block to the prompt text (one user message, and the
runtime stores the block with the prompt). Needed, one of:
`SubmitPromptOptions::meta_user_messages: Option<Vec<String>>` (texts sent as meta user messages
in front of the prompt, not stored as the user's prompt), or a host hook on the request
(`ContextSourcePort` usable by a host for one turn).

## R-T18-10 (run 4; the owner of `crates/polybius/src/chat_config.rs`: lane t4)

Path B builds its provider from `ScreenConfig::endpoint()` (base URL, key, protocol, headers,
window, reasoning rule) under the id `personal:polybius`. To register the configuration's
providers themselves (every declared provider and model, their own ids), path B needs
`pub fn registry_providers(&self) -> Vec<zc_provider::registry::Provider>` on `ScreenConfig`
(the `ModelSide::snapshot.registry.providers` the screen already resolved; chat_config.rs line
417). Measured in run 4 and not pinned against the original yet: a project `zcode.json` with
`{"model":"local/m2"}` does not change the selection (`m1` of the user file stays,
`key_sources(["model"])` is empty); the owner of chat_config.rs should pin it with a probe.

## R-T18-11 (run 4; the owner of `crates/zc-core/src/runtime/methods/turn_loop.rs`: lane t5)

The header (lines 18 to 20) says `compact::auto_compact_if_needed` is gated and "absent";
line 249 calls it on every round. Only the comment is stale; please correct it.

## R-T18-6 (the owner of `crates/zc-core/src/tool/handlers/bash.rs`: lanes t1 / t2)

`create_bash_tool_entry` (bash.rs line 734) sets `resolve_permission_capability: None`. The
original's `bashToolEntry` (core/src/tool/handlers/bash.ts line 509) sets
`resolvePermissionCapability: resolveBashPermissionCapability`, and the Rust function
`resolve_bash_permission_capability` (bash.rs line 113) exists but no entry uses it. Effect: in
build mode every Bash call asks ("High risk tools require explicit approval",
`mode.build.highRisk`), also `echo hi`. Original (lanes/t18/bash_permission_probe.ts, modes
build/edit/guarded): `echo hi`, `cat`, `ls`, `git status` asked 0 times; `rm -f x.txt` asked
once in build and edit, 0 times in guarded. Request: set
`resolve_permission_capability: Some(Arc::new(resolve_bash_permission_capability))` in
`create_bash_tool_entry`. Reproduction: build an `AgentRuntime`, scripted model calls Bash
`{"command":"echo hi"}`, the broker receives a request. Until then `chat_runtime.rs`
`complete_bash_entry` re-registers the runtime's Bash entry with the resolver when the field is
`None` (a no-op once fixed).

## R-T18-7 (the owner of `crates/zc-core/src/runtime/methods/embedded_search_branch.rs` and
`crates/zc-core/src/embedded_search/capability.rs`)

The original selects Glob and Grep only when its embedded-search branch is off; the switch is a
constant (`ENABLE_EMBEDDED_SEARCH_BRANCH = true`, core/src/embedded-search/capability.ts line 4,
port capability.rs line 9) and the runtime passes `embeddedSearchBranchEnabled: undefined`
(embedded-search-branch.ts lines 11 to 18, port embedded_search_branch.rs line 33). The only
other input is Bash being unavailable. Path A runs the branch off (the project's decision,
`chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED = false`). Request: a runtime configuration
field (for example `AgentRuntimeConfig::embedded_search_branch_enabled: Option<bool>`, `None` =
the original's constant) read by `resolve_runtime_embedded_search_enabled` and by the call
runner (call_runner.rs line 904), so that a host can run the original's other configuration.
Until then path B offers no Glob and no Grep (pinned by `the_offered_tools_on_both_paths`).

## R-T18-8 (the owner of `crates/zc-core/src/runtime/methods/resume.rs`)

After `resume_from_store` (resume.rs line 114) the next request carries the restored prompt and
answer but not the agent listing reminder that turn 1 persisted (the screen's own store reads
it back: `a_runtime_turn_is_saved_in_the_screens_database_as_path_a_saves_it`), and the runtime
does not announce the listing again. The original (lanes/t18/resume_probe.ts) sends after a
reopen every reminder of turn 1 in front: `user <system-reminder> skills`, `user
<system-reminder> agentsMd`, `user <system-reminder> Available agent types`, `user First
prompt.`, `assistant First answer.`, `user Second prompt.`. Reproduction:
`crates/polybius/tests/runtime_loop.rs` `a_reopened_session_continues_on_the_runtime_as_on_path_a`
(B's request 2: `user First prompt.`, `assistant First answer.`, `user Second prompt.`; the
scenario pins the count 1 on path A and 0 on path B).

## R-T18-3 (CLOSED; the owner of `crates/zc-provider`, the resolver's personal provider schema)

Run 3 probe (lanes/t18/provider_keyless_probe.ts, the original's resolver with the provider of
path B): empty key, blank key and a missing `apiKey` field each give
`required-field-missing` at `providers.personal:polybius.access.apiKey`; no access block gives
it at `...access`; no provider is registered. Only a non-empty key (`none`) resolves. The
original has no keyless form for a personal provider: `Bearer none` is how the original's
provider form behaves with a placeholder key. The difference to path A (no header) stays
documented. Run 2's text follows.

The screen's own client sends no `Authorization` header when no API key is configured. Path B
registers the endpoint as a personal provider with `access: {type: "api-key", apiKey: ...}`;
an empty `apiKey` is refused (`ConfigValidationIssue { code: RequiredFieldMissing, path:
providers.personal:polybius.access.apiKey }`, measured in run 2), so path B sends the
placeholder `Authorization: Bearer none`. The model execution layer already sends no header
for an empty key (`zc-adapters/src/model/model_execution.rs` line 500 filters it, and
`zc-aisdk/src/compat_provider.rs` line 102). Request: an access form without a key for a
personal provider (as the original allows for keyless local servers, if it does), or the
place in the original that says it does not; until then the difference stays (STATUS.md).

## R-T18-1 (lane t2, `crates/polybius/src/chat_store.rs`)

`ScreenStore` keeps its `Arc<SqliteSessionStore>` private (`store: Arc<SqliteSessionStore>`,
chat_store.rs line 670). The runtime path needs the same connection as its `session_store`
(`CreateAgentRuntimeInput::session_store: Option<Arc<dyn SessionStorePort>>`) so that runtime
turns are saved in the database the screen opened, without a second connection to the same
file. Request: a read-only accessor on `ScreenStore`, for example
`pub fn sqlite(&self) -> Arc<SqliteSessionStore> { self.store.clone() }`, with no other change.
Until then `chat_runtime` passes `None` and runtime turns are not saved.

## R-T18-2 (lane t16, `crates/zc-tui`)

`SessionEventApplierInput::copy(&self) -> &'static TuiCopy` names a type of `zc-i18n`, which
polybius has no dependency edge to (and lanes may not edit manifests). Request: a re-export in
zc-tui, for example `pub use zc_i18n::types::TuiCopy;` in `app_locale.rs`, so that a host crate
can implement `SessionEventApplierInput` and run `SessionEventApplier::apply_event` (with
`setLastEvent`). Until then `chat_runtime_events::RuntimeView::apply` runs the same pipeline
from the public pieces (`is_main_session_event`, `remember_session_event`,
`apply_session_event_to_state` with the default copy) and has no `setLastEvent`.
