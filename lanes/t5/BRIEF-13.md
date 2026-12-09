# Lane t5, thirteenth brief (2026-12-08): the constructor

Read first: `lanes/t5/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; rulings R-T5-15, R-T5-21 and R-T10-12 in its last sections: R-T10-12 names
`AgentRuntime::new` among the entry points a gate must not climb to), the top section of
`lanes/t5/STATUS.md` (the fifteenth run), the tops of `lanes/t11/STATUS.md`,
`lanes/t6/STATUS.md` and `lanes/t12/STATUS.md`, then this file. Bind the lane with
`./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## State you start from

Commit cc03f3f = the fifteenth run: the compaction path, `initialize_mcp`, the target
continuation compile. The model step, the turn loop, the tool executor and the rewind command
compile. `AgentRuntime::new` (`runtime/agent_runtime.rs`) is still gated whole, and with it
the fixture `test_support::test_runtime` and every runtime test of the crate written against
it (26 in your lane alone, more in lanes t11, t12, t13). Three of the constructor's callees
do not compile yet and have agents on them: lane t6's
`helpers::runtime_tools::initialize_runtime_tooling`, lane t12's
`methods::subagent::on_runtime::create_default_subagent_port`, lane t11's
`runtime_command_queue::enqueue_runtime_command`.

## Work, in this order. Stop and report at a finished item when your context has grown large.

1. `AgentRuntime::new` OUT OF ITS GATE NOW. Every statement of the original's constructor in
   the original's order. A call of a function that still does not compile is ONE STATEMENT
   GATE under ruling R-T10-12: `#[cfg(any())]` on that statement, `WAITS ON: <path>`, and in
   the same comment what the constructed runtime lacks while the statement is absent (no
   tools registered, no subagent port, ...). Re-check each of the three callees above in the
   tree first: call directly what has landed. No stand-in, no placeholder value, no second
   constructor. The list of statement gates in the constructor goes to the TOP of
   `lanes/t5/STATUS.md` under the heading THE CONSTRUCTOR.
2. `test_support::{test_runtime, test_runtime_with, test_deps, ...}` out of their gate. Then
   the runtime tests of YOUR lane, module by module: remove the `#[cfg(any())]` of a test
   module whose function compiles and run it. Every expected value was pinned by a probe of
   the original when the test was written. A test that FAILS is the point of this step:
   report expected against happened, find the root (the port, the test, or a part of the
   runtime a statement gate leaves out), fix the port where the port is wrong, and re-gate a
   test only when its cause is a statement gate of the constructor (name the gate in the
   test's `WAITS ON`). Never weaken an expected value.
3. The small requests: R-T13-1 (`scope: Option<RewindScope>` on
   `RewindConversationToMessageOptions`, `internal_turn_methods.rs`), R-T13-3 (the free
   function `methods::resume::inject_target_state_into_message_history`, the original has it
   in `resume.ts`; today only the trait declares it), R-T11-3 (the trait declarations
   `begin_active_turn` and `reserve_turn_start` return `Result<_, RuntimeError>`).
4. What waits on lane t11's queue in your files, as soon as the top of `lanes/t11/STATUS.md`
   lists `enqueue_runtime_command` and `enqueue_cancellable_runtime_command`:
   `background_notifications::enqueue_background_task_notification`,
   `dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder`,
   `target::continue_active_target_if_idle`; and the statement gate on
   `turn::execute_turn_command` in `execute_target_continuation_command`.
5. `methods/plugin_reference.rs` out of its gate when lane t6 lists the module
   `crate::plugin_reference`; the test of the summary model path (a scripted streaming
   `Model`, the folded result pinned by a probe).
6. The 10 remaining skeletons in bulk, largest first, the rest of `config`, the usage facts,
   and LAST `methods/index.rs` (the three traits by one-line delegation, ruling R-T5-15).

## Rules

Those of `lanes/t5/BRIEF.md` and of the ninth brief, unchanged. Only your files and
`lanes/t5/`. No test or fixture reads or writes anything under the user's home directory, a
real configuration, a real session database, a real credential or a real MCP server: the
fixture's deps are in-memory fakes and scratch directories; a test that starts a thread
proves its end. A callee of another lane that does not compile is never a reason to stop.
Every edit sequence is brace-balanced and re-read before a build; keep every file compiling
between edit groups; a build failure in a file of another lane is retried twice before it is
reported. The LAST command of the run, after the final edit, is `./x clippy-mine`. The crate
compiles when you stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

First: whether `AgentRuntime::new` compiles and the list of statement gates in it. Then how
many runtime tests of the lane RUN now, how many pass, and for every failure expected against
happened and its root. Then items 3 to 6, deviations from one to one and why, requests, and
the counts of your last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::` run.
