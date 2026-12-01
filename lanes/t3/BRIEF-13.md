# Lane t3, thirteenth brief (2026-12-01): compaction on the screen (part A), then the result fields

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/REQUESTS.md` section R23b part A (self-contained: the option, the commands, the check,
the overflow path, the status texts, the separator row), the top section of
`lanes/t3/STATUS.md` (it holds the facts and a plan for the result fields, part 2 of brief 12),
`lanes/t3/API.md`, then this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Commit bd1c5cc on wave/1 is verified (clippy with warnings denied 0 findings, 3,163 tests
  passed, 0 failed, 2 ignored) and published. The screen takes checkpoints, has `/rewind` and
  `/fork`, saves subagent responses.
- Lane t2 built the core of context compaction and, in `crates/polybius/src/chat_compact.rs`:
  `parse_compact_command`, `parse_context_window_option`, `context_window`, `auto_threshold`,
  `context_tokens`, `CompactPolicy` (decide, circuit breaker, one reactive compaction per step),
  `is_context_overflow`, `separator_row`. The call that actually compacts (`compact(...)`) and
  its rows in the store do NOT exist yet: another lane t2 agent builds them now and will write
  R23b part B. Until then the screen can decide that a compaction is due but cannot do it.
- The user has a real session database under the home directory and a running screen. Nothing of
  yours may touch the home directory's `.zcodium`.

## Work, in this order. Stop and report after part 2.

1. R23b part A, everything that works without `compact(...)`: the option `--context-window N`
   and `POLYBIUS_CONTEXT_WINDOW` (they win over the server's reported window; the sidebar's
   window row and the context meter follow); the commands `/compact [instructions]` and
   `/compress` parsed and listed; the measure before every request (`context_tokens`) and the
   decision (`CompactPolicy::decide`) computed at the places R23b names, behind ONE function of
   yours that part B will fill with the call (until then: when a compaction is due or asked for,
   the screen says in one line that compaction is not built into this build yet, and goes on as
   today); the overflow recognized (`is_context_overflow`) so that the turn's failure text is the
   original's ("Model request exceeded the provider context window.") where no retry exists yet;
   the separator row drawn from `separator_row` (ported `zc-tui app_compact_timeline.rs`), tested
   on a painted row. Tests on the real turn loop with the scripted model: the threshold decision
   at 170,800 for a 204,800 window from scripted usage numbers; the option changing it; the
   overflow text.
2. The tool result fields (R17b, R20 item 8), as your predecessor planned in STATUS.md: port the
   pieces of the original's call runner that produce `serialization` and `read_file_state`
   (result serialization, the read-file-state metadata builder) and the reopen hydrator, carried
   beside the result in `ToolOutcome`, passed to `tool_settled_with`; on reopen the read-file
   states restored with the original's staleness check, so that an Edit after a reopen needs no
   fresh Read when the file is unchanged. Tests with a scratch database and a scratch workspace.

## Rules that cost your predecessors time

- Your context is finite; eleven predecessors on this lane ran out of it or came close. Read
  files in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- No test opens the real data directory or a real project: scratch database and scratch
  workspace beside the test executable. A test that starts threads or processes proves their end.
- Lane t2's files (`chat_compact.rs`, `chat_store.rs`, the compaction files of zc-core) are being
  edited at the same time: if the build breaks in them, wait and retry; never repair them.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`) or taken
  from the pinned values of lane t2.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
