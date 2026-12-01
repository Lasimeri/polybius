# Lane t4, first brief (2026-12-01): the configuration, all of it (ordered by the user)

The user's order: all configuration gets a lane of its own, so that everything is ported. This
lane owns how the program is configured: every file, variable, option and stored setting the
original reads, their shapes, their precedence, and how each one reaches the chat screen.

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md` (the rules of lanes t2 and t3 are yours
too), `lanes/RESUME-2026-11-30.md`, `lanes/t3/API.md` (the seams of the screen), then this file.
Bind the lane with `./x claim t4` before the first edit; your builds use `ZC_LANE=t4` (the first
build of a new lane compiles everything once and takes several minutes).

## State you start from

- Commit a84ae1c on wave/1 is verified (clippy with warnings denied 0 findings, 3,233 tests
  passed, 0 failed, 3 ignored) and published. `polybius chat` has every tool of the original,
  subagents, saved sessions, checkpoints, context compaction and MCP servers over stdio.
- What it does NOT have is the original's configuration as a whole. The screen takes its endpoint
  from `--base-url`, its model from `--model`, its settings from a handful of options and
  `POLYBIUS_*` variables. Pieces of the original's configuration are read in three unrelated
  places, each by its own partial reader: `crates/polybius/src/chat_mcp.rs` (lane t2: only
  `features.mcp` and `mcp.servers` of the user and project files), `chat_store.rs` (lane t2:
  only `storage.sessionDbPath` and two variables), and the options parser in `chat.rs` (lane t3).
- Yours (in `guard-manifest/lanes/t4.files`, 15 files): the seven skeleton files of
  `crates/zc-adapters/src/config/` (the original: `packages/adapters/src/config`, 7 files, 2,623
  lines), `crates/zc-core/src/runtime/methods/config.rs`, the six configuration skeletons of
  `crates/zc-bootstrap/src/` (`model_config.rs`, `mcp_config.rs`, `app/runtime_config.rs`,
  `app/app_config_options.rs`, `app/legacy_cli_model_config.rs`,
  `app/legacy_cli_personal_provider_config_importer.rs`), and a new contact file
  `crates/polybius/src/chat_config.rs` (two comment lines, declared in lib.rs, in the ledger).
- Already ported by earlier lanes, to be used, not redone: `crates/zc-contracts/src/config/`
  (the contract, 410 lines of the original), `crates/zc-provider/src/config/` (provider
  configuration and registry, about 4,200 lines) and `crates/zc-provider-node/` (the file
  repositories for the model selection and the personal provider configuration), `zc-shared`
  (settings types). The binary now depends on `zc-provider` and `zc-provider-node` (added by the
  coordinator for this lane); it does not depend on `zc-bootstrap`: what the screen needs from
  the bootstrap files is ported into your zc-bootstrap files as their home and called from, or
  mirrored with its origin named in, `chat_config.rs`. No manifest edits by you: ask.
- Lanes t2 and t3 have agents at work or idle in their own files. You do not edit their files:
  what they have to call or change goes into `lanes/t4/REQUESTS.md`, self-contained (function,
  place, arguments, what the screen shows, the expected test), as lanes t2 and t3 do it.

## Rules that bind this lane beyond the common ones

- The user has real configuration, a real session database, real provider settings and a running
  screen under the home directory. No probe, test or command of yours may read, write or open
  anything there: scratch HOME under `lanes/t4/scratch`, scratch files, and a probe refuses to
  run when HOME is anything else. No machine path in a test.
- No connection to any model provider, built-in or declared, by a probe or a test: the network
  is 127.0.0.1 only. The original carries built-in provider definitions for remote services,
  several of them Chinese; the user has ordered that this port makes no live connection to
  Chinese services. Porting their DEFINITIONS as data is part of "everything"; nothing in this
  port may ever contact one unless the user has declared and selected it. Name in your
  inventory every place where the original would contact a service by default (model lists,
  balance, update checks, telemetry, title generation with a default model) and port none of
  those as a default action: each becomes a decision for the coordinator.
- Credentials: the original stores keys and tokens. Pin WHERE and in which form, never print a
  value, never copy a real one, and use made-up placeholders that are obviously not keys.
- The screen's own settings stay as they are until you propose their place in the whole: the
  `POLYBIUS_*` variables and options, the per-project rows in the session store (mode, grants,
  auto-compact, trusted MCP servers; keyed by the exact directory, a decided deviation), the
  built-in memory.

## Work, in this order. Stop and report after part 1. Part 2 only after the coordinator answers.

1. THE INVENTORY, pinned by probes on the original (the bootstrap app with a scripted model,
   scratch HOME, preload `lanes/t3/sea_stub.ts`, as the other lanes' probes do), written into
   `lanes/t4/STATUS.md` as tables. Completeness is the point: nothing the original's command line
   program can be configured with may be missing.
   - Every SOURCE: each file (path, how it is found, format, who writes it: the user, the
     program, an importer), each environment variable, each command line option and subcommand,
     each slash command that changes configuration, each stored setting in the database.
   - Every KEY of every source: name, type, default, validation, legacy spellings, the diagnostic
     when it is wrong, and which code of the original consumes it (file and function).
   - PRECEDENCE and MERGING: the order of sources for each key, how objects and lists merge,
     what a project file may and may not override, the quirks (lane t2 found that of several
     project files only the last survives for `mcp`: pin whether that holds for every key).
   - The MODEL side: how the original gets from its configuration to an endpoint, a model, its
     context window, its output limit, its reasoning level, its request shape (provider
     definitions, personal providers, model selection, the legacy importers), and what a user
     with one OpenAI-compatible server (a llama.cpp server on 127.0.0.1) has to write to use it.
   - For every key: what the chat screen does today (reads it; has its own option instead; ignores
     it; the feature it configures does not exist), and which lane's file would consume it.
   - The decisions that are the coordinator's or the user's, each with the options and your
     recommendation (for example: which of the two wins where a `POLYBIUS_*` option and an
     original key set the same thing; whether the screen writes the original's files).
2. THE PORT (after the answer): the configuration adapters in zc-adapters whole (schema with
   every key and diagnostic, file, project and environment adapters, the merger, the factory),
   each with tests whose expected values come from the probes; `chat_config.rs` as the one place
   the screen and its parts ask (one loaded value, typed accessors, the diagnostics as notices);
   then the requests that move the three partial readers onto it and that give every key its
   consumer.

## Rules that cost earlier agents time

- Your context is finite; agents of the other lanes ran out of it at 450,000 to 900,000 tokens.
  Read files in parts, never dump a large file, a probe printout or a long build log into your
  context (count and sample), write `lanes/t4/STATUS.md` as you go, and stop at the inventory.
- Never write an agent id, a session id or a request id into any file of the repository.
- Every expected value in a test is pinned by running the original (`./x js <probe>`), never
  reasoned by hand.
- Only your files and `lanes/t4/`. No commit (the coordinator commits), no push, no rack, no
  tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no new
  dependency, no manifest change, no change to build settings.

## Report format

Part 1: the inventory as tables with exact names, what you ran to pin it, what you could not pin
and why, the decisions with options and your recommendation, requests. Plain sentences.
