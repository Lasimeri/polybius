# Lane t19: core/src/workflow (runs 1, 2 and 3)

Statement gates (R-T10-12): none.

## Files

All 31 files of the directory are ported (5,251 TypeScript lines). Run 3: 13 files, 2,879 lines.

| Rust file | TS lines | state |
|---|---|---|
| workflow/expert/ids.rs | 29 | done (run 1) |
| workflow/expert/formatters.rs | 35 | done (run 1); run 3 adds formatters_probe and its test |
| workflow/expert/parsers/json.rs | 89 | done (run 1) |
| workflow/expert/parsers/planner_result.rs | 41 | done (run 1) |
| workflow/expert/parsers/critic.rs | 114 | done (run 1) |
| workflow/expert/parsers/node_prompts.rs | 106 | done (run 1) |
| workflow/expert/parsers/graph_seed.rs | 189 | done (run 1) |
| workflow/expert/prompts.rs | 207 | done (run 1) |
| workflow/definition.rs | 129 | done (run 1) |
| workflow/expert/failures.rs | 158 | done (run 2), probe failures_probe |
| workflow/scheduler/types.rs | 161 | done (run 2); run 3 adds `WorkflowSchedulerNodePromise` and `WorkflowSchedulerNodeMessage` |
| workflow/scheduler/graph.rs | 241 | done (run 2), probe graph_probe |
| workflow/scheduler/prompts.rs | 77 | done (run 2), probe expansion_probe |
| workflow/scheduler/planner_expansion.rs | 178 | done (run 2), probe expansion_probe |
| workflow/scheduler/events.rs | 142 | done (run 2); `appendGraphStatus` now replayed through scheduler_probe and expert_probe (the `update_status` record rows) |
| workflow/scheduler/collection_runtime.rs | 10 | done (run 2) |
| workflow/scheduler/collection_events.rs | 73 | done (run 2), replayed through collection_planner_probe |
| workflow/scheduler/collection_planner.rs | 393 | done (run 2), probe collection_planner_probe |
| workflow/lifecycle.rs | 590 | done (run 3), probe lifecycle_probe |
| workflow/scheduler/node_runner.rs | 259 | done (run 3), replayed through scheduler_probe and expert_probe |
| workflow/scheduler/scheduler.rs | 216 | done (run 3), probe scheduler_probe |
| workflow/expert/types.rs | 119 | done (run 3): declarations |
| workflow/expert/runtime_context.rs | 374 | done (run 3), replayed through expert_probe |
| workflow/expert/graph_artifacts.rs | 172 | done (run 3); `seedGraphFromPhaseArtifact` replayed through expert_probe; `updateNodePromptsFromPhaseArtifact` reached by no probe (the probe's definition has no meta_prompt phase) |
| workflow/expert/scheduled_phase.rs | 140 | done (run 3), replayed through expert_probe |
| workflow/expert/retry_state.rs | 86 | done (run 3), replayed through expert_probe ("node-failure-then-retry") |
| workflow/expert/runtime.rs | 276 | done (run 3), probe expert_probe (start, resume, retry, status, cancel, events); `startBackground` and `list` reached by no probe |
| workflow/expert/phase_runner.rs | 200 | done (run 3), replayed through expert_probe |
| workflow/expert/critic_loop.rs | 234 | done (run 3), replayed through expert_probe; the iteration-limit end reached by no probe |
| workflow/expert/run_loop.rs | 186 | done (run 3), replayed through expert_probe |
| workflow/expert/expert.rs | 27 | done (run 3): re-exports |
| index.rs | | run 3 opened the expert.rs, lifecycle.rs and scheduler.rs gates: 5 gates before, 2 after (browser_client/index.rs, repl/node_repl_session.rs) |

## Probes (run: `HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/<name>_probe.ts`)

The `.out` files are the probe output, checked identical with `cmp` against a fresh run.

| probe | rows | replayed by | equal |
|---|---|---|---|
| ids_probe.ts | 17 | ids.rs | 17 of 17 |
| parsers_probe.ts | 56 | json.rs, graph_seed.rs, planner_result.rs, node_prompts.rs, critic.rs | 56 of 56 |
| prompts_probe.ts | 27 | definition.rs, prompts.rs | 27 of 27 |
| failures_probe.ts | 59 lines | failures.rs | 57 of 57 |
| graph_probe.ts | 54 lines | graph.rs | 46 of 46 |
| expansion_probe.ts | 30 | prompts.rs (13), planner_expansion.rs (17) | 30 of 30 |
| collection_planner_probe.ts | 12 whole runs | collection_planner.rs | 12 of 12 |
| scheduler_probe.ts (run 3) | 8 whole runs: plain (trace, session link), retry, dependency-fails (deadlock), error-threshold (Promise.all), cancel-mid-run, aborted-before, concurrency-limit, resume-repair | scheduler.rs | 8 of 8 |
| lifecycle_probe.ts (run 3) | 30: 5 reconcile, 3 cancel, 4 reopen, 11 seed, 7 prompt updates | lifecycle.rs | 29 of 29 replayable (seed row "zod" has a node without `title`, which the typed Rust argument cannot hold) |
| expert_probe.ts (run 3) | 5 whole runs: plain (+status, events:2, events:0), critic-revision, phase-failure-then-resume, node-failure-then-retry, cancel-mid-run (+cancel) | runtime.rs | 5 of 5 |
| formatters_probe.ts (run 3) | 4 | formatters.rs | 4 of 4 |

## Concurrency of the scheduler (run 3)

`WorkflowGraphScheduler::run` owns one `zc_rt` mailbox. `run_workflow_node` runs the start
section on the scheduler's thread, then starts `runner.run` on a `zc_rt::registry` thread
(`workflow-node-<id>`); that thread posts `ChildSessionStarted` (and waits for the reply) and
`Settled` into the mailbox. The scheduler's `Promise.race` takes messages until one node
settles and runs that node's session link and completion or failure section on its own thread
(`WorkflowSchedulerNodePromise::child_session_started` / `settle`); `Promise.all` takes them
until every active node has settled. The snapshot has one owner. The probes fix the order the
original leaves to promise settlement: in scheduler_probe the attempt of rank k settles only
after k - 1 node_completed / node_failed events and only while the scheduler waits (a
macrotask); in expert_probe one node runs at a time and the runner settles on a macrotask. The
Rust tests apply the same rules with a condvar, and their port closures wait until each started
node's runner call is logged (the original calls `runner.run` synchronously after
`node_started`). 10 of 10 repeated runs of the workflow tests passed.

## Deviations

- Run 1 deviations unchanged (serde's JSON parse error text; `WorkflowError`; phase graph key
  order; `workflowDefinitionPhaseMap` as `HashMap`).
- A returned literal's key order is the struct's schema order (all literals of graph.rs,
  planner_expansion.rs, lifecycle.rs, node_runner.rs, runtime_context.rs and the expert files).
  Rows are compared as JSON values where the order differs.
- Patches: `updateGraphCollection` takes a JSON object, `updateGraphNode` `GraphNodePatch`,
  `updateSnapshot` / `updatePhase` `SnapshotPatch` / `PhasePatch` (`Some(None)` = a key set to
  `undefined`).
- `compactWorkflowPayload` takes `(key, Option<Value>)` pairs (`None` = `undefined`).
- `ZodError` of a contracts schema `parse` is `RuntimeError::named("ZodError", zod 3 message)`
  (lifecycle_probe row "zod" of prompt updates equal byte for byte).
- Ports are synchronous; `now` returns epoch milliseconds; `onChildSessionStarted` returns
  `Result<(), RuntimeError>`; `onEvent` / `onWorkflowEvent` are plain callbacks. A
  `WorkflowStorePort` call without a signal takes a token that never fires.
- `throwIfAborted` throws `RuntimeError::Cancelled(reason)` (every reason of a `CancelToken`).
- node_runner: a store failure in the start section returns `Err` from `run_workflow_node`; the
  original's promise rejects while `started` never settles (its scheduler would wait forever).
- node_runner: after the scheduler has rejected, a runner's late `onChildSessionStarted` gets
  `Err("Workflow scheduler stopped")` (the mailbox is gone); in the original the callback still
  runs against the abandoned scheduler's snapshot. No probe reaches it.
- expert/types.rs: `ExpertWorkflowChildSessionStartedEvent` and `ExpertWorkflowAgentRunResult`
  are aliases of the scheduler's structurally equal types; `ExpertWorkflowRetryOptions extends
  ExpertWorkflowLookupOptions` holds the lookup options in a field `lookup`; the `resume` options
  are `ExpertWorkflowResumeOptions` (runtime.rs).
- runtime_context.rs: `new` returns `Result` (the schema parse can throw);
  `registerRunAbortSignal` returns `RegisteredRunAbortSignal` with `dispose(self)`; the
  controllers map holds a number per registration so `dispose` removes only its own;
  `createInitialSnapshot` takes `trace_id` (the only field of `traceContext` it reads).
- runtime.rs: `ExpertWorkflowRuntime::new` returns `Result`; `startBackground` runs
  `continueRun` on a `zc_rt::registry` thread; a failing `run_failed` append in its `.catch` is
  dropped (unhandled in the original).
- failures_probe: `createCoreError` with `"internal_error"` cannot be built in Rust; the probe
  uses `"unknown_error"`.

## Requests

- `ThrownError` (runtime/types.rs, not lane t19's) has no fields for a plain thrown value's own
  `type`, `reason` and `retryable` properties, which `failures.ts` reads (lines 101-103, 132).
  Nothing gated.

## Resume here

All files are ported. Open: probe rows for the paths no probe reaches
(`updateNodePromptsFromPhaseArtifact` with a meta_prompt phase, `startBackground`, `list`, the
critic iteration limit, `registerRunAbortSignal` with an already aborted signal).
