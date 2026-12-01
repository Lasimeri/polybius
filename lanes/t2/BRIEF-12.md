# Lane t2, twelfth brief (2026-12-01): two small store requests, then the DESIGN of MCP on the screen

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
the top section of `lanes/t2/STATUS.md`, `lanes/t3/REQUESTS.md` (the requests named R23 and R24
there, addressed to lane t2), `lanes/t3/API.md`, then this file. Bind the lane with
`./x claim t2` before the first edit.

## State you start from

- Commit b6f68c0 on wave/1 is verified (clippy with warnings denied 0 findings, 3,176 tests
  passed, 0 failed, 2 ignored). It holds lane t2's side of context compaction; lane t3's agent
  plugs it into the screen now and then builds the tool result fields.
- The screen has every tool of the original and none from outside: it has NO MCP (Model Context
  Protocol) client. The original connects to MCP servers declared by the user, the workspace and
  plugins, offers their tools to the model and calls them (`packages/adapters/src/mcp`,
  `packages/core/src/mcp`: about 8,500 lines without tests). In the Rust tree those files are
  one-line skeletons of earlier lanes.
- The user has a real session database, real configuration files, a running screen and real MCP
  servers configured for other programs under the home directory. Nothing of yours may read or
  touch them: probes use a scratch HOME and a stand-in MCP server you write as a small script
  under `lanes/t2/scratch` (a stdio server answering `initialize`, `tools/list`, `tools/call`).

## Work, in this order. Stop and report after part 2.

1. The two requests of lane t3 in `lanes/t3/REQUESTS.md`: R23 (Bash returns its performance
   field in the original's shape, so that the screen can pass it to `tool_settled_with`) and R24
   (the store's rewind returns the notice body; pin whether the original's `/resume` list
   includes forks and make `list_sessions` do the same). Small; tests; write what lane t3 has to
   change, if anything, into `lanes/t2/REQUESTS.md`.
2. MCP: design only, written into `lanes/t2/STATUS.md`, every deciding fact pinned by a probe that
   runs the original against your stand-in server (scratch HOME, the bootstrap app with a
   scripted model, preload `lanes/t3/sea_stub.ts`):
   - where servers are declared (every file and key the original's command line program reads,
     with precedence; the `/mcp` commands and command line subcommands that add, list or remove
     them) and what a declaration holds (stdio command, arguments, environment, working
     directory; HTTP and SSE with headers; OAuth);
   - the life of a connection: when it starts (at start, lazily), the handshake, protocol
     versions, timeouts, reconnects, what happens when a server fails or is slow, and what stops
     it (exit, `/new`, Escape);
   - the tools: how names are formed for the model, where they sit in the offer order, how their
     schemas are passed, deferred or searched tools if the original has them, output limits,
     images and other content types in results, errors;
   - permissions: what asks in each mode, what "always allow" stores, read-only hints;
   - resources and prompts if the terminal program exposes them;
   - what is written to the session store for an MCP call (the `display` field your predecessor
     found only MCP results carry);
   - what the terminal interface shows (rows, a server list, statuses);
   - the smallest faithful first stage (stdio servers from the declared files, tools offered and
     called with approval, results as text), the files it needs and who owns them today, the
     functions of a contact file `crates/polybius/src/chat_mcp.rs`, the calls lane t3 would make,
     and what stays out and why.
   Name the decisions that are the coordinator's or the user's: above all, which declaration
   files the screen reads (the original's own only, or also those of other programs on the
   machine), and whether a server found in a workspace file starts without asking.
   Build nothing for MCP before the coordinator answers.

## Rules that cost your predecessors time

- No test or probe opens the real data directory, the real database, real configuration or a
  real MCP server: scratch only. No machine path in a test.
- Your context is finite. Read files in parts, never dump a large file, a probe printout or a
  long build log into your context (count and sample), never print `bash_command_registry.json`,
  write `lanes/t2/STATUS.md` after every finished piece, and stop at the design report.
- Never write an agent id, a session id or a request id into any file of the repository.
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

Part 1: what is built and tested with counts. Part 2: the design in plain sentences with exact
names (files, keys, commands, texts, numbers), what you ran to pin it, the open decisions,
requests.
