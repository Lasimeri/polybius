# Lane t2, sixteenth brief (2026-12-02): the compaction request of a configured model, cleanup

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the last section of `lanes/t2/STATUS.md` (BRIEF-15 as built), the entry R-T3-CFG-1 and the note
on R-T2-CFG-2 in `lanes/t3/REQUESTS.md`, `lanes/t2/BRIEF-15.md` (its rules bind you), then this
file. Bind the lane with `./x claim t2` before the first edit; builds use `ZC_LANE=t2`.

## State you start from

- Commit c6859ac is verified (3,310 tests passed, 0 failed, 2 ignored) and installed. The screen
  starts from `ScreenConfig`; it calls `McpServers::from_config` and
  `chat_store::configured_session_db_path` itself now. R-MCP-1 is closed (seen on a live run:
  the screen, the database and the server log read `Tool execution timed out after 3000ms`).
- A lane t3 agent writes `chat.rs`, `chat_agent.rs`, `chat_session.rs`, `chat_view.rs` and the
  polybius tests at the same time.

## Work, in this order. Stop and report after part 3, or earlier at a finished piece.

1. R-T3-CFG-1: the compaction summary request of a configured model carries the user's declared
   headers and the model's level fields with the request's output budget, as every turn request
   does since c6859ac. Pin the original's compaction request for a configured model with a
   probe FIRST and follow the original where it differs from the request's wording. For the
   screen's own endpoint nothing changes: prove it with a test that compares the summary
   request body before and after.
2. Remove the wrappers `McpServers::load` and `session_db_path` if no file of the repository
   calls them any more (grep; a caller in another lane's file means: keep the wrapper and name
   the caller in `lanes/t2/REQUESTS.md`).
3. The case your predecessor left unverified: with no home directory known, pin what the
   original reads as the user file (its `os.homedir()` fallbacks) and make `chat_mcp.rs` /
   `chat_store.rs` hand `ScreenConfig` the same, so that no path under `/` is read by accident.
   If that needs a change in `chat_config.rs` (lane t4's file), write the request instead.

## Rules

Those of BRIEF-15, unchanged: scratch only, no real data directory, database, configuration or
MCP server; no machine path in a test; no agent id in any file; no non-ASCII character in a Rust
file; only your files; every build through `./x`; no commit, no push, no rack, no tunnel, no
outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no new dependency, no
manifest change, no change to build settings. Keep your context small; write
`lanes/t2/STATUS.md` after every finished piece.

## Report format

What is done and tested with measured test counts per crate, what is not and why, deviations
from the original with their reason, requests. Plain sentences, exact numbers.
