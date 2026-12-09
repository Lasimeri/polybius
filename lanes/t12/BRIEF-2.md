# Lane t12, second brief (2026-12-08): the runner out of its gates

Read first: `lanes/t12/BRIEF.md` (the rules; the rule for the three inherited files),
`lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place gating; ruling R-T5-15), `lanes/t12/STATUS.md`
whole, the first section of `lanes/t8/STATUS.md` (the five subagent files you asked for in
R-T12-1 and R-T12-2 compile, with their exact signatures), the top two sections of
`lanes/t5/STATUS.md`, then this file. Bind the lane with `./x claim t12` before the first
edit; builds use `ZC_LANE=t12`.

## State you start from

- Commit 3c2e5b5. `subagent/runner.rs` (3,771 lines) holds the whole of `runner.ts`; only the
  usage group compiles, the rest stands in `on_runtime::waiting`. `runtime/methods/subagent.rs`
  (2,002 lines) holds the whole of `methods/subagent.ts`, wrapped.
- Delivered by lane t8 (commit 3c2e5b5): `subagent::completion_notification` (R-T12-1),
  `subagent::{computer_use_policy, borrowed_mcp_port, mcp_config, tool_event_mirror}`
  (R-T12-2), `subagent::persistent_memory_prompt`. ONE DIFFERENCE from what you wrote against:
  the fourth argument of `create_borrowed_subagent_mcp_access` is
  `Option<&BTreeSet<String>>`: pass `Some(&official_cua_server_names)`.
- Delivered by lane t5: `methods::context::ensure_context_initialized`,
  `methods::message_persistence::persist_synthetic_user_notice_for_session`,
  `methods::config::on_runtime::get_tools`.
- Your probe `lanes/t12/runner_probe.ts` wrote `out/sess_p/agent_p/` into the ROOT of the
  repository (a relative output directory). The coordinator moved it to
  `lanes/t12/scratch/out-stray-20261208`. First edit of this run: every path the probe writes
  lies under `lanes/t12/scratch`.

## Work, in this order. Stop and report at a finished group when your context has grown large.

1. `runner.rs`, `on_runtime::waiting`, group by group, callee first: the types (lifecycle,
   abort handle, timers), the lifecycle, the profile resolution, the file writers, then
   `create_explore_subagent_port` with its `impl SubagentPort`. Its path and signature at the
   top of `lanes/t12/STATUS.md` the moment it compiles.
2. `methods/subagent.rs`, `on_runtime`, group by group: the model factories, the tool
   allowlist over the registry, the MCP access and its checks, the `FilteredSkillPort` with
   the computer use policy, the validation. `create_default_subagent_port` itself builds a
   child with `AgentRuntime::new`, which waits on the whole cycle: keep that one call inside
   the smallest function that can carry it and gate only that function and its callers
   (`WAITS ON: AgentRuntime::new`). Everything else of the file compiles.
3. `subagent_messages.rs`: `persist_subagent_message_command` out of its gate (lane t11's
   drain waits on it; signature in R-T11-2 of `lanes/t11/REQUESTS.md`);
   `enqueue_subagent_message` stays gated until lane t11's `enqueue_runtime_command` compiles.
4. Tests: a pure function live; a function over the runtime inside `#[cfg(any())]` with
   `WAITS ON: AgentRuntime::new`; every expected value pinned by the probe run today.

## Rules

Those of `lanes/t12/BRIEF.md`, unchanged. The screen's code in the three files, its public
signatures and its tests stay exactly as they are; `./x mine -p polybius` shows 0 errors after
every unwrap. A callee of another lane that does not compile is never a reason to stop. Before
you call something missing, open the file and look. Unwrap in groups; every edit sequence is
brace-balanced and re-read before a build; a build failure in a file of another lane is
retried twice before it is reported. Where code settles a race on threads the loser is
cancelled before the result becomes visible. The crate compiles when you stop; every file you
leave is formatted (`./x fmt-mine`).

## Report format

Whether `create_explore_subagent_port` compiles; what of `methods/subagent.rs` compiles and
the exact function that carries the gated constructor call; whether
`persist_subagent_message_command` compiles; the count of gates left; every place where one to
one could not be kept and why, requests; the counts of your last
`ZC_LANE=t12 ./x test -p zc-core --lib -- subagent:: runtime::` run.
