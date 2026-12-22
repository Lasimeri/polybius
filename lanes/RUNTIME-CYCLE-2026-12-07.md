# The runtime's import cycle: how lanes t5, t6 and t7 unwrap it (coordinator, 2026-12-07)

The original's runtime files import each other in a cycle (43 files). In the port that shows as
a deadlock of `WAITS ON:` headers: `runtime/internal.rs` (lane t5) waits on TYPES defined in
three helper files of lane t6, whose FUNCTIONS wait on `AgentRuntime` (lane t5), whose
constructor waits on functions of lanes t6 and t7. No lane may edit another lane's file, so
the cycle is opened in this order, each step by the lane that owns the file, with the items
that cannot compile yet kept IN PLACE inside `#[cfg(any())]` (an item, an `impl` block or an
inner `mod waiting { ... }`), never left out of the file:

1. Lane t6: in `runtime/helpers/project_memory_recall.rs`, `project_memory_extraction.rs`,
   `project_memory_dream.rs` (and any other helper `internal.rs` names): the type definitions
   compile and are exported; every function that takes the runtime stays gated in place.
2. Lane t5: unwrap `runtime/internal.rs` (it needs only those types). Then
   `runtime/agent_runtime.rs`: the `AgentRuntime` struct, `lock()`, `Drop` and what needs no
   missing function compile; the constructor and the methods that call missing functions stay
   gated in place. From here `&AgentRuntime` is a real type for everybody.
3. Lanes t6 and t7 (and t5's own `methods/`): unwrap the functions that take `&AgentRuntime`,
   one file at a time.
4. Lane t5: when `initialize_runtime_tooling` (lane t6) and `create_tool_executor` (lane t7,
   after the field sweep of lane t9) exist, unwrap the constructor, then write the test that
   constructs the runtime.

Each lane writes into its STATUS.md, at the top, which step it has reached and the exact
names it now exports, and reads the other lanes' STATUS.md before deciding what is blocked.

## Ruling on R-T5-15 (coordinator, 2026-12-07): how one runtime method calls another

Since commit 5a69ddc `&AgentRuntime` is a real type (step 2 done). `AgentRuntime` implements
none of the three method traits yet (`internal_methods.rs`, `internal_turn_methods.rs`,
`internal_hook_methods.rs`): their `impl` blocks stand in `methods/index.rs` and can compile
only when all methods have bodies. The original binds late for one reason only:
`installAgentRuntimeMethods` copies the free functions of `methods/*.ts` onto the prototype.
Option (b) of the request is the rule, for lanes t5, t6 and t7 alike:

1. Inside the runtime (every file of `runtime/`, `tool/executor/`, `hooks/` and every other
   file that takes `&AgentRuntime`), a call of another runtime method is a call of the callee
   file's FREE FUNCTION with the runtime as first argument:
   `crate::runtime::methods::events::append_event(runtime, ..)`, never `runtime.append_event(..)`
   through a trait. A file unwraps as soon as the free functions it calls compile.
2. The free function is the port of the original's function: same name in snake case, the
   original's `this: AgentRuntime` as `runtime: &AgentRuntime`, every other parameter and the
   return type exactly as the trait method of the same name declares them. Where a trait
   signature and a free function disagree, the trait signature is corrected by lane t5 (its
   files) and the reason written into `lanes/t5/STATUS.md`.
3. `methods/index.rs` (lane t5, last part) holds the three `impl ... for AgentRuntime` blocks
   and nothing else: every trait method is one line that calls the free function. The traits
   stay the public surface for callers outside the runtime.
4. A function whose callee is still gated stays gated IN PLACE with `WAITS ON: <path of the
   free function>`; the owning lane of the callee reads these notes to order its work
   (callee first).
5. A test of the original that replaces or spies on a method of a runtime instance cannot be
   ported as written: it is ported through the port the method reaches (a fake model, store,
   executor or event sink), or listed in the lane's STATUS.md with its reason. Nothing else of
   the one to one rule changes; the promise rule (one critical section per stretch between
   two awaits) is unchanged.

## Ruling R-T5-21 (2026-12-08): the off-peak branch is not ported

`docs/PORTING.md` section 7 stands: the Z.ai / Zhipu account features (login, coding plans,
off-peak, highspeed) have no behaviour and no network code; types the wire protocol or the
database still needs are kept as plain data. It is an earlier decision of the project and it
ranks above "one to one" for those features. Therefore:

- `OffPeakRuntimeExecution.authority` stays plain data (ticket id, provider id, provider error
  code). `createBinding`, `replaceTicket` and `lifecycle.ts` are NOT ported.
- A runtime function whose original has an off-peak branch is ported WITHOUT that branch, with
  one comment line naming this ruling. `get_off_peak_execution` answers `None`; no code path
  may construct an `OffPeakRuntimeExecution`.
- The tenth brief of lane t5 asked for the authority "as the original has it"; that sentence
  was the coordinator's error and is withdrawn.

## Ruling R-T10-12 (2026-12-08): the smallest gate may be one statement

A call of a function that does not compile yet is gated in the smallest unit that can carry
it. Where gating the whole calling function would climb to an entry point of the agent loop
(`run_model_backed_turn_step`, `run_regular_turn_loop`, `execute_turn_command`,
`enqueue_runtime_command`, `AgentRuntime::new`), the gate is put on the single statement:
`#[cfg(any())]` on that statement with `WAITS ON: <path>` and, in the same comment, what the
code does while the statement is absent. Every such gate is listed at the top of the lane's
STATUS.md. Lane t10 did this for the reactive compaction recovery; it is the rule now.

## Lane t10 is dissolved into lane t11 (2026-12-08)

Lane t10 finished: 30 of 30 files compile, `run_model_backed_turn_step` among them. Its 30
files belong to lane t11 from now on (the model step and the turn loop are un-gated together
in the endgame). `lanes/t10/` stays as the record; its STATUS.md and REQUESTS.md are read,
not written.

## Ruling R-T14-1 (2026-12-09): the workflow script analyzer is reached through an installed host function

The analyzer (`@zcode/dynamic-workflow`, `analysis/analyze.ts`: `analyzeWorkflowScript(scriptText:
string): AnalyzeResult`) stays JavaScript under an external child (`docs/PORTING.md` section 7).
The original calls it as a plain function from twelve places (the workflow tool handlers and
two runtime methods), none of which passes a port. The Rust side keeps that call shape:

- `crates/zc-dwf/src/index.rs` (lane t14's file now) holds the analyzer's vocabulary as plain
  data that decodes the JSON the analyzer returns, keys kept in the producer's order:
  `AnalyzeResult` (`diagnostics`, `ok`, `core`, `graph`, `causality`, `flow`, `handoff`,
  `declared_artifacts`, `model_references`), `CompileDiagnostic`, `DeclaredArtifact`,
  `ModelReference { name, line, column }`, `MODEL_UNRESOLVED_CODE = 9011`. A graph member is
  typed as far as a Rust handler reads into it; what no handler reads stays a JSON value.
- The host surface, in the same file: a trait `WorkflowScriptAnalyzer: Send + Sync` with
  `fn analyze_workflow_script(&self, script_text: &str) -> Result<AnalyzeResult,
  WorkflowHostUnavailable>`; `install_workflow_script_analyzer(Arc<dyn WorkflowScriptAnalyzer>)`
  (process-wide, installed once by the program that owns the JavaScript child); and the free
  function `analyze_workflow_script(script_text: &str) -> Result<AnalyzeResult,
  WorkflowHostUnavailable>` that calls the installed analyzer and answers
  `Err(WorkflowHostUnavailable)` when none is installed.
- `tool/handlers/workflow_script_analysis.rs::analyze_script` keeps the original's one-slot
  memo and returns that `Result`. THE ONE DEVIATION the process boundary forces: the original's
  function cannot fail. A caller turns `WorkflowHostUnavailable` into the failure its own tool
  already gives when workflow execution is not available in the session (each original has
  one); no new text is invented.
- Tests: a scripted analyzer whose answers are the ORIGINAL analyzer's output for the test's
  scripts, captured today by a probe (the probe runs `analyzeWorkflowScript` and prints the
  JSON). The process-wide slot is shared by every test thread: a test installs its analyzer
  through one helper that holds a lock for the test's duration, so tests that use the
  analyzer run one after another and never see each other's answers.
- The program-side implementation (the call into the JavaScript child) belongs to the bridge
  crate of a later wave; until then no analyzer is installed outside tests.

## Ruling R-T7-13 (2026-12-09): the two off-peak tools are not ported

- `off-peak.ts` (279 lines; the entries OffPeakCreate and OffPeakList) belongs to the account
  features that section 7 of `docs/PORTING.md` leaves out (no behaviour, no network code). The
  same rule decided R-T5-21. `tool/handlers/off_peak.rs` is not written.
- `built_in_tools` holds 42 of the original's 44 entries when the port is complete. In
  `handlers/index.rs` the two `WAITS ON` comments for the off-peak entries become one comment
  that says the entries are absent on purpose and names this ruling; the index test keeps the
  two names in its list of entries that never register.
- `RegisterBuiltInToolsOptions.include_off_peak` stays (the original's option shape); with
  `Some(true)` nothing is added, which the option's comment states.

## Ruling R-SCHEMA-1 (2026-12-09): a schema is validated by the zod that built it

- Measured on the original (`lanes/t7/zod_interpreter_probe.ts`): the package `contracts`
  resolves its own zod 3.25.76, every other package zod 4.6.5. A schema object carries its
  interpreter with it: `SubmitResultInputSchema` (built in `contracts`) is a zod 3 object even
  when a file of `core` calls its `parse`. Probe lines: `safeParse({})` on it succeeds (zod 3
  accepts an absent `unknown()` key, zod 4.6.5 answers "expected nonoptional");
  `ReadInputSchema.safeParse({})` answers with zod 3's issue (`"received":"undefined"`,
  message `Required`).
- In Rust: a schema function of `zc-contracts` is parsed with `zc_schema::zod3::parse` or
  `zc_schema::zod3::safe_parse`, never with the methods `Schema::parse` / `Schema::safe_parse`
  (those mirror zod 4.6.5 and are right for schemas built in any other crate).
- Applied by a generated sweep on 2026-12-09: 64 call sites in 36 files of zc-core and
  zc-adapters. Left as they were, on purpose: calls on schemas built outside zc-contracts.
  Still to read by hand: schemas held in a variable before the call, and the one name that
  zc-shared and zc-contracts both define (`workspace_hook_event_name_schema`).
- Lane t7's request R-T7-14 is answered by this ruling: neither the schema nor the schema
  crate was wrong, the handler used the wrong interpreter.

## Ruling R-T14-2 (2026-12-09): the ordering reduction of the display fold is ported

- `reduceOrdering` (`dynamic-workflow/src/analysis/causality-reduce.ts`) is a pure function
  over an already decoded causality graph; the core handler `create-workflow-graph-fold.ts`
  imports it directly. It needs no script parsing and no engine state, so it is ported one to
  one into `crates/zc-dwf/src/index.rs` (a section of its own) and pinned by a probe that runs
  the original on the recorded graphs. Ruling R-T14-1 is unchanged: the parser, the analyzer
  and the engine stay JavaScript.
- Reason: gated, the display keeps every phase edge, which shows edges the original removes,
  and it would do so on every machine without an installed analyzer host.

## Ruling R-T13-4 (2026-12-09): the fork's filter on stored highspeed selections stays

- `session-fork.ts` skips a stored model selection whose provider is one of the two highspeed
  provider ids when it chooses the model of a forked session. Section 7 of `docs/PORTING.md`
  leaves the highspeed feature out (no behaviour, no network code) and keeps what stored data
  needs. This filter reads stored data and removes a selection that this program can never
  serve (a session written by the original may hold one), so it is kept, with the two ids as
  plain data in `session_fork.rs`. It differs from R-T5-21 and R-T7-13, which left out code
  that would have performed an account feature.

## R-T18-6 (2026-12-21): the Bash entry carries both resolvers of the original

- Found by lane t18 run 3 with a probe of the original (`lanes/t18/bash_permission_probe.ts`): in build, edit and guarded modes the original asks 0 times for `echo hi`, `cat`, `ls` and `git status`, and once for `rm -f x.txt` in build and edit.
- `create_bash_tool_entry` (`crates/zc-core/src/tool/handlers/bash.rs`) left `resolve_permission_capability` and `resolve_permission_rule_policy` at `None`; the original's `bashToolEntry` sets both (`core/src/tool/handlers/bash.ts` lines 509 and 510). With `None` every Bash call asks in build mode.
- Ruling: the port sets both, as the original does, and a test pins the four read-only commands and the removal against the probe's rows.
- The chat screen's stated difference (a grant covers the whole tool until the screen exits, in place of a stored command pattern) stays in the screen. The port does not carry it: a host that wants it removes or ignores the rule policy on its side.

## R-T18-7 (2026-12-21): the embedded-search switch becomes a runtime configuration field

- The original offers its Glob and Grep tools only while its embedded-search branch is off. The switch is the constant `ENABLE_EMBEDDED_SEARCH_BRANCH = true` (`core/src/embedded-search/capability.ts` line 4), and the runtime passes `embeddedSearchBranchEnabled: undefined` (`core/src/runtime/methods/embedded-search-branch.ts` lines 11 to 18). The only other input is Bash being unavailable.
- The chat screen's own loop runs with the branch off by an earlier decision of the project (`chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED = false`): it offers Glob and Grep as dedicated tools.
- Ruling: `AgentRuntimeConfig` gets `embedded_search_branch_enabled: Option<bool>`. `None` is the original's behaviour (the constant decides). `Some(false)` is a host's stated difference. The field is read at the two places where the original passes `undefined`: `resolve_runtime_embedded_search_enabled` and the call runner. The bootstrap assembly passes it through from the host's input.
- This is a field the original does not have. It exists because the chat screen on the ported runtime must offer the tools its own loop offers. Every test of the one-to-one behaviour keeps `None`, and one test pins the tool list with `Some(false)` against the original's list with Bash unavailable only where that comparison is exact; otherwise against the branch-off list the screen's own loop builds.

## R-T18-8 (2026-12-21): resume restores every persisted reminder

- Found by lane t18 run 3 with a probe of the original (`lanes/t18/resume_probe.ts`): after a reopen the next request carries turn 1's three reminders (skills, agentsMd, the agent listing) in front of the prompts and the answer. The port's request lacks the agent listing reminder.
- Ruling: a difference from the original, to be closed in `crates/zc-core/src/runtime/methods/resume.rs` with a test whose expected request comes from the probe.

## R-T18-8, result (2026-12-21): no difference in the port

- Lane t5 run 23 ran the original's own runtime fixture through a reopen (`lanes/t5/reopen_fixture_probe.ts`): turn 1, a second runtime that calls `resumeFromStore`, turn 2. The original's second request carries the agent listing reminder, the first prompt, the first answer and the second prompt. The port sends the same message list on the equal fixture (`runtime::methods::resume::reopen_tests::the_request_after_a_reopen_carries_turn_ones_listing_as_the_original`).
- The ruling above called it a difference to close in `resume.rs`. That was wrong: the report that led to it came from a comparison in the chat screen's scenario that leaves system messages out. `resume.rs` is unchanged. What remains is a question for the screen's scenario (in which role the runtime path sends the listing), not for the port.

## R-T18-7, state (2026-12-21)

- Done in commit `1131463`: the field, its use by tool registration, agent listing and context, and its inheritance by a child runtime. `None` gives the original's 31 tools; `Some(false)` gives its 33 with Glob and Grep; both lists and the listing text equal a probe (`lanes/t5/embedded_search_off_probe.ts`).
- Open: the call runner still resolves the capability with `None`. It needs the value on the tool executor's options, whose struct literals are in other files.

## R-ROOT-1 (2026-12-21): the port has its own names for its data

Decided by the project's owner on 2026-12-21. It ranks above the one-to-one rule for the names it covers.

- **Home data root.** The port's data root in the home directory is `.polybius`, wherever the original writes `.zcodium` (the session database, the configuration file, the provider file, logs, command output, shell snapshots, subagent output, workflows, skills, agents, commands, the instruction file). The port never reads and never writes `~/.zcodium`. One constant holds the name (`zc_shared::data_root`); no other string literal of it exists in code that runs.
- **Project level: both names are read, the port's own first.** A project may hold `.polybius/` or `.zcode/` (configuration, skills, agents, commands, plans) and `polybius.json` or `zcode.json`. For a single file the first that exists is taken, `.polybius` before `.zcode`. For a directory that lists entries (skills, agents, commands) the entries of both are taken, and an entry under `.polybius/` replaces one of the same name under `.zcode/`. Everything the port writes goes to the polybius name (an approved plan to `.polybius/plans/`, a stored setting to the polybius-named file, which then wins at the next read).
- **Environment.** For every variable `ZCODE_X` that the original reads, the port reads `POLYBIUS_X` first and `ZCODE_X` second. (This extends the decision about project names to variables; it was stated to the owner in the same report.)
- **Tests.** A fixture recorded from the original keeps the original's text. A test that compares a path maps the directory name, in one helper per crate.
- **What it replaces.** The earlier default of this project (the same `~/.zcodium` layout and a session database shared with the original) is withdrawn: sessions and settings are the port's own.

### R-ROOT-1, carried out for the home data root and the variables (2026-12-22)

- **The definition.** `zc_shared::data_root`: the macro `data_root_dir_name!()` holds the literal `.polybius`; the constant `ZCODE_DATA_ROOT_DIR_NAME`, the ownership file name `.polybius-root.json` and the product id `dev.polybius.app` are built from it. The original's name has its own macro and constant (`original_data_root_dir_name!()`, `ORIGINAL_DATA_ROOT_DIR_NAME`) for the one kind of path that means the original's own directory: the reference tree beside the repository (`ref/home/...`).
- **Rows in source files (this replaces one sentence of R-ROOT-1).** A row recorded from the original that stands in a Rust source file carries this program's name: the sweep's generator renamed it once. Files under `lanes/` keep the original's text, and a test that loads one maps it with `zc_shared::data_root::port_names`. Reason: with it, no source line outside a comment names the original's directory, and a test can hold that rule; an allowance for rows would have been a list that grows.
- **The variables.** `zc_shared::port_env`: when the process environment is captured, every `POLYBIUS_X` is also entered as `ZCODE_X` and as `ZCODIUM_X` (the original reads 19 settings under that second prefix) and replaces a variable of that name that is set. The screen's own eleven variables (`OWN_VARIABLES`) are never entered: `POLYBIUS_BASE_URL` is the screen's model endpoint, `ZCODE_BASE_URL` is another setting of the original. Variables the program gives to its children (hooks, commands) keep the original's names; a child also sees both names of what the user set.
- **The rule test.** `crates/zc-shared/tests/data_root_names.rs` reads every Rust source file of the workspace and fails on a line that (1) names the original's directory outside a comment, (2) spells this program's directory as a literal in production code, (3) captures the process environment outside `port_env` (a capture that keeps only `PATH` is allowed), or (4) names a `POLYBIUS_` variable that is not in the list. On its first full run it named one line the sweep had missed (a direct read of `ZCODIUM_DEPS_BASE_URL`).
- **Measured.** 238 lines in 42 files named the original's directory before; after the sweep 9 comment lines name it on purpose and 2 lines hold an identifier that only looks like it (`env.zcodium_deps_base_url`, `window.zcodiumDataRootDecision`). 25 production sites take the name from the definition; 13 places that captured or read the environment go through `port_env`. Two whole-program scenarios under a pseudo-terminal, each on both paths: with a `.zcodium` and a `.zcode` directory lying in the home (configuration files that are not JSON, an instruction marker, a database file that is none), the session database is created under `.polybius`, the own instruction file reaches the request, no error and no marker appear, and both directories hold the same entries with the same bytes afterwards; with both names of the database variable set, the session is saved where `POLYBIUS_SESSION_DB_PATH` points and the file of `ZCODE_SESSION_DB_PATH` is not created.
- **Open under R-ROOT-1: the project level** (lane t21): `.polybius/` and `polybius.json` before `.zcode/` and `zcode.json`, writes to the polybius names. 36 production lines in 23 files spell a project-level name of the original.
- **Ruling R-ROOT-2: the home directory is not a project for the fallback.** When the project directory is the user's home directory, the project-level fallback to `.zcode/` and `zcode.json` is not applied: there `.zcode` is the official client's data root, and this program never reads it.

### R-ROOT-1, carried out for the project level (2026-12-22, lane t21, commit 446a563)

- **The definition.** `zc_shared::project_names`: four macros (`project_dir_name!()` = `.polybius`, `original_project_dir_name!()` = `.zcode`, `project_config_file_name!()` = `polybius.json`, `original_project_config_file_name!()` = `zcode.json`) and the lookups every site uses (`first_existing`, `listed_directories`, `write_path`, `seed_from_original`, `port_path`). The rule test has a fifth rule: production code spells no project-level name of either program outside the definition.
- **Configuration files.** Each of the original's two files of a directory is one slot: `polybius.json`, else `zcode.json`; `.polybius/config.json`, else `.zcode/config.json`. With both names present the original's file is not read.
- **Listed directories** (commands, skills, agent profiles, saved workflows): the union of both directories, the polybius directory first; a polybius entry replaces one of the same name under the original's name.
- **Writes** (saved workflows, workflow drafts, plans, agent memory, the hook switch, the locale) go under the polybius names. An agent memory directory that exists only under the original's name is copied once when it is loaded, because the agent then edits files there.
- **The workspace hook trust store** keeps its three source names (`zcode.json`, `.zcode/config.json`, `explicit`) and gains `polybius.json` and `.polybius/config.json`. A hook switched from the original's file is asked for review once more: its source path, and with it its digest, changes.
- **Not probed in that run:** the order of the roots and the walk from the git root down are taken from the port's existing code and its recorded rows of the original.
- **Ruling R-ROOT-3: copy on write.** A write that changes a file which exists only under the original's name creates the polybius-named file from that file's content plus the change, and leaves the original's file untouched. Reason: with one slot per file, a polybius file holding only the changed setting would hide everything else the user configured.
- **Ruling R-ROOT-4: tool descriptions name this program's directory first.** The Agent tool and the Workflow tool tell the model where agent definitions and saved workflows live; the original's text names `.zcode/...`. The port names `.polybius/...` first and `.zcode/...` second. Reason: the model reads these texts and may write there, and writes belong under the polybius names. A stated difference from the original's tool definitions (lane t18 run 11).
- **Open after lane t21:** the runtime path passes no project agent profiles to the runtime (`subagent_profiles: None`); lane t18 run 11.
