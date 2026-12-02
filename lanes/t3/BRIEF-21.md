# Lane t3, twenty-first brief (2026-12-02): the configuration on the screen, parts 2 and 3

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the section `BRIEF-20` at the top of `lanes/t3/STATUS.md` (part 1 as built and the resume plan
for part 2), `lanes/t3/BRIEF-20.md` (its rules, its "rule above all others" and its part list
bind you unchanged), the entries R-CFG-8 to R-CFG-13 of `lanes/t4/REQUESTS.md`, sections 18 and
19 of `lanes/t4/STATUS.md`, then this file. Bind the lane with `./x claim t3` before the first
edit.

## State you start from

- Commit c6859ac is verified (3,310 tests passed, 0 failed, 2 ignored), run on a live model and
  installed: the screen starts from `ScreenConfig` (endpoint, model, window, limit, headers,
  notices, permission defaults, the memory switch). Live facts: an empty scratch home behaves as
  before; a scratch home whose `cli/config.json` declares a provider on 127.0.0.1 starts on it
  (window from the declaration, no model-list request, the request carries
  `max_completion_tokens` and `reasoning_effort` from the option maps, no identifying header).
- Parts 2 and 3 of BRIEF-20 are not started.
- A lane t2 agent works in `chat_compact.rs`, `chat_mcp.rs`, `chat_store.rs` at the same time.

## Work, in this order. One part at a time; stop and report after part 3, or earlier at a
## finished part when your context has grown large. A finished part compiles and its tests pass.

2. R-CFG-8 (feature switches), R-CFG-9 (stream timeout, network, tool concurrency), R-CFG-10
   (theme, locale, `/locale` with its save), R-CFG-11 (the instruction files of answer 7, after
   the screen's home file).
3. R-CFG-12 (profiles and subagents: a child on another provider through `resolve_selection`
   and `endpoint_for`, the failure texts of an unknown provider or model as the original gives
   them), R-CFG-13 (`/model` and `/effort` with their saves through
   `save_default_selection`; a sidebar line or notice that says which model and level are
   active after the command).

The test `configured_start::without_configuration_the_screen_starts_as_before` stays green and
unchanged through every part.

## Rules

Those of BRIEF-20, unchanged. In particular: scratch HOME only, nothing written at start or on
load, never a data root marker, never the original's identifying headers, no agent id in any
file, no non-ASCII character in a Rust file, only your files, every build through `./x`, no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
