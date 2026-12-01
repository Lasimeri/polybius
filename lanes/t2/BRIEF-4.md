# Lane t2, fourth brief (2026-12-01): saved sessions for the chat screen, design first

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/STATUS.md` (top section), `lanes/t3/API.md` (the seams of the screen), then this file.
Bind the lane with `./x claim t2` before the first edit.

## State you start from

- Snapshot commit bed0002 on wave/1, verified: clippy with warnings denied 0 findings, 72 test
  binaries, 3,007 passed, 0 failed, 2 ignored, fmt clean, gate pass. Your lane's earlier work
  (shell parser, read-only policy, background commands, the task registry, TaskOutput, TaskStop,
  completion notices up to the queue) is in it; lane t3 makes the notice calls (R14) now.
- The chat screen saves nothing today: a conversation is gone when the screen exits, todos live
  in memory (`ScreenTodoStore` in lane t3's chat_session.rs), and ReadSessionContext answers
  "Session <id> was not found." for every id because its store (`ToolSessionStore`: read_todos,
  update_todos, get_session, messages) has no session.
- The original's session storage on SQLite is ported and tested in
  `crates/zc-adapters/src/storage/session_store/` (41 modules, the 23 migrations with the
  original's checksums). Nothing calls it from the screen.
- A new file is yours: `crates/polybius/src/chat_store.rs` (one comment line now, declared in
  lib.rs, in the ledger and in `guard-manifest/lanes/t2.files`, 113 lines). It is the contact file
  for this work, as chat_tools_exec.rs is for command execution: lane t3's files call into it,
  you do not edit lane t3's files.

## Work

1. Design, then STOP AND REPORT before building. Write into `lanes/t2/STATUS.md`:
   - what the original stores for a session and when (session row, messages and parts, todos,
     mode, model, working directory, titles), read from the original's runtime and pinned where
     it matters by a probe on a scratch data root;
   - where the original keeps the database (data root, file name) and how it finds it;
   - the smallest faithful first stage for the screen: a store opened at start, the conversation
     written as it happens in the original's row shapes, todos through the real repository,
     ReadSessionContext finding the current and earlier sessions, a way to list and reopen a
     session (the original's command line options and slash commands for that, named exactly);
   - the functions chat_store.rs would offer and the calls lane t3 would have to make (as you did
     for R10 and R14);
   - what stays out of the first stage and why.
   The data root is a decision for the coordinator: name the original's default and what a
   shared database with a real ZCodium installation would mean (concurrent writers, migrations
   run by the older or newer program).
2. Only after the coordinator answers: build the first stage.

## Rules that cost your predecessors time

- No test opens a real user directory or a real data root: scratch directories beside the test
  executable only. No machine path in a test.
- Your context is finite. Read files in parts, never dump a large file or a long build log into
  your context, never print `bash_command_registry.json`, write `lanes/t2/STATUS.md` as you go,
  and stop at the design report.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

The design in plain sentences with exact names (tables, columns, functions, options), what you
ran to pin it, the open decisions, requests.
