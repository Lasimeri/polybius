# Lane t3, eighth brief (2026-12-01): the Agent tool, stage 2 (background subagents)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/REQUESTS.md` section R19 (the calls of stage 2, written to be worked from alone), the
top two sections of `lanes/t3/STATUS.md` and the section "BRIEF-6" there (stage 1 as built) with
the Agent design's staged plan, `lanes/t3/API.md` section 6c, then this file. Bind the lane with
`./x claim t3` before the first edit.

## State you start from

- Commit d79ef45 on wave/1 is verified (clippy with warnings denied 0 findings, 3,057 tests
  passed, 0 failed, 2 ignored) and ran live on the model: saved sessions (save per turn, reopen
  with `-c`, `/resume`, `/new`), foreground subagents of both built-in types.
- Lane t2 built the task side of background subagents in `crates/polybius/src/chat_tools_exec.rs`
  (verified in commit 23607f7): the notice queue takes agent notices, `complete_background_agent`,
  `fail_background_agent`, `stop_background_agent`, `seal_background_task_notifications`, the
  trait `SubagentTaskStop` with `set_subagent_task_stop`, TaskOutput and TaskStop on agent tasks,
  `cancel_background_tasks()` stopping background agents on Escape and exit. Pinned on the
  original by `lanes/t2/agent_task_probe.ts`.
- Lane t2's agent is finishing a store addition for the agent listing; when it reports, a section
  R15b appears in `lanes/t2/REQUESTS.md`.

## Decisions that bind this work

- A background subagent that asks for approval while no turn of the parent runs is denied, as
  the original does.
- Escape and screen exit stop background subagents, as they stop background commands (recorded
  deviation; the original leaves them running).
- The built-in memory stays off for subagents. A subagent's child session is not saved.

## Work, in this order. Stop and report after part 2.

1. R19: `run_in_background` on Agent. The child runs on its own thread after the Agent call
   answers with the original's background launch text; its end calls complete or fail on the
   parent's ports (the notice then reaches the model through the path that exists); TaskStop and
   Escape/exit stop it through `SubagentTaskStop`; every child's ports are sealed at its end
   (foreground children too, as the original does); the refusal text of stage 1 goes away. The
   sidebar shows a background subagent as running until it ends. Tests on the real turn loop with
   the scripted model: a background agent whose completion notice starts an idle turn; one read
   with TaskOutput while running and after the end; one stopped by TaskStop (the child's model
   request is aborted; one "stopped" notice); Escape with a background agent running (stopped, no
   notice, no turn woken); a background child's approval request with no parent turn running is
   denied with the original's text; a sealed child is not woken by its own background command.
2. Three small items:
   a. R15b from lane t2 if it is present in `lanes/t2/REQUESTS.md` when you reach this point
      (the agent listing saved and restored through the store, so that a reopened session does
      not rebuild it); if it is not there yet, say so and skip it.
   b. Seen live after reopening a session: the status line read `prompt ~5650.6 tok/s`. A rate
      over a prompt that the server answered from its cache means nothing; when the server
      reports that only few tokens were processed, or when the screen has only its own estimate
      and no server timing, apply the same rule as for small prompts (count and time, no rate).
      Find the exact condition from the numbers the screen holds and test it on painted rows.
   c. Seen live: the `/resume` list printed the time of a session as 11:34 when the local time
      was 05:34. Pin what the original's list prints (its format and whether it is local time)
      and do the same.

## Rules that cost your predecessors time

- Your context is finite; six predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- No test opens the real data directory: sessions in tests have saving off or a scratch database
  beside the test executable. A test that starts processes or threads proves their end.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`) or taken
  from lane t2's pinned texts.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
