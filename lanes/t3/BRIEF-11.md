# Lane t3, eleventh brief (2026-12-01): the remaining database calls of the screen

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/REQUESTS.md` sections R20 (items 4 to 9), R17b and R15b, the top section of
`lanes/t3/STATUS.md`, `lanes/t3/API.md` sections 6b and 6c, then this file. Bind the lane with
`./x claim t3` before the first edit.

## State you start from

- Commit 032e267 on wave/1 is verified (clippy with warnings denied 0 findings, 3,101 tests
  passed, 0 failed, 2 ignored) and ran live on the model: RespondToCoordinator (the parent read a
  subagent's progress note), the usage rows, the input history recalled with Up in a new run.
- Lane t2's store (`crates/polybius/src/chat_store.rs`) offers more than the screen calls. Built
  and tested there, not called yet: the notice ledger admission hook, generated titles
  (`take_title_seed`, `generate_session_title`), subagent child sessions (`begin_child_session`,
  `begin_turn` for a child, `child_sessions`, `load_child`), the project mode
  (`project_mode`, `save_project_mode`), `tool_settled_with` with `ToolResultFields`
  (serialization, display, read_file_state, perf), the queued-prompt ledger
  (`admit_queued_prompt`, `TurnRecorder::queued_prompt`, `settle_queued_prompt`).
- Lane t2's agent builds workspace checkpoints, rewind and fork at the same time in its files;
  its calls for the screen will be a later request (R22). Not part of this brief.
- The user has a real session database under the home directory and a running screen. Nothing of
  yours may touch the home directory's `.zcodium`.

## Decisions that bind this work

- The project mode is stored for every mode, as the original does, the yolo switch included; a
  project reopens in the mode last chosen there; `--mode`, `--yolo` and `POLYBIUS_MODE` given at
  start win; a reopened session's own saved mode wins over the project's.
- Lane t2's request R21 (making "always allow in this project" permanent) is NOT to be made: the
  user has not decided. The grant keeps lasting for the run of the screen.
- A subagent's child session is saved from now on; the built-in memory stays off for subagents.

## Work, in this order. Stop and report after part 2.

1. R20 items 4 to 7 and 9: the notice ledger admission; the generated title (a call of its own to
   the endpoint after the first prompt of a new session, off the turn's thread, never delaying
   or failing the turn; system and user messages as lane t2 specifies; the title shown where the
   screen shows a session's title, and in the `/resume` list); the child session calls in
   `chat_subagent.rs` (a child's turns recorded, an ended child reopened from the store for
   SendMessage in a reopened parent session, so that ended children no longer live only in
   memory); the project start mode; the queued-prompt ledger from the screen's input queue.
   Tests with scratch databases on the real turn loop with the scripted model: rows equal to
   lane t2's pinned rows; a parent session reopened in a second session object can message a
   child that ended in the first.
2. R17b and R20 item 8: `ToolExecutionResult` carries `serialization`, `display`,
   `read_file_state` and `perf` as the original's `tool/types.ts` declares them; the handlers of
   your lane fill them as the original's do (Read: read-file state and serialization; Write and
   Edit: read-file state; lane t2's Bash fills `perf`: write that part as a request to lane t2);
   the turn loop passes them to `tool_settled_with`; on reopen the read-file states are restored
   (an Edit after a reopen no longer needs a fresh Read when the file is unchanged, with the
   original's staleness check) and a restored Write or Edit row shows its diff again where the
   screen has what it needs for it (say exactly what the original stores for the diff: lane t2
   found that only MCP results carry a `display`, so pin where the terminal interface gets a
   restored diff from, or that it has none).

## Rules that cost your predecessors time

- Your context is finite; nine predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- No test opens the real data directory: sessions in tests have saving off or a scratch
  database, and command ports built from test options. A test that starts threads or processes
  proves their end.
- Lane t2's `chat_store.rs` is being edited at the same time: if the build breaks in it, wait
  and retry; never repair it.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`) or taken
  from the pinned rows of lane t2.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
