# Lane t5, sixth brief (2026-12-07): the constructor's own callees, three requests, the tests

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole), `lanes/RUNTIME-CYCLE-2026-12-07.md` whole, `lanes/t5/BRIEF.md` (what one
to one means; its rules bind you), `lanes/t5/BRIEF-4.md` section "State you start from" (THE
RULE FOR THE INHERITED FILES: it binds you), `lanes/t5/STATUS.md` (the top section, the file
table, section 2 the promise rule, section 7 with the eighth run), `lanes/t10/REQUESTS.md`,
the tops of `lanes/t7/STATUS.md`, `lanes/t10/STATUS.md` and `lanes/t11/STATUS.md` (what compiles
there today), then this file. Bind the lane with `./x claim t5` before the first edit; builds
use `ZC_LANE=t5`.

## State you start from

- Commit 142927e (your predecessor's eighth run): 245 tests of `runtime::` and `agent::`.
- THE LANE WAS CUT IN THREE on 2026-12-07. You keep 104 files
  (`guard-manifest/lanes/t5.files`): the struct and its constructor, context, events, the
  persistence files, configuration, usage, background, MCP, subagent, resume, titles, target,
  compaction, dynamic workflow, `methods/index.rs`. Lane t10 took the model and the model step
  of a turn (27 files); lane t11 took the turn, the command queue and steering (20 files).
  Neither is yours to edit any more: what you need of them is a `WAITS ON` and a look at the
  top of their STATUS.md.
- Landed for you since: `turn_model::persist_runtime_model_selection` (lane t10, commit
  471a36b): `ensure_session_persisted` and `persist_session` can un-gate.
  `embedded_search/capability.rs` is being written by lane t7 now (watch its STATUS.md):
  `resolve_runtime_embedded_search_enabled` un-gates after it.
  `runtime_command_queue::enqueue_runtime_command` is lane t11's (watch its STATUS.md):
  `enqueue_background_task_notification` un-gates after it.
- The constructor (`AgentRuntime::new`, gated) calls four functions of YOURS that do not
  compile: `context::initialize_message_history_from_context` (context.rs is wrapped),
  `create_workflow_blocked_reminder` (dynamic_workflow_blocked_reminder.rs is wrapped),
  `mcp::start_mcp_startup` (mcp.rs has 20 gated items), `subagent::on_runtime::
  create_default_subagent_port` (not written; methods/subagent.rs is an inherited file).
  Beyond them it waits on lane t6's tooling, lane t7's trait impl and lane t11's steering.
  The runtime cannot be constructed before all of that compiles; your part of it is item 3.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. Lane t10's three requests, all accepted: R-T10-2 (`ModelExecutionContext.selection_scope`
   becomes `Option<..>` in `types.rs`; adjust your own uses), R-T10-3 (the trait signature of
   `create_model_status_sink` takes the shared event list lane t10 names), R-T10-1
   (`turn_model_state_delete(self)` in the gated `impl Drop`). Mark each at the top of your
   STATUS.md when it compiles: lane t10 un-gates from that list.
2. Un-gate `ensure_session_persisted`, `persist_session` and the four persist functions of
   `message_persistence.rs`.
3. The constructor's four callees, in this order: `context.rs` and `context_refresh.rs`
   (unwrap in groups), `residency.rs` (with `track_residency_blocking_work` and
   `has_active_or_queued_turn_work`), `dynamic_workflow_blocked_reminder.rs`, the gated items
   of `mcp.rs` up to `start_mcp_startup`, then `create_default_subagent_port` beside the
   screen's code in `methods/subagent.rs` (inner module `on_runtime`).
4. The tests owed since the third brief: for every function over the runtime that compiles,
   the test written now inside `#[cfg(any())]` beside the code with
   `WAITS ON: AgentRuntime::new`, its values pinned by a probe of the original today. One
   probe file for a batch is fine. This item is not optional and not last by accident: do it
   before item 5 if your context is half used.
5. The rest of the configuration functions over the runtime (`get_tools`, `update_config`,
   `get_context_builder`, `notify_external_child_session_event`, `create_child_client_ports`,
   `get_pending_permission_requests`, `set_execution_state`, `get_session_shell_selection`),
   `record_model_usage_fact`, `record_turn_usage_fact`.
6. `methods/index.rs`: the three `impl ... for AgentRuntime` blocks, written WHOLE and wrapped:
   every trait method one line that calls its free function at the path where that function
   stands or will stand (the original's `installAgentRuntimeMethods` gives the list). It
   compiles last; writing it now fixes every path and exposes every signature mismatch
   between a trait method and a free function: list those in STATUS.md.

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place with `WAITS ON:`, write the request, and take
the next item.

## Rules

Those of `lanes/t5/BRIEF.md` and of BRIEF-4, unchanged (the full list stands in BRIEF-5,
section "Rules"). The crate compiles when you stop; the screen still builds after every
inherited file (`./x mine -p polybius`).

## Report format

Per file: done with its test count, compiles with its test waiting on the constructor, done
except gated items (each with its `WAITS ON`), written and still wrapped, or not written.
Which of the constructor's four callees compile. How many tests are written and waiting on the
constructor. Every place where one to one could not be kept and why, requests. Exact numbers.

## Addendum (2026-12-08): what landed overnight, and four more callees

- `embedded_search/capability.rs` compiles (lane t7, commit 02b4049; signature at the top of
  `lanes/t7/STATUS.md`): un-gate `resolve_runtime_embedded_search_enabled` with item 2.
- Lane t11's drain of the command queue waits on four functions of yours (its request
  R-T11-2 in `lanes/t11/REQUESTS.md` gives the exact signatures it codes against). Take them
  right after item 3, before the tests: `dynamic_workflow_blocked_reminder::
  note_workflow_reminder_command_started` (with that file's unwrap), `background_notifications::
  persist_background_task_notification_batch` (un-gate), `subagent_messages::
  persist_subagent_message_command` (beside the screen's code, inner module `on_runtime`),
  `target::execute_target_continuation_command` (`methods/target.rs` is a skeleton of 431
  lines: write the file whole).
- `permission_responder_race.rs` changed in commit e7a8dab (the loser is aborted before the
  outcome becomes visible). The same rule holds for anything of yours that settles a race or a
  deferred on threads: issue the cancellation BEFORE the result becomes visible to a waiter;
  the original's single tick guarantees that order and its tests assert it.
