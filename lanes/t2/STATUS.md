# Lane t2 status -- 2026-11-30 (second brief, Block A in progress)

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
