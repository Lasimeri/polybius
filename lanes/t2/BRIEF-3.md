# Lane t2, third brief (2026-12-01): the task registry, TaskOutput, TaskStop, completion notices

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/STATUS.md` (top section first), `lanes/t2/REQUESTS.md` (sections R9 and R10), then this
file. Bind the lane with `./x claim t2` before the first edit.

## Why you are here

The agent that held this lane had used almost all of its context. You take the lane over with the
same file list, plus three files (R9, granted).

## State you start from

- Snapshot commit d757650 on wave/1 holds everything your predecessor reported: the shell parser,
  the command analysis, the read-only policy, the command registry embedded with a lazy index,
  background commands (`run_in_background`, and the move to the background at the time limit) with
  the bridge in `crates/polybius/src/chat_tools_exec.rs` and `ExecPorts::cancel_background_tasks()`.
- Its suites at report time: zc-libs 150, zc-core 143, zc-adapters 113, polybius 59 unit plus
  integration 4 + 19 + 13 + 3 + 3 + 3, 0 failed. The coordinator's whole-workspace verification of
  d757650 is running; if it finds something in your files you get a message.
- A live run on the model of the published state (one commit earlier) passed: read-only commands
  run without the panel, the rest asks.
- R9 is granted: `crates/zc-core/src/runtime_task/registry.rs`, `notification.rs` and
  `notification_policy.rs` are in `guard-manifest/lanes/t2.files` now (112 lines) and no longer in
  lane t3's list. They are one-line skeletons; port them whole.
- R10 goes to lane t3 from the coordinator (Escape and screen exit call
  `session.exec.cancel_background_tasks()`, exit also closes the execution port).

## Work, in this order. Stop and report after part 2.

1. The runtime task registry (`core/src/runtime-task/registry.ts`, 314 lines), the notification
   text (`notification.ts`, 417 lines) and the notification policy (18 lines). Pin every text and
   every state change with a probe that runs the original.
2. TaskOutput and TaskStop on the screen, registered in the original's order with the golden
   definition test, and the background tracking they read (`background-tasks.ts`,
   `background-task-registry.ts`). TaskStop stops a task through the background control your
   predecessor built. Prove a stop by the process table (process group by `/proc/<pid>/stat`),
   never by a text search over command lines.
3. Completion notices: when a background command ends, the model is told with the original's
   notification text at the place the original puts it. If that place is in lane t3's files
   (`chat_agent.rs`, `chat_parts.rs`), build your side to a function lane t3 can call, write the
   exact call into `lanes/t2/REQUESTS.md`, and say so in the report. Do not edit lane t3's files.

## Rules that cost your predecessors time

- Your context is finite. Read files in parts, never dump a large file or a long build log into
  your context (`./x mine`, `./x test ... 2>&1 | tail`), never print
  `bash_command_registry.json` or the line of the TypeScript file it came from, write
  `lanes/t2/STATUS.md` after every finished piece, and report at the end of part 2.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  change to build settings. Lane t3 writes in the same tree at the same time: if its half-written
  files break the build, wait and retry.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
