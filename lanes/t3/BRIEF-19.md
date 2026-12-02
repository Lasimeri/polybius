# Lane t3, nineteenth brief (2026-12-01): the child view, built

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the section `BRIEF-18` at the top of `lanes/t3/STATUS.md` (the pinned facts of the child view
and the five-step build plan: lines 1 to about 106), `lanes/t3/API.md` section 6c,
`lanes/t3/BRIEF-17.md` (its rules bind you), then this file. Bind the lane with `./x claim t3`
before the first edit.

## State you start from

- Commit 46e0282 is verified (3,263 tests passed, 0 failed, 3 ignored). Custom agent profiles
  are built, tested (also the background profile and the stripped bypass) and installed.
- The child view is pinned on the original by `lanes/t3/child_view_probe.ts` (frames under
  `lanes/t3/scratch/child-view-probe/frames.txt`) and NOT built. Nothing of the build plan is
  written.
- Lane t4 (another agent) writes `crates/polybius/src/chat_config.rs` and zc-bootstrap files at
  the same time. Not your files.

## The coordinator's answers

1. The build plan of STATUS.md is accepted as written (relay thread, per-child transcripts held
   by the screen, the view's layout and the sidebar rows, keys, the reopened child from the
   saved session, five tests).
2. The reopened child shows its saved answer (accepted deviation: the original shows none under
   a model that does not stream). Name it in the module text and in STATUS.md.
3. The original opens the view by a mouse click only. The screen's mouse handling can be
   switched off (F2), so add ONE keyboard route as a named deviation: a command `/agents` that
   lists the subagents of the session (running, then ended) with numbers, and `/agents N` that
   opens the view of number N. Escape leaves it, as pinned. Put the command into the command
   list and the help the screen already has.
4. The third model request of the probe's parent that your predecessor did not explain: explain
   it by reading the probe's printout before you rely on any frame after it. If it is a
   completion notice turn, say so in STATUS.md; if it is something else, report it.

## Work, in this order. Stop and report when the five tests pass, or earlier at a finished step.

1. Steps 1 and 2 of the plan (the relay, the per-child transcripts), with a test on the real
   turn loop that a gated child's rows arrive on the screen's side while it runs and that the
   relay thread ends.
2. Steps 3 and 4 (the view, the sidebar, the clicks and keys, answer 3's command, the reopened
   child), then step 5's tests: open and leave (click, Escape, the command; typed keys dropped
   and the composer empty afterwards); rows grow while a gated child runs; a finished child (the
   header reads completed, the view stays open); a reopened session; the warning row while a
   child's approval waits and the panel with Deny preselected after Escape.

## Rules that cost your predecessors time

- Your context is finite; many predecessors on this lane ran out of it or came close. Read files
  in parts (the chat*.rs files are large: grep and line ranges), never dump a large file or a
  long build log into your context (`./x mine`, `./x test ... 2>&1 | tail`), write
  `lanes/t3/STATUS.md` after every finished step. A finished step leaves the tree compiling and
  its tests passing: never stop inside one.
- Run every build through `./x` (never a plain `cargo`).
- No test or probe reads a real agent, skill or configuration directory: scratch HOME and
  scratch project only. No machine path in a test. A test that starts threads or processes
  proves their end.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); lanes t2 and t4 own theirs. No commit, no
  push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI
  crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
