# Lane t3, seventh brief (2026-12-01): saved sessions on the screen (the calls into the store)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/REQUESTS.md` section R15 (it is written so that you can work from it alone: seven
blocks, each with function, place, arguments, what the screen shows and the expected test),
`lanes/t3/API.md` (sections 6b and 6c), `lanes/t3/STATUS.md` (top section only), then this file.
Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Snapshot a00092e on wave/1 is verified (clippy with warnings denied 0 findings, 3,046 tests
  passed, 0 failed, 2 ignored) and ran live on the model, including stage 1 of the Agent tool
  (foreground subagents). The screen offers all 17 tools of the original.
- Lane t2 built the store side in `crates/polybius/src/chat_store.rs` (2,421 lines, 9 tests): the
  database path (`~/.zcodium/cli/db/db.sqlite`, the environment variables of the original),
  `ScreenStore`, a `TurnRecorder` with 12 calls in the original's write order, `load` for
  reopening, the answer texts. Nothing on the screen calls it yet: a conversation is still gone
  when the screen exits.
- A new agent on lane t2 works in its own files on the hooks for background subagents; not your
  concern in this brief.

## Decisions that bind this work

- The database is the original's (`~/.zcodium/cli/db/db.sqlite`). A store that cannot be opened,
  or a write that fails, gives ONE notice on the screen and the run goes on unsaved.
- `/new` with the alias `/clear` starts a new session and answers as the original; `--resume <id>`,
  `--continue` / `-c`, `/resume [id]`, `/continue` as the original; bare `/resume` prints the
  list as a notice (no selection panel in this stage).
- `--no-memory` is about the built-in memory only; saving sessions gets its own off switch: the
  option `--no-save` and the variable `POLYBIUS_SAVE=off` (the screen's own, not the original's).
  With it the screen behaves as today.
- A subagent's child session is not saved in this stage; the parent's Agent tool row and its
  result are.
- No test opens the real data directory: every test builds its session with a scratch database
  beside the test executable or with saving off. The coordinator checks after your tests that
  `~/.zcodium/cli/db` does not exist.

## Work, in this order. Stop and report after part 2.

1. R15 blocks 1 to 5: the options, the store opened at start, `ChatSession` holding it, one
   `TurnRecorder` per turn called from the turn loop in the write order of R15 (prompt, notices,
   reminders, follow-ups, steps, reasoning, text, tool states, turn end, Escape and failure),
   `ToolOutcome.execution` for every path, todos and ReadSessionContext through
   `ScreenStore::session_port()`. Tests on the real turn loop with the scripted model and a
   scratch database: the rows of a turn with a tool call equal what lane t2's probe pinned;
   ReadSessionContext finds the current session after its first prompt; an Escape leaves the
   pinned rows; a failing store gives one notice and the turn completes.
2. R15 blocks 6 and 7 and R-AGENT-2: mode and model changes written; `/resume`, `/continue`,
   `/new`, `/clear`, `--resume`, `--continue` with `Conversation::restore` (the transcript of a
   reopened session painted from the restored items: prompts, answers, thought rows, tool rows,
   task notices in their place, todos in the sidebar, mode and plan flag restored, the agent
   listing not sent a second time). Tests: save a conversation with the scripted model, reopen
   it in a second session object on the same scratch database, compare the painted transcript
   and the next request's history with the first run's.

## Rules that cost your predecessors time

- Your context is finite; five predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`) or taken
  from lane t2's pinned rows.
- A test never reads real user directories and never names a machine path.
- Only your files (`guard-manifest/lanes/t3.files`); what you need in chat_store.rs goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
