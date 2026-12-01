# Lane t2, fifth brief (2026-12-01): the hooks for background subagents, in your files

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/STATUS.md` (top section), `lanes/t3/STATUS.md` (the two top sections: stage 1 of the
Agent tool as built, and the Agent design with its staged plan), `lanes/t3/API.md` section 6c,
then this file. Bind the lane with `./x claim t2` before the first edit.

## State you start from

- Snapshot a00092e on wave/1 is verified (clippy with warnings denied 0 findings, 3,046 tests
  passed, 0 failed, 2 ignored) and ran live on the model. The screen offers all 17 tools of the
  original. Agent runs foreground subagents only (lane t3's `crates/polybius/src/chat_subagent.rs`);
  `run_in_background` on Agent is refused with a plain text until stage 2.
- Your lane owns the runtime task registry, the background tracker, the notice queue of
  `ExecPorts` (`crates/polybius/src/chat_tools_exec.rs`), TaskOutput and TaskStop. Today they
  know only `local_bash` tasks.
- Lane t3 (a new agent) wires saved sessions into the screen at the same time, in its own files
  and through your `chat_store.rs` API. If it needs something from the store it writes into
  `lanes/t3/REQUESTS.md`; read that file before you report and answer what is small.

## Work. Stop and report when part 2 is done.

1. Pin on the original (a probe under lanes/t2/, run with the preload `lanes/t3/sea_stub.ts` as
   lane t3's `agent_probe.ts` does, scratch HOME only): for a subagent started with
   `run_in_background: true`: the registry entry of the `local_agent` task through its life, the
   completion notice text (with its `<result>` and `<usage>` lines) for a completed, a failed and
   a stopped agent, what TaskOutput answers for an agent task while it runs and after it ended
   (block true and false), what TaskStop answers and does for an agent task, and whether a notice
   follows a TaskOutput read of a finished agent task.
2. Build your side so that lane t3 can make stage 2 with calls only:
   - the notice queue accepts a notice for a task that is not a Bash command (formatted by
     `format_task_notification` for `local_agent`), handed out once like the others;
   - a child session's own notices are sealed when the child ends, as the design says (name
     exactly what "sealed" does in the original and do that);
   - TaskOutput reads an agent task (status, result text) through the registry;
   - TaskStop routes a `local_agent` task to a stop function the screen's subagent port will
     provide (a trait or a callback registered on `ExecPorts`; define it, with a test double);
   - `cancel_background_tasks()` (Escape, exit) also stops registered background subagents
     through the same function, and claims their notices first, as it does for commands.
   Tests at the port level with a stand-in subagent: every text equal to the probe's.
   Write the calls lane t3 has to make into `lanes/t2/REQUESTS.md` as R19 (function, place,
   arguments, what the screen shows, the expected test).

## Rules that cost your predecessors time

- No test or probe opens a real user directory: scratch directories only. No machine path in a
  test. A test that starts processes proves their end by the process table.
- Your context is finite. Read files in parts, never dump a large file or a long build log into
  your context, never print `bash_command_registry.json`, write `lanes/t2/STATUS.md` as you go.
- Never write an agent id, a session id or a request id into any file of the repository.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as a Rust escape, never as the literal character.
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
