# Lane t3, fourteenth brief (2026-12-01): the tool result fields (part 2 of brief 13)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t3/BRIEF-13.md` (its part 2 is your task, its rules bind you), the sections of
`lanes/t3/STATUS.md` named "BRIEF-13" (top) and "BRIEF-12 part 2" (the facts and the plan for the
result fields), `lanes/t2/REQUESTS.md` sections R17b and R20 item 8, `lanes/t3/API.md`, then this
file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Commit 2589138 on wave/1 is verified (clippy with warnings denied 0 findings, 3,171 tests
  passed, 0 failed, 2 ignored) and published.
- Part 1 of brief 13 is done: the screen's side of compaction, with ONE function
  `chat_agent::compact(CompactCall) -> CompactOutcome` that returns `NotBuilt` today. A lane t2
  agent is building the call behind it right now (`chat_compact.rs`, `chat_store.rs`) and will
  write R23b part B. Filling that function is NOT your task; do not change its signature.
- The user has a real session database, a running screen and real projects under the home
  directory. Nothing of yours may touch them.

## Work. Stop and report when it is done, or earlier at a finished piece.

Part 2 of brief 13 as written there: the pieces of the original's call runner that produce
`serialization` and `read_file_state` (result serialization, the read-file-state metadata
builder) and the reopen hydrator, carried beside the result in `chat_tools::ToolOutcome`, passed
to lane t2's `tool_settled_with`; on reopen the read-file states restored with the original's
staleness check, so that an Edit after a reopen needs no fresh Read when the file is unchanged.
Pin every expected value by running the original. Tests with a scratch database and a scratch
workspace beside the test executable on the real turn loop with the scripted model: a Read then
an Edit in one session; the same Edit after a reopen without a new Read succeeds when the file
is unchanged and is refused with the original's text when the file changed in between; the saved
part metadata equals lane t2's pinned row. Bash's `perf` field is lane t2's: write that call as a
request into `lanes/t3/REQUESTS.md` (R23 there already names it; extend it if needed).

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.

## Update of 2026-12-01 13:48 (read this after the brief; it replaces "State you start from")

- The newest verified commit is a3df674 on wave/1 (clippy with warnings denied 0 findings, 3,182
  tests passed, 0 failed, 2 ignored). Since this brief was written your predecessor filled
  `chat_agent::compact` (the screen compacts: manual, automatic, after an overflow, reopen) and
  made "always allow in this project" survive a restart (`/permissions`). Both ran or are
  covered by tests; a real compaction ran on the live model. The line in this brief about not
  touching `chat_agent::compact` is void: it is built; do not rework it.
- Your predecessor paused this brief's work before writing code and left the facts it had read
  in `lanes/t3/STATUS.md` (the sections on the result fields). Start from them.
- Two more small calls for this brief, from `lanes/t2/REQUESTS.md` (sections "R23 call" and
  "R24 call"): pass Bash's performance value (`take_handler_telemetry`, `tool_performance`) as
  the `perf` field to `tool_settled_with`, and use `rewind_with_notice` in place of the second
  read after a rewind.
- After a compaction the read-file state is cleared (your predecessor built that as the original
  does); the restored read-file state of a reopened session must respect a compaction boundary
  the same way.
- Lane t2's agent builds an MCP client in its own files at the same time (`chat_mcp.rs`, the
  mcp directories of zc-core and zc-adapters). Its request for the screen (R26) is not part of
  this brief.
