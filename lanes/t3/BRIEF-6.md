# Lane t3, sixth brief (2026-12-01): the Agent tool, stage 1 (foreground subagents)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t3/STATUS.md` (the top section is the Agent design your predecessor wrote: facts, the
screen's shape, the staged plan), `lanes/t3/API.md`, then this file. Bind the lane with
`./x claim t3` before the first edit.

## State you start from

- Snapshot 0f27a5e on wave/1 is verified (clippy with warnings denied 0 findings, 3,014 tests
  passed, 0 failed, 2 ignored) and ran live on the model: completion notices start a turn by
  themselves, the input queue, the Skill tool. Later commits add only notes and two empty files.
- The design of the Agent tool is accepted as written in STATUS.md. The probe that pins it:
  `lanes/t3/agent_probe.ts` (run as STATUS.md says, with the preload `lanes/t3/sea_stub.ts`).
- Your new file exists: `crates/polybius/src/chat_subagent.rs` (two comment lines, declared in
  lib.rs, in the ledger and in your file list, 671 lines).
- Lane t2 builds saved sessions in `crates/polybius/src/chat_store.rs` at the same time; its
  half-written file can break the build for minutes: wait and retry. Its request R15 (calls from
  the screen into the store) is not part of this brief.

## Decisions on the design's open points

- D1: show the origin on the approval panel when a subagent asks (for example
  `Agent general-purpose: <description>`). The original does not; here the user must see whose
  question it is. Recorded deviation.
- D2 (stage 2): a background subagent that asks while no turn runs is denied, as the original.
- D3 (stage 2): Escape and screen exit stop background subagents, as they stop background
  commands. Recorded deviation.
- D4: the built-in memory is off for subagents: no recall for a child's prompt, no record of a
  child's turns, no memory tools in the child's tool set.
- D5: the unread `maxTurns` is not ported.

## Work: stage 1 of the plan in STATUS.md, in this order. Stop and report after part 2.

1. zc-core: `tool/handlers/agent.rs` whole (definition equal to the golden request), the two
   built-in profiles (general-purpose, Explore), `normalizeAgentProfiles`, the agent listing and
   its delta reminder (equal to the golden first request), the child's system prompt and context
   (pinned by a probe of the child's full request), the child tool filter, the interaction
   origin. Tests pinned by the probe.
2. polybius: Agent registered first in the offer order; `ChatSession::child`; the child's turn run
   inside the existing turn loop with its own process state (a child's background-command
   notices go to the child, never to the parent); `chat_subagent.rs` as the screen's subagent
   port (launch, run, the `local_agent` task in lane t2's registry, the result text); the origin
   row on the approval panel; the sidebar section `Subagents (n)`; Escape during a child (the
   child's model request is aborted, the parent turn ends with the original's text, no further
   parent request). Tests on the real turn loop with the scripted model: a child that reads a
   file and answers; a child whose Bash call asks, with the origin on the painted panel; Escape
   mid-child; the child's tool set (no Agent, SendMessage, EnterPlanMode, ExitPlanMode); the
   registry task's states; `run_in_background: true` answered as the original answers when it
   cannot run in the background yet, or refused with a plain text that says it is not built
   (say which and why).
   With this part also, one text: the Queue panel's hint says "Submitted after the next tool
   call." but this screen submits the oldest queued input when the turn ends; make the hint say
   what happens.

## Rules that cost your predecessors time

- Your context is finite; four predecessors on this lane ran out of it or came close. Read files
  in parts, never dump a large file or a long build log into your context (`./x mine`,
  `./x test ... 2>&1 | tail`), write `lanes/t3/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at the end of part 1 and report.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- A test never reads real user directories and never names a machine path.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape (`\u{2014}`), never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit, no push, no rack, no tunnel, no outside network, no `/tmp`,
  no `rm`, no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
