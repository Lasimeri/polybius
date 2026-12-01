# Lane t3, fifth brief (2026-12-01): completion notices, two screen repairs, the Agent design

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t3/STATUS.md` (top sections), `lanes/t3/API.md`, `lanes/t2/REQUESTS.md` (section R14), then
this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Snapshot commit bed0002 on wave/1, verified: clippy with warnings denied 0 findings, 72 test
  binaries, 3,007 passed, 0 failed, 2 ignored, fmt clean, gate pass.
- The screen offers 17 tools of the original's set (everything except Agent) plus Glob, Grep and
  the memory tools. SendMessage and ReplyToChannel refuse with the original's texts: no second
  agent and no channel exist.
- Seen live on the model with the build of 37d742c: the plan review (feedback gives a revised
  plan, Approve writes the plan file), TaskOutput (`not_ready`, running) and TaskStop, the
  prompt rows (`29 new in 2.3 s`).
- Lane t2 (a new agent) works on saved sessions in its own new file
  `crates/polybius/src/chat_store.rs`; it starts with a design and asks you for call sites through
  `lanes/t2/REQUESTS.md` later. Not your concern in this brief.

## Work, in this order. Stop and report after part 2, and again after part 3.

1. R14 (lanes/t2/REQUESTS.md): completion notices of background commands. Mid-turn: before every
   request after the turn's first, not during a continuation, each pending notice from
   `ExecPorts::take_background_task_notices()` becomes its own reminder message after the tool
   results and before the step's other reminders. Idle: set the wake at session start; on the
   wake and after every turn's end, when no turn runs and
   `take_background_task_notice_batch()` returns a body, start a turn whose last message is that
   body. No row is painted for a notice. Decision taken: a task stopped by Escape or by the
   screen's exit sends no notice (lane t2 built it so). Check what lane t2 asks you to check
   there (synthetic user message against attachment in the reminder history; whether the screen
   has mid-conversation system messages off). Tests on the real turn loop with the scripted
   model: a background command that ends during a turn, one that ends while the screen is idle
   (the idle turn starts by itself), one stopped by TaskStop, and no second delivery.
2. Two things seen live:
   a. After feedback in the plan review, the feedback text stood on two rows of the transcript
      close together. Find out whether one is the tool row and one the user's band, or a true
      duplicate; the user's text is shown once.
   b. A prompt typed and sent with Enter while a turn was running was not sent and stayed in the
      input box without any sign. Find what the original's terminal interface does with input
      during a running turn (queue it, steer the turn, refuse it with a text) by reading and by a
      probe, and make the screen do the same.
3. The Agent tool (subagents): design only. Write into `lanes/t3/STATUS.md` what the original
   starts for a subagent (its own turn loop, tool set, permission mode, model, how approvals of a
   subagent reach the user), how its rows appear in the transcript, how Escape reaches it, what
   SendMessage needs from it, what of this needs the task registry lane t2 has now ported
   (`crates/zc-core/src/runtime_task/registry.rs`), and a staged build plan with the smallest
   faithful first stage. Report it. No Agent code before the coordinator answers.

## Rules that cost your predecessors time

- Your context is finite; three predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece, and report
  at the two stops named above.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- A test never reads real user directories and never names a machine path.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
