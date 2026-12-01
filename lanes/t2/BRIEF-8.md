# Lane t2, eighth brief (2026-12-01): the rest of the database (continues brief 7)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/BRIEF-7.md`, the top section of `lanes/t2/STATUS.md` (brief 7: the inventory table and
"Not built yet"), `lanes/t2/REQUESTS.md` (R20, R18b, R17b), then this file. Bind the lane with
`./x claim t2` before the first edit.

## State you start from

- Commit 23faece on wave/1 is verified (clippy with warnings denied 0 findings, 3,070 tests
  passed, 0 failed, 2 ignored). It holds your predecessor's inventory (probe
  `lanes/t2/db_inventory_probe.ts`, 15 phases, a real file database in scratch) and, in
  `crates/polybius/src/chat_store.rs`: the three usage tables, the input history, the bash shell
  entry, the database path from the config files, soft delete. The screen does not call the new
  functions yet (R20, for lane t3 after its current work).
- The user now has a real session database under the home directory and a running screen.
  Nothing of yours may touch the home directory's `.zcodium`.
- Lane t3 (another agent) builds messages to and from subagents in its own files.

## Decisions on your predecessor's open points

- The per-project mode preference (`local_setting`): build it as the original has it: the mode
  chosen in a project is stored and is the mode the screen starts in for that project; `--mode`,
  `--yolo` and `POLYBIUS_MODE` given at start win over it. Store side and the call for lane t3.
- The "always allow in this project" rule in `local_setting`: build the STORE SIDE ONLY (write,
  read, remove, with the original's row shape for a whole-tool rule) and write the screen's call
  as its own request R21, marked "not to be made before the user decides": today the screen's
  grant lasts for the run of the screen, by the user's earlier order, and making it permanent is
  the user's decision.

## Work, in this order. Stop and report when part 2 is done, or earlier at a finished piece.

1. The pieces your predecessor listed as not built, each with rows equal to the inventory
   probe's (extend the probe where a case is not pinned yet):
   - the session-input ledger for background notices (queued, promoted, discarded on resume) and
     `originMeta` on the notice rows;
   - the generated title: pin the cleanup function case by case, build the store side and the
     function that asks the model as a call the screen can make (which model, which prompt, which
     limit, when, and what happens when it fails);
   - the subagent child session: its rows and the link to the parent, as an API the screen's
     subagent port can call at the child's start, during its turn (the same recorder) and at its
     end; and what a reopened parent session needs to resume an ended child (for SendMessage);
   - rewind and fork: the store functions with the original's row effects (name the original's
     commands and what each lists);
   - `local_setting` as decided above;
   - the store side of R17b: saving and restoring `serialization`, `display`, `read_file_state`
     and `perf` once the tool result carries them, behind optional inputs so that it compiles and
     is tested now with stand-in values.
2. The requests, self-contained (function, place, arguments, what the screen shows, the expected
   test): extend R20 for everything new; R21 as said; for R18b write the byte-order test, ignored,
   with the exact expected key order per row kind, so that the coordinator can apply the field
   order and switch the test on.

## Rules that cost your predecessors time

- No test or probe opens the real data directory or the real database: probes refuse to run
  unless HOME is a scratch directory under `lanes/t2/scratch`; tests use scratch databases beside
  the test executable. No machine path in a test.
- Your context is finite; your predecessor stopped half way through this work because of it.
  Read files in parts, never dump a table, a large file or a long build log into your context
  (count and sample), never print `bash_command_registry.json`, write `lanes/t2/STATUS.md` after
  every finished piece, and stop at a finished piece when your context has grown large.
- Never write an agent id, a session id or a request id into any file of the repository (mask
  them in probe output).
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as an escape, never as the literal character.
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

What is built and tested with measured test counts, what is not and why, deviations from the
original with their reason, the requests. Plain sentences, exact numbers.
