# Lane t3, third brief (2026-11-30, evening): finish Skill, then the message tools, then Agent

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t3/STATUS.md` (top section first), `lanes/t3/API.md`, `lanes/t2/REQUESTS.md` (sections R5b
and R8), then this file. Bind the lane with `./x claim t3` before the first edit.

## Why you are here

The agent that held this lane ran out of context in the middle of the Skill tool. Its last line
was "Now the Skill handler and the context port." You take the lane over with the same file list.

## State you start from

- Verified and published: commit 5c2cd75 plus README (wave/1 281f8be, main 3dc92ed). Whole
  workspace: clippy with warnings denied 0 findings; 72 test binaries, 2,964 passed, 0 failed,
  2 ignored; fmt clean; gate pass.
- In that state the screen offers, in this order: AskUserQuestion, Bash, Edit, EnterPlanMode,
  ExitPlanMode, Glob, Grep, Read, TodoRead, TodoWrite, WebFetch, Write, ReadSessionContext, then
  the memory tools.
- NOT committed, half-written by your predecessor (Skill): `crates/zc-adapters/src/skills/index.rs`,
  `roots.rs`, `scan.rs`, `crates/zc-core/src/tool/handlers/skill.rs`,
  `crates/zc-core/src/tool/types.rs`, `crates/polybius/src/chat_tools.rs`, `lanes/t3/skill_probe.ts`,
  `lanes/t3/STATUS.md`. Nobody has checked that this state compiles. First act: `./x mine` and
  `git diff` on these files; decide per file whether to keep, finish or redo, and say which in
  the report. `git diff 281f8be -- <file>` shows exactly what the predecessor left.
- Lane t2 is writing at the same time (background commands, TaskOutput, TaskStop, the command
  registry). Its half-written files can break the build for minutes: wait and retry.

## Work, in this order. Stop and report after each numbered part.

1. Skill: the tool and where the original finds skills on disk. Pin the listing and the load
   with a probe on a scratch directory beside the test executable. A test never reads the user's
   real skill directories and never names a machine path. Register the tool on the screen in
   the original's order, with the golden definition test as for the other tools.
   With this part also:
   - R5b: the doc comments of `SessionGate` and of `chat_tools::bash_runtime_capability` that
     still say read-only Bash commands are not ported are stale; correct them (check first
     whether your predecessor already did).
   - R8: do not hook up the Bash rule policy. "Always allow in this project" grants the whole
     tool; that is the user's order.
   - The mode list under `/mode` prints its rows without a gap between the command and the
     description (`/mode planInspect the code ...`, `/mode buildAsk before ...`,
     `/mode guardedyolo: Full access ...`), seen at 110 columns. Give it the column gap the `/`
     command list has, with a test on the painted row.
2. SendMessage and ReplyToChannel. If either cannot do anything real on the screen yet (no
   channel, no second agent), port definition, schema and the original's refusal or error path
   exactly, say so plainly, and do not build a mock that pretends to deliver.
3. Agent (subagents). Before any code: write the design into `lanes/t3/STATUS.md` (what the
   original starts for a subagent: its own turn loop, tool set, permission mode, model; how its
   rows appear in the transcript; how Escape reaches it) and report it. Build only after the
   coordinator answers.

## Rules that cost your predecessors time

- Your context is finite and your predecessor died of it. Read files in parts, never dump a
  large file or a long build log into your context (`./x mine` and `./x test ... 2>&1 | tail`),
  write `lanes/t3/STATUS.md` after every finished piece, and report at the end of each numbered
  part instead of going on.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`), never
  reasoned by hand.
- Only your files (`guard-manifest/lanes/t3.files`); what you need elsewhere goes into
  `lanes/t3/REQUESTS.md`. No commit (the coordinator commits), no push, no rack, no tunnel, no
  outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build
  settings.

## Report format

What is done and tested, what is not, the measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
