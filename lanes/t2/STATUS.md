# Lane t2 status -- 2026-12-02 (seventeenth brief: three small requests) -- DONE (STOP: report)

## Brief 17 (lanes/t2/BRIEF-17.md)

### File states (coordinator's working order 2026-12-02: batch writing, then per-file checks)
The order arrived after the three parts were built in small steps; the files were then checked
one by one as the order says (`./x mine -p polybius` and `./x clippy-mine -p polybius`, output
grepped per file path; `./x fmt-mine`, no change to the diff, 379 insertions 173 deletions;
then each file's tests alone):
- `crates/polybius/src/chat_mcp.rs`: done (0 diagnostics, 0 clippy findings, `--lib chat_mcp::`
  6 passed 0 failed).
- `crates/polybius/src/chat_store.rs`: done (0, 0, `--lib chat_store::` 42 passed 0 failed).
- `crates/polybius/src/chat_compact.rs`: done (0, 0, `--lib chat_compact::` 14 passed 0 failed).
- `lanes/t2/compact_stall_probe.ts`: done (ran against the original, printout
  `lanes/t2/scratch/compact-stall-out/1796211858302.txt`; 0 non-ASCII bytes).
- Written, not compiled: none.
From the next brief on, lane t2 writes each part's whole change in one pass, then compiles and
fixes one file at a time, and records the state of each file here.

### Final checks (after parts 1 to 3)
- `./x mine -p polybius`: 0 diagnostics in lane t2's files, whole build 0 errors 0 warnings;
  `clippy-mine` (all targets) 0; `fmt-mine` run. 0 non-ASCII bytes in chat_compact.rs,
  chat_mcp.rs, chat_store.rs, compact_stall_probe.ts.
- Whole polybius (`--no-fail-fast`, HEAD 8935a6d + my three files): 311 passed, 0 failed,
  0 ignored (lib 152, agent_loop 92, approval 38, bash_tool 20, file_tools 3, home_file 3,
  tools 3). No zc-core or zc-adapters file changed (not rerun).
- Nothing outside `lanes/t2/` written by the probe (`git status`: only my three Rust files,
  STATUS.md and the probe; the probe's working directory `lanes/t2/scratch/compact-stall-cwd`
  stayed empty).

### Part 3, R-T3-NET-1: the summary request's transport and a stalled stream -- DONE
- Original pinned FIRST: probe `lanes/t2/compact_stall_probe.ts` (real bootstrap, the app's own
  model adapter and runner, provider `local` openai-chat-completions on a Bun.serve stand-in on
  127.0.0.1 port 0, project file `{"modelStream":{"idleTimeoutMs":1000}}` under a scratch root
  with `.git`, two turns then `/compact`; working directory moved to
  `lanes/t2/scratch/compact-stall-cwd`). Run:
  `env -u XDG_CONFIG_DIRS HOME=$PWD/lanes/t2/scratch/compact-stall-home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t2/compact_stall_probe.ts`.
  Printout `lanes/t2/scratch/compact-stall-out/1796211858302.txt` (85 lines, 34 requests, 7 cases):
  - stall-ok (headers + role delta, then nothing; fallback answers): warn
    `compact.summary.stream_to_non_stream_fallback` errorMessage `Model stream stalled: no event
    received for 1000ms.` at 1029 ms, fallback (non-streamed) at 1032 ms, `Compacted`.
  - hang-ok (no headers at all): same text at 1018 ms, fallback at 1021 ms, `Compacted` (a stall
    before the headers is NOT a setup failure).
  - tool-stall (role delta + one complete tool call, then nothing): text at 1025 ms, fallback at
    1028 ms, `Compacted` (the tool call is handed over only at the stream's end: no commit).
  - reason-stall (role delta + reasoning_content + content, then nothing): NO fallback; `/compact`
    throws `Compact failed` (type unknown_error) at 1030 ms; timeline row and compaction part
    `failed`, reason `Model stream stalled: no event received for 1000ms.`.
  - stall-500 (fallback HTTP 500): fallback at 1023 ms, `Compact failed`, reason `Provider
    returned a server error.` (the original's classified text).
  - stall-hang (fallback answers nothing for 5000 ms, then bun answers 500): the fallback waited
    the whole 5000 ms (failed at 6161 ms): the non-streamed request has NO idle limit.
  - stall-ok-r1 (`ZCODE_MODEL_RETRY_MAX_RETRIES=1`): still ONE streamed request (fallback at
    1046 ms): the compaction stream is not retried (a turn's is, lane t3's probe).
  - Also seen, not examined: one concurrent non-streamed request per `/compact` (the original's
    memory extraction subagent, last message "You are now acting as the memory extraction
    subagent...", also req4/req8/req12 of compact_configured_probe's printout).
- Port checked before building: zc-aisdk compat_stream emits ToolInputEnd/ToolCall only at
  flush and closes reasoning when text starts, so SummaryStreamFold commits where the original
  did; `stream_text` is lazy (worker thread), so a stall before the headers arrives through
  `stream.next`, never as the setup failure of `stream_text()`. `client_options` on an empty
  `EndpointNetwork` = the old `ClientOptions { idle_timeout: None, ..default }` (default proxy
  and tls are None): nothing changes without configuration.
- Built (chat_compact.rs `EndpointSummaryModel`): `language_model(request, stalled)`: client
  from `endpoint.network.client_options(streamed)` (streamed = the summary stream; the fallback
  `client_options(false)`: no idle limit, proxy and trust roots kept); with an idle limit the
  stream's transport is wrapped in `chat_client::StallWatch` (before the option-map fetch, as
  `run_step`). `stream_text`: every failure while the stall flag is set becomes
  `request_error(stalled_text)` (cancelled flag kept, setup_failure false, committed flag kept),
  so zc-core's `handle_compact_summary_stream_failure` falls back unless a block was committed.
  Doc of `EndpointSummaryModel` names the pinned facts.
- Test (polybius lib): `a_stalled_summary_stream_ends_as_the_originals`: a std TcpListener
  stand-in thread on 127.0.0.1 (joined in every case), idle limit 1000 ms, fetch None, through
  zc-core's `run_compact_summary_model_request`: stall-ok, hang-ok, tool-stall -> the summary,
  requests [streamed, non-streamed], the fallback 950 ms..10 s after the stream; reason-stall ->
  `Err("Model stream stalled: no event received for 1000ms.")`, one request; slow-fallback (the
  fallback answers after 2500 ms) -> the summary. Controls: stall text disabled -> reason-stall
  fails with the transport's own `fetch failed`; client without the idle limit -> stall-ok's
  fallback 20.16 s after the stream (the stand-in's read timeout); both restored.
  `the_screens_own_summary_request_is_unchanged` unchanged and green. `--lib chat_compact`
  14 passed (13 before).
- DEVIATIONS: none added. Known and unchanged: the original's timeline reason of a failed
  fallback is its classified text (`Provider returned a server error.` for HTTP 500); the port
  has no such text anywhere in `crates/` (grep), its reason is the error's own message (not
  verified for this case). The idle limit counts bytes in the port, stream events in the
  original (lane t3's deviation, same transport).
- Not verified: the port's whole `/compact` on the screen against a stalling endpoint (tested
  at the summary request through zc-core's request function, not through `compact()` and the
  timeline row); the proxy and CA settings on the summary request (same `client_options` as the
  turn's, no test here).

### Part 1, R-CFG-21: the declaring project file from ScreenConfig -- DONE
- chat_mcp.rs: the private `project_mcp_file(config)` (one loaded project file: that file; several:
  zc-adapters' `load_project_configs` run a second time) is gone; `from_config` names
  `config.project_mcp_file().unwrap_or_default()` (lane t4's: last loaded project layer with an
  own `mcp` object). The `load_project_configs` import is gone: the project files are read once.
  `None` is never named for a server (a project server implies such a file).
- Test: `the_configuration_decides_as_the_original` case e (deeper `repo/sub/zcode.json` without
  `mcp`, servers from `repo/zcode.json`) green. Control: `sources.project.path` in its place ->
  case e fails (`project:<R>/repo/sub/zcode.json` instead of `project:<R>/repo/zcode.json`);
  restored. `--lib chat_mcp` 6 passed 0 failed.

### Part 2, R-CFG-22 (lane t2's side): no home -> load_without_home; McpServers::load REMOVED
- grep over `crates/` and `lanes/t3/API.md`: no caller of `McpServers::load` outside chat_mcp.rs's
  own tests (lane t3's chat.rs `load_screen_config` already picks `ScreenConfig::load_without_home`
  when `zc_libs::fsx::home_dir()` is `None`). REMOVED with it: `load_with`, `user_home`,
  `USER_FILE_UNNAMED`, the own no-home diagnostic, the `HOMEDIR_FAILURE` and `PathBuf` imports.
  `McpServers::from_config` is the only entry point. The HOME "" deviation of BRIEF-16 part 3
  now lives in the caller's choice of home (chat.rs: `zc_libs::fsx::home_dir()`), not here.
- Tests rewritten onto the screen's path (test helper `load(home, cwd)` = `ScreenConfig::load` +
  `from_config`); the wrapper comparisons in `declarations_load_as_the_probe` and
  `the_configuration_decides_as_the_original` are gone (they compared the wrapper with itself).
  `an_unknown_home_is_the_originals_homedir_and_never_the_root` replaced by
  `a_process_without_a_home_reads_no_user_file`: `load_without_home` with `inputs.home` naming a
  scratch home WITH a user file (server `u`): `home_dir()` None, servers = only project `p`
  (equal to its load with the home, declared in `repo/zcode.json`), one diagnostic
  `config_file_invalid`, node's text, `~/.zcodium/cli/config.json`, enabled. Pinned by lane t4's
  run of the original without a home, `lanes/t4/scratch/nohome-out/1796210167498.txt` lines
  `H.createConfig.userPath` (user not loaded, servers ["p"]) and `H.homedir.node`. Control:
  `ScreenConfig::load` in its place -> fails at `home_dir()` (Some(scratch home)); restored.
- chat_store.rs (builds no ScreenConfig outside tests): `the_data_root_is_the_originals` adds
  `load_without_home` cases through `configured_session_db_path(&config, true)`: default path ->
  node's failure text even with `home_known` true; `ZCODE_SESSION_DB=x.sqlite` -> `<cwd>/x.sqlite`.
  `HOMEDIR_FAILURE` doc no longer names chat_mcp.
- Checks: `./x mine -p polybius` 0 diagnostics (whole build 0 errors 0 warnings); clippy-mine 0;
  `--lib chat_mcp` 6 passed; `--lib chat_store` 42 passed. No non-ASCII in both files.
- Not verified: the original's behaviour beyond lane t4's printout (it does not start without a
  home at all; loading the project servers then is lane t4's documented deviation).

## Brief 16 (lanes/t2/BRIEF-16.md)

### Final checks (after parts 1 to 3)
- `./x mine -p polybius`: 0 diagnostics in lane t2's files, whole build 0 errors 0 warnings
  (twice a transient error in lane t3's chat_session.rs while that agent was mid-edit
  (`SessionFeatures` undefined); waited, it compiled again, not touched). clippy-mine 0.
  No non-ASCII character in chat_compact.rs, chat_mcp.rs, chat_store.rs.
- Whole polybius: 293 passed, 0 failed, 0 ignored (lib 146, agent_loop 80, approval 38,
  bash_tool 20, file_tools 3, home_file 3, tools 3), lane t3's files as they were at that moment.
  No zc-core or zc-adapters file was changed in this brief (not rerun).
- STRAY OUTPUT (mine, coordinator 04:39): the first run of `lanes/t2/homedir_fallback_probe.ts`
  ran its children in the repository root; bun wrote its install cache under the relative homes:
  `.bun/` (HOME "") and `rel/h/.bun/` (HOME "rel/h") in the repository root. Fixed: children run
  in `lanes/t2/scratch/homedir-cwd` (rerun: the caches landed there, nothing new in the root,
  the 10 answer lines identical, printout `lanes/t2/scratch/homedir-out/1796208501509.txt`;
  `/.bun` does not exist). The MOVE IS NOT DONE: the guard denies `mv` (and `mkdir`) to lane
  agents; target `lanes/t2/scratch/stray-20261202/` exists (ORIGIN.txt). Still to move by the
  coordinator: `.bun/` and `rel/` of the repository root.
- Also mine, outside every allowed place: `/path/to/polybius-dev/claude-scratch-unused/diagram.txt`
  (one line `placeholder`, written by mistake with the Write tool while drafting the report
  diagram); not removable by me (no `rm`).

### Part 3: the user file when no home is known -- DONE (requests to lanes t3 and t4)
- Pinned: probe `lanes/t2/homedir_fallback_probe.ts` (parent under a scratch HOME; children
  under bun with the original's `resolvePath` and under node 26.13.1 with `os.homedir()` only;
  strings only, nothing stat'ed or read, the real home masked). Run:
  `env -u XDG_CONFIG_DIRS HOME=$PWD/lanes/t2/scratch/homedir-home ./x js lanes/t2/homedir_fallback_probe.ts`.
  Printout `lanes/t2/scratch/homedir-out/1796207980874.txt` (5 cases x 2 runtimes, 11 lines):
  HOME scratch: that dir; HOME unset: bun and node the passwd home (user file
  `<passwd-home>/.zcodium/cli/config.json`); HOME "": bun the passwd home, node "" (user file
  `.zcodium/cli/config.json` under the working directory); HOME "/": `/.zcodium/cli/config.json`
  in both; HOME relative: relative. The original reads under `/` only when HOME is literally `/`.
- Built (chat_mcp.rs): `McpServers::load(None | Some(""), cwd)` no longer loads with an empty
  home (which named `/.zcodium/cli/config.json`): private `user_home(home, os_homedir)` = the
  caller's home, else `zc_libs::fsx::home_dir()` (HOME when not empty, else the passwd entry);
  `load_with(home, cwd, os_homedir)` takes the fallback (tests inject a scratch one, no test reads
  the process HOME). Neither known: nothing is loaded, one diagnostic `config_file_invalid`,
  `A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)`, file
  `~/.zcodium/cli/config.json`, `enabled` true, no servers.
- Built (chat_store.rs): `configured_session_db_path` treats a configuration loaded with an
  empty home as an unknown home for a `~/` path (`tilde_names_home`): the original's failure
  text instead of a database under `/`. `HOMEDIR_FAILURE` is `pub` (chat_mcp uses it).
- Tests: chat_mcp `an_unknown_home_is_the_originals_homedir_and_never_the_root` (scratch user
  server `u` + project server `p`; None and "" with a scratch fallback equal the given home's
  servers; a given home asks no fallback; no home at all = the diagnostic above, also for a
  fallback giving an empty path; `user_home` cases); `the_configuration_decides_as_the_original`
  now checks `load_with(None, .., scratch home)` equal for all 16 cases (it called `load(None)`,
  which looked for `/.zcodium/cli/config.json`); chat_store `the_data_root_is_the_originals`
  asserts `tilde_names_home`. Control: `user_home` giving the old empty home -> the new test
  fails (user server `u` missing); restored. `--lib chat_mcp` 6 passed (5 before),
  `--lib chat_store` 42 passed.
- DEVIATIONS: HOME "" follows bun and `zc_libs::fsx::home_dir` (passwd home), not node (relative
  `.zcodium/cli/config.json`): an empty home handed to `ScreenConfig` names files under `/`, and
  `ScreenConfig` cannot express node's relative join. No home at all: the original's whole
  configuration fails; here only MCP reports it (code `config_file_invalid` chosen, the
  original has no MCP diagnostic for it) and the session path fails for `~/`.
- Requests: R-T2-HOME-1 (lane t3, chat.rs: the configuration's home from `zc_libs::fsx::home_dir()`;
  `run` loads with an empty home when HOME is unset or empty, i.e. reads the user file and the
  personal provider file under `/`), R-T2-HOME-2 (lane t4: a load without a home).
- Not verified: the case "no HOME and no passwd entry" (cannot be produced without changing the
  user database); the ENOENT text is the one already in chat_store (libuv's), not printed by a
  run of the original here. Node's own run of the original's `resolvePath` (node was asked only
  for `os.homedir()`; the join is the same `node:path` function under bun).

### Part 2: the wrappers -- DONE (one kept, its caller named)
- `chat_store::session_db_path` REMOVED (grep over `crates/`: no caller outside chat_store.rs's
  tests). Its tests now load the configuration themselves (test helper `db_path`:
  `ScreenConfig::load` + `configured_session_db_path`); `the_data_root_is_the_originals` moved
  from the fake home `/h/me` and cwd `/c/wd` (which made the loader look for files under `/`) to
  a scratch home and working directory under a scratch root holding `.git`, expected values
  substituted (the probe's paths with home and cwd injected).
- `McpServers::load` KEPT: caller lane t3's `chat_session.rs` (`McpLaunch::start`, `None` arm,
  via `ChatSession::start_mcp(home, env)`, used by approval.rs's MCP tests); named in
  REQUESTS.md "Part 2: the wrappers".

### Part 1, R-T3-CFG-1: the summary request of a configured model -- DONE (one line requested of lane t3)
- Original pinned FIRST: probe `lanes/t2/compact_configured_probe.ts` (real bootstrap via
  createRegistryBackedTestApp WITHOUT a model executor, so the app's own AiSdkModelExecution,
  option-map fetch and openai-compatible provider run; provider `local` openai-chat-completions,
  key `k-probe`, headers `X-Probe-One: 1`, `x-probe-two: two`, maps
  `{"reasoning_effort":reasoningLevel}` / `{"max_completion_tokens":maxOutputTokens}`; capture
  server Bun.serve on 127.0.0.1 port 0; two turns then `/compact`). Run:
  `env -u XDG_CONFIG_DIRS HOME=$PWD/lanes/t2/scratch/compact-cfg-home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t2/compact_configured_probe.ts`
  (XDG_CONFIG_DIRS names the real home: the probe refuses to run while it is set). Printout
  `lanes/t2/scratch/compact-cfg-out/1796192271160.txt`: 13 requests, 100 lines.
- Pinned facts: every compaction request (req3 m1 max 4096 level high; req7 m2 max 64000 level
  low; req11 streamed + req13 fallback, m1 level off, the stream answered with only `[DONE]`)
  carries `authorization: Bearer k-probe`, `x-probe-one: 1`, `x-probe-two: two`; body keys
  streamed `model, messages, tools, tool_choice, stream, stream_options, reasoning_effort,
  max_completion_tokens`, fallback `model, messages, tools, tool_choice, reasoning_effort,
  max_completion_tokens`; level = the session's selected level; map budget 4096 (max 4096) and
  20000 (max 64000) = `capCompactSummaryMaxOutputTokens`.
- Differs from the request's wording, original followed: NO `max_tokens` key. Root: the
  original's adapter passes only temperature and topP to the SDK
  (`adapters/src/model/runner-options.ts` lines 78-79, 141-142); the budget reaches the body only
  through the max-output map (`resolveRequest({ options: { maxOutputTokens, reasoningLevel } })`).
- Built (chat_compact.rs `EndpointSummaryModel`): `language_model(request)` wraps the transport
  with `endpoint.option_map_fetch(fetch, budget)` (budget = request's `max_output_tokens`, else
  `endpoint.max_output_tokens`, else 32,000) and gives the provider `endpoint.provider_headers()`;
  `settings` sends `max_output_tokens` only when `endpoint.reasoning` is `None` (the screen's own
  endpoint; lane t4's `registry_endpoint` sets a rule for every configured model). A map that
  does not compile fails the request as a setup failure (`setup_failure: true`, no fallback) with
  the turn's text. `CompactJob::max_output` doc: the model's limit (`--max-tokens`, else the
  declared max).
- Tests (polybius lib chat_compact): `the_screens_own_summary_request_is_unchanged` (own endpoint,
  key, temperature 0.5, top-p 0.95, limit 3000: URL, method, the three headers and both bodies
  byte for byte; the literals were printed by this test on the code BEFORE the change and pass
  unchanged after); `a_configured_models_summary_request_carries_its_headers_and_levels`
  (streamed + fallback for m1/high, fallback for m1/off, and the whole `compact()` for m2 with
  `max_output` 64000 -> `max_completion_tokens` 20000; keys and fields as the probe).
  Control: with `max_tokens` forced back on for configured models the second test fails at the
  key list (`"max_tokens"` second); restored.
- Checks: `./x mine -p polybius` 0 diagnostics (whole build 0 errors 0 warnings); clippy-mine 0;
  `--lib chat_compact` 13 passed 0 failed (11 before).
- Request R-T2-CMP-1 (lane t3, chat_agent.rs, one line): `max_output:
  spec.sampling.max_tokens.or(spec.endpoint.max_output_tokens)`. Until then a configured model
  without `--max-tokens` gets the summary budget 20,000 instead of min(declared max, 20,000).
- Not verified: the original's own identifying headers (user-agent ZCode/..., x-zcode-*, x-title,
  http-referer, ...) are sent by the original and not by the port (answer 5 of
  lanes/t4/BRIEF-2.md, unchanged). The failure text of a map that does not compile is not pinned
  for compaction (the original fails at model binding, before any compaction).

## Brief 15 (lanes/t2/BRIEF-15.md)

### Part 1, R-MCP-1: the executor's timeout text wins -- DONE
- Root: zc-core arms the executor's timer on the clock (zc-rt's process-wide timer thread) at
  T0; the adapter then took its own deadline of the same length at T1 > T0, rounded the time
  left DOWN to whole ms and waited with a condvar beside the timer queue. Its wait ended up to
  1 ms before T0 + t while the timer thread woke a little after it: the adapter's
  `MCP error -32001: Request timed out` won (control runs below: 200 of 200 and 50 of 50).
- Fix (zc-adapters `mcp/timeout.rs`): every adapter wait (`with_timeout`, new
  `with_time_limit`, `wait_within_mcp_deadline`) is a timer on the same zc-rt queue
  (`SystemClock::schedule`, the port of `setTimeout`) linked to the caller's token through a
  private token that `Mailbox::recv` waits on; the first of token and timer decides (a
  `OnceLock`, the TypeScript's `settled`); a queued answer is taken first. New
  `remaining_mcp_deadline` gives the EXACT time left (no rounding), used by
  `wait_within_mcp_deadline` and by `call_tool` (`RpcCall.time_limit: Duration`). The queue
  runs tasks by (instant, arming order); the executor's timer is armed first for an instant
  that is strictly earlier, so it always runs first and cancels the call's token on the timer
  thread before the adapter's timer runs: the server gets `notifications/cancelled` with
  `Error: Tool execution timed out after <ms>ms`, the model reads the executor's text.
  Precondition (module text of both crates): the executor's clock is a `SystemClock` (the
  screen's `McpSession` uses one; a `FakeClock` executor is not ordered against real timers).
- Tests: zc-adapters `the_executors_timer_of_the_same_length_always_ends_the_wait_first`
  (200 races at 3 ms in the order of a call: 200 executor, 0 own, 0 other) and
  `a_timed_wait_ends_by_its_timer_an_earlier_cancel_or_the_answer`; polybius chat_mcp
  `a_call_that_outlives_its_timeout_ends_with_the_executors_text_every_time` (zc-core's entry
  with the session's clock and adapter, sh stand-in tool that never answers, 40 ms, 50 calls:
  50 x `ToolTimeout: Tool execution timed out after 40ms`, 50 server lines with
  `"reason":"Error: Tool execution timed out after 40ms"`, 0 server processes left).
- Controls (old timed wait put back temporarily, then removed): the zc-adapters race test
  gave `(0, 200, 0)` (200 of 200 own timeouts); the polybius test gave 50 of 50
  `ToolExecutionFailed: MCP error -32001: Request timed out`.
- Lane t3's ignored test `approval.rs mcp::a_call_that_outlives_its_timeout_reads_the_executors_text`
  with `--include-ignored`: 20 of 20 runs passed (REQUESTS.md R-MCP-1 answered).
- Checks: `./x mine -p zc-adapters` 0 diagnostics (whole build 0/0); clippy-mine 0 in
  zc-adapters, zc-core, polybius; `--lib mcp::` of zc-adapters 11 passed 0 failed (9 before);
  polybius `--lib chat_mcp` 4 passed 0 failed (3 before).
- Found, not ported (pre-existing, module text of adapters index.rs): the SDK's
  `resetTimeoutOnProgress: true` of `tools/call` (a progress notification pushes the request's
  own timeout back). Through zc-core it changes no outcome: the executor's timeout, which
  progress never resets, ends the call first.

### Part 2, R-CFG-14: chat_mcp takes its MCP configuration from ScreenConfig -- DONE
- New `McpServers::from_config(&ScreenConfig)`: `config().features.mcp`, `config().mcp.servers`
  (order kept: project servers first, a user server in a project server's place),
  `sources().mcp.server_sources[name]` (Project -> `McpServerSource::Project { file }`, every
  other source -> `User`: the environment parser names no MCP key, pinned C.env), diagnostics =
  `sources().user.diagnostics` + `sources().project.diagnostics` with code
  `config_mcp_server_invalid` or `config_file_invalid` (they are also among
  `ScreenConfig::notices`; a screen shows one list, not both).
- `McpServers::load(home, cwd)` keeps its signature for lane t3's `chat_session.rs` and is a
  thin wrapper: `ScreenConfig::load` with that home and working directory, no environment, no
  options, then `from_config`. `None` = empty home (user file `/.zcodium/cli/config.json`,
  zc-adapters never falls back to the process HOME).
- The own reader is DELETED (declaration_files, DeclarationFiles, ParsedFile, read_config_file,
  the MCP server schema and its legacy normalization, format_mcp_server_error, project cwd
  resolution, posix_resolve; 345 lines and the zc_schema imports). ONE reader remains.
- Disagreements found (temporary side-by-side test of both readers over 16 cases, removed), each
  pinned by the original (probe `lanes/t2/config_reader_probe.ts`, run
  `HOME=$PWD/lanes/t2/scratch/cfg-home ./x js lanes/t2/config_reader_probe.ts`, printout
  `lanes/t2/scratch/cfg-out/1796189789565.txt`, 16 of 16 cases, 113 lines). ScreenConfig equals
  the original in all of them; the own reader deviated:
  a. user file invalid elsewhere (`ui.theme: 5`): original drops the file, `config_file_invalid`
     `ui.theme: Invalid option: expected one of "auto"|"dark"|"light"`; own reader kept `u`.
  b. user file not JSON: original `JSON Parse error: Expected '}'`; own reader gave serde's text.
  c. `features.mcp: "no"`: original drops the file (`features.mcp: Invalid input: expected
     boolean, received string`); own reader ignored the key and kept `u`.
  i. project file invalid elsewhere (`permission.mode: "bogus"`): original drops it; own kept `p`.
  j. project file not JSON: original `JSON Parse error: Unexpected identifier "nope"`.
  k. `mcp: 5`: original `mcp: Invalid input: expected object, received number`; own: nothing.
  l. root array: original `<config>: Invalid input: expected object, received array`; own: nothing.
  e. (file named for a project server, not part of the original) repo/zcode.json declares `p`,
     repo/sub/zcode.json has no `mcp`: own reader named repo/zcode.json (right);
     `sources().project.path` names repo/sub/zcode.json (wrong for the O2 question's "Declared
     in"). Followed: the file is the last loaded project file with an `mcp` object (original's
     merge rule, pinned by e, f, h). With one loaded project file it comes from ScreenConfig;
     with several, `project_mcp_file` asks zc-adapters' `load_project_configs` (the function
     ScreenConfig::load runs) again: a second pass of the same loader, for the file name only,
     until lane t4 exposes it (REQUESTS.md R-T2-CFG-1). Control: with `project.path` the test
     fails at e (`repo/sub/zcode.json` named).
  Agreeing cases also pinned: d (`servers: [1]`), f (`mcp: {}` later: no project server), g
  (project `features.mcp: false` wins), h (zcode.json then .zcode/config.json: only the latter's
  `b`), n (nested project files: only the deeper file's `in`), o (unknown key kept), p (invalid
  user `s` does not shadow project `s`), q (relative `cwd` `../x`, legacy http by `url`).
- Tests (polybius chat_mcp): `declarations_load_as_the_probe` now loads through
  `ScreenConfig::load` + `from_config`, asserts the wrapper gives the same value and counts the
  project files from `sources().project.paths` (3, 3, 1 as C.*); new
  `the_configuration_decides_as_the_original` (16 cases, outlines pinned from the printout, the
  wrapper equal, `load(None)` equal in case e). `--lib chat_mcp` 5 passed 0 failed.
- Checks: `./x mine -p polybius` 0 diagnostics (whole build 0/0); clippy-mine 0.
- Not measured: the cost of a whole `ScreenConfig::load` (model side included) inside the
  wrapper; it runs once per screen start (`chat_session::McpLaunch::start`).

### Part 3, R-CFG-15: chat_store takes the session database path from ScreenConfig -- DONE
- `session_db_path(vars, home, cwd) -> Result<String, String>` keeps its signature for lane
  t3's `chat.rs` and is a thin wrapper: `ScreenConfig::load` (that environment, home, working
  directory) then new `configured_session_db_path(&ScreenConfig, home_known)` =
  `ScreenConfig::session_db_path()`, or the original's `uv_os_homedir returned ENOENT` text when
  the home is unknown and the configured path starts with `~/` (kept from the former reader;
  `None` otherwise loads with an empty home).
- The own reader is DELETED (config_file_session_db_path, user_session_db_path,
  project_session_db_path, posix_normalize, DEFAULT_SESSION_DB_PATH; the module text's
  strict-JSON deviation line removed). ONE reader remains.
- Disagreements (phase S of `lanes/t2/config_reader_probe.ts`, the original's `createConfig`
  and `getSessionDbPath`, printout `lanes/t2/scratch/cfg-out/1796190346789.txt`, 22 of 22
  cases, 131 lines; the former reader's answers are read off its deleted code, not run):
  s1 user file invalid elsewhere with `sessionDbPath` `/abs/u.sqlite`: original the default
     `<home>/.zcodium/cli/db/db.sqlite` (file dropped); former reader `/abs/u.sqlite`.
  s2 project file invalid elsewhere (`/abs/p.sqlite`) over a user `/abs/u.sqlite`: original
     `/abs/u.sqlite`; former reader `/abs/p.sqlite`.
  s5 repo/zcode.json `/abs/r.sqlite`, then repo/sub/zcode.json `storage: {dir}` without the key:
     original the default (the later `storage` object replaces the earlier); former reader
     `/abs/r.sqlite` (last file naming the key).
  Agreeing, pinned too: s3 `ZCODE_SESSION_DB_PATH="  "` -> `<cwd>/  `, s4 `"  /abs/e.sqlite  "`
  -> `<cwd>/  /abs/e.sqlite  ` (padded values are relative paths), s6 user `sessionDbPath: 5`
  (file dropped) + project `/abs/p.sqlite` -> `/abs/p.sqlite`. ScreenConfig follows the
  original in all six.
- Tests (polybius chat_store): `the_config_files_place_the_database_as_the_original` (17
  probe cases of lanes/t2/db_path_config_probe.ts) now also asserts
  `ScreenConfig::load(..).session_db_path()` per case; `the_data_root_is_the_originals`
  (variables, order, empty, no home) runs through the wrapper unchanged; new
  `the_database_path_comes_from_the_loaded_configuration` (s1 to s6: ScreenConfig,
  `configured_session_db_path`, the wrapper; unknown home fails exactly for s1 and s5).
- Checks (final, after `configured_session_db_path` and after lane t3's concurrent chat.rs edit
  compiled again): `./x mine -p polybius` 0 diagnostics (whole build 0/0), clippy-mine 0;
  whole polybius 283 passed 0 failed 1 ignored (lib 143, agent_loop 74, approval 37 + the
  ignored R-MCP-1 test, bash_tool 20, file_tools 3, home_file 3, tools 3); zc-adapters 138
  passed, zc-core 252 passed (run before lane t3's edit, no lane t2 change in them since);
  R-MCP-1 test with `--include-ignored` 5 of 5 passed again after parts 2 and 3 (before the
  `configured_session_db_path` split, which touches no MCP path).

## Brief 14 (lanes/t2/BRIEF-14.md) + coordinator's decision 14:35 -- DONE (STOP: report)
FINAL FORM (14:35 decision; supersedes the first form described further down this section):
- `project_settings_id(directory)` = `proj_` + first 63 slug units + `~` + first 16 hex digits of
  the SHA-256 of the directory string as given, for EVERY directory (no branch, no
  normalisation). The ONE route for every `local_setting` row of scope project (6 sites:
  project_mode, save_project_mode, project_rules, save_project_rules, project_setting,
  save_project_setting). `project_id_from_directory` restored to its pre-brief text; session rows
  and input history keep it (input history stays shared by equal slugs, as the original).
- Rows under the original's id, short or long, are not migrated and no longer read; module text
  says polybius does not read or write a real ZCodium's project settings, only its sessions.
- `~` check: the original's slugify over all 1,112,064 Unicode scalar values (alone and between
  `a` and `b`; probe `slugify.alphabet`) produces exactly 39 characters
  `-.0123456789_abcdefghijklmnopqrstuvwxyz`, no `~`; the port's, same scan, same 39
  (test `slugify_never_produces_the_settings_separator`, 1.32 s alone in debug).
- Probe pins (`id.*` `port`): `/w/a/b` 0fce286df23b7a56, `/w/a-b` da716785b6d9ab3c, `/w/a b`
  e3b001a5212b0f13, `/W/A/B` 59e3acca2f970812, `/w/a/b/` abf39036901bc68c (all
  `proj_w-a-b~...`), `/` proj_session~8a5edab282632443, `/` + two CJK chars
  proj_session~ff892135ad5d4068, `/w/proj` proj_w-proj~783cc1983e91460e; id-shaped names get
  `proj_proj_w-a-b-0fce286df23b7a56~67a76df9aec7f975` and the like (slugify turns `~` into `-`).
- Tests (chat_store): every_directory_gets_its_own_settings_id_with_its_digest (17 pinned
  directories, 17 distinct ids, structure: one `~`, digest = fingerprint prefix),
  slugify_never_produces_the_settings_separator,
  directories_the_original_folds_together_keep_separate_project_settings (9 directories: the 5
  folded short ones, 2 long siblings, `/`, non-ASCII-only; each reads nothing before its own
  writes; 9 scope ids x 4 rows; rows under the 3 original ids stay and are not read, also not
  by fresh `/w/a//b`, a third long sibling, `//`), sessions_and_input_history_keep_the_originals_project_id.
  Adapted: project_auto_compact_survives_a_reopen_in_its_own_row and
  project_settings_are_stored_as_the_original now pin `proj_w-proj~783cc1983e91460e`.
- Control (original id forced by a temporary early return, removed): 36 passed, 5 failed; the
  separation test failed at `/w/a-b` reading `/w/a/b`'s Some(Plan).
- Checks after restore: `./x mine -p polybius` 0 diagnostics (whole build 0/0), clippy-mine 0,
  `--lib chat_store` 41 passed 0 failed, whole polybius 239 passed 0 failed (lib 124,
  agent_loop 62, approval 24, bash_tool 20, file_tools 3, home_file 3, tools 3).
- Residual: two directories share only if the first 64 bits of their SHA-256 and their first 63
  slug units agree (chance about n*n/2^65; on purpose about 2^64 SHA-256 evaluations).
- Effect on an installed screen: the mode, auto-compact setting and MCP trust an earlier polybius
  stored per project are no longer read (start from defaults, ask again once).
- Lane t3: no test in lane t3's files pins a settings scope id literally (REQUESTS.md note).

FIRST FORM (before 14:35, superseded):
- chat_store.rs: `project_settings_id(directory)`, the ONE route for every `local_setting` row of
  scope project (6 sites: project_mode, save_project_mode, project_rules, save_project_rules,
  project_setting, save_project_setting; auto-compact and MCP trust go through the last two).
  Slug <= 80 units: the original's id byte for byte. Longer: `proj_` + first 63 slug units + `_`
  + first 16 hex digits of the SHA-256 of the whole directory string (85 units, the original's
  longest). Session row and input history keep `project_id_from_directory`. Rows under the cut id
  are not migrated (module text).
- Digest: polybius has no `ring` entry in its manifest; the brief's fallback
  (`stdio_declaration_digest`) hashes a canonical JSON of an MCP declaration, not a plain
  string; the pub(crate) `sha256_hex` helpers of zc-adapters and zc-provider-node are
  unreachable. Used `zc_shared::project_access_token::project_access_token_fingerprint`
  (ring SHA256 + lowercase hex of the string's bytes). Its four outputs in the tests equal bun's
  node:crypto (probe `sha16`) byte for byte.
- Probe lanes/t2/project_id_collision_probe.ts (real bootstrap app, scratch HOME and file db;
  run 2: checks 3, failed 0): the ORIGINAL shares. Two sibling dirs, slugs 116 and 114 units,
  common prefix 109: one mode row and one ruleset row whose scope_id equals both ids; B starts in
  A's `edit`; C (slug 69) starts in `build` and reads rules null; session projectID = core's id,
  85 units. Pure ids: core = bootstrap for every case except an empty slug (`/`, CJK-only):
  core `proj_session`, bootstrap `proj_default`.
- Tests (chat_store, scratch db beside the test executable, no machine path):
  the_settings_id_is_the_originals_up_to_80_slug_units_and_digested_beyond,
  two_long_directories_keep_separate_project_settings,
  a_long_directory_keeps_the_originals_session_project_id.
- Control: with the original id forced (temporary `|| black_box(true)`, removed), the 3 new tests
  FAIL (37 passed, 3 failed; the other directory read Some(Plan) where None was expected).
- Checks after restore: `./x mine -p polybius` 0 diagnostics (whole build 0/0), `clippy-mine`
  0, `./x test -p polybius --lib chat_store` 40 passed 0 failed, whole polybius 238 passed 0
  failed (lib 123, agent_loop 62, approval 24, bash_tool 20, file_tools 3, home_file 3, tools 3).
- In THIS tree lane t3's compaction test does not reach the defect: its dirs slug to 85 and 83
  units and differ at unit 79 (common prefix 78). The long case is covered by the new tests.
- Deviations / residuals (pinned, the original shares all of these too):
  1. slugs <= 80 that are equal still share: `/w/a/b`, `/w/a-b`, `/w/a b`, `/W/A/B`, `/w/a/b/`
     are all `proj_w-a-b` (kept by the brief for ZCodium row compatibility);
  2. an 80-unit slug shaped `<63>_<16 hex>` equals a long directory's new id, since `_` and
     [0-9a-f] are in the slug alphabet; a separator outside it (e.g. `~` or `:`) would close it;
  3. empty slug: the original keys the mode row by bootstrap's `proj_default` and the rules by
     core's `proj_session`; polybius keys both by `proj_session` (pre-existing, not changed);
  4. long ids hash the full string, so case and trailing-slash variants of a LONG directory no
     longer share, while their short counterparts still do.
- Lane t3: no caller builds a project id for a setting by another route (REQUESTS.md note).

# Earlier briefs

## R27 (coordinator 13:55, the user's order): compaction setting -- DONE
chat_compact.rs: AutoCompact (Off, 75/80/90/95), threshold, guard at window - 1,000, decide_with_setting,
context_full_text. Interface and decisions: lanes/t2/REQUESTS.md R27. Checks: `./x mine -p polybius`
0 diagnostics, clippy-mine 0, `./x test -p polybius --lib chat_compact` 11 passed 0 failed (3 new).

## Brief 13 (lanes/t2/BRIEF-13.md): MCP stage 1 -- IN PROGRESS
- zc-core mcp/name.rs: DONE (toMcpToolName, part sanitizing, server-name match; P.name pinned).
- zc-core mcp/index.rs: DONE (mcp_tool_entries = registerMcpTools without registry,
  create_mcp_tool_entry, format_mcp_tool_result, serialize_mcp_tool_result = stage-1 text form +
  50,000-byte truncate budget, handler timeout race with the executor's texts, progress events,
  mcp_tool_presentation for rows). image_normalization.rs: as_data_url + payload only.
  app_tools.rs: not ported (MCP Apps). zc-core `--lib mcp::` 9 passed.
- zc-adapters mcp/timeout.rs, descriptor.rs, process_tree.rs: DONE (4 tests: kill sequence by
  real processes, SIGINT / SIGTERM at >=250 ms / SIGKILL at >=1,000 ms, group empty after).
- zc-adapters stdio_transport.rs (3 tests), index.rs (2 tests: the whole D2 run against a sh
  stand-in = 7 servers incl. bad/gone/slowstart/off/http, handshake bytes, call meta, progress,
  timeout cancel, crash + reconnect, unknown tool, list_changed, disconnect, close with 0 group
  members alive; sanitize pinned by lanes/t2/mcp_stderr_probe.ts): DONE. `--lib mcp::` 9 passed.
- R28 (coordinator 14:08): chat_store project_auto_compact / save_project_auto_compact + generic
  pub(crate) project_setting / save_project_setting (reused by MCP trust rows): DONE, 2 tests.
- chat_mcp.rs: DONE (McpServers::load = O1 files, legacy keys, zod-equal diagnostics, project
  cwd, last-project-file quirk, user shadows project, features.mcp; O2 WorkspaceServerQuestion /
  answer + chat_store trusted_workspace_servers / trust_workspace_server (row project/mcp/
  workspaceServers, sha-256 digest of type/command/args/envKeys/cwd from adapters
  stdio_declaration_digest); McpSession start/wait_ready/revision/tool_entries/tool_names/
  result_fields/status (untrusted while waiting)/questions/answer/command (/mcp texts)/
  sidebar_lines (original layout, en-US copy)/shut_down). 3 tests (C.* pins reproduced;
  whole session vs sh stand-in with scratch HOME + db, 0 server processes left; localeCompare
  pinned by bun). chat_store: failed parts keep `display` (T4.rows.part).
- bash_tool.rs `the_performance_field_of_a_bash_result_is_the_originals` adapted to lane t3's
  uncommitted R23 wiring (execute now takes the telemetry; the test reads outcome.fields.perf).
- Checks (14:4x): `./x mine` + `clippy-mine` 0 in polybius, zc-adapters, zc-core;
  zc-core `--lib mcp::` 9 passed; zc-adapters `--lib mcp::` 9 passed; polybius whole suite:
  lib 120 passed, other binaries 58+24+3+3+3 passed, bash_tool 20 passed after the adaptation.
- R26 (the screen's calls, lane t3) written in REQUESTS.md. STOP: report.
- Deviations: O2 (ask before workspace servers), O3 (initialize only, no discover sibling),
  O4 (image as stored text), O8 (clientInfo polybius), servers in their own process group,
  group members killed even after the leader died, http/sse = failed runtime_unavailable,
  handler-level timeout race, budget in the formatter, SDK 1.x error texts (unverified),
  sidebar/panel texts of O2 are new.

## Brief 12 (lanes/t2/BRIEF-12.md) part 1: R23 and R24 of lane t3 -- DONE
Checks: `ZC_LANE=t2 ./x test -p polybius --no-fail-fast`: 215 passed, 2 failed over 9 binaries
(lib 113, bash_tool 20, agent_loop 50+2: the 2 failures are lane t3's in-progress compaction
screen tests `compaction::a_failed_compact_command_draws_its_separator_row_and_ctrl_r_sends_it_again`
and `compaction::an_automatic_compaction_before_a_turn_and_three_failed_attempts`, agent_loop.rs
5869, a painted separator row; no lane t2 code on that path); `./x test -p zc-core`: 226 passed,
0 failed; clippy-mine polybius and zc-core: 0 findings; fmt-mine applied; no non-ASCII byte.
- R23 (Bash `performance`): zc-core bash.rs `bash_handler_with_telemetry(input, context,
  policy) -> (Value, Option<ToolExecutionTelemetry>)` (the handler body now returns the
  BashOutput with its perf; the entry's handler is unchanged). chat_tools_exec.rs: the Bash
  entry's handler keeps the perf in a thread-local slot keyed by tool call id;
  `take_handler_telemetry(call_id)` (= `readToolExecutionTelemetry(output)`, take once, empties
  the slot) and `tool_performance(handler, permission_wait_ms, total_ms) -> Option<Value>`
  (= `mergeToolExecutionTelemetry(read, { permissionWaitMs, totalMs })`, original key order:
  totalMs, permissionWaitMs, detail; `count` before `name`). Probe lanes/t2/perf_probe.ts
  (HOME=lanes/t2/scratch/perf-home, refuses otherwise): 10 commands + 1 control. Found: the
  original's command detail puts `count` BEFORE `name` (spread of classifySafeCommandIdentity);
  the contract struct (zc-contracts, not mine) serializes name first and bash_output.rs's own
  unit test pins the struct order; nothing saved depends on it (the store reads only exitCode).
  The perf exit code equals `output.exitCode` in all 10 rows (timeout 143 both; blank and
  background: none in both), so the store's fallback never disagreed.
  Test: tests/bash_tool.rs `the_performance_field_of_a_bash_result_is_the_originals`.
- R24: chat_store.rs `TurnRecorder::rewind_with_notice -> RewindAnswer { text, notice }`
  (`rewind` kept, returns `.text`, so lane t3's call site still compiles). Test
  `a_rewind_returns_the_notice_it_saved`. `/resume` and forks: pinned by
  lanes/t2/resume_list_probe.ts (original's TUI chain listSessionsForTui -> listZCodeSessions
  -> listSessions roots:true): 2 rows of 5 sessions (two roots of this directory; the fork, the
  subagent child and the other directory's root are left out), every meta `root`. The port's
  `list_sessions` (roots only) already does the same: nothing to change.

## Brief 12 part 2: DESIGN of MCP on the screen (nothing built; waits for the coordinator)
Probe: `HOME=$PWD/lanes/t2/scratch/mcp-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/mcp_probe.ts` (refuses unless HOME and os.homedir() are lanes/t2/scratch/mcp-home; every
config file, the workspace, the database are under lanes/t2/scratch/mcp/<stamp>). Stand-in server
lanes/t2/scratch/mcp-stand-in/server.ts (bun, newline-delimited JSON-RPC, logs spawns and every
message; sets full/small/bad, options --delay). Verified run: printout
lanes/t2/scratch/mcp-out/1796153034079.txt (254 lines) + .server.log (51 lines); earlier run
1796152936420 (358 lines) holds the four-mode run. Phases C (createConfig), P (pure: entry,
names, formatting, permission per mode, rules), A (createZCodeApp via the registry backed test
helper, scripted model, file database: T1 calls, T2 timeout, T3 crash, T4 Escape, `/mcp`,
modes, close).

### D1. Where servers are declared (pinned C.*)
- Files: user `~/.zcodium/cli/config.json` (`getDefaultConfigPath`), project files from the
  nearest directory holding `.git` (dir or file) down to the working directory, in each
  directory `zcode.json` then `.zcode/config.json` (no `.git` upward: the working directory
  only). Key `mcp.servers.<name>`; switch `features.mcp` (default true; `false` = no MCP port at
  all). No environment variable and no command line flag adds or removes a server (env/cli
  sources exist in resolveEffectiveMcpServers but the CLI fills neither). No CLI subcommand
  (`mcp add/list/remove` do not exist; the desktop app edits the files).
- Precedence by server name: project < user (user shadows project; order of keys = project's
  first, user-only after). QUIRK pinned: of several project files only the LAST discovered file's
  `mcp` object survives (mergeConfigs' `Object.assign` replaces `mcp` before its deep merge):
  in `<repo>/sub` the servers of `<repo>/zcode.json` and `<repo>/sub/zcode.json` were dropped,
  those of `<repo>/sub/.zcode/config.json` kept.
- Declaration (`schema.ts`, strict): stdio `{type, command (min 1), args?, cwd?, env?}`, http/sse
  `{type, url, headers?, oauth?}`; all: `alwaysLoad?, protocolVersion? (auto|legacy|2026-07-28),
  enabled?, timeoutMs? (positive)`. Normalized before parsing: `environment` -> `env`; `enable`
  -> `enabled` (false wins over `enabled: true`); `timeout`, `startup_timeout_sec` dropped; type
  `remote` -> `http`; no type + command -> `stdio`, + url -> `http`; `http_headers` -> `headers`.
  An invalid server is skipped with diagnostic `config_mcp_server_invalid` ("command: Invalid
  input: expected string, received undefined", path `mcp.servers.bad`), the rest load.
- Project stdio servers get `cwd` resolved against the file's base directory (the directory of
  `zcode.json`, the parent of `.zcode`), default `.`; user servers keep `cwd` as written and the
  adapter resolves a relative one against the session working directory; none = the working
  directory. Plugins add `plugin:<name>:...` servers from `.mcp.json`/manifest (the screen loads
  no plugins). `runtime-config.ts`: "workspace MCP works out of the box: project scope trusted by
  default and auto-connected" (`untrustedProjectMcpServers` stays empty).

### D2. Life of a connection (pinned A.*, T2-T4)
- Start: when the session runtime is created (agent-runtime.ts `startMcpStartup`), all servers in
  parallel; the first turn's first model request WAITS for every server to settle
  (`initializeMcp` in turn-loop.ts; probe: a server delayed 3,000 ms with timeoutMs 1,200 held T1
  to 1,101 ms after the probe's 300 ms wait). Status before: `connecting`.
- Spawn: command + args, cwd as D1, env = the app's whole environment (process env in the CLI;
  sanitized ZCODE_ runtime keys, proxy keys, PATH with the runtime's directory first) + SDK
  defaults (HOME, LOGNAME, PATH, SHELL, TERM, USER) + the declaration's `env` (probe: child saw
  MCP_PARENT_ONLY from the app env and MCP_PROBE_FLAG from the declaration), stderr piped (last
  4,000 chars kept for errors).
- Handshake (protocolVersion auto): FIRST a disposable sibling process gets `server/discover`
  (id `server-discover-probe-1`, `_meta` protocolVersion `2026-07-28`, clientInfo, capabilities),
  probe timeout min(5,000, timeoutMs/2) ms; a server answering -32601 is killed and a SECOND
  process gets `initialize` {protocolVersion `2025-11-25`, capabilities `{"extensions":
  {"io.modelcontextprotocol/ui":{"mimeTypes":["text/html;profile=mcp-app"]}}}`, clientInfo
  `{"name":"zcode","version":<app version>}`}, then `notifications/initialized`, `tools/list`.
  Every connect spawns 2 processes (12 pids for 5 connects + 1 reconnect in the run). Status
  `connected`, `protocolEra: "legacy"`. Server `instructions` are NOT put into any prompt.
- Timeouts (server `timeoutMs`, default 30,000): connect "MCP server <name> connection timed
  out after <ms>ms" (failureKind connection_timeout), list "MCP server <name> tool listing timed
  out after <ms>ms"; spawn failure "ENOENT: no such file or directory, posix_spawn '<cmd>'"
  (process_start_failed); a tools/list the SDK rejects fails the whole server ("Invalid result
  for tools/list: [...zod issues...]", probe `bad.tools`); `enabled: false` = status `disabled`,
  no spawn. A failed server is never retried automatically (only `/mcp connect`).
- Calls: a crash mid-call -> the model reads "Connection closed"; the next call reconnects once
  (new discover + initialize + tools/list) and runs (T3 "echo: after crash"). Timeout of a call:
  model reads "Tool execution timed out after <ms>ms", client sends `notifications/cancelled`
  {requestId, reason "Error: Tool execution timed out after 2000ms"}, the server keeps running.
  Escape: `notifications/cancelled` {requestId, reason "AbortError: The operation was aborted."},
  turn cancelled, part `status: error`, `error: "MCP tool <name> was cancelled"` (the next request
  carries that text as the result), server kept. `notifications/tools/list_changed` -> re-list
  at the next turn start only.
- Stop: app close (exit, `/new` = close the app and create a new one): per server process tree
  SIGINT (group and each pid), 250 ms, SIGTERM, 750 ms, SIGKILL, verify 250 ms (process-tree.ts);
  probe: 2 alive before close, 0 after 1.5 s. `/mcp disconnect` does the same for one server.

### D3. Tools (pinned P.entry.*, T1.req1)
- Name `mcp__<server>__<tool>`, each part: every char outside `[a-zA-Z0-9_-]` -> `_`, runs of
  `_` collapsed, empty -> `unknown` (`probe.two` -> `probe_two`, `make.image` -> `make_image`,
  `a b/c` -> `a_b_c`, a non-ASCII letter -> `_`).
- Offer order: the built-ins sorted, then the other built-ins in registration order, then MCP
  tools in server order (project servers first, then user) and the server's tools/list order
  (T1: ... ListModels, mcp__probe_two__echo, mcp__probe_two__slow, mcp__stand-in__echo, ...).
- Definition: description = the server's description; parameters = the server's inputSchema with
  `type: "object"` forced and `properties` replaced by `{}` when not an object; none ->
  `{"type":"object","properties":{},"additionalProperties":true}`. Tool search is OFF in the CLI
  (`--toolsearch-mode` default `off`, `toolSearchEnabled: false`): every MCP tool is sent whole
  although its metadata says `shouldDefer: true`.
- Entry: riskLevel low (readOnlyHint) / high (destructiveHint) / medium; sideEffectScope
  network; needsApproval; concurrentSafe = readOnly or idempotent; timeout = tool
  `_meta.timeoutMs` (clamped 1,000..1,800,000) else server timeoutMs else 30,000, no call
  override; cancellation text "MCP tool <name> was cancelled"; result budget 100,000 inline,
  50,000 model bytes, truncate head; permission reason "MCP tool <server>/<tool> executes
  through an external server".
- Result text (`formatMcpToolResult`): text blocks (empty dropped) joined by a blank line; image
  -> an image block to the model (stored output "...\n\n[Attached image/png: MCP image]" +
  artifact attachment); image without mimeType "[MCP image content omitted: unknown]"; audio
  "[MCP audio content omitted: <mime>]"; resource "MCP resource content:\n<JSON 2-space>"; other
  blocks as JSON; non-empty structuredContent appended "Structured content:\n<JSON>"; isError ->
  "MCP tool returned an error:\n<text>" unless `_meta["zcode/errorPresentation"] ==
  "message-only"`; over 50,000 bytes -> head + "\n\n[Tool output truncated by resultBudget:
  originalBytes=120000, maxModelBytes=50000, strategy=truncate]" (50,000 chars in all). Unknown
  tool name: "Tool not found: mcp__stand-in__nothere".
- tools/call `_meta`: trace_id, span_id, parent_span_id, session_id, turn_id, runtime_scope,
  workspace_path, workspace_key, client_mode, delivery_kind, `com.zcode/request-context` (the
  same ten), progressToken (a number); progress notifications become ToolCallProgress events.

### D4. Permissions (pinned P.decision.*, P.rule.*, T1.asked, MODE.*)
- build/edit: ask (`mode.build.sideEffect` "Tool has side effects and requires approval";
  destructive: `mode.build.highRisk` "High risk tools require explicit approval"). guarded and
  yolo: allow (`mode.yolo`), so the screen's yolo switch (= guarded) runs MCP tools unasked.
  plan: read-only ask `mode.build.sideEffect`; other ask `mode.plan.mcp` "Plan mode requires
  approval for MCP tools that are not read-only" with optionsPolicy `no-always-allow`;
  destructive deny `mode.plan.nonReadOnly`.
- Panel: Allow once / Always allow in this project / Deny; description = the permission reason.
  "Always allow" stores `{toolName: "mcp__<server>__<tool>"}` (one tool; rules `mcp__stand-in`,
  `mcp__stand-in__*`, `mcp` do not match). The screen's tool-wide project grant is the same.

### D5. Resources, prompts: the terminal program exposes neither (no prompts API in the adapter;
resources only for MCP Apps UI, no tool or command reads them).

### D6. Rows (pinned T1.rows.*, T4.rows.part)
Tool part: `state.title` = tool name, `state.output` = the model text, `state.metadata` =
`{schemaVersion 1, display: {kind "mcp_tool", serverName, toolName (raw: "make.image"),
description}, serialization {...}}`; an error part keeps `display` without serialization.
Tool usage row: side_effect_scope network, read_only from the hint, exit_code 0 on success,
output_bytes = returned bytes, truncated 1 for the cut result.

### D7. Screen (original TUI: tui/src/app-sidebar-mcp.tsx, app-mcp-status.ts; command center
handlers/mcp.ts)
- Sidebar section "MCP": `Servers   <connected>/<total> connected`, up to 5 rows `<status padded
  to 12> <name> <transport> <n tool|tools>` (+ an error line), "+<n> more"; "Loading MCP
  status...", "No MCP servers configured.", "MCP status unavailable."; polled every 5,000 ms
  (10,000 after an error).
- `/mcp`, `/mcp list|status`: "MCP servers:\n- <name>: <status> via <transport>; <n> tools
  (<error>)" sorted by name, or "No MCP servers configured."; `/mcp connect <s>` "MCP server <s>:
  connected via stdio; 2 tools." / "Unable to connect MCP server nope: MCP server is not
  configured: nope"; `/mcp disconnect <s>` "MCP server <s>: disconnected via stdio; 0 tools." /
  "MCP server is not connected: nope"; else "Usage: /mcp [list|status|connect <server>|disconnect
  <server>]". Help line "/mcp [list|status|connect|disconnect]  Show or manage MCP servers".
- Tool rows: no MCP-specific row in the TUI (the generic row of an unknown tool).

### D8. Smallest faithful first stage (proposal)
In: stdio servers from the original's own files (D1, incl. the last-project-file quirk and the
legacy normalization), connect at session start in parallel, first request waits, the legacy
handshake, tools offered whole (D3) and called with the screen's approval (D4), text results
(D3 formatting, 50,000-byte budget), timeouts/cancel/crash-reconnect as D2, `/mcp` (D7 texts),
the sidebar section, rows with `display` (D6), kill sequence on exit and `/new`.
Out (with reason): http/sse and OAuth (browser flow, callback listener, token store: a separate
stage); the `server/discover` sibling probe (decision O3); images to the model (the screen
sends no media: the stored text form instead, decision O4); elicitation, MCP Apps UI,
resources, plugins' servers, official/CUA servers, node_repl, tool search, telemetry.
Files: polybius `chat_mcp.rs` (NEW, coordinator: lib.rs + manifest); zc-adapters
`mcp/stdio_transport.rs`, `mcp/index.rs` (a stdio-only McpPort over zc-rt child pipes),
`mcp/descriptor.rs`, `mcp/timeout.rs`, `mcp/process_tree.rs`; zc-core `mcp/name.rs`,
`mcp/index.rs` (createMcpToolEntry, formatMcpToolResult); zc-adapters `config/schema.rs`,
`config/project_config_adapter.rs`, `config/config_factory.rs` (only the mcp part, or a reader
in chat_mcp.rs); zc-tui `app_sidebar_mcp.rs`, `app_mcp_status.rs`. ALL of these are on lane
t3's manifest today (and t1's); the contract `zc-contracts interfaces/mcp_port.rs` (McpPort
trait, McpServerConfig, McpToolDescriptor, McpToolCallResult) is ported (1,186 lines).
chat_mcp.rs functions: `McpServers::load(home, cwd) -> (servers, diagnostics)`;
`McpSession::start(servers, env, cwd) -> Arc<McpSession>` (spawns the connect threads);
`McpSession::wait_ready(cancel)`; `McpSession::tool_entries() -> Vec<ToolEntry>`;
`McpSession::status() -> Vec<(String, McpServerStatus)>`; `mcp_command(args) -> String`;
`McpSession::shut_down()`. Lane t3's calls: `ChatSession` holds `Option<Arc<McpSession>>`,
started at session creation; turn loop before the first request `wait_ready` then
`ChatTools::register` of each entry (after the built-ins and memory tools: decision O5); `/mcp`
in chat.rs; sidebar rows from `status()`; `shut_down` where `stop_background_tasks` runs and
on `/new`; `ToolResultFields::display` from the entry's presentation.

### D9. Open decisions (coordinator or user)
- O1 (user): which files the screen reads: the original's own only (`~/.zcodium/cli/config.json`,
  `zcode.json`, `.zcode/config.json`), or also other programs' declarations on the machine. The
  original reads no other program's file (no `.mcp.json` outside plugins, no `.claude*`).
- O2 (user): a server in a workspace file starts without asking (the original: yes, trusted by
  default) or only after a confirmation.
- O3: legacy `initialize` only (one process per connect) or the original's discover sibling
  (two processes per connect, byte-equal to the original).
- O4: images: stored text placeholder to the model (deviation) or image parts on the wire.
- O5: offer order of MCP tools relative to the screen's memory tools (not in the original).
- O6: ownership: move the D8 files from lane t3 to lane t2, or split (t2 adapters + core +
  chat_mcp.rs, t3 the screen calls, sidebar and `/mcp`).
- O7: the `_meta` sent with every call carries session id, turn id and workspace path to the
  server (faithful) or is trimmed.
- O8: clientInfo name/version: `zcode` and which version string.

## Brief 11 (lanes/t2/BRIEF-11.md): store rows, reopen, the screen's compact call -- DONE (STOP: report)
Checks: `ZC_LANE=t2 ./x test -p polybius`: 212 passed, 0 failed (9 binaries; lib 112, of which
12 compaction tests: 7 earlier chat_compact + `the_summary_stream_is_folded_as_the_original` +
chat_store `a_manual_compaction_is_written_and_reopened_as_the_original` (A3 rows field by
field), `an_automatic_compaction_keeps_the_last_round_and_a_rewind_before_it_is_file_only`
(B2 segment, parent, anchor 2 rounds, reopen kept items; A5 file_only), `skips_failures_and_
escape_are_written_as_the_original` (D1, D3, D6, B4), `a_compaction_left_running_reopens_
interrupted`); `./x clippy-mine -p polybius`: 0 findings; fmt applied; no non-ASCII byte.
Fixed while testing: `to_part` refused `compaction` parts (saving stopped); the timeline map
was keyed by operation instead of message id (wrong lastSummarizedMessageId). Test errors
corrected against the probe: a manual compaction's rows carry no `attempt` until it fails.
The call for the screen: lanes/t2/REQUESTS.md R23b part B (fills lane t3's
`chat_agent::compact(CompactCall) -> CompactOutcome`, commit 6b14733, with one call).
Deviations: (1) history order after a compaction = summary, kept round, reminders (core's
`buildPostCompactRuntimeEntries`); the original's request projection moves the agent listing
before a kept trailing prompt (B2 request order), the screen does not. (2) A failed save of the
summary stops saving (notice once) and the compaction stands; the original removes the rows and
fails it. (3) The usage row has no `variant` and its raw usage carries the screen's six keys
(as every screen usage row). (4) Recovery of a killed row patches the saved row (status, end,
replace, boundary ids) instead of rebuilding it from the current session facts. (5) An error
returned before the stream began counts as a setup failure (no non-streamed retry), the
original also exempts HTTP 404 there. Not verified: the endpoint model against a live server
(no rack, no tunnel); `EndpointSummaryModel` is exercised only through `SummaryStreamFold`.
Not built: fork changes (the probe's A5 fork copies up to the target prompt, which the existing
fork already does; no compaction rows are copied: not tested on a compacted session).
Probe: `ROWS_ONLY=1 HOME=$PWD/lanes/t2/scratch/compact-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/compact_probe.ts` (new mode of the old probe: phases A1-A4, B1-B4, E1-E2, C1-C2, D1-D6,
every new row of every table printed whole, JSON columns parsed). Verified run: printout
lanes/t2/scratch/compact-rows-out/1796142459513.txt (679 lines).
Pinned there (beyond Brief 6): timeline message parentID = latest conversation message at the
FIRST write (A3: the previous answer; B2: the prompt), no anchor, tokens without total, finish =
status; timeline part id `part_<partId>_timeline`; the turn's anchor lists the timeline,
summary and reminder ids and a completed compaction counts one round (B2 2 = 1 step + 1, E2 3,
C2 2, B4 failed 1); reminder rows: message+part metadata `{runtimeMessage, source, visibility}`,
no anchor, no top-level source; usage row id `usage_model_compact_<span16>_0`, query source
`compact`, no assistant/parent ids, one row per attempt (B4: 6 requests, 3 rows), Escape:
status cancelled + cancelledByUser (D6), D3 turn row error_type unknown_error/UNKNOWN_ERROR;
D1 (first input /compact) creates the session titled "/compact".
Code (built and tested, see Checks above):
- chat_store.rs: `TurnRecorder::{compact_command, compact_command_failed, latest_message_id,
  set_latest_message_id, trace_context, compact_preservable_messages, compact_timeline,
  compact_model_usage, compact_summary}`, `CompactReminderRow`, `CompactSummaryRows`,
  `CompactUsageEnd`; `load` -> `LoadedSession::compactions: Vec<RestoredCompaction {operation_id,
  item_index, status, trigger, attempt, max_attempts, reason, true_post_compact_token_count,
  summary: Option<RestoredSummary {content, kept: Vec<RestoredItem>, reminders}>}>` (the rows
  are NOT items: no new RestoredItem variant, lane t3's match stays whole); started/retrying rows
  recovered (completed when a summary exists, else interrupted) and rewritten; rewind
  `file_only` + the answer sentence when the checkpoint's message precedes the last boundary.
- chat_compact.rs: `ScreenEntry` (CompactRuntimeEntry/CompactPostEntry), `CompactJob`,
  `CompactReminders`, `CompactRows`, `Compacted`, `CompactFailure`, `compact(job, model, rows,
  progress, cancel)`, `EndpointSummaryModel` (CompactSummaryModel at the endpoint with the turn's
  ToolSet), `SummaryStreamFold` (applyCompactSummaryStreamEvent without provider boundaries).

## Brief 10 (lanes/t2/BRIEF-10.md): compaction stage 1 -- part 1 IN PROGRESS
Probes: `lanes/t2/compact_pure_probe.ts` (`./x js lanes/t2/compact_pure_probe.ts`, printout
lanes/t2/scratch/gen/pure-probe.txt, 66 lines: summary cleanup, read-file reminders, round
selection, overflow reselection, truncation, post entries) and `lanes/t2/gen_compact_prompt.ts`
(generates the three prompt constants from the original's source; control: they join to
`buildCompactPrompt(undefined)`, 5,977 units; printout lanes/t2/scratch/gen/compact_prompt_consts.rs.txt).
Piece 1a DONE (zc-core, `ZC_LANE=t2 ./x test -p zc-core compact`: 25 passed, 0 failed; clippy 0):
- compact/rounds.rs, policy.rs, manual.rs, prompt.rs, index.rs: whole files. Pinned: P.threshold
  (6 configs + 4 of compact-policy.test.ts), P.decide, P.estimate, P.prompt (5,977 units, two
  U+2014 as escapes, trailer 172, instructions +49), P.summaryMessage (497, one U+2014), format.*.
- runtime/helpers/compact_selection.rs (generic over trait `CompactRuntimeEntry`: role, prefix,
  attachment, provider messages, plain user; the error walk = `PromptTooLongCause { texts }`),
  compact.rs (phase/reason by trigger, failure reason, post entries via `CompactPostEntry::
  invalidated`), compact_post_reminders.rs (returns `PostCompactReminder {source, content}`),
  compact_preservation.rs (`select_persisted_compact_tail` over `PreservableMessage {id, role}`
  given by the caller; SYSTEM_REMINDER_PERSISTED_SOURCES copied: system-reminder/source.ts is
  not ported and not mine).
- Not ported (reason): microcompact.rs and helpers' maybeLocalMicrocompactRuntimeEntries (off in
  the original app); compact_media.rs (the screen sends no media); the truncation retry's logger.
- Deviation found while pinning: none in behaviour. Notes: `formatCompactSummary` replaces with an
  expression WITHOUT a group, so "$1" in a summary stays literal (probe format.* case).
Piece 1b DONE (zc-core runtime/methods; `./x test -p zc-core compact`: 37 passed, 0 failed;
clippy 0; fmt applied; no non-ASCII byte in any of the 12 files):
- compact_summary_model_request.rs: `CompactSummaryModel<M>` port (`stream_text` folds the stream
  and reports the original's stream checks + `committed_content_block`; `generate_text`), the
  fallback rule (no fallback on cancel, overflow, media, setup failure, committed content),
  `CompactRequestError` (message, chain messages, markers, gap texts, core type, retryable,
  cancelled, media, setup), and model-errors.ts' overflow rules (`is_model_context_exceeded_
  {error,marker,message}`; that file is not ported and not mine, so they live here).
- compact_active_helpers.rs: tool-use/empty-summary errors (`Box<CoreError>`), prompt-too-long
  error, finish-reason overflow (incl. empty `length` answer), `create_model_context_exceeded_
  finish_error` ("Model request exceeded the provider context window.").
- compact_active.rs: `compact_active_conversation(host, input, cancel)` over trait
  `CompactActiveHost<E>` (request messages, model, max output, timeline upsert, usage record,
  post reminders, summary entry, persisted tail, persist summary, latest message id, ids, time).
  Timeline payload = compact-persistence.ts `buildCompactTimelinePayload`. Tested with a scripted
  host: manual (all rounds, 12 request messages, boundary 9 summarized, kept 0), auto (keeps last
  round, attempts 1/3, willRetrigger), B4 (6 requests, started 1/3, retrying 2/3 and 3/3 with the
  reason, failed 3/3), D1 skip, D3 model error (2 requests), D4 tool call, D5 empty summary,
  summary overflow (manual marker; auto keeps 2 rounds, kept 4; 4 overflows -> "Conversation too
  long to compact automatically..."), cancel (before start: no row; during: interrupted + reason).
- Deviation (recorded): `preCompactDiscoveredTools` is always [] (no tool search on the screen);
  the error is `CompactActiveError::{Cancelled(reason), Failed(CompactFailureError)}`.
- Not ported (reason): methods/compact.ts (`executeManualCompact`, `autoCompactIfNeeded`,
  `reactiveCompactAfterContextExceeded`, the provider-usage token override): runtime glue over
  events and RuntimeMessageEntry; its decisions go into polybius chat_compact.rs (CompactPolicy)
  as designed. compact_persistence.rs (rows) and agent/compact_session.rs (reopen from the
  boundary): the screen's store is chat_store.rs, where part 2 puts them. compact_log_context.rs,
  context_usage_log_compact.rs (logging/telemetry), microcompact*.rs, compact_media.rs.
Piece 2a DONE (polybius; `./x test -p polybius`: 203 passed, 0 failed over 9 test binaries,
of which chat_compact 7; clippy 0; fmt applied):
- chat_compact.rs: `parse_compact_command` (TUI regex then core rule; P.parse 7 cases + 1),
  `context_window(option, n_ctx)`, `parse_context_window_option`, `auto_threshold(window,
  max_output)` with the D6.1 floor (8,192 -> 4,096; 40,000 -> 20,000; others = P.threshold),
  `compact_messages` (aisdk -> CompactModelMessage: one message per tool result, calls outside
  content, reasoning kept, no media), `provider_usage_override` / `context_tokens` (B2 measure
  970,012), `CompactPolicy` (`begin_turn`, `decide(DecideInput) -> Decision {compact, reason,
  tokens, threshold, rapid_refill_blocked}`, `record_success`, `record_failure`,
  `tool_batch_done`, `take_reactive_attempt`, `evaluate_rapid_refill`), `rapid_refill_error_text`,
  `request_error` / `is_context_overflow(message)` (P.overflow), `separator_row(status, attempt,
  max, command, width)` (CompactTimelineRow's arithmetic; labels copied from zc-i18n en-US because
  polybius does not depend on zc-i18n), status constants.
- Deviation found while porting: the original does NOT read the response body for the overflow
  rule (`responseBody` is no key it walks; probe P.overflow.badRequestOnly false), so
  `is_context_overflow` takes the error message only.
- chat_store.rs title (coordinator decision): `clean_generated_title` now accepts a title only
  when the answer holds the `{"title": ...}` object (bare or fenced, after `<think>` removal);
  else `None` (first-input title stays). The original's cleanup stays as
  `clean_generated_title_as_original` with its 35 pinned cases; the test also checks the screen
  rule on all 35 plus 2 more. Recorded deviation.
NOT BUILT yet (next piece, stopped here for context): the screen's `compact(...)` host
(`CompactActiveHost` over zc-aisdk stream/generate with the turn's tools, the screen's entry type
implementing `CompactRuntimeEntry`/`CompactPostEntry`, reminders: agent listing, plan file,
read-file state), chat_store.rs `TurnRecorder::compact_timeline`, `compact_summary`,
`ScreenStore::begin_compact_turn`, the boundary in `load` (+ recoverInterruptedCompactTimelines),
rewind `file_only` before a boundary, fork copying pre-compaction messages, the scratch-database
tests against probe rows (A3, B2, C2, A6, B4, D6), and R23b in full.


## Brief 6 (lanes/t2/BRIEF-6.md + update 09:32): context compaction -- DESIGN WRITTEN, STOPPED
Nothing is built. Probe `lanes/t2/compact_probe.ts` (`HOME=$PWD/lanes/t2/scratch/compact-home ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t2/compact_probe.ts`; refuses unless HOME, os.homedir() and
the workspace are under lanes/t2/scratch; real bootstrap app, scripted model, real file db, a
logger keeping the `compact.*` events; printout masked to lanes/t2/scratch/compact-out/<stamp>.txt).
Verified run: stamp 1796139724167 (1,035 lines, 529 entries; 5 thrown, all expected: C3, D3-D6).
Part P runs the original's pure functions; A manual `/compact` + rewind + fork + reopen; B auto
before a turn (provider usage) + auto failing 3 times; E auto mid-turn; C endpoint overflow
(llama.cpp's error text); D nothing to compact, failures, Escape, `/compact` twice; F todos and plan
mode. The test registry's model: window 1,000,000, output max 1,000,000 -> threshold 966,000, so an
answer with usage 970,000 triggers.

### Pinned: the two mechanisms and their difference
- Microcompaction: replaces the CONTENT of older tool results (Read, Bash, Grep, Glob, WebFetch,
  WebSearch, Edit, Write, ApplyPatch; not error results, not media) by "[Old tool result content
  cleared]", keeping the newest 5 tool batches, when idle > 60 min since the last answer or the
  estimate >= min(floor(0.9 x threshold), threshold - 2,000) (153,720 for 204,800; P.threshold),
  and only if >= 256 tokens are saved; no model call, no summary. OFF in the original app: on only
  when `config.compact.microcompact.enabled === true`, which nothing sets; every request of every
  run logs `compact.micro.skipped` reason `disabled`.
- Full compaction: one model request writes a summary; the history the model sees is replaced by
  the context prefix + summary + (auto/reactive only) the last round kept verbatim + reminders.

### Pinned: triggers
- Threshold (P.threshold) = max(0, W - min(min(O, 21,000), W) - 13,000), W = the model's window
  (200,000 when unknown), O = the model's output max (32,000 when unknown): 204,800 -> 170,800;
  204,800 with O 4,096 -> 187,704; unknown -> 166,000; 8,192 -> 0 (compacts before every request
  once 2 rounds exist).
- Measure (B2 log `compact.auto.started`): tokenSource provider_usage = input + output tokens of
  the latest committed answer (970,000 + 7 = 970,007) + estimate of the messages after it (+5) =
  970,012 >= 966,000. Without such usage (right after a compaction; C2 next check) the estimate:
  sum over messages of ceil(chars / 3), reasoning and tool-call name + JSON input counted
  (P.estimate: 30 chars -> 10).
- Checked before EVERY model request: step 0 phase pre_request (B2: sequence `summary main`),
  later steps mid_turn (E2: `main summary main main`). Needs >= 2 assistant-started rounds and one
  assistant message outside the context prefix (D1 fresh session: "Context is up to date; no
  compression needed"; the same check makes `/compact` right after a compaction a skip, D7.again),
  and < 3 consecutive failures (P.decide.breaker). Rapid refill (code): the 3rd compaction in a row
  with fewer than 3 tool batches since the previous one fails the turn with "Autocompact stopped
  because the context refilled within fewer than 3 tool turns after compaction 3 times in a row. A
  file or tool output may be too large. Read it in smaller chunks, or start a new session."
- Manual (P.parse): the core takes trimmed "/compact" or "/compact " + instructions (trimmed;
  empty = none). The TUI maps `/^\/(?:compact|compress)(?:\s+([\s\S]*))?$/iu` to "/compact <instr>"
  first, so "/COMPACT", "/compact\tfoo", "/compress keep it short" work there; "/compactx" is a
  prompt. Its own turn: answer "Compacted" (A3) or "Context is up to date; no compression
  needed" (D1); the command text is NOT a message row (input_history row only).
- Overflow (P.overflow, C2): llama.cpp's HTTP 400 "request (N tokens) exceeds the available
  context size (M tokens), try increasing it" is recognized (message holds "context"+"exceed"); a
  bare "Bad Request" is not. Reactive compaction once per model step, then the same request again
  (C2 `main summary main` -> "Three."). A second overflow in that step fails the turn: "Model
  request exceeded the provider context window." (type model_context_exceeded, C3).

### Pinned: the summary request
- Messages: the same leading messages as a turn request (system prompt, skills listing, agentsMd
  context), the selected rounds, then a user message `buildCompactPrompt` (5,977 UTF-16 units, two
  U+2014; instructions add "\n\nAdditional Instructions:\n" + the instructions before the 172-unit
  trailer, P.prompt). Selection: manual = ALL rounds (A3: 15 messages); auto and reactive keep the
  last assistant-started round out of the summary (B2 kept [answer "Read done.", prompt "Continue
  please"]; E2 kept [Read call, its result]; C2 kept [answer "Two.", prompt "Third"]).
- Tools: the turn's whole tool list (28 in the probe), toolSearchEnabled false; options
  {maxOutputTokens 20,000, reasoningLevel = the turn's}. (A normal request's maxOutputTokens is
  window - estimate - 1,000: A4 992,911.)
- Transport (code + D3/B4 logs): streamed first; on a stream failure one non-streamed retry (log
  `compact.summary.stream_to_non_stream_fallback`) unless cancelled, overflow, media, an HTTP setup
  rejection, or content already committed.
- Auto: up to 3 attempts (B4: 6 summary requests = 3 x (stream + fallback), timeline `retrying`
  2/3 and 3/3, then `failed` reason "summary endpoint down"); the turn then GOES ON with the
  uncompacted history ("B4 done anyway."), failure count 1.
- Manual failures fail the command turn with "Compact failed" (type unknown_error): model error
  (D3), a tool call in the answer (D4; code text "Tool use is not allowed during compaction"),
  empty summary (D5; code text "Failed to generate compact summary"); the timeline row keeps the
  real reason (D3 "summary endpoint down"). Escape (D6): "Turn was cancelled.", timeline
  `interrupted` reason "user escape".
- The summary request itself overflowing (code): auto/reactive keep one more recent round per
  retry (llama.cpp's text has no "N tokens > M" gap); manual drops the oldest 20% of rounds per
  retry (marker "[earlier conversation truncated for compaction retry]"), at most 3 times, then
  "Conversation too long to compact automatically. Try /compact again after narrowing the active
  context."

### Pinned: the conversation after
- A4 (after manual): prefix + summary message + the FULL agent listing again + one read-file
  reminder per recently Read file ("Called the Read tool with the following input:
  {"file_path":"..."}\nResult of calling the Read tool:\n<n>\t<line>..."; newest 5, each <= 5,000
  approx tokens, 50,000 total, else "Note: <path> was read before the last conversation was
  summarized, but the contents are too large to include. Use Read tool if you need to access it.")
  + the new prompt. B2 order: summary, kept "Read done.", agent listing, kept "Continue please",
  read-file reminder. E2: summary, kept Read call + result, agent listing. C2: summary, "Two.",
  agent listing, "Third". C3: an earlier summary is summarized like any user message.
- Summary message (P.summaryMessage, 497 units, one U+2014): "This session is being continued from
  a previous conversation that ran out of context. The summary below covers the earlier portion of
  the conversation.\n\n" + formatCompactSummary (first <analysis>..</analysis> removed,
  "<summary>x</summary>" -> "Summary:\n" + x trimmed, blank-line runs collapsed, trimmed) +
  "\nContinue the conversation from where it left off without asking ...".
- Plan mode: the full plan-mode reminder follows (F3.m7). Todos stay (store); no todo reminder
  right after (the rule counts turns over the compacted entries). Read-file state is cleared and
  project memory recall reset (code). An approved plan file `<workspace>/.zcode/plans/plan-<session
  >.md` returns as a `plan_file_reference` reminder (code; ported: helpers/plan_file_continuity.rs).
  Media: only stripped on a media-too-large retry (the screen sends none).
- Meter: the result's projection.contextUsed = truePostCompactTokenCount after a compaction (A3
  6,085; F2 6,012); after the next answer its input + output (16).

### Pinned: the store and reopen
- A3 (manual) writes: a timeline assistant message (semantics timeline_event, providerVisibility
  hidden) with parts `timeline` {timelineType context_compaction, display separator, status,
  operationId cmp_<uuid>, trigger, phase, compactReason, boundaryId, summaryMessageId, pre/post/
  truePost token counts, attempt, maxAttempts, reason, time} and `compaction` {auto, trigger,
  phase, compactReason, operationId, timelineStatus, timelineDisplay, replace, ..., tail_start_id},
  written `started` and rewritten (same ids) `completed`/`skipped`/`failed`/`interrupted`; the
  summary user message (summary {title "Compact summary", body = formatted summary, diffs []},
  semantics compact_summary, uiVisibility hidden, providerVisibility visible) + synthetic text part
  (the summary message) + `compaction` part with compactBoundary {boundaryId compact_<uuid>,
  preCompactDiscoveredTools [], trigger manual, phase standalone_turn, compactReason
  user_requested, summarySource model, preCompactTokenCount 6,013, postCompactTokenCount 940 (=
  the summary answer's total tokens), truePostCompactTokenCount 6,085, summarizedMessageCount 9,
  keptMessageCount 0, lastSummarizedMessageId, summaryMessageIds, customInstructions true, traceId,
  turnId}; one message per reminder. Delta: message +4, part +6, model_usage +1, turn_usage +1,
  input_history +1, NO session_entry. Skip (D1): the timeline message only. Failure (D3): timeline
  message + model_usage.
- Reopen (A6): the model gets prefix + summary + its reminders + everything after the boundary;
  nothing before it (agent/compact-session.ts: from the boundary message on, a kept segment
  head..tail inserted after the anchor).
- Rewind after (A5): a checkpoint before the boundary -> answer "Rewound workspace to checkpoint
  <id>: restored 1 file. Workspace files were restored; conversation history stayed at the
  compacted context." and notice line "strategy: file_only" (contracts rewind evaluateRewindTarget:
  target covered by a compaction). Fork from it copies the ORIGINAL pre-compaction messages up to
  the target prompt (A5.fork.messages: user_prompt, timeline_event, fork_notice).
- Subagent children (code, runtime/methods/subagent.ts:277): the child runtime config has no
  `compact` key, so a child auto- and reactive-compacts with the same policy and its model's
  window, rows in the child session; a child has no `/compact`.

### Design: the smallest faithful first stage (proposal)
Manual `/compact [instructions]` (+ the TUI's `/compress` mapping), automatic before every request
(pre_request and mid_turn), reactive on the endpoint's overflow error, the original's rows,
reopen from the boundary, rewind `file_only` after a boundary, the separator row, status texts and
meter; children through the same loop. The window is the endpoint's `meta.n_ctx`
(`Conversation::context_window`, llama.cpp slot n_ctx), else 200,000; O = `--max-tokens` else
32,000 (so 170,800 on the user's 204,800 server).
- zc-core (pure ports, tested against the probe): compact/policy.rs, manual.rs, prompt.rs,
  rounds.rs (owned by t1/t3 today: request R23a), runtime/helpers/compact_selection.rs,
  compact_post_reminders.rs, compact_preservation.rs, compact.rs (mine).
- `crates/polybius/src/chat_compact.rs` (lane t2) offers:
  `parse_compact_command(line) -> Option<Option<String>>` (the TUI regex, then the core rule);
  `auto_threshold(window: Option<u64>, max_output: Option<u64>) -> u64`;
  `context_tokens(history: &[ModelMessage], last_answer: Option<LastUsage>) -> TokenCount`;
  `CompactPolicy` (per ChatSession: consecutive failures, rapid-refill tracking; `decide(..) ->
  Decision {compact, reason, tokens, threshold}`, `record_success`, `record_failure`,
  `tool_batch_done`); `is_context_overflow(error_text) -> bool`;
  `compact(job: CompactJob, port: &dyn SummaryPort, progress: &mut dyn FnMut(TimelineChange),
  cancel) -> Result<Compacted, CompactFailure>` (selection by trigger, prompt, the summary request
  with the turn's tools, 20,000 output, stream then non-stream fallback, auto 3 attempts, overflow
  reselection, tool-call/empty checks, the new history = summary message + kept round + reminders,
  boundary payload and token counts); `separator_row(status, width) -> String` (the original's
  dashes, labels from zc-i18n en_us.rs:314-354).
- chat_store.rs (lane t2): `TurnRecorder::compact_timeline(&TimelineState)` (upsert of the
  timeline message), `TurnRecorder::compact_summary(&Compacted)` (summary + text + compaction part
  + reminder messages in one transaction), `ScreenStore::begin_compact_turn(session, command)`
  (input_history, turn_usage, lastOutcome; no message for the command); `load` ->
  `RestoredItem::Compaction {..}` and the model history from the last boundary (a started/retrying
  row left by a killed screen read as interrupted, recoverInterruptedCompactTimelines);
  `rewind` -> strategy `file_only` + the extra answer sentence when the target precedes the
  boundary (today fixed `active_chain`, chat_store.rs:57/4269/4300); fork copies compaction parts.
- Lane t3 (R23): `/compact`, `/compress` in chat.rs (queued like a prompt while a turn runs);
  chat_agent::turn_loop calls `CompactPolicy::decide` before every request and `compact` when
  told, reactive on `is_context_overflow` once per step; chat_state.rs `Item::Compaction` (drawn as
  the separator row; `history_messages` starts at the last completed one) and a mid-turn marker in
  chat_parts.rs PartList; reminder history and read state reset; chat_view.rs status texts
  ("Compressing context...", "Conversation compacted.", "Context compression failed.") and the
  meter = truePostCompactTokenCount until the next answer.
Out of the first stage: microcompaction (off in the original app, no visible effect), tool-search
announcement and discovered tools (no ToolSearch/DeferredToolCall on the screen), media stripping
(no media), session_memory/partial triggers and goal compaction (not reachable from `/compact`),
telemetry and log events, the v4 projection's own 200,000 window (the screen shows n_ctx).
Size of the original involved (TS lines): policy 160, manual 166, prompt 165, rounds 35,
compact-selection 419, compact-post-reminders 126, compact-preservation 59, helpers/compact 188,
compact-active 783, compact-active-helpers 128, compact-summary-model-request 429,
compact-persistence 381, compact-session 87, methods/compact 468 (runtime glue mostly).

### Decisions for the coordinator
- D6.1 Window: n_ctx of `/v1/models` (slot n_ctx), else 200,000; a `--context-window` flag?
  Windows below 34,000 give threshold 0 (compaction before every request): keep the original's
  arithmetic or floor it.
- D6.2 Tools in the summary request: the original sends the turn's whole set (a call fails the
  compaction). Keep (same request prefix, so llama.cpp can reuse the slot's cached prompt: my
  inference, not measured) or send none.
- D6.3 Summary transport: streamed with one non-streamed fallback (original) or streamed only.
- D6.4 Overflow reselection/truncation of the summary request in stage 1 (recommended: a reactive
  compaction's summary request carries almost the same history and overflows too without it).
- D6.5 Mid-turn compaction in stage 1 (recommended; needs the PartList marker of lane t3).
- D6.6 "Ctrl-R to retry /compact" on a failed or interrupted row: bind Ctrl-R, or show the text
  only, or drop the suffix.
- D6.7 Reopened transcript: draw the turns before the boundary (the model does not get them) or
  start the transcript at the separator.
- D6.8 Ownership: zc-core compact/{policy,manual,prompt,rounds,index}.rs (t1/t3 lists) and
  zc-tui app_compact_timeline.rs (t3 list) to lane t2, or lane t3 ports them.
- D6.9 The original caps every normal request's output at window - estimate - 1,000 (A4); the
  screen sends no cap unless `--max-tokens`. Not compaction; leave as it is?

### Code reading (kept; superseded where the pins above differ)
- Policy (code, core/src/compact/policy.ts): window = model.properties.contextWindow, else
  DEFAULT_COMPACT_CONTEXT_WINDOW 200_000; output reserve = min(maxOutputTokens ?? 32_000, 21_000)
  where maxOutputTokens = resolveNormalRequestMaxOutputTokens(model max) = model max else 32_000;
  effective = window - reserve; threshold = effective - AUTOCOMPACT_BUFFER_TOKENS 13_000.
  For a 204,800 window: 204_800 - 21_000 - 13_000 = 170_800. Compact when tokenCount >= threshold,
  enough messages (>= 2 assistant-started rounds after dropping system and `<system-reminder>`
  user messages, and one assistant), and consecutive failures < 3 (circuit breaker).
- Token count (code): the latest committed assistant's provider usage (contextUsageTokens ??
  inputTokens) + estimate of the messages after it; else estimate = sum over messages of
  ceil(chars / 3) (ESTIMATED_TOKEN_CHAR_DIVISOR 3; reasoning text counted; tool call name + JSON
  input counted).
- Microcompaction (code, compact/microcompact.ts, runtime/methods/microcompact.ts): replaces old
  tool results of Read, Bash, Grep, Glob, WebFetch, WebSearch, Edit, Write, ApplyPatch with the
  text "[Old tool result content cleared]", keeping the newest 5 groups; OFF unless
  `config.compact.microcompact.enabled === true` (the bootstrap app never sets `compact`).
- Where (code, turn-loop.ts:83-121): before EVERY model request of a turn: microcompactIfNeeded,
  then autoCompactIfNeeded (phase pre_request at step 0, mid_turn later). Rapid-refill breaker
  (turn-loop-state.ts): a compaction fewer than 3 completed tool batches after the previous one
  counts; the 3rd such in a row throws "Autocompact stopped because the context refilled within
  fewer than 3 tool turns after compaction 3 times in a row. A file or tool output may be too
  large. Read it in smaller chunks, or start a new session." Auto: up to 3 attempts of the
  summary request (retry on a retryable error), timeline status `retrying`.
- Reactive (code, turn-model-step.ts:821): a model request failing with a context-exceeded error
  (markers context_exceeded, context_length_exceeded, context_window_exceeded,
  model_context_window_exceeded, prompt_too_long, model_context_exceeded; or a message holding
  "context"+"exceed", "context"+"too long", "prompt"+"too long"; or finish reason with such a
  marker) compacts once per model step (trigger reactive) and retries the request. llama.cpp
  (desktop source f5b9bd3, server-context.cpp:3136) answers HTTP 400 type
  exceed_context_size_error "request (N tokens) exceeds the available context size (M tokens),
  try increasing it": matched by the message rule; its form has no "N tokens > M" so no token gap.
  llama.cpp `/v1/models` meta.n_ctx = slot_n_ctx (server-context.cpp:5064): what the screen reads.
- `/compact [instructions]` (code, runtime/helpers/commands.ts): trimmed input "/compact" or
  starting "/compact " (instructions trimmed, empty = none); the TUI also maps `/compress`
  (app-compact-timeline.ts, case-insensitive). Manual = one attempt, phase standalone_turn,
  reason user_requested, its own turn (input model-only).
- Summary request (code, compact-active.ts): messages = context prefix + the selected rounds +
  a user message `buildCompactPrompt(instructions)` (NO_TOOLS_PREAMBLE + BASE_COMPACT_PROMPT +
  "\n\nAdditional Instructions:\n<instr>" + NO_TOOLS_TRAILER, prompt.ts, holds U+2014); tools sent
  = the turn's tools minus ToolSearch/DeferredToolCall when tool search is off (none if > 100);
  output limit min(model max ?? 32_000, 20_000, model max); a tool call in the answer fails it
  ("Tool use is not allowed during compaction"); empty summary fails ("Failed to generate compact
  summary", retryable). Selection (compact-selection.ts): manual summarizes ALL rounds, auto and
  reactive keep the last assistant-started round verbatim (when there are 2 or more).
- After (code): history = context prefix + summary user message ("This session is being
  continued from a previous conversation that ran out of context. The summary below covers the
  earlier portion of the conversation.\n\n" + formatted summary (analysis removed, "<summary>..."
  -> "Summary:\n...") + "\nContinue the conversation from where it left off without asking ...")
  + preserved round + reminders: agent listing, approved plan file, up to 5 recently Read files
  (<= 5,000 approx tokens each, 50,000 total, else a "Note: <path> was read before ..." line),
  tool-search announcement. readFileState cleared; project memory recall reset.
- Store (code, compact-persistence.ts): user message (summary {title "Compact summary", body},
  semantics kind compact_summary, uiVisibility hidden, providerVisibility visible) + text part
  (synthetic) + `compaction` part with `compactBoundary`; reminder messages; an assistant
  timeline message (timelineType context_compaction, status started -> completed/skipped/failed/
  interrupted) with its own `compaction` part. Reopen (agent/compact-session.ts): messages from
  the last boundary message on, the preserved segment (head..tail ids) inserted after it.
- TUI (code, i18n en-US + app-transcript-components.tsx): one separator row
  `-----  <label>  -----` with labels "Compressing context", "Retrying context compression (a/m)",
  "Context compressed", "Context is up to date; no compression needed", "Context compression
  failed", "Context compression interrupted", plus " | Ctrl-R to retry /compact" when failed or
  interrupted; status texts "Compressing context...", "Conversation compacted.", "Context
  compression failed.". zc-i18n already holds these texts (en_us.rs:314-354).

## Brief 9 (lanes/t2/BRIEF-9.md), part 1: the three small pieces -- BUILT, tested
Checks 2026-12-01: fmt-mine clean; clippy-mine -p polybius 0 findings; mine -p polybius 0 errors
0 warnings (whole build); ./x test -p polybius: lib 97 (chat_store 28: 25 before + 3 new),
agent_loop 30, approval 23, bash_tool 19, file_tools 3, home_file 3, tools 3 = 178 passed, 0 failed.
- Counter (coordinator's decision, recorded deviation): `ScreenStore::open` raises the process-wide
  `runtime_command_<n>` sequence to the ledger's highest `<n>` (`raise_runtime_command_sequence`,
  read-only query, best effort). Test `the_runtime_command_counter_counts_on_after_the_ledger` (two
  opens of one scratch db: the second run's id is above the first run's row, both rows kept).
- R17b store side: `ToolResultFields { serialization, display, read_file_state, perf }` (all
  `Option<Value>`, the original's shapes) and `TurnRecorder::tool_settled_with(call, result, &fields)`
  (`tool_settled` = no fields, unchanged). Part metadata = tool-part-metadata.ts
  `completedToolPartMetadata`: `schemaVersion`, `display`, `serialization` (rebuilt: truncated,
  originalBytes, returnedBytes, budgetStrategy, artifactPath when truthy), `readFileState`; usage:
  output_bytes = returnedBytes, truncated, exit_code = perf.detail.command.exitCode (turn-tool-usage.ts,
  usage-observability.ts). Restore: `RestoredTool::{display, read_file_state}`,
  `LoadedSession::read_file_states()`. `RestoredPart::Tool` now holds `Box<RestoredTool>` (clippy
  large_enum_variant; field access in chat_state.rs and agent_loop.rs unchanged, both compile and
  pass). Test `result_fields_are_saved_and_restored_as_the_original` (the inventory's Read row and
  second Bash row byte-equal with a placeholder path; usage rows; restore).
  Finding: the inventory run has NO `display` in any completed part (Write included): the
  original's Write/Edit result carries no display in that harness; only MCP results build one in
  tool-part-metadata.ts. `perf` is read from `result.performance` (the R17b name is kept).
- Queued prompts: `ScreenStore::admit_queued_prompt(session, running_turn_id, text) -> ledger id`
  (`pending_<turn id>_<n>`, n per session in this run from 1; row sendText|queue|{text}|admitted),
  `TurnRecorder::turn_id()`, `TurnRecorder::queued_prompt(facts, text, ledger_id)` (the prompt
  message + part written with the promotion in one transaction, `promote_session_input`),
  `ScreenStore::settle_queued_prompt(session, id, QueuedPromptEnd)` (UserRemoved =
  cancelled/user_removed, TurnCancelled = cancelled/turn_cancelled, TurnFailed =
  cancelled/turn_failed, SessionResumed = discarded/session_resumed); `load` already sweeps rows left
  admitted. Test `queued_prompts_go_through_the_session_input_ledger_as_the_original`.
  Pinned: inventory rows P6/P13 (ids, kind, delivery, payload, sequences, resume sweep);
  steering.ts/events.ts for the reasons (code reading, not run). Deviation: the original's TUI
  queue promotes through its v4 protocol layer, whose prompt row carries `metadata.inputIntent` and
  an anchor `sourceCommandId`; not pinned, not written (the screen has no intent object).
  "Back into the input box" is the original's `user_removed` = status `cancelled`, not `discarded`.

## Brief 9, part 2 build (coordinator 09:17: D9.1-D9.4 decided) -- BUILT, tested (STOP: report)
Checks 2026-12-01: fmt-mine clean; clippy-mine 0 findings in zc-core and polybius; mine 0 errors
0 warnings (whole build); zc-core lib 191 passed (5 new); polybius 185 passed, 0 failed (lib 100:
chat_store 31 = 28 + 3 new: `checkpoints_are_taken_listed_and_rewound_as_the_original_with_the_d93_check`,
`a_fork_copies_the_conversation_and_restores_the_file_as_the_original_with_the_d93_check`,
`a_subagent_response_is_saved_and_reopened`). Every test file and snapshot is in a scratch root
beside the test executable (`chat_store_scratch/<name>-<pid>-<ms>/{cli/db,cli/artifacts,project}`).
- Fork (`ScreenStore::fork_from_checkpoint(facts, target)`): the probe's rows (session row, 1
  entry, copied messages with forkOrigin and mapped parentID, `session_fork` timeline part with
  the original's part id form, fork_notice with the original's `runtimeMessage.source`
  `rewind_notice`), D9.3 refusal named in the answer; restoredFileCount counts restored files only.
- Lane t3's R21: `TurnRecorder::subagent_message(facts, text, &SubagentMessageIds, mid_turn)`;
  shapes from the original's code (synthetic-notice-metadata.ts, runtime-reminders.ts,
  projection-anchor.ts), NOT run on the original (a probe needs a background subagent answering
  with RespondToCoordinator; not done for context). Idle form reopens as a reply starting with its
  reminder (no new RestoredItem: it would break chat_state.rs's exhaustive match).
- The six other skeletons (rewind.rs, rewind_message.rs, session_fork.rs, stable_fork_boundary.rs,
  file_rewind.rs, workspace_checkpoints.rs) now name what is built where and what is not ported.
- zc-core done, tested (5 tests): `runtime/helpers/rewind.rs` (candidate, artifact text byte-equal
  to the inventory's Write artifact, selection, notice bodies, unavailable answers),
  `runtime/methods/workspace_fork.rs` (`checkpoint_after_state`, `matches_checkpoint`,
  `restore_workspace_checkpoint_files` with the D9.3 refusal), `runtime/methods/
  workspace_checkpoint_persistence.rs` (entry id and data, read back). Texts compared instead of
  SHA-256 hashes (zc-core has no SHA-256 dependency; equal texts = equal hashes).
- chat_store.rs (written, compiles in my files): `session_artifact_root(db_path)` (D9.1:
  `<root>/cli/artifacts` for `<root>/cli/db/db.sqlite`, else `artifacts` beside the db),
  `ScreenStore::{artifact_root, list_checkpoints, rewind_status, snapshot_usage}` (D9.2, read
  only), `TurnRecorder::workspace_checkpoint(&result)` (after tool_settled of a Write/Edit),
  `TurnRecorder::rewind(facts, target)` (inside the command's own turn), `refused_file_text`.
  Test `checkpoints_are_taken_listed_and_rewound_as_the_original_with_the_d93_check` written.
  Entry `sequenceNumber` = the session's checkpoint count + 1 (no event log; deviation).

## Brief 9, part 2: checkpoints, rewind, fork -- PINNED, design STOPPED for the coordinator
Nothing of part 2 is built: the design writes outside the scratch area (the user's data directory
and project files), so by the brief it is reported first. Probe `lanes/t2/checkpoint_probe.ts`
(`HOME=$PWD/lanes/t2/scratch/checkpoint-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/checkpoint_probe.ts`; refuses unless HOME, os.homedir() and the workspace are under
lanes/t2/scratch; real bootstrap app, scripted model, real file db; printout masked to
lanes/t2/scratch/checkpoint-out/<stamp>.txt). Verified run: stamp 1796137418613 (89 lines).
Scenario: a.txt "alpha\n", b.txt "beta\n"; turn 1 Read a, Edit a (alpha->ALPHA) + Write made.txt
"one\n"; turn 2 Read b, Write b "BETA\n"; list; bare `/rewind`; `/rewind <Edit a>`; user edits
made.txt then `/rewind <Write made>`; `/rewind checkpoint_nope`; fork from turn 2's checkpoint.
What a checkpoint is (tools.ts `emitFileMutationCheckpoint`, helpers/rewind.ts):
- ONE per successful file-mutation call (output has `filePath`, an array `structuredPatch`, and
  `originalFile` string or null: Write and Edit in the run; any other tool whose output has that
  shape, not checked), taken right after the call; Read and Bash take none. 3 calls -> 3
  checkpoints, 3 artifacts.
- Snapshot = a tool-result artifact FILE `<storage.dir>/cli/artifacts/<session id>/<call id>-
  tool-result-<uuid>.json` (create-app.ts:371; storage.dir = `~/.zcodium` for the real app),
  content type `application/vnd.zcode.workspace-checkpoint+json`, `JSON.stringify(artifact, null,
  2)`: `{createdAt, files:[{afterContent?, afterContentLength?, beforeContent, existedBefore, path,
  structuredPatch}], kind:"workspace_file_before_change", toolCallId, toolName, version:1}`;
  afterContent only when the output has `content` (Write yes, Edit no). Sizes in the run: 598
  (Edit, 6-byte file), 461 (Write new), 660 (Write overwrite). Each holds the WHOLE file before the
  change (and after, for Write). NOTHING deletes them (retention "session" is a label; no pruning
  code in adapters/storage): they grow with every Write/Edit for ever.
- Entry row: `session_entry` id `workspace-checkpoint:<event uuid>`, type
  `runtime/workspace_checkpoint`, data `{eventId, payload:{checkpointId:"checkpoint_<uuid>",
  messageId, targetMessageId (= the turn's USER PROMPT message), toolMessageId (the step's
  assistant message), scope:"workspace", snapshotRef, diffRef (= snapshotRef, the
  `zcode-artifact://<session>/<artifact id>` uri), fileCount:1}, sequenceNumber, traceId, turnId}`.
- `listCheckpoints({limit:50})`: newest first, `{checkpointId, createdAt, diffRef, fileCount,
  messageId, targetMessageId, toolMessageId, preview (the target prompt's text), scope,
  snapshotRef}`. `/rewind` and `/fork` without argument open a selection of these in the TUI
  (selections.ts: "Rewind To Checkpoint", "No workspace checkpoints are available yet.").
What `/rewind <checkpointId>` does (rewind.ts `rewindWorkspaceToCheckpoint`, workspace-fork.ts
`restoreWorkspaceCheckpointFiles`):
- restores ONLY that checkpoint's file: `existedBefore` false or beforeContent null -> the file is
  DELETED (missingOk); else beforeContent is written back (atomic, parents created). No conflict
  check: made.txt edited by the user after the Write was deleted anyway (C5). Later checkpoints of
  the same file are not undone, earlier ones not applied.
- conversation NOT changed (strategy active_chain, reason target_in_active_chain); rows: one
  synthetic user message (semantics kind rewind_notice, source rewind, model-only, hidden) + text
  part "Workspace rewind applied.\nrewindId: rewind_<uuid>\ncheckpointId: <id>\nstrategy:
  active_chain\nrestoredFiles: 1\nrestore <path>\nConversation history was not rewritten by this file
  restore." (`delete <path>` for a deleted file), input_history +1, turn_usage +1, session
  lastOutcome. The `/rewind` text itself is NOT saved as a message. Answers: "Rewound workspace to
  checkpoint <id>: restored 1 file."; bare: "Latest checkpoint: <id> (1 file). Run /rewind latest
  to restore workspace files from it."; unknown: "Checkpoint checkpoint_nope was not found." (no
  message row).
What fork does (`forkFromCheckpoint({targetCheckpointId})`, workspace-checkpoints.ts):
- new session row: task_type fork, parent_id = source, title "Fork of <title>", title_source
  generated, permission {mode}; one `runtime/execution_state` entry (id `<fork id>:runtime-execution-
  state`); copies the source's messages up to and including the target prompt (6 in the run: the
  prompt with contextSnapshot, its agent-listing reminder with `metadata.forkOrigin {sessionId,
  messageId}`, turn 1's 3 assistant messages, turn 2's prompt) with new ids; then a timeline
  assistant message (kind timeline_event, finish completed) and a fork_notice user message
  (metadata `forkContext {kind session_fork, parentSessionId, targetMessageId, targetCheckpointId,
  restoredFileCount}`, text "This session was forked from a previous session checkpoint.\n
  parentSessionId: ...\ncheckpointId: ...\ntargetMessageId: ...\nrestoredSnapshotRef: ...\n
  restoredFiles: 1\nrestore <path>\nContinue from this fork. Do not assume messages after the fork
  point happened in this session."). Rows: message +8, part +15, session +1, session_entry +1.
- AND it restores the checkpoint's file IN THE SAME WORKSPACE (b.txt back to "beta\n"): a fork
  rewrites the user's project files too; no worktree, no copy.
Decisions for the coordinator (before anything is built that writes outside scratch):
- D9.1 Where snapshots go: the original's `~/.zcodium/cli/artifacts/<session>/` (the screen
  already uses the original's data root for the db, decision D1), or another directory.
- D9.2 Disk: the original never deletes them (whole-file copies per Write/Edit). Keep that, or a
  cap (per file size, per session, age).
- D9.3 Rewind and fork overwrite or DELETE project files with no conflict check (the user's later
  edits are lost). Keep the original's behaviour, or refuse when the file's current content is not
  the checkpoint's after state (file-rewind.ts has such a safe/unsafe plan with content hashes for
  its `file_summary_rewind`, not used by `/rewind`).
- D9.4 Fork switches the screen to the new session (the TUI's `forkApp`) while the files of the
  ONE workspace change under the parent session too.
Size of the port (TS lines): rewind.ts 391, rewind-message.ts 740, workspace-checkpoints.ts 357,
session-fork.ts 1498, file-rewind.ts 717, helpers/rewind.ts 324, workspace-checkpoint-persistence.ts
266, stable-fork-boundary.ts 155, workspace-fork.ts 297 = 4,745. The `/rewind` + `/fork` path above
needs from them: candidate + artifact text + notice texts + checkpoint selection (helpers/rewind),
the entry (persistence), list/fork/copy (workspace-checkpoints, session-fork's createForkedSession
and copy), restore (workspace-fork). The conversation rewind, file_summary_rewind, goal and
verifier copies and the stable boundary are not reachable from the original TUI's two commands.
Port pieces available: `zc_adapters::storage::index::NodeToolArtifactStore` (root_dir option), the
Write/Edit outputs carry filePath, structuredPatch, originalFile, content (zc-contracts tools).

## Brief 8 (lanes/t2/BRIEF-8.md) -- STOPPED at a finished piece (context). Calls = R20 4.-7., R21
Built and tested: pieces 1, 2, 3, 5 and part 2's R18b ignored test; R20/R21 written. NOT built:
piece 4 (rewind and fork) and piece 6 (R17b store side). Checks 2026-12-01: fmt-mine clean;
clippy-mine -p polybius 0; mine -p polybius 0 errors 0 warnings (whole build); ./x test -p polybius:
lib 93 (chat_store 24 + 1 ignored), agent_loop 28, approval 23, bash_tool 19, file_tools 3,
home_file 3, tools 3 = 172 passed, 0 failed, 1 ignored.

### Piece 4: rewind and fork -- NOT BUILT (pinned only)
The original's `/rewind <checkpoint>` and `/fork` (bootstrap `listCheckpoints`, `submitPrompt
("/rewind <id>")`, `forkFromCheckpoint`) work on `runtime/workspace_checkpoint` entries and artifact
snapshots (`zcode-artifact://<session>/tool-result-<uuid>`), written after a step whose file tools
changed files (workspace-checkpoint-persistence.ts). Both lists are empty without them, and the
screen writes none. Inventory P10: a workspace rewind is a control turn: input history `prompt`,
a user message + text part (CORRECTED by brief 9's probe: that message is the synthetic
rewind_notice, the `/rewind <id>` text is not saved), lastOutcome, turn_usage; files restored on disk (1); no
messages removed (strategy active_chain, scope workspace). P11: getSession, messages, createSession
(task_type fork, title "Fork of <title>", title_source generated, parent_id), an execution_state
entry, the copied messages up to the target (1 user message + part), a `session_fork` timeline
(assistant + timeline part), a user message + text part; the deleted file restored. Needed first:
the checkpoint entries and the snapshot artifacts (a subsystem of its own). Next run.

### Piece 5: project settings (`local_setting`) -- BUILT, tested
Pinned: inventory rows (mode `{"mode":"build"}`; ruleset `{"version":1,"allow":[{"toolName":"Write",
"ruleContent":"<path>"}]}` from the probe broker's path-scoped suggestion), session-facade.ts setMode
(saves the mode the session ends in, unless group-scoped), create-app.ts:258 (read only when no
start mode is configured), permission-rules-persistence.ts (only addRules; merge with
`applyPermissionUpdates`). Built: `project_mode`, `save_project_mode` (best effort),
`project_rules`, `allow_tool_in_project` (whole-tool row; error = the original's tool failure),
`remove_tool_from_project` (no original counterpart). Test (+1):
`project_settings_are_stored_as_the_original`. Calls: R20 7., R21 (not before the user decides).

### Part 2: R18b test -- WRITTEN (ignored), see REQUESTS R18b status.

### Piece 6: R17b store side -- NOT BUILT (context); unchanged from brief 7.

### Piece 1: session-input ledger of completion notices + `originMeta` -- BUILT, tested
Pinned: inventory run 1796133903946 rows (P3, P13) and the original's code
(background-notifications.ts, steering.ts `discardPersistedPendingSteerInputs`, command-queue.ts);
`lanes/t2/notice_origin_probe.ts` (`./x js lanes/t2/notice_origin_probe.ts`, no HOME, no database:
10 cases of `resolveBackgroundTaskNotificationOriginMeta`). Built:
- chat_tools_exec.rs: `BackgroundTaskNotice` + `origin_meta` (original key order backgroundSource,
  title, workId; `notice_origin_meta`) + `ledger_id`; the queue gives `runtime_command_<n>`
  (`chat_store::next_runtime_command_id`, process-wide counter; every prompt also takes one, as
  turn.ts) and calls the admission hook before the wake; `ExecPorts::set_background_task_notice_admission`.
- chat_store.rs: `admit_background_notice(session, notice)` / `notice_admission(session)` (row
  `{text, taskId, originMeta}`, kind backgroundNotification, delivery queue, admitted; best effort);
  `task_notice` and `reminder("task_notification")` unchanged in signature: they match the
  admitted notices in the body, write the BARE text (the original stores it without
  TASK_NOTIFICATION_PREFIX and prefixes at projection, incoming-message.ts), `originMeta` in message
  and part metadata, anchor `turnId` = the turn that LAUNCHED the task (pinned: offset -3 in the
  inventory = P3's turn, found through the `<tool-use-id>`), then `markSessionInputPromoted`;
  `load` sweeps admitted rows to discarded/session_resumed; restore re-prefixes notice texts.
- Finding (original's defect, reproduced): `runtime_command_<n>` restarts at 1 per process and
  session_input's key is `id` alone: in a second run the first notice's `on conflict(id)` rewrites
  an OLD row's kind/payload and keeps its session and status, so the new admission is lost and its
  promotion matches nothing. Kept as the original; a fix would be a deviation (coordinator).
- NOT built: the `sendText` ledger rows of queued/steered prompts (`pending_turn_<id>_<n>`; the
  screen's queue is lane t3's, R20 4.).

### Piece 2: the generated title -- BUILT, tested
Pinned: `lanes/t2/title_clean_probe.ts` (`./x js lanes/t2/title_clean_probe.ts`; cuts the private
functions out of title-generation-sidecar.ts and runs them through Bun's transpiler: 35
cleanGeneratedTitle cases, 5 normalizeTitleInput, 4 guard cases), the prompt's UTF-16 length 997 and
FNV-1a 6c377100 (notice_origin_probe.ts), inventory P1 rows (title row, `session_title` usage row).
When: the first prompt of a NEW session (resume.ts sets turnNumber to the user-message count, so a
reopened session never asks), right after the prompt is saved, beside the turn (turn.ts:758),
normalised input >= 10 code points. Model: the session's, lowest reasoning level, max output
min(5000, model max), no tools, 60 s. Failure: logged only; the first-input title stays.
Built: `normalize_title_input`, `should_generate_title`, `clean_generated_title` (zc_regex JsRegex),
`title_messages`, `SESSION_TITLE_SYSTEM_PROMPT`, `TurnRecorder::take_title_seed`,
`ScreenStore::generate_session_title(seed, ask)` (ask = the screen's model call, returns
`TitleAnswer {text, finish_reason, tool_calls, usage}`; writes the usage row either way; guarded
update with expectedTitleSources default/first_input/generated + titleMessageID; skips child,
custom, first-query-edited), `set_custom_title` (setCustomSessionTitle).
Tests (chat_store 16 -> 22, +6): `background_notices_go_through_the_session_input_ledger_as_the_original`,
`a_batch_and_a_mid_turn_notice_are_promoted_with_their_message`,
`the_batch_origin_is_resolved_as_the_original` (10 cases), `the_title_functions_answer_as_the_original`
(35+5+4 cases + prompt hash), `a_generated_title_replaces_the_first_input_title_as_the_original`,
`a_title_request_that_fails_or_answers_nothing_keeps_the_title`. Changed:
`follow_ups_notices_and_reminders_are_written_as_the_original` (restored notice bodies carry the
prefix again). Checks: clippy-mine 0, chat_store 22/22.
Deviations: title usage row `variant` null (no reasoning level on the screen's endpoint), rawUsage in
the port's usage shape (as main_turn rows).

### Piece 3: the subagent child session -- BUILT, tested
Pinned: inventory P4 rows (child row: task_type subagent_child, parent_id, title = first input
"Look.", first_input, permission {mode}, trace_id = the PARENT's trace id, last_outcome; 3 entries;
messages timeline_event, user_prompt, assistant_response all with agent `zcode-<agentType>`
(subagent.ts:310); usage row query_source `subagent`, task_type subagent_child, id
`usage_model_subagent_<assistant msg>_0`; 1 turn_usage row, 0 tool rows); runner.ts:811 child id =
`createSessionId("subagent_" + agentId)` (the agent id alone finds the child after a restart; the
parent's Agent row holds only `agentId: agent_<uuid>` in its output); subagent.ts:463-483 +
timeline-persistence.ts: a NEW child (or a resumed one whose model changed) gets a model-change
separator before its first prompt (message id `msg_<part id>_message`, its own parentID; part
`part_<part id>_timeline`, toModel only).
Built: `ScreenStore::child_session_id(agent_id)`, `begin_child_session(child facts, parent id, agent
name, prompt)` (row + entries + separator; nothing again for an existing child),
`begin_turn(child id)` records the child's turns (agent, `subagent`, `subagent_child`: the recorder
carries a `SessionRole`), `child_sessions(parent)`, `load_child(parent, agent_id)` (checks the
parent link; registers the child so its next turns are the child's). `to_part` accepts timeline
parts; restore skips timeline-only messages (providerVisibility hidden).
Test (+1, chat_store 23): `a_subagent_child_session_is_written_and_found_again_as_the_original`
(row, entries, message kinds and agents, separator message and part content equal to the
original's, usage rows, listing, reopened child, wrong parent refused, resumed child without a
second separator). Checks: fmt-mine clean, clippy-mine 0, chat_store 23/23.
Not built: a resumed child whose model changed gets no `fromModel` separator (the screen's child
always runs the parent's model); `notifySessionReady`/SubagentSpawned events (no event log).

## Brief 7, part 1: the inventory (probe `lanes/t2/db_inventory_probe.ts`) -- done
Run: `HOME=$PWD/lanes/t2/scratch/inventory-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/db_inventory_probe.ts` (refuses unless HOME and os.homedir() are under lanes/t2/scratch;
the real bootstrap app through `createRegistryBackedTestApp`, scripted model, title generation ON
as the TUI (`TUI_TITLE_GENERATION_CONFIG = {}`), the TUI's own input path `app.sendInput`, a REAL
FILE database `lanes/t2/scratch/inventory/<stamp>/db/db.sqlite` opened with
`SqliteSessionStore.openStartup` behind a proxy that logs every store call per phase; the printout
goes to `lanes/t2/scratch/inventory-out/<stamp>.txt`, masked). Verified run: stamp 1796133903946;
the scratch HOME has no `~/.zcodium` before or after. Phases: P1 turn with TodoWrite, Read, Write
(answered "always allow in this project"), Bash; P2 `setMode(plan)`, a turn, back to build; P3 a
background Bash and its idle notice turn; P4 a foreground Agent; P5 Escape mid-tool; P6 steer +
queued input during a turn; P7 slash-command history + Up recall; P8 `/goal` (setTarget, paused,
clear); P9 custom title; P10 `/rewind <checkpoint>`; P11 `/fork` (forkFromCheckpoint); P12 `/new`
(a second app, new session); P13 resume of A in a new app; P14 soft delete of the second session.
Final row counts: session 4, message 37, part 70, todo 1, session_entry 11, model_usage 19,
tool_usage 7, turn_usage 11, input_history 12, session_input 3, local_setting 2, schema_migration 24;
every other table 0 (session_target was 1 between setTarget and clearTarget).
Probe limits: P5's abort through `sendInput({abortSignal})` did NOT cancel the Bash call in this
harness (the call completed after 3 s); the Escape rows stay the ones pinned at runtime level by
`session_cases_probe.ts` (Brief 4). P6's steer and queued input were not drained (the TUI drains its
queue itself, `completeExternalQueueDrain`), so they stayed `queued` until P13's resume discarded
them.

| table | written by the original (code, when) | read by | screen today |
|---|---|---|---|
| schema_migration | migration runner at every open (24 ids) | runner | W+R (ported runner) |
| session | core events.ts `persistSession` at the first prompt; `updateSession` lastOutcome+timeUpdated at every turn end; title: session-title.ts (first_input at creation, generated by the title sidecar after the first prompt, custom by `setCustomSessionTitle`); fork: session-fork.ts (task_type fork, title "Fork of <title>", parent_id); subagent child (task_type subagent_child, parent_id, title = first input of the child prompt); soft delete: `softDeleteSession` only from the protocol server's deleteSession (`zcode agent-server`/`app-server`), not the TUI | resume, `/resume` list, `--continue`, fork, rewind | W+R (first_input title, lastOutcome); no generated/custom title, no fork, no child, no delete |
| message, part | core message-persistence (prompt, steps, tools, reminders, notices), rewind (a user row for `/rewind`), fork (copied rows + a `timeline` part), goal (user rows for set/pause/clear), child session (own rows) | resume, rewind, fork, transcript | W+R (prompt, steps, tools, reminders, notices, agent listing); no rewind/fork/goal/child rows |
| todo | TodoWrite handler `updateTodos` | todo reminder (`readTodos` each turn), resume | W+R |
| session_entry | `runtime/model_selection` (session-facade at creation + model switch), `runtime/bash_shell_selection` (bash-shell-snapshot.ts at creation), `runtime/execution_state` (creation + every setMode), `runtime/workspace_checkpoint` (workspace-checkpoint-persistence.ts after a step whose file tools changed files), fork copies, dynamic-workflow activation | resume (5 `sessionEntries` reads), `/rewind` and `/fork` lists (checkpoints) | W+R model_selection, execution_state; not bash_shell_selection, workspace_checkpoint |
| model_usage | usage-observability.ts `recordModelUsage` per model request (main_turn, session_title, goal_summary_title, child) | protocol server only (queryAppUsage/queryTaskUsage); the TUI reads none | none |
| tool_usage | usage-observability.ts / turn-tool-usage.ts `upsertToolUsage` at running, completed, error (one row per call, upserted) | protocol server only | none |
| turn_usage | usage-observability.ts `upsertTurnUsage` at every turn end (also `/rewind`'s control turn) | protocol server only | none |
| input_history | input-facade.ts: `prompt` (a started turn), `steered_input` (a queued input), `slash_command` (command-center history.ts) | Up/Down recall `recallPreviousInputHistory` (per project, newest first) | none (Up/Down in memory) |
| session_input | core events.ts ledger: `sendText` at TurnSteerQueued (steer/queue), `backgroundNotification` at a notice's admission (then `markSessionInputPromoted` with the message id); resume settles leftovers `discarded`/`session_resumed` | resume (`listSessionInputs`) | none |
| local_setting | session-facade setMode -> `saveProjectPermissionMode` (namespace permission, key mode); "always allow in this project" -> `saveProjectPermission` (namespace permission, key ruleset) | app start `getProjectPermissionMode` (the project's default mode); every tool call `getProjectPermission` | none (the user's order: the project rule is not saved; the mode default is not read) |
| permission | NOTHING writes it (legacy table; `getProjectPermission` falls back to it when local_setting has no ruleset) | legacy fallback read | none |
| session_target | `/goal` (setTarget, updateTargetStatus, clearTarget deletes), goal runs (start/heartbeat/finish), `updateTargetSummaryTitle` (goal_summary_title request) | `readTarget` before every turn and in resume | none |
| dwf_run, dwf_node, dwf_event, dwf_actor | dynamic workflows (`/dwf`, CreateWorkflow; bootstrap dynamic-workflow-run-*); `workflowJournalStore()` opened at app start, no rows without a workflow | workflow status/replay | none (no workflow feature) |
| workflow_run, workflow_event, workflow_activity, workflow_definition, session_task_link | script workflows (`/workflow`, bootstrap script-workflow-*) | workflow status | none (no workflow feature) |
| zcode_database_identity | NOTHING writes it (created empty by the shared legacy migration; read with `WHERE 0`) | none | none |
| sqlite_sequence | SQLite's own (no AUTOINCREMENT table had rows) | SQLite | n/a |

## Brief 7, part 2: PARTLY BUILT (STOPPED at a finished piece: context). Calls = R20
Second probe `lanes/t2/db_path_config_probe.ts` (`HOME=$PWD/lanes/t2/scratch/dbpath-home ./x js
lanes/t2/db_path_config_probe.ts`; 21 cases of getSessionDbPath(createConfig({env,
workingDirectory}))): env over project files over the user file; a ZCODE_ variable set but EMPTY
gives the default even when a file names a path; "", a number, bad JSON or a `//` comment in a file
count as not set; project files = `zcode.json` then `.zcode/config.json` in each directory from the
nearest `.git` above the working directory down to it (last wins); relative paths and a bare `~`
resolve against the process cwd, `~/x` against home.
Built in crates/polybius/src/chat_store.rs (module text lists every deviation):
- usage tables: `TurnRecorder::set_tool_metadata`, `tool_permission(call, ToolPermissionStep)`,
  `model_request_ended(finish, usage, &UsageEnd)` (falls back to `step_finished` / `turn_ended`),
  tool rows upserted at pending (scheduled), permission steps, settle (event + result writers, the
  store's merge gives the final row), model row per step, turn row after the session update;
  best effort (a failed usage write never stops saving).
- input history: `ScreenStore::record_input_history(dir, session, text, kind)` and
  `recall_previous_input_history(dir, skip)` (per project, newest first, survives a restart).
- `runtime/bash_shell_selection` entry at session creation, between model selection and execution
  state (`open` resolves the shell with `resolve_effective_bash_shell_selection`;
  `set_shell_selection` overrides).
- `session_db_path` reads the user and project config files with the pinned precedence (same
  signature: chat.rs needs no change).
- soft delete: `ScreenStore::delete_session(id)`.
- one trace id per session and run (session row and usage rows share it, as the original's app).
Tests (chat_store 11 -> 16, +5): `the_usage_tables_are_written_as_the_original` (2 tool rows incl.
a permission ask and an error, 2 model rows, turn row; Escape mid-stream: cancelled request and
turn), `the_input_history_survives_a_restart_and_recalls_newest_first`,
`a_new_session_writes_the_shell_selection_entry_between_the_others`,
`the_config_files_place_the_database_as_the_original` (18 of the probe's cases),
`a_deleted_session_is_neither_listed_nor_reopened`. Changed: `a_turn_is_written_in_the_original_rows`
leaves the shell entry to its own test. Found by the tests: an error row has no exit code and 0
output bytes (as the original's error row of probe run 1796133815156), absent token counts are 0
in the store (its integer default), the id keys are `assistantMessageID` / `parentUserMessageID` /
`userMessageID`.
Checks 2026-12-01: `fmt-mine` clean; `clippy-mine -p polybius` none (2 fixed); `mine -p polybius`
0 errors 0 warnings (whole build); `./x test -p polybius`: lib 85, agent_loop 24, approval 23,
bash_tool 19, file_tools 3, home_file 3, tools 3 = 160 passed, 0 failed; chat_store 3 repeated
runs 16/16, 0.75-0.76 s.
NOT built (left for the next run of this brief, in this order): the session-input ledger of
background notices + `originMeta` on the notice rows (pinned: ledger row id `runtime_command_<n>`,
kind backgroundNotification, delivery queue, payload {text, taskId, originMeta {backgroundSource
"bash", title, workId}}, status promoted with the message id; resume settles leftovers
discarded/session_resumed); the generated title (pinned: SESSION_TITLE_SYSTEM_PROMPT request after
the first prompt, input >= 10 chars, updateSession with expectedTitleSources; cleanGeneratedTitle
not yet pinned case by case); the subagent child session (pinned in the inventory: task_type
subagent_child, parent_id, title = first input, its own 3 entries); rewind and fork rows; the
project mode preference in local_setting (a coordinator decision: it changes the start mode); the
ignored byte-order test of R18b; nothing of this is called by the screen yet (R20).

## R-AGENT-2 in the store (coordinator 05:30) -- BUILT and tested (STOP: report). Calls = R15b
Probe `lanes/t2/agent_listing_probe.ts` (run: `HOME=$PWD/lanes/t2/scratch/sessions-probe/home
./x js lanes/t2/agent_listing_probe.ts`; original AgentRuntime, in-memory SQLite store, one
session, four runtimes: A first turn, B resumed same types, C resumed + profile `reviewer`, D
resumed without it; V and X tool states). Facts:
- The listing is its OWN synthetic user message (not a part of the prompt): semantics kind
  `system_reminder`, source `agent_listing_delta`, origin agent_runtime, ui/transcript hidden,
  provider visible, model-only, message metadata `{source, visibility}`, anchor `{turnId,
  origin: synthetic}`; one text part (synthetic, time start=end) with metadata
  `{runtimeMessage: {source, agentListingDelta: {addedTypes, addedLines, removedTypes, isInitial,
  showConcurrencyNote}}, source, visibility}`. Row order: prompt, listing, assistant (parent =
  prompt, orderedMessageIds = [prompt, listing, assistant]).
- Request order: the listing goes IN FRONT OF its round's prompt (A req0 listing, req1 prompt),
  live and after a resume (C req5 delta, req6 prompt).
- "Already listed" is RESTORED from the rows (the hydrator reads `runtimeMessage.
  agentListingDelta`, `parseAgentListingDelta`): B (same types) sends no listing and writes no
  listing row; C sends and stores only `New agent types are now available for the Agent tool:\n-
  reviewer: Reviews a diff. (Tools: Read)` (isInitial false); D the removal + ambient note.
- V (TaskOutput `task_id: ""`): tool row error `Task ID is required`, state metadata
  `{modelContent: "<tool_use_error>Task ID is required</tool_use_error>"}`, part metadata {}.
- X (Escape during Bash `sleep 3`, Write second in the step): Bash error `Bash was cancelled and
  the child process was asked to stop`; Write (never started) error `Tool execution cancelled`,
  state metadata {}; the file was not written.
Built in crates/polybius/src/chat_store.rs: `TurnRecorder::agent_listing(facts, &delta, body)`
(row shape above), `LoadedSession::agent_listing: Vec<AgentListingDelta>` (restored in saved
order, malformed deltas dropped as the hydrator drops them), module text updated.
Tests (+2, chat_store now 11): `the_agent_listing_is_written_and_reopened_as_the_original` (3
turns A/C/D through the screen's own collector with the embedded-search branch on: bodies equal
to the probe's, message rows 1/4/7 and part rows 1/6/11 equal, parent + ordered ids; reopened
deltas equal; the collector over them: B none, C reviewer, D removal, all none; reminder kept in
the reply; malformed delta dropped, text kept) and
`a_validation_failure_and_a_call_cancelled_before_it_started_are_written_as_the_original` (V
through the screen's own ChatTools result, X through `failed_execution`; rows equal to the
probe's). Both passed on their first run.
Checks: `fmt-mine` clean; `clippy-mine -p polybius` none; `mine -p polybius` 0 errors 0 warnings
(whole build, lane t3's in-progress files included); polybius lib 80, agent_loop 18, approval 23,
bash_tool 19, file_tools 3, home_file 3, tools 3, 0 failed; chat_store 5 repeated runs 11/11,
0.46-0.47 s.
Not verified: the screen's calls (R15b, lane t3); the listing's order relative to a
`todo_reminder` row in the same turn (not probed).

## Brief 5, part 1: the original pinned (probe `lanes/t2/agent_task_probe.ts`) -- done
Run: `HOME=$PWD/lanes/t2/scratch/agent-task-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/agent_task_probe.ts` (the real bootstrap app, scripted model, scratch HOME; ids, dates,
HOME and durations normalized in the printout). Facts:
- Registry entry of a `run_in_background` agent. Running: taskId = agentId, agentType,
  childSessionId `sess_subagent_<id>`, description, isBackgrounded true, outputFile
  `<storage>/cli/agents/<parent session>/<id>/output.txt`, parentToolCallId, parentSessionId,
  prompt, startedAt, status running, taskType + type local_agent, traceContext, turnId,
  branchGeneration 0, messageSink. Completed: messageSink dropped (`withoutRuntimeMessageState`),
  + completedAt, output (the AgentOutput completed record), usage {durationMs, modelUsage,
  toolUseCount, totalTokens}, notified true. Failed: + completedAt, error, usage {durationMs},
  notified true. Stopped (TaskStop): status killed, error "Background agent task stopped.",
  usage {durationMs}, notified true. `notified` is set when the notice is queued, at the end.
- Notices (each a `<system-reminder>` with the notification prefix; mid-turn after the tool
  results, idle as a new turn): completed `<task-id>/<tool-use-id>call_bg/<output-file>/
  <status>completed/<summary>Agent general-purpose task &quot;Look around&quot; completed./
  <result>` (text XML-escaped) `/<usage><subagent_tokens>7</subagent_tokens><tool_uses>0
  </tool_uses><duration_ms>N</duration_ms></usage>`; failed: summary `... failed. child model
  failed`, `<error>child model failed</error>`, `<usage><duration_ms>N</duration_ms></usage>`;
  stopped: summary `... stopped.`, usage duration only, no result, no error.
- TaskOutput, running: block false `not_ready` and block true (timeout 300) `timeout`, both
  with task_id, task_type local_agent, status running and no output block. Ended: block false
  and block true `success`, status completed, `<output>` = the agent's text unescaped. Stopped:
  `success`, status killed, `<output>Background agent task stopped.</output>` (read from the
  output file the runner writes) and `<error>Background agent task stopped.</error>`.
- A notice FOLLOWS a TaskOutput read of a finished agent task (E1: read after the end; E2: a
  block-true read that waited through the end): the notice is queued at the end, before any
  read, and the read's `notified` mark does not take it back.
- TaskStop on a running background agent: `{"message":"Successfully stopped task: <id> (Stop
  me)","task_id":"<id>","task_type":"local_agent","command":"Stop me"}`; the registry entry is
  killed, the child's model call is aborted with `Error: Background agent task stopped.: <id>`,
  the stopped notice follows the TaskStop result mid-turn; a second TaskStop: `Task <id> is not
  running (status: killed)`; no second notice from the aborted child (terminal check).
- Sealed (S1 with a control S1x where the seal is a no-op): when a child's turn ends the
  runner calls `sealBackgroundTaskNotifications({reason: subagent_terminal | subagent_cancelled})`
  on the child runtime. Sealed, a child's background Bash that ends later queues nothing (the
  tracker's `shouldEnqueueBackgroundTaskNotification` says no; queued ones are dropped when
  drained): S1 enqueued [] and the child made 2 model calls. Unsealed (S1x) the child runtime
  queued `child:Bash` and ran a third model call with the notice (an idle notice turn of an ended
  child). Only Bash (tool name Bash or registry type local_bash) is sealed; a cancelled child
  also stops its running background Bash tasks (`cancelRunningRuntimeBackgroundTasks`).

## Brief 5, part 2: lane t2's side BUILT and tested (STOP: report). The calls are R19 (lane t3)
- crates/polybius/src/chat_tools_exec.rs: trait `SubagentTaskStop` (`stopTask`), registered with
  `ExecPorts::set_subagent_task_stop`; `ExecPorts::enqueue_task_notification(task_id, text)`
  (`enqueueBackgroundNotification`: registry claim, title = trimmed description or id),
  `complete_background_agent(id, &AgentOutput)`, `fail_background_agent(id, error)`,
  `stop_background_agent(id, abort)` (the runner's finalize functions: output files
  `output.txt` + `task.output`, registry entry, notice once), `seal_background_task_notifications
  (NoticeSealReason)`; `format_local_agent_task_notification` + `LocalAgentTaskNotificationInput`
  + `LocalAgentNoticeStatus` (copy of completion-notification.ts, lane t3's skeleton);
  `BACKGROUND_AGENT_STOPPED_MESSAGE`, `background_agent_stopped_reason(id)`;
  `BackgroundTaskNotice.tool_name`; `BackgroundControl` gained `task_registry`, `queue_notice`,
  `seal_background_task_notifications`, `set_subagent_task_stop`. TaskStop's control routes
  `local_agent` to the registered stop (none: "cannot be stopped"; `None`: not found, lost).
  `cancel_background_tasks` claims and stops running background agents through the stop (commands
  first in the returned ids; foreground agents untouched; a command claim only when the adapter
  exists). The tracker's `should_enqueue_background_task_notification` and the notice drain apply
  the seal (`should_suppress_sealed_subagent_bash_notification`, zc-core).
- Tests (bash_tool.rs, +2): `background_agents_notify_and_answer_task_output_and_task_stop_as_the_
  original` (stand-in subagent port; E1 running not_ready/timeout, completed entry, ended reads
  block false/true, notice after the reads, once; E2 block-true read through the end + notice; F
  failed entry, output file, idle batch; G TaskStop text, stop routed, token reason, killed entry,
  stopped notice, no second notice, second TaskStop, TaskOutput on killed; Escape: background
  agent stopped through the stop, no notice, foreground left running) and
  `a_sealed_child_queues_no_notice_for_its_background_commands` (unsealed control delivers;
  queued-then-sealed dropped; sealed before the end: nothing queued, entry `notified: false`;
  every process group gone from /proc within 4 s). Found by the second test: the tracker
  registers a command with `notified: false`, not absent (my expectation, corrected).
- Checks 2026-12-01: `fmt-mine` clean; `clippy-mine -p polybius` none (3 clone-on-copy findings
  fixed); `mine -p polybius` whole build 0 errors 0 warnings; tests: zc-core 176 passed 0 failed;
  polybius lib 75 passed 2 FAILED (lane t3's in-progress chat_view.rs: its command panel tests
  miss `/quit`, not lane t2's code), agent_loop 10, approval 23, bash_tool 19, file_tools 3,
  home_file 3, tools 3, 0 failed; bash_tool 5 repeated runs 19/19 each, 1.97-1.98 s.
- Deviations (module text): the end of an agent task is one atomic registry step (update +
  claim; the original relies on one event loop and has a race between its artifact write and
  update); a stop of a task the screen's Escape/exit claimed commits without a notice (the
  original would roll it back and throw; it never claims a running agent); output-file write
  errors ignored, `metadata.json` not written; no session events, no logger; the seal is not
  checked against a child flag (the caller seals only a child's ports; ZCodium ignores a seal on
  a main runtime); `subagentBackgroundBashMaxMs` (1 h cap of a child's background Bash) still not
  ported (tracker module text).
- NOT verified: anything on the screen (R19 not made); a real child thread racing a stop (the
  atomic end is tested only sequentially and with one completing thread); TaskOutput of a FAILED
  agent (not printed by the probe, not asserted).
- R-AGENT-2 (lane t3's request, saved listing deltas): answered in REQUESTS.md, not done.

## Brief 4, stage 1: BUILT and tested (STOP: report). The screen's calls are R15 (lane t3).
- crates/polybius/src/chat_store.rs (whole file, lane t2): `session_db_path(vars, home, cwd)`,
  `ScreenStore::{open, path, saving, take_notice, list_sessions, latest_session, load,
  session_port, set_execution_state, set_model, begin_turn}`, `SessionFacts`, `TurnRecorder::
  {user_prompt, follow_up, task_notice, reminder, step_started, reasoning, text, tool_pending,
  tool_running, tool_settled, step_finished, turn_ended}`, `StepUsage`, `TurnOutcome`,
  `LoadedSession`, `RestoredItem/RestoredReply/RestoredPart/RestoredTool/RestoredToolState`,
  `ResumeCounts`, texts `format_resume_result`, `format_new_session_result`,
  `session_list_text` (+ `session_selection_items`, `short_id`, `format_time`), constants
  `ZCODIUM_CLI_VERSION` "0.17.0", `SCREEN_PROVIDER_ID` "polybius-endpoint",
  `RESUME_CONTINUE_CONFLICT`, `no_resumable_session`, `open_failed_notice`,
  `saving_stopped_notice`. R16 copies inside, each named with its TS file in the module text.
- Tests (chat_store.rs, 9; scratch databases beside the test executable, home and cwd
  injected, never the real root): data root (8 cases), a full turn vs the probe's rows
  (3 messages, 10 parts, session columns, 2 entries, todo), pending/running states,
  Escape mid-stream / mid-tool / endpoint failure, todo reminder + follow-up + mid and idle
  notices + parents + completion anchors, refused calls (denied, invalid input, unknown tool),
  reopen (counts 3/3, 10 parts, mode, model, todos, items, list, latest, not found, no second
  row), D3 (open failure, one notice, todos kept in memory), texts.
- Found and fixed by the tests: the model-selection entry carries the bare selection (the
  storage adapter wraps it in `{ modelSelection }`, as the original's); written double-wrapped
  first.
- Found, not mine (R18): user message and tool part rows have the same content as the
  original's but another key order (struct-field order); tests compare rows by content.
- Checks 2026-12-01: `fmt-mine` clean; `clippy-mine -p polybius`: no findings; `mine -p
  polybius`: 0 errors 0 warnings (whole build); `./x test -p polybius`: unit 74 (chat_store 9)
  + agent_loop 7 + approval 22 + bash_tool 17 + file_tools 3 + home_file 3 + tools 3, 0
  failed; chat_store 5 repeated runs: 9/9 each, 0.36-0.37 s.
- Deviations (also in the module text): store open failure or a failed write -> one notice,
  unsaved run (D3); not written: usage tables, generated title, shell-environment entry,
  session-input ledger (follow-up `sourceCommandId`, `markSessionInputPromoted`), notices'
  `originMeta`; completed tool metadata = `{ schemaVersion: 1 }` (R17: no read-file state, no
  display: after a reopen an Edit needs a fresh Read, Write/Edit rows have no diff box); user
  config file key `storage.sessionDbPath` not read; bare `/resume` = notice list (D4); part
  order within a step follows the screen's events (the original's streaming coordinator
  writes an early read-only tool before the reasoning part).
- NOT verified: anything on the screen (R15 not made yet); `validate_input` and
  cancel-before-start tool states (not pinned); the anchor of a notice that carries a turn id
  (pinned with an empty trace context); a real ZCodium reading these rows (no ZCodium
  installation here; D1 shares its file).
- Scratch: 80 files under target/t2/.../out/chat_store_scratch after 8 test runs (no rm).

## Brief 4, stage 1 build (coordinator 04:20: design accepted; D1 original root, D2 pin,
## D3 notice + unsaved, D4 notice list, D5 pin, D6 /new + /clear, R16 copies in chat_store.rs)
Second probe `lanes/t2/session_cases_probe.ts [case]` (same HOME rule), results:
- escape_stream (abortSignal mid-text): reasoning + text parts saved with what streamed, NO
  step-finish, assistant saved completed with no finish and error `{ name: "Error", data: {
  message: "Turn was cancelled.", code: "TURN_CANCELLED", attribution: { providerErrorCode:
  "20", retryable: false }, turnResult: "cancelled" } }`; session last_outcome "interrupted".
- escape_tool (Bash sleep, abort 400 ms): tool pending, running, error "Bash was cancelled and
  the child process was asked to stop" (metadata {}), step-finish tool-calls, assistant
  completed finish tool-calls, no error; last_outcome "interrupted".
- plan (planEnabled): NO reminder row (runtime_mode and plan_mode_exit stay in memory only,
  turn-loop.ts commitTurnRequestEntries); entry execution_state {mode, planEnabled: true}.
- continuation (finish "length"): NO continuation message; next step = next assistant
  message (parent = the prompt).
- follow_up (steer guide): a real user prompt message with metadata { turnSteerDelivery:
  "guide" }, written after the step's assistant completed; the next assistant's parentID is it.
- task notices (persistBackgroundTaskNotificationBatch): user message kind
  background_notification, source "background_task", synthetic, visibility model-only, anchor
  origin backgroundResult, metadata { inputPresentation: "task_notification" (idle) or
  "task_notification_steer" (mid-turn), originMeta?, visibility, source }; part text = bodies
  joined by a blank line, metadata { inputPresentation, originMeta?, visibility,
  runtimeMessage: { source: "legacy_synthetic" }, source }.
- refused: denied Write -> error "<denial message>" metadata {}; invalid TodoWrite -> error
  "Tool input failed inputSchema validation", metadata.modelContent "<tool_use_error>..."; unknown
  tool -> error "Tool not found: NoSuchTool". All parts pending at arrival, running, then error.
- D2: a user-defined provider's id is the user's own key (legacy CLI config importer: "my-llama"
  -> providerId "my-llama"; the desktop service seeds "new-provider"): no fixed id ->
  `polybius-endpoint`. D5: version = apps/zcode-cli/package.json "0.17.0" (build.mjs
  readRootPackageVersion -> __CLI_VERSION__ -> createApp version -> session.version).

### Pinned on the original
Probe `lanes/t2/session_rows_probe.ts` (run: `HOME=$PWD/lanes/t2/scratch/sessions-probe/home
./x js lanes/t2/session_rows_probe.ts`; refuses to run unless HOME is inside that scratch
directory; store = ":memory:"; ids and the scratch path are masked in its output). A real
`AgentRuntime` (core/tests createTestAgentRuntime, streaming model, mode build, node file system
adapter, title generation off) runs 3 turns: T1 = reasoning + text + TodoWrite + Read, then
"Done."; T2 = 10 Read steps then text (fires the TodoWrite reminder); T3 after
`resumeFromStore` on a new runtime. Store write calls are logged in order.
- Data root: `getSessionDbPath(createConfig({ env }))` (bootstrap/src/app/session-store.ts):
  default `~/.zcodium/cli/db/db.sqlite` (also `getDefaultSessionDbPath`), env
  `ZCODE_SESSION_DB_PATH` or `ZCODE_SESSION_DB` (env-config.adapter.ts, prefix `ZCODE_`; with
  both set the one later in the env object won: `rel/d.sqlite`), `~/x` -> home, a relative path
  -> process cwd (with an explicit workingDirectory: that directory). User config file
  `~/.zcodium/cli/config.json` key `storage.sessionDbPath` also sets it (read, not run).
  Migrations write table backups under `<root>/backup` (`<root>` = the directory above
  `cli/db/`; ported migration_runner.rs).
- Tables written by T1 (row counts): session 1, session_entry 2, message 4, part 11, todo 1,
  model_usage 2, tool_usage 2, turn_usage 1 (schema_migration 24 before any turn).
- Write order of T1 (store calls): createSession; saveSessionEntry runtime/model_selection;
  saveSessionEntry runtime/execution_state; saveMessage(user prompt) + savePart(text);
  saveMessage(user, synthetic reminder) + savePart(text) [the agent listing; the screen's lead
  reminders take this place]; per step: saveMessage(assistant, no `completed`) ; savePart
  step-start; savePart tool `pending` (as the call arrives) ; savePart reasoning (at its end,
  time start/end) ; savePart text (at its end) ; savePart tool `running` ; updateTodos (inside
  TodoWrite's handler) ; savePart tool `completed` ; savePart step-finish ; saveMessage(assistant
  with completed, finish, tokens). Turn end: saveMessage(last assistant again), updateSession
  `{ id, lastOutcome: "completed", timeUpdated }`, upsertTurnUsage. Usage rows interleave
  (upsertToolUsage per tool state, recordModelUsage per step).
- Session row (lazy: written at the FIRST prompt, not at start; core runtime/methods/events.ts
  `ensureSessionPersisted`/`persistSession`): id `sess_<uuid v4>` (the screen's format already),
  projectID `proj_` + slugify(directory)[..80] (`projectIdFromDirectory`), slug =
  slugify(id) (= the id), directory = path = the start directory, title = titleFromInput(prompt)
  (whitespace runs -> one space, trimmed, > 60 chars -> first 57 + "..."; empty -> "Untitled
  session"), titleSource "first_input", traceID, version, permission `{ "mode": <mode> }`,
  task_type "interactive"; time_title_updated set; last_outcome after each turn.
- Session entries: id `<session id>:runtime-model-selection` type `runtime/model_selection` data
  `{ modelSelection: { providerId, modelId } }`; id `<session id>:runtime-execution-state` type
  `runtime/execution_state` data `{ mode, planEnabled }` (rewritten by
  applyRuntimeExecutionState on each mode/plan change, only once the session row exists; the
  model entry by persistRuntimeModelSelection on a model switch).
- User prompt message data: role user, time.created, agent "zcode-agent", modelSelection,
  contextSnapshot.envInfo, semantics { origin real_user, kind user_prompt, ui/provider/transcript
  visible }, anchor { turnId, origin realUser }, tools { <name>: true ... }, model { providerID,
  modelID } (added by the codec); part: text = the prompt UNTRIMMED, time start = end.
- Reminder message (persistRuntimeReminderMessage): role user, synthetic, visibility
  model-only, metadata { source, visibility }, semantics { origin agent_runtime, kind =
  the source ("todo_reminder"), source, ui hidden, provider visible, transcript hidden }, anchor
  origin synthetic; part text = the body (no tags), synthetic, metadata { runtimeMessage: {
  source }, source, visibility model-only }.
- Assistant message per STEP: parentID = the prompt's message id, modelId, providerId, mode,
  planEnabled, agent, path { cwd: current (moves with Bash cd), root: start }, cost 0, tokens {
  input, output, reasoning, cache { read, write } }, finish, semantics assistant_response.
  Parts: step-start; reasoning { text, time }; text { text, time }; tool { callID,
  declarationIndex, tool, metadata {}, state }; step-finish { reason, cost 0, tokens }.
- Tool state (tool-result-settlement.ts settleToolResults): completed { input, output =
  stringifyToolResultOutput (the model's text), title = tool name, metadata { schemaVersion 1,
  serialization {...}, readFileState {...} (Read), display (when the result has one) }, time };
  error { input, error = result.error.message ?? content, metadata { modelContent (when a
  string) }, time }.
- Todos: table `todo` (session_id, content, status, priority, position, times) via
  updateTodos from TodoWrite's handler (the port's `update_todos`).
- Ids: message `msg_<8 base36 time>_<uuid>`, part `part_<8 base36 time>_<uuid>`.
- listSessions({ directory, limit, roots: true }) matches the directory exactly (a subdirectory
  lists nothing).
- Resume (`resumeFromStore`): "Session not found: <id>" when absent or soft-deleted; result {
  appliedMessageCount 17, messageCount 17, partCount 46, interruptedToolCount 0, directory,
  readFileStateRestoredCount 11, ... }. The resumed request replays the saved rows: the
  persisted reminders (agent listing, todo_reminder) come back in place; NOT the same as the
  live history: the live "You have called Read with the same..." reminder is not saved (absent
  after resume), and every resumed assistant message carries `toolCalls: []`.
- Options (cli/src/arguments.ts, resume.ts, run.ts): `--resume <id>`, `--continue` / `-c`
  (latest root session of the cwd: listSessions limit 1), both: "--resume and --continue cannot
  be used together.", none: "No resumable session found for <cwd>" (an Error at start).
- Slash commands (cli/src/command-center/slash-commands.ts, create.ts, formatters.ts,
  selections.ts, utils.ts; all zc-cli skeletons): `/resume` bare = selection "Resume Session"
  (prompt "Choose a session to resume.", help "Type to filter, Up/Down choose, Enter resumes,
  Esc cancels", empty "No saved sessions found for this directory.", item primary = title or
  id, secondary `<shortId> | <directory>`, meta `<YYYY-MM-DD HH:MM UTC> | root` or `fork of
  <shortId>`, command `/resume <id>`; shortId = id if <= 18 chars else first 15 + "...");
  list = 50 newest root sessions of the cwd. `/resume <id>`: that session; `/continue` (no
  args): the latest of the cwd. Answer: "Resumed session <id>.\nDirectory: <dir>\nMessages:
  <applied>/<total>; parts: <n>; interrupted tools: <n>" and the transcript is redrawn.
  `/new` (alias `/clear`): new session, "Started new session <id>."; with args "Usage: /new".
  The TUI generates an LLM title by default (TUI_TITLE_GENERATION_CONFIG = {}).

### Design: the first stage (smallest faithful)
1. Data root (COORDINATOR DECISION, see open decisions). `chat_store::session_db_path(env,
   cwd) -> Result<String, String>` ports getSessionDbPath: `ZCODE_SESSION_DB_PATH` /
   `ZCODE_SESSION_DB`, `~/` expansion, relative -> cwd, else the default.
2. Store opened at start: `ScreenStore::open(db_path) -> Result<ScreenStore, String>` over
   `zc_adapters::storage::session_store::SqliteSessionStore::open_startup` (WAL, busy 5 s, the
   23 migrations). Failure: the screen runs unsaved and shows one notice (deviation: the
   original exits).
3. The session row is created at the first prompt (as the original), with the entries
   model_selection and execution_state. Each turn is written as it happens, in the pinned
   order and row shapes above, from the turn thread (synchronous, as the original awaits).
4. Todos through the real repository: `ScreenStore::session_port() -> Arc<dyn
   ToolSessionStore>` (read_todos/update_todos = todo table; get_session/messages = the
   store), so ReadSessionContext finds the current session (after its first prompt) and every
   earlier one by id.
5. List and reopen: `--resume <id>`, `--continue`/`-c`, `/resume` (bare: the list), `/resume
   <id>`, `/continue`, `/new` and `/clear` (= new session, message as the original). Reopen =
   load rows -> the screen's items (user rows, replies with thinking/answer/tool rows, hidden
   reminders/notices), the todo list (sidebar), mode + plan flag (execution_state entry), and
   the session id; the next request is built from those items, so the model reads the saved
   history (pinned rule: what was not saved is not replayed).

### chat_store.rs API (lane t2 writes; lane t3 calls)
- `pub fn session_db_path(env: impl Fn(&str) -> Option<String>, cwd: &str) -> Result<String,
  String>`; `pub const RESUME_CONTINUE_CONFLICT: &str` ("--resume and --continue cannot be used
  together."); `pub fn no_resumable_session(cwd: &str) -> String`.
- `pub struct ScreenStore` (Clone; Arc<SqliteSessionStore> inside): `open(db_path)`,
  `list_sessions(directory, limit) -> Result<Vec<SessionInfo>, String>` (roots, newest first),
  `latest_session(directory)`, `load(session_id) -> Result<LoadedSession, String>`
  ("Session not found: <id>"), `session_port() -> Arc<dyn ToolSessionStore>`,
  `set_execution_state(&SessionFacts, mode, plan_enabled)`, `set_model(&SessionFacts, model)`
  (both only once the row exists), `begin_turn(&SessionFacts) -> TurnRecorder`.
- `pub struct SessionFacts { session_id, start_directory, model_id, provider_id, mode,
  plan_enabled, env_info, tool_names, version }` (what the rows carry; built by lane t3 from
  ChatSession).
- `pub struct TurnRecorder` (one per turn, moved into the turn thread; every call returns
  Result<(), String>): `user_prompt(text)` (row on first use + prompt message),
  `task_notice(body)` (persistSyntheticUserNoticeForSession, source task_notification),
  `reminder(source, body)`, `follow_up(text)`, `continuation(text)` (shapes pinned in the
  build stage), `step_started(cwd)`, `reasoning(text, start_ms, end_ms)`, `text(text,
  start_ms, end_ms)`, `tool_pending(call_id, tool, input, declaration_index)`,
  `tool_running(call_id)`, `tool_settled(call_id, &ToolExecutionResult)` (settleToolResults'
  state block), `step_finished(finish, usage)`, `turn_ended(outcome)` (updateSession
  lastOutcome + timeUpdated).
- `pub struct LoadedSession { info: SessionInfo, items: Vec<RestoredItem>, todos:
  Vec<TodoItem>, mode: Option<(String, bool)>, model: Option<String>, counts: ResumeCounts }`;
  `pub enum RestoredItem { User(String), TaskNotice(String), Reply(Vec<RestoredPart>) }`;
  `pub enum RestoredPart { StepStarted, Reasoning(String), Text(String), Tool(RestoredTool),
  Reminder { source, body }, Continuation(String), FollowUp(String), StepFinished }`;
  `RestoredTool { call_id, tool, input, status: Completed { content } | Error { content,
  message } | Interrupted, display: Option<Value> }` (screen-neutral: lane t3 turns them into
  its PartChange/ToolCall rows with its own row builder).
- Texts: `format_resume_result(id, directory, &ResumeCounts)`, `format_new_session_result(id)`,
  `session_list_text(&[SessionInfo])` (the selection's rows as a notice, see D4).
- Helpers ported inside it unless R16 grants the real files: titleFromInput, slugify,
  projectIdFromDirectory (runtime/helpers/project.ts), buildExecutionStateEntry
  (runtime/execution-state.ts), shortId/formatTime (command-center/utils.ts).
- Tests in a `#[cfg(test)]` module of chat_store.rs: scratch database beside the test
  executable, expected rows from the probe; never the real root (no new test file needed).

### Out of the first stage (and why)
- usage tables model_usage/tool_usage/turn_usage: no reader on the screen; statistics only.
- LLM title generation: an extra request to the single local endpoint; first_input title only.
- shell environment snapshot entry; agent listing reminder (no Agent tool on the screen).
- forks, `/fork`, `/rewind`, revert, soft delete, session-input ledger, goals, workflows,
  input history table (up/down recall stays in memory), media attachments.
- readFileState / serialization / display in completed tool metadata: the port's
  `ToolExecutionResult` has no such fields (R17); consequence: after a reopen an Edit needs a
  fresh Read, and Write/Edit rows reopen without their diff box.
- the selection panel (zc_tui app_selection_panel.rs, app_selection_state.rs are skeletons):
  bare `/resume` prints the list as a notice with full `/resume <id>` commands (D4).

### Open decisions (coordinator)
- D1 data root: (a) the original's `~/.zcodium/cli/db/db.sqlite`, shared with a real ZCodium:
  both programs write one WAL file (busy wait 5 s each; rows are per session, but the same
  session open in both at once interleaves with no lease); each lists the other's sessions of
  the same directory in /resume; a NEWER ZCodium's extra migrations are ignored by the port's
  runner (unknown applied ids are skipped), after which the port inserts with the older column
  set (fails on any new NOT NULL column without default) ; an older ZCodium reads a port-made
  database unchanged (same ids + checksums); a changed historical migration SQL ->
  "Migration checksum mismatch: <id>" -> unsaved run. (b) a polybius root with the same layout,
  `~/.polybius/cli/db/db.sqlite` (backups `~/.polybius/backup`), with the ZCODE_ variables still
  honoured to point at ZCodium's file on purpose. Recommendation: (b).
- D2 modelSelection.providerId for the screen's endpoint (ZCodium cannot rebuild a model from
  an unknown provider when it resumes a polybius session).
- D3 write failure mid-turn: original fails the turn; proposal: one error notice, saving stops
  for the run, the conversation goes on.
- D4 bare `/resume` as a notice list (now) or the selection panel ported first.
- D5 `version` value (polybius's version proposed); D6 `/clear` becomes `/new` (today it only
  clears the screen).

### Still to pin in the build stage (probe before each test)
Escape mid-stream and mid-tool (cancelled/interrupted parts, lastOutcome values,
interruptedToolCount), plan-mode reminders, continuation and follow-up rows, task_notification
rows through the runtime, denied and invalid-input tool states, resumed request vs the screen's
history_messages, the env precedence of the two ZCODE_ variables in a real environment.

## Brief 3, part 3: completion notices -- lane t2's side done (STOP: report); call = R14
- Probe `lanes/t2/notice_probe.ts` (original): mid-turn each notice is its own user message
  `<system-reminder>\n{TASK_NOTIFICATION_PREFIX}{notice}\n</system-reminder>` after the whole
  tool-result batch (drained before the step's reminders, only after the turn's first
  request); idle: all pending notices joined by "\n\n" in one such message that starts a turn;
  with mid-conversation system on, mid-turn notices merge into one `system` message (not the
  screen's case). A Bash notice escapes every `<`, so the builder's tag escaping never applies.
- polybius chat_tools_exec.rs: `BackgroundTaskNotice`, `TASK_NOTIFICATION_PREFIX` (copy of
  incoming-message.ts's text, lane t3's unported file), the tracker's queue (`NoticeQueue`),
  `ExecPorts::take_background_task_notices()` (mid-turn bodies),
  `take_background_task_notice_batch()` (idle body), `set_background_task_notice_wake(..)`.
  DECISION: `cancel_background_tasks()` (Escape, exit) claims the notices of the tasks it stops:
  no notice and no wake follow a user's stop (ZCodium does not stop on Escape, so it never
  wakes the model after one); TaskStop by the model still notifies, as in ZCodium.
- Test bash_tool `completion_notices_are_handed_out_once_in_the_original_form`: idle batch of 2
  (failed exit 3 + completed), handed out once, registry notified; mid-turn 2 bodies (completed
  + TaskStop "was stopped"); Escape: no wake, no notice. task_output test pins `parse.defaults`
  again (R13 fixed by the coordinator).
- Checks 2026-12-01: `fmt-mine` clean; `clippy-mine` zc-core, polybius: none; `mine` 0/0;
  tests zc-libs 150, zc-core 160, zc-adapters 113, polybius 63 unit + agent_loop 4 + approval 22
  + bash_tool 17 + file_tools 3 + home_file 3 + tools 3, 0 failed; bash_tool 5 repeated runs
  17/17 each, 1.97-2.02 s.
- Not ported: the batch's `originMeta` title (titles joined by a middle dot, "+N"; no row of the terminal screen shows
  it), the session-input ledger, the stale-branch drop (no rewind on the screen).

## Brief 3, part 2: TaskOutput, TaskStop, background tracking -- done (STOP: report)
- zc-core (whole files unless named): background_task_registry.rs, background_tasks.rs (Bash and
  generic execution-port path), task_output.rs, task_output_bash.rs, task_output_projection.rs,
  task_stop.rs (+ BackgroundTaskControlPort types from the original's tool/types.ts),
  bash_background_lifecycle.rs: seam `RuntimeTaskPorts` + `runtime_task_ports(context)`
  (REQUESTS R12).
- polybius chat_tools_exec.rs: LazyExecutionAdapter holds the session's
  InMemoryRuntimeTaskRegistry, the BackgroundTaskTracker (made with the adapter, closed with the
  port) and a projection of the tracker's event payloads; the Bash entry's handler is wrapped to
  track a backgrounded call (the executor's step after the handler); ScreenBackgroundTaskControl
  ports the local_bash branch of runtime/methods/background.ts stopBackgroundTask; TaskOutput and
  TaskStop are registered after Grep (request order is the provider-visible order anyway).
- Probe `lanes/t2/task_tools_probe.ts` (original TaskOutput/TaskStop handlers with fakes, and the
  original BackgroundTaskTracker on the original adapter: 3 background commands).
- Tests (all values from the probe): zc-core task_output 3 (handler: 11 probe cases incl. the
  30,000-byte running prefix, stdout+stderr files, same-file stderr, 8 MiB tail with
  "[1024KB of earlier output omitted]", snapshot-text fallback, timeout, removal, abort, progress
  event), task_output_projection 1, background_tasks 1; polybius bash_tool +3:
  golden TaskOutput/TaskStop definitions; TaskOutput/TaskStop on the screen's call path (unknown
  ids, not_ready with the first line, TaskStop text and key order, process group gone from /proc
  within 4 s, success/killed/exit 137/"Execution cancelled", second stop "is not running (status:
  killed)"); the tracker vs the original (registry states, 3 notification texts, origin meta,
  started/completed key sets and statuses).
- Deviations: the command in TaskStop's success text comes from the tracker's started payload,
  as the original's projection gives it (`commandFromRuntimeTask` of background.ts, read, not
  run: the original runtime was not started); TaskOutput's unknown-id
  check runs in the handler (after permission) not in validateInput (no registry there, R12);
  tracker events stay inside the port (no event log), session id empty; no stop events
  (cancelRequestedAt) appended; no logger. Subagent/workflow tracking not ported (module text).
- Found: R13 (absent `block` rejected by the contract's schema).
- Checks 2026-12-01 (lane t3's files as they were): `fmt-mine` clean; `clippy-mine` zc-core and
  polybius: none; `mine` whole build 0 errors 0 warnings; tests: zc-libs 150, zc-core 157,
  zc-adapters 113, polybius 62 unit + agent_loop 4 + approval 22 + bash_tool 16 + file_tools 3 +
  home_file 3 + tools 3, all passed, 0 failed; bash_tool repeated 5 times: 16/16 each,
  1.97-1.98 s.
- NOT DONE (part 3, not started by order): the notification queue on the screen
  (`enqueue_background_task_notification` is None), delivery to the model.

## Brief 3, part 1: runtime task registry, notification text, notification policy -- done
- zc-core runtime_task/registry.rs (whole file): RuntimeTaskType, usage, pending messages,
  message sink (Arc, equal by identity), RuntimeTaskSnapshot (SubagentTaskSnapshot's fields
  flat), trait RuntimeTaskRegistry, InMemoryRuntimeTaskRegistry (stamping of off-peak id and
  branch generation, Map order + JS object key order in `all()`, listeners as a Set by Arc,
  blocking waits through zc_rt deferreds, cancel = Err(reason) and the waiter is dropped),
  is_terminal_runtime_task(status), has_running_background_runtime_task.
  Decision: `update`'s patcher runs under the registry lock (atomic claim, as single-threaded
  JS); listeners and waiter resolution run after the lock is released.
- notification.rs (whole file except the provider-stop block, see below): every task type's
  shape, workflow guidance (all 3 terminal words x 5 stop reasons + fallback), usage lines,
  120,000 UTF-16 cap, escapeXml / local-bash escaping. Em dashes of the original's guidance are
  written `\u{2014}` in the source.
- notification_policy.rs (whole file).
- Probe `lanes/t2/runtime_task_probe.ts` (original): 37 registry/policy lines, 27 notification
  cases (UTF-16 length + FNV-1a 64; 3 also in full) incl. astral characters cut at the cap.
  Rust tests: registry 4, notification 2 (27 cases), policy 1 (48-row table): 7 passed, all
  values equal on the first run. `clippy-mine -p zc-core` none.
- NOT PORTED: notification.ts's re-exports of workflow-notification-copy.ts and the
  provider-stop `<error>` block (`formatWorkflowProviderStopError`): that file is lane t3's
  skeleton (REQUESTS R11). Unreachable on the screen (no workflows).

## User's decision 2026-12-01 (coordinator 03:12): the interim unread-command rule is gone -- done
- Removed from zc-core bash.rs: `INTERIM_UNREAD_DANGEROUS_RULE` ("safety.bash.unread-command"),
  its helper `may_hold_dangerous_command`, the `Unsupported` arm in
  `resolve_bash_permission_capability`, the doc bullet, the unused `analyze_bash_command` import.
  A line the shell parser rejects carries no user-approval rule in guarded mode (the screen's
  yolo), as in the original. Kept: the matcher's rules for lines the parser reads (`rm -rf build`
  still asks once in yolo); the build-mode deviation (an early-stopped line is not read-only).
- Original pinned (`./x js lanes/t2/capability_probe.ts`, guarded): `rm -rf 'unterminated` none,
  `ls; valueOf; rm -rf build` readOnly; the port answers no rule for both (the second is not
  read-only here, so its capability is none; guarded runs it without a question either way).
- Tests: zc-core `--lib bash` 42 passed; polybius bash_tool 13 passed (guarded part now: `ls; rm
  -rf y` asks with safety.bash.remove-critical-path and `y` stays; `ls; valueOf; rm -rf y` runs
  without the panel and `y` is gone; recorded rules = [remove-critical-path] only). `mine -p
  zc-core` 0/0, `clippy-mine -p polybius` none. Lane t3's chat_tools.rs still names the rule in
  two doc comments and one decision test (coordinator tells lane t3).

## Block B -- part 1 done (background commands), part 2 BLOCKED on R9
- BLOCKED on R9 (REQUESTS.md): TaskOutput, TaskStop (via backgroundTaskControlPort ->
  runtime/methods/background.ts stopBackgroundTask), the background tracker
  (executor/background-tasks.ts, background-task-registry.ts) and the completion notifications
  all read/write RuntimeTaskRegistry (runtime_task/registry.rs, owned by t1/t3, skeleton).
  Until then the Bash result still says "You will be notified when it completes" (the
  original's text) but no notification comes; the model can Read the output file.
- DONE: zc-adapters node_execution_adapter_lifecycle.rs (start, runBashWithBackgroundLifecycle,
  getBackgroundTask, waitForBackgroundTask, cancelBackgroundTask, readBackgroundBashOutput,
  plus cancel_all_background_tasks), base.rs records + `new_shared` (weak self-reference) +
  close stops/joins background tasks, run.rs RunHooks (on_exit, progress off in background),
  results.rs normalisers, execution_adapter_types.rs lifecycle types, node_execution_adapter.rs
  port methods (shared adapter only).
- DONE: bridge (R4) in polybius chat_tools_exec.rs: LazyExecutionAdapter (shared adapter) is
  ExecutionPort + BashBackgroundLifecycleExecutionPort + BackgroundControl; `ports_with`;
  `ExecPorts::cancel_background_tasks`. Lane t3 must call it on Escape and exit (R10).
- Original's text pinned by lanes/t2/background_probe.ts (original Bash handler on its own
  adapter): explicit and auto-on-timeout both answer "Command running in background with ID:
  exec_<uuid>. Output is being written to: <root>/<session>/<call>-stdout.log. You will be
  notified when it completes. To check interim output, use Read on that file path."; snapshot
  running with a pid; cancelBackgroundTask -> cancelled.
- Behaviour change on the screen (as the original with a lifecycle port): a command that
  overruns its time limit moves to the background instead of being stopped (test renamed
  `echo_a_failure_and_a_command_moved_to_the_background_at_its_time_limit`).
- Tests: bash_tool 13 passed (new: the time-limit move, and
  `background_commands_run_on_and_the_stop_of_the_screen_kills_their_process_groups`: two
  background tasks, process groups read from /proc/<pid>/stat field pgrp, all members gone
  within 4 s of cancel_background_tasks, statuses cancelled); 5 repeated runs 13/13 each,
  1.95 s per run.
- Deviation (user's order): Escape stops background tasks; in the original they survive Escape.
- Checks 2026-12-01 (lane t3's files in the tree as they were): `clippy-mine` on zc-libs,
  zc-core, zc-adapters, polybius: none; `mine`: 0 errors, 0 warnings whole build; tests:
  zc-libs 150, zc-core 143, zc-adapters 113, polybius 59 unit + 4 + 19 + 13 (bash_tool) + 3 +
  3 + 3, all passed, 0 failed.
- Not ported in the adapter (named in execution_adapter_types.rs): the piped-execution hooks
  of the lifecycle (onPersistedLimit, shouldStopOnPersistedLimit,
  sharePersistedOutputLimitAcrossStreams, shouldRetainExecutionAfterRootExit); the screen only
  sends Bash commands (one output file) to the background.

## Registry wired in (after the coordinator's commit 5c2cd75, R6 + R7 done) -- done
- generated/bash_command_registry.rs: `include_str!("bash_command_registry.json")`. Lazy: the
  first lookup indexes the top-level object with one byte scan (key -> value span), a node is
  parsed from its span on first request; test compares all 707 lazy nodes with the full parse.
- Release measurements (`ZC_LANE=t2 ./x test -p zc-core --release --lib embedded_registry --
  --nocapture`, 3 runs): full serde parse 71,169 / 71,177 / 72,330 us; index scan 1,700 / 1,729
  / 1,744 us; first lookup of `git` (index + node) 2,046 / 2,072 / 2,072 us. (Before the lazy
  index: 5 full parses in one run 116,142 / 41,336 / 40,236 / 50,894 / 65,228 us.)
- Release binary (`ZC_LANE=t2 ./x build -p polybius --release`, same code, only the data
  constant switched): `"{}"` 16,295,536 bytes, embedded 18,204,272 bytes: +1,908,736 bytes for
  1,906,184 bytes of JSON.
- tool_perf: safe command name through `has_bash_command_registry_entry`; bash_output tests
  now expect `echo` / `cd` (original: classifySafeCommandIdentity("echo hello") =
  {"count":1,"name":"echo"}, ("cd /") = {"count":1,"name":"cd"}).
- Registry table (lanes/t2/registry_probe.ts): 72 rows of suggested rules + safe name + count,
  combined e7ecd159, equal. `ZC_LANE=t2 ./x test -p zc-core --lib`: 142 passed, 0 failed.

## Block A, piece 1: unbash 4.0.1 port (crates/zc-libs/src/bash) -- done
- types.rs, chars.rs, word.rs, parts.rs, lexer.rs, arithmetic.rs, parser.rs: the whole package
  except printer.js (not used by ZCodium's analysis; no skeleton). UTF-16 code units throughout.
- Proof (`ZC_LANE=t2 ./x test -p zc-libs --lib bash::`, 3 tests pass):
  - differential table: 288 hand cases x 4 variants (plain, inside `$( )`, inside a function
    body, as a here-document body) = 1152 rows, tree as JSON on both sides (getters of
    ArithmeticCommand/ArithmeticFor included), combined FNV digest 5e5a1295 equal;
  - seeded random rows (xorshift32 over 150 fragments, 1 to 16 each): 4000 pinned (a2217d67);
    one-off sweeps 30000 (fc6488f5) and 100000 (610451c0) equal on both sides;
  - probe: `./x js lanes/t2/unbash_probe.ts [--random [N]] [--rows | --show N | --throws]`; it
    reads the case and fragment blocks from parser.rs (one input list for both sides);
  - nesting limit test: every recursive construct past the limit on a 1 MiB thread.
- Quirks of the original found by running it, kept as they are (they are the parser's
  behaviour; the policy consequences are decided in the analysis, see below):
  - `toString` / `valueOf` in command position are found on Object.prototype by the
    reserved-word lookup: the script ends there silently (`ls; toString; rm -f x` parses to
    `ls` alone, no error). Same for a list terminator in command position: `ls; fi; pwd` and
    `ls; then pwd` parse to `ls` alone, no error.
  - a here-document's target word carries stale positions (targetPos of an earlier token).
  - `(( a = 1 + 2 )) > out`: the node takes position and (empty) body of the token after the
    redirect (the parser keeps a reference to a reused token object).
  - `echo >` gets the previous word's text as target content.
- Deviations (all named in the module texts):
  - The original loops forever on `$'...\` with the backslash last in its window; here the
    parse fails (`ParseFailure`) or the word is `unresolved`.
  - Nesting deeper than MAX_NESTING = 48 levels (measured: about 0.8 MiB of debug-build stack
    at the limit, nested `if` the worst) fails; JavaScript goes on until its stack runs out.
  - Word parts are computed when the word is built, under a child context; a word whose parts
    cannot be computed (the original would throw a stack overflow or hang when it reads it,
    e.g. an unterminated backtick ending in `>`) is marked `unresolved` instead of failing the
    parse (the original only fails when the word is read, and drops some words unread).
  - Lone surrogates (left by the original's `slice(..., pos - 1)` of an unterminated
    construct ending in an astral character) become U+FFFD; the probe applies the same mapping
    before hashing, so the table pins everything else.
- Request: crates/zc-libs/src/bash/mod.rs still says "NOT YET PORTED" (REQUESTS.md R6).

## Block A, piece 2: analyzeBashCommand on the parser (bash_command_parser.rs) -- done
- Whole file ported. Differential table (lanes/t2/parser_subset_probe.ts, now reading the case
  block ANALYSIS_CASES + 3000 seeded random rows from ANALYSIS_FRAGMENTS out of the Rust file):
  3094 rows, JSON.stringify(analysis) digests equal (combined 0d01cf15). It replaces the
  446-row simple-subset table of 2026-11-26.
- SAFETY DEVIATION (probe lanes/t2/early_stop_probe.ts): unbash stops at a token that cannot
  go on in command position (`fi`, `done`, `then`, `)`, `;;`, `toString`, `valueOf`) and the
  original drops the rest silently: `ls; valueOf; rm -rf build` is judged read-only (runs
  without approval in build mode) and not dangerous in guarded mode, while bash runs the rm.
  Here `Script.unparsed_rest` is set and the analysis is unparseable (asks).
- Where the original throws or hangs while reading a word (only possible through the ANSI-C
  loop in a substitution, e.g. `echo $(echo $'a\x`; `timeout 8` exit 124), the analysis is
  unparseable. `a \`b>` answers as the original (the recursing word is never read).

## Block A, piece 3a: read-only policy -- done
- bash_readonly_policy*.rs (types, flags x5, simple commands, git subcommands x2, multiword x2,
  commands, callbacks, git callbacks, argv, argv_direct, argv_flags, argv_git, argv_io),
  bash_git_runtime_safety.rs, bash_semantics.rs (isSearchOrReadBashCommand,
  isBashReadOnlyCommand, isSimpleReadOnlyBashCommand, isRuntimeReadOnlyBashCommand,
  hasBestEffortWritePattern; the file is complete).
- Tables generated from the original's runtime values by lanes/t2/readonly_tables_gen.ts
  (FlagSet per kind; spreads resolved).
- Differential table lanes/t2/readonly_probe.ts: every policy prefix x 76 suffixes + 150 lines =
  11998 rows, six verdict bits per row, combined a47951e0 equal.
- bash_semantics tests updated to the original's values now that the parser reads them
  (`[ -f x ]` exit 1 = "Condition is false", `cat f | grep x` = "No matches found",
  `mkdir a && cd a` silent; pinned by running the original).
- Deviations: git runtime safety does not NFC-normalise paths; X_OK is the mode's execute bit.

## Block A, piece 3b: rule policy, registry, capability -- done (registry data missing)
- bash_command_rule_evaluator.rs, bash_command_permission_policy.rs: done (values of
  lanes/t2/rule_policy_probe.ts in the test). generated/bash_command_registry.rs: types, JSON
  parser, lookup; THE DATA IS NOT EMBEDDED (1.9 MB, file outside the list, REQUESTS R7): no
  stable prefix outside the policy's overrides (`pnpm --dir x run lint` gives the exact command
  instead of `pnpm run lint:*`); tool_perf categories stay "other".
- bash.rs: `resolve_bash_permission_capability` = the original (guarded rule first, then the
  read-only capability in every mode) plus the guarded deviation below;
  `is_bash_input_read_only`, `is_bash_input_concurrency_safe`, `check_bash_input_permissions`.
- Guarded mode now (piece 4 of the brief): the interim rule `safety.bash.unread-command` stays
  only for a line the parser REJECTS (parse error, or stopped early) that holds a dangerous
  word; the original runs such a line without a question (deviation). Lines the parser reads
  get the original's rule or none (`(rm -rf x)`, `if ...` stay unsupported and run, as in the
  original). Tests: bash.rs guarded test and guarded/command.rs table now state the original's
  answers (lanes/t2/capability_probe.ts, lanes/t2/guarded_probe.ts rows 122-137).
- `ZC_LANE=t2 ./x test -p zc-core --lib`: 127 passed, 0 failed.

## Block A, piece 5: screen proof -- done
- crates/polybius/tests/bash_tool.rs `read_only_commands_run_without_the_panel_and_the_rest_asks`:
  build mode, `ls -la` and `cat f | grep x` run with no question (output checked); `rm f`,
  `ls; rm -rf y`, `ls; valueOf; rm -rf y` ask (rule `mode.build.*`), denied, nothing removed;
  guarded mode, `ls | wc -l` runs, `ls; rm -rf y` asks `safety.bash.remove-critical-path`,
  `ls; valueOf; rm -rf y` asks `safety.bash.unread-command`. bash_tool: 12/12 pass.
- Lane t3: no code change needed (REQUESTS R5b; doc comments in chat_tools.rs are stale).

## Checks of Block A (2026-11-30, lane t3's files in the tree as they were)
- `ZC_LANE=t2 ./x fmt-mine`: applied. `clippy-mine -p zc-libs -p zc-core -p zc-adapters -p
  polybius`: no findings. `mine` (same crates): 0 errors, 0 warnings in the whole build.
- `ZC_LANE=t2 ./x test -p <crate> --no-fail-fast`: zc-libs 150 passed; zc-core 130 passed;
  zc-adapters 104 passed; polybius 57 unit + 4 + 14 + 12 (bash_tool) + 3 + 3 + 3 integration
  passed. 0 failed anywhere.

## Not verified
- No live model, no `polybius chat` run (forbidden for lanes).
- printer.js of unbash not ported (unused by the analysis).

Stage 1 (foreground Bash) is done and installed. Then, by the user's order, the guarded block
and the search tools (Glob, Grep; below) are done. Stages 2 and 3 not started.

## Guarded block (simple analysis, guarded matcher, runtime capability)
- bash_command_parser.rs: real analysis for the simple subset (one command of literal words:
  ASCII letters/digits, `- _ . / , : = @ % + ^`, non-ASCII alphanumerics; spaces/tabs between
  words; leading/trailing spaces, tabs, line feeds; first word without `=` and not a reserved
  word). Proven against unbash by a differential table: 446 generated inputs
  (lanes/t2/parser_subset_probe.ts, mirrored in the Rust test); 370 are a single plain command
  in the original, the port reads 287 of them, and all 287 equal the original's analysis byte
  for byte (SHA-256 of JSON.stringify, positions included). Everything else stays unparseable.
- guarded/command.rs, options.rs, wrappers.rs, git.rs, find.rs: done (POSIX and Git Bash).
  121 probed simple commands give the original's verdict, rule and range; the 16 probed
  commands beyond the subset answer Unsupported here (the original matches 12 of them).
  guarded/cmd.rs, windows_delete.rs: not ported (Windows; CMD dialect and Git Bash robocopy
  answer Unsupported).
- bash.rs `resolve_bash_permission_capability`: guarded branch done + interim rule; read-only
  branch is stage 3. The call lane t3 must make: lanes/t2/REQUESTS.md R5.
- Unlocked on the result path (pinned by bash_core_probe.ts): `No matches found` etc. for exit
  status 1 of simple commands, silent commands (`mkdir a`, `cd /`), `sed -i` as Update.
  Still not (beyond the subset): `[ -f x ]`, `cat f | grep x`, `mkdir a && cd a`.

### What guarded mode does with a command the analysis cannot read (2026-11-26; SUPERSEDED
### 2026-11-30 by Block A piece 3b above: the rule now covers only lines the full parser rejects)
- ORIGINAL (permission/service.ts, probed with lanes/t2/guarded_probe.ts): only a `Matched`
  result yields `userApprovalRule`; `Unsupported` (the original's matcher could not read the
  command: a parse error, a subshell, an `if` block, an unknown wrapper option, an interpreter
  like `bash -c`) yields nothing, and guarded mode then ALLOWS the call without a question
  (`mode.yolo`, "Yolo mode bypasses permission prompts").
- THIS PORT (interim, until the full parser): the analysis reads far fewer commands, so
  Unsupported also covers commands the original matches (`rm -rf "build"`, `rm -rf $X`,
  `cd x && rm -rf y`, `rm -rf *`, `x=1 rm -rf y`, `rm -rf x &`). Therefore
  `resolve_bash_permission_capability` returns the interim rule `safety.bash.unread-command`
  for an unreadable command whose words could name a dangerous command (see R5), so guarded
  mode asks (single use). Unreadable commands without such a word (`ls | wc -l`) run without a
  question, as in the original. Net effect: every command the original asks about in guarded
  mode is asked about here too; a few more are asked about (`echo rm -rf x | cat`,
  `bash -c "rm -rf x"`).

## Files

### zc-core (crates/zc-core/src/tool/handlers)
- tool_perf.rs: done. Hand-written SHA-256 (zc-core has no hash dependency) gives the
  original's 13 probed `commandHash` values. Not ported (stage 3): the BASH_COMMAND_REGISTRY
  lookup of a single parsed command name (unreachable with the interim parser; answers "other").
- bash_command_parser.rs: done on the unbash port (Block A piece 2, 2026-11-30).
- guarded/command.rs, options.rs, wrappers.rs, git.rs, find.rs, word.rs: done (POSIX, Git
  Bash); cmd.rs, windows_delete.rs: not ported (Windows).
- bash_semantics.rs: done (2026-11-30).
- bash_metadata.rs: done.
- bash_image_output.rs: done for a context without an image processor port (the context has no
  such field yet); the resize branch comes with that port.
- bash_output.rs: done (`now_ms` passed in for the gh rate-limit hint; no context parameter).
- bash_model_content.rs: done (all 24 probed texts equal).
- bash.rs: done for the foreground. Not ported: command telemetry (PORTING section 7),
  resolvePermissionCapability / isBashInputReadOnly / checkBashInputPermissions /
  resolvePermissionRulePolicy (stage 3), applyBashReadFileStateEffects (stage 3), the
  embedded-search prelude in the request (no `embeddedSearch` context field).

### zc-adapters (crates/zc-adapters/src/exec)
- execution_utils.rs, execution_adapter_types.rs, output_encoding.rs, bash_output_preview.rs,
  bash_progress_poller.rs, bash_file_output.rs, process_tree.rs, bash_shell_provider.rs,
  execution_command.rs, cwd_capture.rs, embedded_search_prelude.rs, bash_startup_script.rs,
  shell_init_snapshot.rs, output_collector.rs, node_execution_adapter_base.rs,
  node_execution_adapter_results.rs, node_execution_adapter_process.rs,
  node_execution_adapter_run.rs, node_execution_adapter.rs, index.rs: done for the foreground,
  POSIX only.
- node_execution_adapter_lifecycle.rs: not ported (stage 2).
- bash_resource_telemetry.rs: not ported, by design (no telemetry).
- windows_executable.rs: not ported (Windows out of scope; zc_rt::child is Unix only).
- Windows branches of output_encoding (chcp), bash_shell_provider (Git Bash / CMD detection),
  execution_command (argv executable lookup, .cmd shims): not ported, named in module texts.
- bash_file_output.rs `diagnoseLostBashOutput`: not ported (needs statfs = unsafe libc, not
  allowed in zc-adapters); reports nothing.

### polybius
- src/chat_tools_exec.rs: done. `entries()` = [Bash] (timeout policy from the environment,
  description with embedded search on = golden). `ports()` = a lazily made NodeExecutionAdapter
  (no thread, no file until the first command), `bash_background` empty until stage 2.
- tests/bash_tool.rs: 7 tests, all pass.

## Decisions and deviations
- Direct file stdio: the original hands the output file's fd to the child as stdout and stderr.
  zc_rt::child only gives pipes, so the run prepends `exec >>'<file>' 2>&1` to the shell
  script (file pre-created by the adapter: O_APPEND|O_CREAT|O_NOFOLLOW, 0600) and appends what
  still reaches the pipes (login-profile output before that line).
- Stop semantics as the original: a stopped Bash run returns at once with exit code 143
  (timeout) or 137; SIGTERM to group + descendants now, SIGKILL 1.5 s later from a pending-kill
  thread joined by `close()`.
- /tmp: ZCodium puts Bash output files (bashOutputTempDir) and cwd capture files in
  os.tmpdir(). The screen uses TMPDIR when set and not under /tmp, else `<storage>/cli/tmp`.
  The adapter itself keeps the original default (os.tmpdir() of its environment) when no
  directory is given.
- Handler JSON output omits `perf` (non-enumerable in the original); the typed BashOutput
  carries it. Key order of the JSON output = contract (BashOutputSchema) order.
- Escape: the handler returns the adapter's cancelled output; ZCodium's executor shows the
  entry's cancellation message instead (request R1).
- The shell init snapshot creation runs `<shell> -c -l <script>` through run_child (10 s,
  1 MiB cap); non-zero exit, timeout or overflow = no snapshot (execFile rejects there too).
- Executable check of shell candidates: metadata + execute bit (no access(2) in zc-adapters).
- Generic (non-Bash) child stop: zc_rt supervisor kill_tree with 750 ms SIGKILL delay (signals
  descendants too, not only the group).

## Checks of the guarded block (2026-11-26, after 10:30)
- `ZC_LANE=t2 ./x mine -p zc-core`: 0 errors, 0 warnings; `clippy-mine -p zc-core`: none.
- `ZC_LANE=t2 ./x test -p zc-core --lib`: 102 passed, 0 failed (new: parser differential
  446 rows, guarded table 121 + 16 rows, capability, options, updated semantics/metadata/perf).
- `ZC_LANE=t2 ./x test -p polybius --no-fail-fast`: bash_tool 7/7, agent_loop 3/3,
  file_tools 3/3, home_file 3/3, tools 3/3 pass; 3 lib tests (chat_view x2, chat_tools
  `the_default_mode_decides_as_the_original`) and 2 approval.rs tests fail in lane t3's files,
  which t3 is editing at this moment (none of them calls lane t2 code).

## Search tools (Glob, Grep) -- done
- THE SWITCH: `polybius::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED` (const, false).
  false = the original's configuration with the embedded-search branch off: Bash (description
  "Avoid ... `find`, `grep`, `cat`, ..."), Glob, Grep. true = Bash alone with the golden
  description. `entries_for(bool)` builds either.
- Model's tool list now (provider order): Bash, Edit, Glob, Grep, Read, Write (plus whatever
  else the screen registers in its own lane).
- handlers/glob.rs, handlers/grep.rs: done; definitions equal the original (description and
  parameters pinned), every result text pinned by lanes/t2/search_probe.ts. Read-only, no
  approval, `permission: read` with `path`/`input` pattern sources, as Read.
- zc-adapters fs/index.rs `search` module: searchFiles (walk + glob matcher, newest first),
  searchText via `rg` from PATH (original's arguments + `-j1`, `--no-ignore-parent`,
  `--no-ignore-vcs` when the root has no `.git`) and the JavaScript engine as fallback when
  `rg` is absent or cannot start (ported: about 470 TypeScript lines of the fallback engine and
  its helpers). The bundled WASM engine and its worker seams are not ported.
- Grep numeric inputs are truncated to integers (the original passes `String(1.5)` to rg).
- tool/search/*.rs (description, exposure, history, local_projection, search): NOT ported;
  they are the deferred-tool search (ToolSearch, DeferredToolCall), not file search, and the
  screen offers no deferred tools.

## Search tools -- findings (probes)
- The original's decision (core/src/embedded-search/capability.ts, runtime/methods/
  embedded-search-branch.ts, handlers/index.ts registerBuiltInTools): the embedded-search
  branch is ON whenever Bash is available (constant ENABLE_EMBEDDED_SEARCH_BRANCH = true); it
  never depends on the search binaries. Then Glob and Grep are NOT registered and the Bash
  description allows find/grep. Its default backend (bootstrap/src/app/embedded-search-
  backend.ts) is native-binaries bfs/ugrep/rg (env overrides), and the injected shell functions
  fall back to the system find/grep when bfs/ugrep are absent. The only original configuration
  with Bash + Glob + Grep is the branch turned off by that global flag ("disabled_by_global_
  flag"): Bash with the embedded-off description + Glob + Grep, order Bash, Edit, Glob, Grep,
  Read, Write (probed). That is the configuration to build, per the coordinator's order.
- searchFiles: JavaScript walk + glob-to-regex, mtime order. searchText: the bundled ripgrep
  WASM (npm ripgrep 0.3.1 = ripgrep 15.1.0) in a worker, the JavaScript engine as fallback when
  the WASM cannot run. Under bun the worker cannot resolve "ripgrep"; the probe runs the same
  call in-process through setRipgrepWorkerFactoryForTests. Real-engine answers differ from the
  JS fallback (honours .ignore, rg walk order for content/count, multiline lines).
  Plan: rg on PATH (15.2.0 here) with the original's arguments plus `-j1` and
  `--no-ignore-parent` (the single-threaded order and the preopen boundary of the WASM build),
  JS engine when rg is absent; fixture and expected texts in lanes/t2/search_probe.ts.

## Checks of stage 1 (2026-11-26)
- `ZC_LANE=t2 ./x mine -p zc-core -p zc-adapters -p polybius`: 0 errors, 0 warnings (whole build).
- `ZC_LANE=t2 ./x clippy-mine -p zc-core -p zc-adapters -p polybius`: no findings.
- `ZC_LANE=t2 ./x fmt-mine`: applied.
- `ZC_LANE=t2 ./x test -p zc-core -p zc-adapters`: 90 + 104 lib tests pass (31 new t2 tests in
  zc-core, 25 in zc-adapters exec).
- `ZC_LANE=t2 ./x test -p polybius`: all pass (42 unit, bash_tool 7, other integration tests).
- bash_tool repeated 5 times before the zsh test was added: 30/30 pass, 1.06-1.07 s per run.

## Not verified
- No live-model run, no `polybius chat` started (forbidden for lanes).
- The real user environment (fish login shell, zsh picked from PATH, ~/.zshrc sourced into the
  snapshot): the snapshot path is tested with a scratch HOME only.
- Windows, macOS.
