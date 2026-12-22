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
