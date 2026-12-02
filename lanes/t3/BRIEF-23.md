# Lane t3, twenty-third brief (2026-12-02): a configured session saved and reopened

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the section `BRIEF-22` at the top of `lanes/t3/STATUS.md` (what was built and what its agent
named as not verified), `lanes/t3/BRIEF-20.md` (its rules and its "rule above all others" bind
you unchanged), then this file. Bind the lane with `./x claim t3` before the first edit.

## State you start from

- Commit 22e5a39 is verified (3,332 tests passed, 0 failed, 2 ignored), run on a live model and
  installed. Seen live on a configured scratch home: the sidebar and the input footer read
  `rack/<model> (xhigh)`, `/model` and `/effort` list and switch, `/effort low` wrote the
  personal provider file with mode 600 and no marker file, the next turn answered.
- Seen in that run's scratch database: the assistant message of a configured session is stored
  with `providerId` `polybius-endpoint`, not the configured provider. Your predecessor named
  `--resume` after a configured `/model` as not verified (`record_model` stores the model id
  only).
- Lane t2 (compaction, store, MCP files) and lane t5 (the runtime object in zc-core) have
  agents writing at the same time. Not your files.

## Work, in this order. Stop and report after part 3, or earlier at a finished piece.

1. What the original stores for a turn of a configured session (message `providerId`,
   `modelId`, the model selection of the user message, the level, the timeline row of a model
   change) and what it does on a resume when the stored selection differs from the configured
   default: pin with a probe. Then make the screen store and restore the same: a session
   reopened with `-c`, `--resume` or `/resume` goes on with its stored provider, model and
   level where the original does. Where the store's functions are lane t2's
   (`chat_store.rs`), write the request and build your side against it.
2. The tests your predecessor named as missing: the screen's dispatch of `/model` and `/effort`
   (not only `configured_model_command`), a background profile on a configured provider, the
   sidebar row of a child whose selection was refused (pin the original's row first).
3. R-T3-CFG-4 is lane t4's (a provider's display name); when `ScreenConfig::provider_label`
   exists, `/model` prints the name as the original does. Until then leave the list as it is.

The test `configured_start::without_configuration_the_screen_starts_as_before` stays green and
unchanged.

## Rules

Those of BRIEF-20, unchanged. In particular: scratch HOME only, probes run with their working
directory under `lanes/t3/scratch`, nothing written at start or on load, never a data root
marker, never the original's identifying headers, no agent id in any file, no non-ASCII
character in a Rust file, only your files (`guard-manifest/lanes/t3.files`; the runtime
skeletons under `crates/zc-core/src/runtime/` belong to lane t5 since today), every build
through `./x`, no commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`,
no Python, no terminal-UI crate, no change to build settings.

## Report format

What is done and tested, what is not, measured test counts per crate, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
