# Lane t2, seventh brief (2026-12-01): the whole database (ordered by the user; comes BEFORE brief 6)

The user's order: the database is to be ported as well, not only the part the first stage of saved
sessions writes. Brief 6 (context compaction, design first) is not started and waits until this
brief is reported.

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/STATUS.md` (the sections on saved sessions: "Brief 4" and what follows it),
`lanes/t2/REQUESTS.md` (R15, R15b, R17, R18), `lanes/t3/API.md`, then this file. Bind the lane
with `./x claim t2` before the first edit.

## State you start from

- Commit c8b9e7e on wave/1 is verified (clippy with warnings denied 0 findings, 3,059 tests
  passed, 0 failed, 2 ignored) and published. The screen saves every turn through your
  `crates/polybius/src/chat_store.rs` into the original's database
  (`~/.zcodium/cli/db/db.sqlite`) and reopens sessions; it ran live on the model.
- The storage layer of the original is ported and tested in
  `crates/zc-adapters/src/storage/session_store/` (41 modules, 23 migrations with the original's
  checksums). The screen uses a part of it.
- What the first stage does NOT write or read, by your own report: the usage tables
  (model_usage, tool_usage, turn_usage), the LLM-generated title, the shell-environment entry,
  the session-input ledger, the input-history table, the notices' `originMeta`, forks, rewind,
  soft delete, goals, workflows, a subagent's child session, the `storage.sessionDbPath` key of
  the config file; tool results are saved without `display`, `serialization` and
  `readFileStateMetadata` (R17), so a reopened session has no diff boxes and no read-file state;
  rows equal the original's in content but not in JSON key order (R18).
- Lane t3 (another agent) builds background subagents at the same time in its own files. You do
  not edit them: what the screen has to call goes into `lanes/t2/REQUESTS.md`.

## Work, in this order. Stop and report after part 2.

1. The inventory, pinned by a probe on the original (scratch HOME, the bootstrap app with a
   scripted model; a real file database in the scratch directory this time, so that every table
   can be dumped): every table of the schema after all migrations, and for each: which code of
   the original's command line program writes it and when, which reads it, and whether the
   screen writes and reads it today. Write it as a table into `lanes/t2/STATUS.md`. Run the
   probe through a session that uses: several turns, tool calls, a todo list, plan mode, a
   subagent, a background command, an Escape, `/new`, a resume, a title, and whatever else the
   original's terminal program can do that touches a table (rewind, fork, delete, goals, the
   input history), so that no table stays unexplained. A table nothing in the command line
   program writes is named as such.
2. Build, in your files, everything of that inventory the screen can write or read without a
   screen feature that does not exist yet, each with rows equal to the probe's:
   - the usage tables, written at the places the original writes them;
   - the input history (the prompts reachable with Up and Down survive a restart, as in the
     original, if that is what its table is for);
   - the shell-environment entry and every other session entry the original writes;
   - the session-input ledger and the notices' `originMeta`;
   - the `storage.sessionDbPath` key of the config file, with the original's precedence against
     the environment variables;
   - a subagent's child session (rows and the link to its parent), as an API the screen's
     subagent port can call;
   - the title: the first-input title exists; pin how and when the original replaces it with a
     generated one and build the store side and the function that needs the model, as a call the
     screen can make;
   - soft delete, rewind and fork: the store functions with the original's row effects, even
     where the screen has no command for them yet (name the original's commands).
   R18: name the exact structs and files whose field order must change for byte-equal rows (they
   are in other lanes' crates); if the list is short and mechanical, write it into
   `lanes/t2/REQUESTS.md` as R18b with the wanted order per struct, and compare rows byte by
   byte in a test that is ignored until the coordinator applies it.
   R17: write what `ToolExecutionResult` must carry (fields, types, which handlers fill them)
   as R17b for lane t3, and build the store side (saving and restoring them) behind it.
   Everything the screen has to call goes into `lanes/t2/REQUESTS.md` as R20, self-contained:
   function, place, arguments, what the screen shows, the expected test.

## Rules that cost your predecessors time

- No test or probe opens the real data directory or the real database: scratch directories only.
  No machine path in a test. The coordinator checks after your tests that the real database was
  not created by them.
- Your context is finite; this brief is large. Read files in parts, never dump a table dump, a
  large file or a long build log into your context (count and sample), never print
  `bash_command_registry.json`, write `lanes/t2/STATUS.md` after every finished piece. If your
  context grows large before part 2 is done, stop at a finished piece and report what is done
  and what is left.
- Never write an agent id, a session id or a request id into any file of the repository (mask
  them in probe output).
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as an escape, never as the literal character.
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

The inventory table, what is built and tested with measured test counts, what is not and why,
deviations from the original with their reason, the requests. Plain sentences, exact numbers.
