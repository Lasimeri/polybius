# Lane t4, fifth brief (2026-12-02): what the other lanes asked of the loaded configuration

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t4/BRIEF.md`, `lanes/t4/BRIEF-2.md` (the eight answers), sections 18 to 20 of
`lanes/t4/STATUS.md`, the entries R-T3-CFG-2 and R-T3-CFG-3 of `lanes/t3/REQUESTS.md`, the
entries R-T2-CFG-1 and R-T2-HOME-2 of `lanes/t2/REQUESTS.md`, then this file. Bind the lane with
`./x claim t4` before the first edit; builds use `ZC_LANE=t4`.

## State you start from

- Commit 8a8196f is verified (3,320 tests passed, 0 failed, 2 ignored) and installed. The screen
  starts from `ScreenConfig`; lanes t2 and t3 call it. A lane t3 agent writes `chat.rs`,
  `chat_agent.rs`, `chat_session.rs`, `chat_view.rs` and the polybius tests at the same time.

## Work, in this order. Stop and report after part 5, or earlier at a finished piece.

1. R-T3-CFG-2: an accessor that says whether a FILE or a variable set
   `modelStream.idleTimeoutMs` (today lane t3 cannot tell a stated 600000 from the default).
   General form preferred: for any key path, the source that set it (default, user file, which
   project file, environment, command line), as the original's sources report it.
2. R-T3-CFG-3: `save_locale` writes where the original's `/locale` writes when a project file
   declares `ui.locale`. Pin with a probe first; follow the original.
3. R-T2-CFG-1: expose the project file whose `mcp` object supplies each project server, so that
   lane t2's second loader pass can go.
4. R-T2-HOME-2: a way to load `ScreenConfig` with no home directory at all (no user file read,
   no path under `/` built), with the original's behaviour for that case pinned by a probe.
5. R-CFG-16, if `crates/zc-provider-node` files are given to you by then (ask in your report;
   until then leave the conversion in your save as it is).

Every public function you change keeps its present callers compiling (they are in other lanes'
files): add, do not rename.

## Rules

Those of BRIEF-4, unchanged: scratch HOME only (probes import `lanes/t4/guard.ts`), no machine
path in a test, never a data root marker, never print the built-in release into your context,
no agent id in any file, no non-ASCII character in a Rust file, only your files, every build
through `./x`, no commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`,
no Python, no terminal-UI crate, no new dependency, no manifest change, no change to build
settings. Keep your context small; write `lanes/t4/STATUS.md` after every finished piece.

## Report format

What is built and tested with measured test counts, what is not and why, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
