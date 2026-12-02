# Lane t4, fourth brief (2026-12-01): the answers to R-CFG-1 to R-CFG-4, the runtime's methods

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t4/BRIEF.md`, `lanes/t4/BRIEF-2.md` (the eight answers), `lanes/t4/STATUS.md` section 18
(what your predecessor built: `ScreenConfig`), `lanes/t4/REQUESTS.md`, then this file. Bind the
lane with `./x claim t4` before the first edit; builds use `ZC_LANE=t4`.

## State you start from

- Commit f2bea97 is verified (3,278 tests passed, 0 failed, 3 ignored): `chat_config.rs` with
  `ScreenConfig`, the legacy import in zc-bootstrap, the selection resolver. Nothing on the
  screen uses it yet; lane t3 wires it after its present work.
- Commit defd68d (coordinator): `crates/polybius/src/zcode_builtin.json` is the original's
  built-in release, byte for byte (177,930 bytes), and is your file now; polybius depends on
  zc-option-map.

## The coordinator's answers

- R-CFG-1: done as asked. Add the constant, pass it as the release wherever no input and no
  variable names another, and make every chat_config test pass WITHOUT the reference tree
  (keep one test that compares the bundled file with the reference file byte for byte when the
  reference tree is there). The templates stay data: no provider is contacted unless the user
  stored a key for it and selected one of its models.
- R-CFG-2: done as asked. Build `ScreenEndpoint::option_fields` with the four pinned bodies.
- R-CFG-3: until the user decides the marker: the save goes on WITHOUT writing a marker
  (option c), exactly as the session store already creates `~/.zcodium/cli/db` today. Never
  write `.zcodium-root.json`, never move or rename a data root. State it in the module text.
- R-CFG-4: accepted. The first `/model` or `/effort` save on a home without the personal file
  writes the whole in-memory layer (the legacy import plus the new choice). Build the save
  function in `chat_config.rs` (temp file, rename, mode 0600, as the original writes that file;
  pin the bytes with a probe on a scratch home) so that lane t3 only calls it. Same for the
  `/locale` save through the adapter you already have.
- `features.memory` and `memory.use`: report the original's defaults for both. The screen's
  built-in memory is turned off by them only when a FILE names the value false explicitly;
  a default never turns it off. Give lane t3 an accessor that says "explicitly off" or not, and
  the notice text.
- A rule your predecessor broke: three lines of Rust source hold non-ASCII characters (the
  original's Chinese texts in `legacy_cli_personal_provider_config_importer.rs` lines 82 and
  718, a comment in `chat_config.rs` line 1315). Rewrite them with Rust escapes (`\u{...}`);
  comments in ASCII. No touched file holds a non-ASCII character afterwards.
- Update `lanes/t4/REQUESTS.md` where it still says R-CFG-1 or R-CFG-2 are open, so that lane t3
  reads the final call shapes.

## Work, in this order. Stop and report after part 2, or earlier at a finished piece.

1. Everything of the answers above, with its tests.
2. `crates/zc-core/src/runtime/methods/config.rs` (the runtime's configuration methods) to the
   end, pinned by a probe.

## Rules that cost earlier agents time

- Scratch HOME only, 127.0.0.1 only, no real credential. A probe refuses to run unless HOME is
  under `lanes/t4/scratch` (import `lanes/t4/guard.ts`). The user has a real configuration, a
  real session database and a running screen under the home directory: nothing of yours reads
  or touches them, and no test names a machine path.
- Your context is finite; all three of your predecessors stopped for it. Read files in parts,
  never dump a large file (the built-in release is 177,930 bytes: never print it), a probe
  printout or a long build log into your context (count and sample), write
  `lanes/t4/STATUS.md` after every finished piece, stop at a finished piece.
- Run every build through `./x` (never a plain `cargo`).
- Never write an agent id, a session id or a request id into any file of the repository.
- Only your files (`guard-manifest/lanes/t4.files`) and `lanes/t4/`. Lane t3 has an agent
  writing `chat.rs`, `chat_state.rs`, `chat_subagent.rs`, `chat_view.rs` and its tests now. No
  commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
  terminal-UI crate, no new dependency, no manifest change, no change to build settings.

## Report format

What is built and tested with measured test counts, what is not and why, deviations from the
original with their reason, requests. Plain sentences, exact numbers.
