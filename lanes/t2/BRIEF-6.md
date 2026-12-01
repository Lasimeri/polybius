# Lane t2, sixth brief (2026-12-01): context compaction for the chat screen, design first

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/STATUS.md` (top section), `lanes/t3/API.md` (the seams of the screen), then this file.
Bind the lane with `./x claim t2` before the first edit.

## State you start from

- Commit c8b9e7e on wave/1 is verified (clippy with warnings denied 0 findings, 3,059 tests
  passed, 0 failed, 2 ignored) and published. The screen offers all 17 tools of the original,
  runs foreground subagents, saves and reopens sessions through your `chat_store.rs`.
- The screen has NO context compaction. A conversation only grows: with saved sessions and
  reopening, a long one reaches the model's context window (204,800 tokens on the user's server)
  and then fails. The original compacts: `core/src/compact/microcompact.ts`,
  `core/src/agent/compact-session.ts`, `core/src/runtime/helpers/compact*.ts`,
  `core/src/runtime/methods/compact*.ts`, `microcompact.ts`, `context-usage-log-compact.ts`
  (about 3,700 lines without tests).
- Their 15 Rust files under `crates/zc-core/src/` are one-line skeletons and are yours now (moved
  from the lists of lanes t1 and t3 into `guard-manifest/lanes/t2.files`, 129 lines), with a new
  contact file `crates/polybius/src/chat_compact.rs` (two comment lines, declared in lib.rs, in
  the ledger and in your list).
- Lane t3 (another agent) builds background subagents at the same time in its own files
  (chat_agent.rs, chat_subagent.rs, chat_session.rs and others). You do not edit them: what the
  screen has to call goes into `lanes/t2/REQUESTS.md`, as for R10, R14, R15 and R19.

## Work

1. Design, then STOP AND REPORT before building. Write into `lanes/t2/STATUS.md`, with every
   deciding fact pinned by a probe that runs the original on a scratch HOME (the bootstrap app
   with a scripted model, as `lanes/t3/agent_probe.ts` and your own probes do; preload
   `lanes/t3/sea_stub.ts`):
   - the two mechanisms and their difference: microcompaction (what it removes or shortens, when,
     which tool results, what the model reads in their place) and full compaction (the summary);
   - the triggers: the automatic one (which measure of context use, which threshold, where the
     window size and the reserve come from for a model the catalogue does not know, as with a
     local OpenAI-compatible endpoint), the manual one (the `/compact` command and its arguments
     and answers), and what happens on a context-overflow error of the endpoint;
   - the summary request: the prompt, which messages are selected and which are preserved, the
     model used, tools on or off, the output limit, what the turn does while it runs, Escape
     during it, a failure of it;
   - what the conversation is after it: the messages the model sees, the reminders added after a
     compaction, what happens to todos, plan mode, the agent listing, read-file state, media;
   - what is written to the session store (rows, entries, the compaction boundary) and what a
     reopened compacted session sends;
   - what the terminal interface shows (rows, status text, the context meter);
   - the smallest faithful first stage for the screen, the functions `chat_compact.rs` would
     offer, the calls lane t3 would have to make, and what stays out and why.
   Name the decisions that are the coordinator's.
2. Only after the coordinator answers: build the first stage.

## Rules that cost your predecessors time

- No test or probe opens a real user directory or the real session database: scratch directories
  only. No machine path in a test.
- Your context is finite. Read files in parts, never dump a large file or a long build log into
  your context, never print `bash_command_registry.json`, write `lanes/t2/STATUS.md` as you go,
  and stop at the design report. This is a design task: the only code you write now is probes
  under `lanes/t2/`.
- Never write an agent id, a session id or a request id into any file of the repository.
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as an escape, never as the literal character.
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

The design in plain sentences with exact names and numbers (thresholds, texts, functions), what
you ran to pin it, the open decisions, requests.

## Update of 2026-12-01 09:32 (read this after the brief; it replaces "State you start from" where they differ)

- The newest verified commit is 48338f3 on wave/1 (clippy with warnings denied 0 findings, 3,109
  tests passed, 0 failed, 2 ignored). Since this brief was written, lane t2 built the rest of the
  session database in `crates/polybius/src/chat_store.rs` (usage tables, input history, notice
  ledger, generated titles, subagent child sessions, project settings, result fields, queued
  prompts, workspace checkpoints with rewind and fork) and the screen runs subagents of all
  kinds. Your file list has 138 lines now.
- So the design must also say: what a compaction writes to the session store and how a reopened
  compacted session is rebuilt (your `load` and `TurnRecorder` are the place); what it does to a
  subagent's child conversation (does a child compact, with which window); how it meets the
  workspace checkpoints (the store notes that the checkpoint strategy is always `active_chain`
  because the screen has no compaction) and fork.
- The user has a real session database under the home directory and a running screen. Probes use
  a scratch HOME under `lanes/t2/scratch` only.
- Lane t3 (another agent) wires the store's remaining calls into the screen at the same time.
