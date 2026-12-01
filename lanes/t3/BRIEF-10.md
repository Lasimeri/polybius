# Lane t3, tenth brief (2026-12-01): RespondToCoordinator, then the database calls of the screen

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the top section of `lanes/t3/STATUS.md` (stage 3 part 1 as built, and the pinned facts and build
plan for RespondToCoordinator), `lanes/t3/API.md` section 6c, `lanes/t2/REQUESTS.md` section R20,
then this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Commit 3fea7ac on wave/1 is verified (clippy with warnings denied 0 findings, 3,080 tests
  passed, 0 failed, 2 ignored) and ran live on the model: a message sent with SendMessage to an
  ended Explore subagent resumed it in the background, and its answer started a turn by itself.
- RespondToCoordinator (the child's tool for messages to its parent) is pinned on the original by
  `lanes/t3/respond_probe.ts` and not built.
- Lane t2 built, in `crates/polybius/src/chat_store.rs` (verified in commit 23faece): the three
  usage tables, the input history, the bash shell entry, soft delete. The screen calls none of
  them; R20 lists the calls. Another lane t2 agent is extending the store right now (input
  ledger, titles, child sessions, rewind, fork, project settings) and will extend R20 later:
  make only the calls whose functions exist in the committed state (`git show 23faece --stat`
  and the current file tell you), and leave the rest.
- The user has a real session database under the home directory and a running screen. Nothing of
  yours may touch the home directory's `.zcodium`.

## Work, in this order. Stop and report after part 2.

1. RespondToCoordinator as pinned: its definition equal to the original's, offered only to
   children, at its place in the child's tool list; the child's result text; what the parent's
   model reads while a parent turn runs (a system reminder after the tool result) and while idle
   (a plain user message that starts a turn by itself). Tests on the real turn loop with the
   scripted model, each proving the child's thread ended; no second delivery.
2. R20, the part that exists: usage rows written at the places R20 names (model step, tool call
   with its permission steps, turn end), the input history recorded for prompts and slash
   commands and recalled with Up and Down across a restart (per project, newest first, as the
   original), and nothing for delete (the terminal interface of the original has no delete
   command; say so). Tests with a scratch database: the usage rows of a turn equal lane t2's
   pinned rows; a second session object on the same database recalls the first one's prompts.

## Rules that cost your predecessors time

- Your context is finite; eight predecessors on this lane ran out of it or came close. Read files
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
