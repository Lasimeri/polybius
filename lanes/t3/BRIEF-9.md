# Lane t3, ninth brief (2026-12-01): the Agent tool, stage 3 (messages to and from subagents)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the top section of `lanes/t3/STATUS.md` (stage 2 as built), its section with the Agent design
(facts and the staged plan, stage 3), `lanes/t3/API.md` section 6c, then this file. Bind the lane
with `./x claim t3` before the first edit.

## State you start from

- Commit 327f4f1 on wave/1 is verified (clippy with warnings denied 0 findings, 3,065 tests
  passed, 0 failed, 2 ignored) and ran live on the model: a background Explore subagent was
  launched, the sidebar showed it running, and its result started a turn by itself.
- The screen offers all 17 tools. SendMessage is offered but refuses
  (`Subagent port is not configured for SendMessage`); the handler in
  `crates/zc-core/src/tool/handlers/send_message.rs` is a whole port and only lacks a port on the
  screen. RespondToCoordinator (the child's tool for messages to its parent) is not built.
- Lane t2 (another agent) ports the rest of the session database in its own files
  (`chat_store.rs` and zc-adapters storage); among other things it adds an API to save a
  subagent's child session. Its requests for calls from your files arrive in
  `lanes/t2/REQUESTS.md` as R20 and R17b; they are NOT part of this brief unless stated below.

## Work, in this order. Stop and report after part 2.

1. SendMessage to a subagent, as the original does it (pin with a probe on the original: the
   bootstrap app with a scripted model, scratch HOME, preload `lanes/t3/sea_stub.ts`): a message
   to a RUNNING subagent (foreground cannot receive one from its own parent turn, so: a running
   background subagent) is delivered into its current turn or queued, in the original's form and
   place (`subagent/message_steering.rs`); a message to an ENDED subagent resumes it as a
   background run with its earlier conversation; an unknown id, and the other refusals, with the
   original's texts. On the screen: the subagent port that `chat_subagent.rs` provides to the
   handler; an ended child's conversation kept for the run of the screen so that it can be
   resumed (from the session store later, when lane t2's child-session API is wired).
   Tests on the real turn loop with the scripted model: a message that the running child reads
   in its next request; a resumed ended child whose request carries its earlier conversation and
   the message, and whose result arrives as a notice; the refusals.
2. RespondToCoordinator: the child's tool, its definition equal to the original's, offered only
   to children; what the parent's model reads and where (drained like notices, as the design
   says: pin it); tests on the real loop.

## Rules that cost your predecessors time

- Your context is finite; seven predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- No test opens the real data directory: sessions in tests have saving off or a scratch
  database, and command ports built from test options (`ChatSession::with_exec_options`), so
  that nothing is written under the home directory. A test that starts threads or processes
  proves their end.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
