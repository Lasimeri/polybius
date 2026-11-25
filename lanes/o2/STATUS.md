# Lane o2 status

All 21 files are ported (20,332 Rust lines for 7,577 TS lines). zc-shared does not compile as a
whole yet: o2 files import items of files that are still one-line stubs (lane o1 files not written
yet, and files no wave-1 lane owns, see REQUESTS.md). An unresolved import stops rustc before type
checking, so every o2 file is checked with `sh lanes/o2/harness/run.sh` (entry
`lanes/o2/harness/o2_harness.rs`: clippy-driver -D warnings, rustc -D warnings, all o2 tests;
foreign items are stand-ins in `stub_*.rs`, lane o1's real remote_target.rs is mounted).
Last harness run: `test result: ok. 101 passed; 0 failed`. `ZC_LANE=o2 ./x mine` shows only
E0432 unresolved imports of foreign stub files in o2 files.

"unverified" below = harness-clean with passing tests, not yet compiled inside zc-shared against the
real foreign files (only possible once those exist).

| file | state |
|---|---|
| zcode_protocol_v4/workflow_runs.rs | unverified: imports o1 workflow_artifacts (stub) |
| zcode_protocol_v4/workflow_runs_caps.rs | unverified: crate not compilable yet |
| zcode_protocol_v4/workflow_runs_holes.rs | unverified: crate not compilable yet |
| zcode_protocol_v4/workflow_runs_eviction.rs | unverified: imports workflow_runs_unlisted (no owner; port offered in harness) |
| conversation_share_content.rs | unverified: imports conversation_share_tool_presentation (no owner) |
| zcode_task_types_core.rs | unverified: imports o1 tool_display / legacy types / background_task_controls (stubs), workspace_purpose (no owner) |
| zcode_agent_policy.rs | unverified: imports command_types (no owner) |
| protocol.rs | unverified: imports o1 source_server/* (stubs), workspace_purpose (no owner) |
| zcode_protocol_v4/input_intent.rs | unverified: imports o1 core / attachment_ref / highspeed (stubs) |
| zcode_protocol_v4/rows.rs | unverified: imports tool_display (o1), execution_output_preview, workflow_row_meta (no owner) |
| zcode_protocol_v4/snapshot.rs | unverified: imports session_config, shared_context_import (no owner), workspace_hook_review (o1) |
| bots/bots.rs | unverified: imports zcode_protocol/trace, channel_mention (no owner) |
| remote_app_config.rs | unverified: crate not compilable yet |
| remote_ssh_host_key.rs | unverified: crate not compilable yet (tested against o1's real remote_target.rs) |
| subagents_types.rs | unverified: crate not compilable yet |
| subagent_profile.rs | unverified: crate not compilable yet |
| zcode_protocol_v4/delta.rs | unverified: imports mcp_apps/instance (no owner), core::StreamablePath (o1) |
| zcode_protocol_v4/sessions_index_workflow_activity.rs | unverified: crate not compilable yet |
| zcode_protocol_v4/sessions_index.rs | unverified: crate not compilable yet |
| zcode_protocol_v4/workflow_runs_delta.rs | unverified: crate not compilable yet |
| coding_plan_subscription.rs | unverified; zai types only: ForceUpdateConfig, provider ids, unavailable reason, busy code kept, billing API shapes not ported (no consumer) |

## Conventions o2 introduced (for lanes that code against these files)

- Inline `z.enum` fields become named enums `<Type><Field>` (e.g. `WorkflowRunNodePhase`).
- A literal discriminator field (`type: "tool_call"`, `kind: "image"`, `op: "row.removed"`) is a
  one-variant enum made by `crate::zcode_task_types_core::literal_tag!` (variant `Value`, also the
  `Default`); unions of such structs are made by `tagged_union!` (reads the tag once, dispatches;
  serializes the member as is). Both macros are `pub(crate)` in zcode_task_types_core.rs.
- `z.literal(true).optional()` is `Option<bool>`; `x?: T | null` is `zc_json::Maybe<T>`;
  `Record<string, T>` is `serde_json::Map<String, Value>` (key order kept).
- Numbers: counts / tokens / sizes `u64`, epoch ms `i64`, fractional JS numbers `f64` serialized
  through `zcode_task_types_core::js_number` / `js_number_opt` (prints `14`, not `14.0`).
- `const X = {..} as const` objects are `pub const X: XStruct` with snake_case `usize` fields.
- Reducer-style functions take and return `WorkflowRunState` by value.
- Large union members are boxed (`ConversationRow`, `ConversationDelta`,
  `TaskStreamMirrorableEvent` members) to keep clippy::large_enum_variant quiet.
