# Lane t2, fifteenth brief (2026-12-01): the MCP timeout text, one reader of the configuration

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the last two sections of `lanes/t2/STATUS.md`, the entry R-MCP-1 of `lanes/t3/REQUESTS.md`, the
entries R-CFG-14 and R-CFG-15 of `lanes/t4/REQUESTS.md`, section 18 of `lanes/t4/STATUS.md` (the
loaded value `ScreenConfig` of `crates/polybius/src/chat_config.rs`: read its public functions,
not the whole file), then this file. Bind the lane with `./x claim t2` before the first edit;
builds use `ZC_LANE=t2`.

## State you start from

- Commit 737c74f is verified (3,284 tests passed, 0 failed, 3 ignored).
- Lane t4 built `ScreenConfig` (one loaded configuration value: files, variables, options,
  merged MCP servers with their sources, the session database path). Nothing uses it yet. A lane
  t4 agent is still writing `chat_config.rs` (additions only: saves, option fields); a lane t3
  agent will make the screen start from it afterwards.
- Your files `chat_mcp.rs` and `chat_store.rs` each hold their own partial reader of the same
  files and variables.

## Work, in this order. Stop and report after part 3, or earlier at a finished piece.

1. R-MCP-1: a timed-out MCP call reads `Tool execution timed out after <ms>ms` (the executor's
   text) and the server receives `notifications/cancelled` with that reason, as the original
   does; today the adapter's own timeout wins the race and the model reads `MCP error -32001:
   Request timed out`. Fix it at the root named in the request (the executor's deadline must be
   decided before the adapter reports its own), prove it with a test in your crate that repeats
   the race at least 50 times, and tell lane t3 in `lanes/t2/REQUESTS.md` that the ignored test
   `mcp::a_call_that_outlives_its_timeout_reads_the_executors_text` of
   `crates/polybius/tests/approval.rs` can lose its `#[ignore]` (that file is lane t3's: do not
   edit it; run it with `--include-ignored` and report the count of 20 runs).
2. R-CFG-14: `chat_mcp.rs` takes `features.mcp`, the merged servers and their sources from a
   `&ScreenConfig`. Keep the present entry point's signature working for its callers in lane
   t3's files, but make it a thin wrapper that builds the `ScreenConfig` from the same inputs:
   ONE reader remains. The existing `chat_mcp` tests give the same servers, sources and enabled
   flag through the new path. Where the two readers disagree on a case, pin the original with a
   probe and follow the original; list every such case in STATUS.md.
3. R-CFG-15: the same for `chat_store.rs` and the session database path
   (`storage.sessionDbPath`, `ZCODE_SESSION_DB_PATH`, `ZCODE_SESSION_DB`).
   Then write into `lanes/t2/REQUESTS.md` what lane t3 has to call once its screen holds a
   `ScreenConfig` (function, arguments), so that the wrappers can be removed later.

## Rules

- No test or probe opens the real data directory, database, configuration or a real MCP server;
  scratch only; no machine path in a test. The user runs this program with a real session
  database under the home directory: nothing of yours reads or writes `~/.zcodium`.
- Your context is finite: read files in parts, never dump a large file or a long build log into
  your context, write `lanes/t2/STATUS.md` after every finished piece, stop at a finished piece.
- Run every build through `./x` (never a plain `cargo`).
- Never write an agent id, a session id or a request id into any file of the repository. No
  non-ASCII character in a Rust file (Rust escapes where the original's text needs one).
- Only your files (`guard-manifest/lanes/t2.files`) and `lanes/t2/`; `chat_config.rs` is lane
  t4's (a request in `lanes/t2/REQUESTS.md` if you need something from it). No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate,
  no new dependency, no manifest change, no change to build settings.

## Report format

What is done and tested with measured test counts per crate, what is not and why, deviations
from the original with their reason, requests. Plain sentences, exact numbers.
