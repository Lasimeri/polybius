# Lane t13, second brief (2026-12-08): the message rewind out of its wrapper, then the fork

Read first: `lanes/t13/BRIEF.md` (the rules and the rule for the three inherited files),
`lanes/RUNTIME-CYCLE-2026-12-07.md` (rulings R-T5-15, R-T5-21, R-T10-12 in its last
sections), `lanes/t13/STATUS.md` whole (your predecessor's run and its list for the start of
the next one), the top of `lanes/t5/STATUS.md`, then this file. Bind the lane with
`./x claim t13` before the first edit; builds use `ZC_LANE=t13`.

## State you start from

Commit 3d684a2 = the first run: `methods::rewind::execute_rewind_command` and
`stable_fork_boundary::persist_stable_fork_completion_boundary` compile. TWO STATEMENT GATES
stand in `rewind_command_response`: the `Fork` arm waits on
`workspace_checkpoints::fork_workspace_from_checkpoint`, the `Message` and `CascadeMessage`
arms on `rewind_message::{rewind_to_message, rewind_cascade_to_message}`. While gated each
arm returns an error text the original does not have ("... is not compiled yet"): that text
is transitional and leaves with the gate. `rewind_message.rs` is written whole; its
conversation half is still wrapped. `session_fork.rs` (original 1,498 lines) and
`file_rewind.rs` (717) are not written; `workspace_checkpoints.rs` has one function.
Your predecessor could not run borrow check, lints or tests at its stop (another lane was
mid-edit); the coordinator's verification of 3d684a2 covers that.

## Answers to your predecessor's requests

- R-T13-2: `hydrateReadFileStateFromSession` EXISTS: `crate::runtime::deps::
  hydrate_read_file_state_from_session` (an alias, `runtime/deps.rs` line 279, of
  `crate::agent::read_file_state_hydrator::hydrate_read_file_state`, signature at line 56 of
  that file). Call it.
- R-T13-1 (`scope: Option<RewindScope>` on `RewindConversationToMessageOptions`) and R-T13-3
  (a free function `inject_target_state_into_message_history`; the original has it in
  `resume.ts`) are lane t5's files; they are in lane t5's next brief. Until they land keep
  your third parameter, and gate the one call as one statement.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. First `./x mine`, `./x clippy-mine`, the lane's test command and `./x mine -p polybius`
   on what the first run left; fix what they show.
2. `rewind_message.rs`: the conversation half out of its wrapper (`rewind_to_message`,
   `rewind_cascade_to_message`, the conversation plan). Then the `Message` and
   `CascadeMessage` arms of `rewind_command_response` call them, the gate and its
   transitional error text go.
3. `workspace-checkpoints.ts` (357 lines) whole: `fork_workspace_from_checkpoint` first; then
   the `Fork` arm calls it and the second gate goes. `forkWorkspaceAtMessage` in
   `workspace_fork.rs` (`on_runtime`).
4. `session-fork.ts` (1,498 lines) and `file-rewind.ts` (717 lines), each written whole in
   one pass and wrapped, then unwrapped in groups.
5. The test of `persist_stable_fork_completion_boundary` over the runtime (inside
   `#[cfg(any())]` with `WAITS ON: AgentRuntime::new`, values from a probe today).

## Rules

Those of `lanes/t13/BRIEF.md`, unchanged. Only your files and `lanes/t13/`. An inner module
added to a file that a barrel re-exports by glob keeps a file-specific name (your predecessor
used `rewind_on_runtime`). A callee of another lane that does not compile is never a reason
to stop. Before you call something missing, grep the whole crate for it, the alias names in
`runtime/deps.rs` included. No test runs git or touches a repository outside a scratch
directory. Every edit sequence is brace-balanced and re-read before a build; keep every file
compiling between edit groups; a build failure in a file of another lane is retried twice
before it is reported. Every path a probe writes lies under `lanes/t13/scratch`. The crate
compiles when you stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

First: whether both statement gates of `rewind_command_response` are gone. Then per file:
done, done except gated items, written and not compiled, not written; deviations from one to
one and why; requests; and the counts of your last
`ZC_LANE=t13 ./x test -p zc-core --lib runtime::` run.
