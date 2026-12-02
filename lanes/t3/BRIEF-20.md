# Lane t3, twentieth brief (2026-12-01): the screen starts from the loaded configuration

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t4/REQUESTS.md` (the entries R-CFG-5 to R-CFG-13 are addressed to you and name the final
call shapes), sections 18 and 19 of `lanes/t4/STATUS.md` (the loaded value `ScreenConfig` of
`crates/polybius/src/chat_config.rs`: read its public functions, not the whole file),
`lanes/t4/BRIEF-2.md` (the eight answers of the coordinator: they bind you), `lanes/t3/API.md`,
then this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Commit 22e6f8d is verified (3,298 tests passed, 0 failed, 3 ignored). The child view is built,
  run on a live model and installed.
- Lane t4 built `ScreenConfig`: ONE loaded configuration value (the original's files, the
  variables, the screen's options, the model side with the bundled provider release, the saves
  for `/model`, `/effort`, `/locale`, the selection resolver the agent profiles asked for in
  R-PROF-1). Nothing on the screen uses it yet. That is this brief.
- A lane t2 agent is moving `chat_mcp.rs` and `chat_store.rs` onto the same value at the same
  time (its present entry points keep working as wrappers); what you call afterwards will stand
  in `lanes/t2/REQUESTS.md`. Not your files.

## The rule above all others

A machine WITHOUT any of the original's configuration files, started as today (`polybius chat`,
or with `--base-url` / `--model`), behaves exactly as today: same endpoint, same model, same
window, same request body, same first screen. Prove it with a test that compares the request
body and the first frame before and after your change on an empty scratch home. The user runs
this program daily against a server reached through the build's default URL.

## Work, in this order. One part at a time; stop and report after part 2, or earlier at a
## finished part when your context has grown large. A finished part compiles and its tests pass.

1. R-CFG-5 (the screen starts from the loaded value: endpoint, model, window, limit, headers
   never identifying, an unusable model refused with the original's text, an API type the screen
   does not speak refused with a notice), R-CFG-6 (every notice as a dim row at start), R-CFG-7
   (the permission defaults; `--mode` and the stored project mode keep their order). Also the
   memory switch: when `memory_explicitly_off()` says so, the built-in memory is off for the run
   and `memory_off_notice()` is shown; a default never turns it off.
2. R-CFG-8 (feature switches), R-CFG-9 (stream timeout, network, tool concurrency), R-CFG-10
   (theme, locale, `/locale` with its save), R-CFG-11 (the instruction files of answer 7, after
   the screen's home file).
3. R-CFG-12 (profiles and subagents: a child on another provider through `resolve_selection`
   and `endpoint_for`, the failure texts of an unknown provider or model as the original gives
   them), R-CFG-13 (`/model` and `/effort` with their saves through
   `save_default_selection`).

For every request: the test the request names, on the real turn loop with the scripted model
and scratch homes. Where a request and the original disagree, pin the original with a probe and
follow the original; write the case into STATUS.md.

## Rules that cost your predecessors time

- Your context is finite; many predecessors on this lane ran out of it or came close. Read files
  in parts (the chat*.rs files are large: grep and line ranges), never dump a large file or a
  long build log into your context (`./x mine`, `./x test ... 2>&1 | tail`), write
  `lanes/t3/STATUS.md` after every finished part.
- Run every build through `./x` (never a plain `cargo`).
- No test or probe reads a real configuration, agent or skill directory, the real session
  database or a real credential: scratch HOME and scratch project only (the loaded value takes
  its home directory and environment as inputs: tests pass scratch ones). No machine path in a
  test. A test that starts threads or processes proves their end.
- Nothing is written at start or on load. A configuration file is written only by `/model`,
  `/effort`, `/locale`, through lane t4's save functions. Never a data root marker.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`).
- Where the original's text holds a non-ASCII character that must be reproduced, write it as a
  Rust escape, never as the literal character.
- Only your files (`guard-manifest/lanes/t3.files`); lanes t2 and t4 own theirs
  (`chat_config.rs` is lane t4's: a request in `lanes/t3/REQUESTS.md` if you need a change). No
  commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
  terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
