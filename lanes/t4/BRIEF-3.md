# Lane t4, third brief (2026-12-01): the screen's loaded configuration

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t4/BRIEF.md` and `lanes/t4/BRIEF-2.md` (their rules and the eight answers bind you),
`lanes/t4/STATUS.md` sections 16 and 17 (what your predecessor built, and its resume plan for
this part), `lanes/t3/API.md`, the entry R-PROF-1 of `lanes/t3/REQUESTS.md`, then this file. Bind
the lane with `./x claim t4` before the first edit; builds use `ZC_LANE=t4`.

## State you start from

- Part 1 of BRIEF-2 is accepted: the adapters in `crates/zc-adapters/src/config/` (commit
  e7fc19b; 136 tests of zc-adapters passed, 175 of 175 probe lines identical).
- The open point of section 17 is decided: polybius now depends on zc-bootstrap (commit
  8b48719, manifest and lock done by the coordinator). Port the legacy import into YOUR
  zc-bootstrap files (`app/legacy_cli_model_config.rs`,
  `app/legacy_cli_personal_provider_config_importer.rs`) and call it from `chat_config.rs`. No
  copy of it in `chat_config.rs`. The import stays in memory (answer 4): it never writes the
  personal provider file.
- The data root marker is still not decided. Never write `.zcodium-root.json`, never move or
  rename a data root, never create `~/.zcodium` from this lane's code at load.
- Lane t3 built custom agent profiles and asks this lane (R-PROF-1) for: (a) a resolver from a
  model selection (`provider/model`, optional reasoning level) to the selection or its issue
  (`provider-not-found`, `model-not-found`, `reasoning-level-missing`, ...) as the original's
  `resolveEffectiveModelSelection` decides; (b) for a resolved selection the endpoint (base URL,
  key, API format) and the request model id; (c) the session's own selection as
  `provider/model`; (d) the resolved `storage.dir`. Build these into the loaded value.

## Work, in this order. Stop and report after part 1, or earlier at a finished piece.

1. Part 2 of BRIEF-2, whole: `crates/polybius/src/chat_config.rs` with the one loaded value
   (layers, `mode_given`, the diagnostics as notice texts, the model side with the personal
   file, the in-memory legacy import, the built-in templates as data, the overrides), the four
   items of R-PROF-1, its tests with scratch homes, then `lanes/t4/REQUESTS.md` (lane t3 and
   lane t2, each request self-contained) and the key table in STATUS.md.
2. Only if part 1 is finished and your context is still small: `crates/zc-core/src/runtime/
   methods/config.rs` (the runtime's configuration methods) to the end, pinned by a probe.

## Rules that cost earlier agents time

- Scratch HOME only, 127.0.0.1 only, no real credential. A probe refuses to run unless HOME is
  under `lanes/t4/scratch` (import `lanes/t4/guard.ts`). The user has a real configuration, a
  real session database and a running screen under the home directory: nothing of yours reads
  or touches them, and no test names a machine path.
- Your context is finite; both of your predecessors stopped for it. Read files in parts, never
  dump a large file, a probe printout or a long build log into your context (count and sample),
  write `lanes/t4/STATUS.md` after every finished piece, stop at a finished piece.
- Run every build through `./x` (never a plain `cargo`).
- Never write an agent id, a session id or a request id into any file of the repository.
- Only your files (`guard-manifest/lanes/t4.files`) and `lanes/t4/`. No commit, no push, no
  rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no manifest change, no change to build settings.

## Report format

What is built and tested with measured test counts, what is not and why, deviations from the
original with their reason, the requests, the key table. Plain sentences, exact numbers.
