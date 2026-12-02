# Lane t3, twenty-second brief (2026-12-02): the configuration on the screen, part 3

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the sections `BRIEF-21` and `BRIEF-20` at the top of `lanes/t3/STATUS.md` (parts 1 and 2 as
built, the step-by-step resume plan for part 3), `lanes/t3/BRIEF-20.md` (its rules and its "rule
above all others" bind you unchanged), the entries R-CFG-12 and R-CFG-13 of
`lanes/t4/REQUESTS.md`, section 19 of `lanes/t4/STATUS.md` (the saves, the resolver), then this
file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Commit 8a8196f is verified (3,320 tests passed, 0 failed, 2 ignored), run on a live model and
  installed: feature switches, the stream idle limit, network settings, theme, `/locale` with its
  save, the original's instruction files. Seen live: both instruction files reached the model;
  `/locale zh-CN` wrote `ui.locale` into the scratch user file with mode 600.
- One thing the live run showed: with both of the original's instruction files loaded, the
  sidebar line `instructions` still read `none` (it names the screen's home file only).
- A lane t4 agent works in `chat_config.rs` at the same time (your requests R-T3-CFG-2 and
  R-T3-CFG-3). Not your file.

## Work, in this order. Stop and report after part 3, or earlier at a finished piece.

0. The sidebar line `instructions` names every instruction file that is sent (the home file and
   the original's files), or their count where the line is too short. Test on the frame.
3. R-CFG-12: profiles and subagents on another provider. A profile's `provider/model` (and its
   `thoughtLevel`) is resolved with `resolve_selection` and `endpoint_for`; the child talks to
   that endpoint with that model's fields; an unknown provider, an unknown model or a missing
   level fails the Agent call with the original's text (pin each with a probe). Without a
   configuration a profile's model id goes to the screen's one endpoint, as today.
   R-CFG-13: `/model` and `/effort` for a configured session, with their saves through
   `save_default_selection` (never a marker file, never a write at start). The sidebar and the
   input box's footer show the active provider/model and level after the command. For the
   screen's own endpoint `/model` stays as it is.

The test `configured_start::without_configuration_the_screen_starts_as_before` stays green and
unchanged.

## Rules

Those of BRIEF-20, unchanged. In particular: scratch HOME only, nothing written at start or on
load, never a data root marker, never the original's identifying headers, no agent id in any
file, no non-ASCII character in a Rust file, only your files, every build through `./x`, no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
