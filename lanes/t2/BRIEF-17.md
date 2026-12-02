# Lane t2, seventeenth brief (2026-12-02): three small requests

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the last section of `lanes/t2/STATUS.md` (BRIEF-16 as built), the entries R-CFG-21 and R-CFG-22
of `lanes/t4/REQUESTS.md`, the entry R-T3-NET-1 of `lanes/t3/REQUESTS.md`, `lanes/t2/BRIEF-15.md`
(its rules bind you), then this file. Bind the lane with `./x claim t2` before the first edit;
builds use `ZC_LANE=t2`.

## State you start from

- Commit b2a53f4 is verified (3,325 tests passed, 0 failed, 2 ignored). Lane t4 added to
  `ScreenConfig`: `project_mcp_file()`, `load_without_home`, `home_dir()`, the source of a key.
  Lane t3's files no longer call `McpServers::load`.
- A lane t3 agent writes `chat.rs`, `chat_session.rs`, `chat_subagent.rs`, `chat_view.rs` and
  the polybius tests at the same time.

## Work, in this order. Stop and report after part 3, or earlier at a finished piece.

1. R-CFG-21: `chat_mcp.rs` names the declaring project file through `project_mcp_file()`; the
   second pass of the project loader goes. The existing test of the case with a deeper project
   file without an `mcp` key stays green.
2. R-CFG-22 (your side): where your code builds a `ScreenConfig` with no home known, use
   `load_without_home`. Then remove `McpServers::load` if nothing in the repository calls it
   (grep; keep it and name the caller otherwise).
3. R-T3-NET-1: the compaction summary request uses `endpoint.network` (proxy, CA, the stream
   idle limit) as every turn request does, and a stalled summary stream ends with the same text
   `Model stream stalled: no event received for <n>ms.`. Pin the original's compaction behaviour
   on a stalled stream with a probe first and follow the original where it differs. Nothing
   changes for the screen's own endpoint without configuration: the byte-for-byte test stays.

## Rules

Those of BRIEF-15, unchanged: scratch only, no real data directory, database, configuration or
MCP server; no machine path in a test; probes run with their working directory under
`lanes/t2/scratch`; no agent id in any file; no non-ASCII character in a Rust file; only your
files; every build through `./x`; no commit, no push, no rack, no tunnel, no outside network, no
`/tmp`, no `rm`, no Python, no terminal-UI crate, no new dependency, no manifest change, no
change to build settings. Keep your context small; write `lanes/t2/STATUS.md` after every
finished piece.

## Report format

What is done and tested with measured test counts per crate, what is not and why, deviations
from the original with their reason, requests. Plain sentences, exact numbers.
