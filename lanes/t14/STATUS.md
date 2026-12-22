# Lane t14 status

## Run 4 (2026-12-21): reduceOrdering, hole splice, script walker host surface, key order, probes

### zc-dwf (crates/zc-dwf/src/index.rs), new sections
- R-T14-2 `reduceOrdering` (causality-reduce.ts): `enum OrderKind { Data, Control, Fifo, Seq,
  Carry }` with `rank()` (KIND_RANK), `as_str()`, `parse()`; `trait ReducibleEdge { from, to,
  kind, carry_of }`; `pub fn reduce_ordering<E: ReducibleEdge + Clone>(&[E]) -> Vec<E>` (edges
  identified by input index). Probe lanes/t14/reduce_probe.ts: 9 edge lists (3 recorded, 6 with
  implied edges incl. a residual cycle and carries); every kept-index list equal to the original.
- R-T14-1 script walker host surface: `trait WorkflowScriptWalker { hole_splice_sites(script)
  -> Result<Option<Vec<HoleSpliceSite>>, WorkflowHostUnavailable>; snippet_world_run_scan(code)
  -> Result<SnippetWorldRunScan, WorkflowHostUnavailable> }`, `install_workflow_script_walker`,
  free fns `hole_splice_sites`, `snippet_world_run_scan`, `splice_hole_body_text(script, hole,
  body) -> Result<Option<String>, _>`; TEST SUPPORT `install_scripted_workflow_script_walker(
  Option<(&[(&str,&str)], &[(&str,&str)])>)` (lock for the guard's life), consts
  `WALKER_PROBE_HOLE_SITES` (5) and `WALKER_PROBE_WORLD_RUN` (4) from lanes/t14/walker_probe.ts.
  Vocabulary: `HoleSpliceSite { id, has_body, last_argument_end, call_start }` (UTF-16 offsets of
  the wrapped program), `SnippetWorldRunScan { compile_diagnostic_count, world_run }`,
  `WorldRunCommands`, `WORLD_RUN_LITERAL_CODE` 9003, `SCRIPT_PRELUDE_LENGTH` 38 (measured).
- R-T14-2 `spliceHoleBody` (hole-splice.ts): `pub fn splice_hole_body(script, &[HoleSpliceSite],
  hole, body) -> Option<SplicedHoleBody>`; 9 splices + misses equal to the original (UTF-16 case
  included). DISCREPANCY with the brief: hole-splice.ts has no parser import, but its SiteTable
  holds TypeScript nodes (`call.getStart()`, `lastArg.getEnd()`), so the positions come through
  the walker host (R-T14-1) and only the text splice is Rust. `checkSiteStability` not ported
  (no core caller).

### Gates removed
- create_workflow_graph_fold.rs: reduction runs (probe fold_implied/fold_component equal).
- fill_workflow_hole_splice.rs and fill_workflow_hole_resolve.rs `remember_fill_preview`: the
  preview is recorded when a walker is installed (no walker: no preview, approval asks without
  a display).
- eval_workflow_snippet.rs `prepare_eval_workflow_snippet_approval` registered; no walker = ask.
  Test: recorded snippets give proceed, ask, proceed, proceed as the original.

### Item 3 (getTask throws in FillWorkflowHole resolve)
- Measured (lanes/t14/fill_resolve_probe.ts): the original rejects with `Error: port down`.
  `try_resolve_fill_workflow_hole_input -> Result<ToolInputResolutionResult, PortError>` returns
  that error (test). REMAINING GATE (WAITS ON, fill_workflow_hole_resolve.rs): the entry resolver
  `resolve_fill_workflow_hole_input` still maps `Err` to run_not_found because
  `ToolInputResolutionResult` (crates/zc-core/src/tool/types.rs) has no thrown form. REQUEST: add
  a thrown variant there and make crates/zc-core/src/tool/executor/call_runner.rs return it as
  `Err` (the original's rejection propagates out of executeToolCall).

### Items 4 and 5 (probes, key order)
- lanes/t14/create_handler_probe.ts runs the original CreateWorkflow handler (path source, no
  port and a scripted submit port): 6 outputs + 3 approvals now pinned byte for byte.
  DIFFERENCES FOUND AND CLOSED: (a) backgrounded output put `causalityGraph` before `status`/
  `backgroundTaskId`; (b) an unresolved-model diagnostic (9011) is `{code,line,column,message}`
  in the original, the port wrote `{code,column,line,message}`. Both fixed by
  `create_workflow::to_create_workflow_output_value` (key order CREATE_WORKFLOW_OUTPUT_KEY_ORDER,
  also used by AmendWorkflow incl. the retune output, `retuned` after `response`).
- lanes/t14/amend_probe.ts: amend type-error output, approval, retune failures (27/28/29),
  retune response, concurrency limit sentences, amend source validation and max concurrency:
  all equal, now pinned. Out-of-contract `null` arguments print "null" in the original; Rust
  types cannot carry them (not a difference within the contract).
- NOT probe-pinned yet: amend_workflow_resolve tests (structural: provider prefix, model choice
  states, forged predecessor dropped), create_workflow_description test, the two
  analyzer-absent tests (Rust-only `WorkflowHostUnavailable` mapping, no original counterpart).

### Not done
- Item 6 (positions of the optional graph keys `labelPattern`, `lanes`, `source`, `fill`):
  not started this run.

## Run 3 (2026-12-09): graph decoders, create family, amend family; ALL 26 FILES WRITTEN

ENTRY READY (both compile, 0 diagnostics; un-gate them in crates/zc-core/src/tool/handlers/index.rs, lane t7's file):
- `crate::tool::handlers::create_workflow::create_workflow_tool_entry() -> ToolEntry`
  (file crates/zc-core/src/tool/handlers/create_workflow.rs)
- `crate::tool::handlers::amend_workflow::amend_workflow_tool_entry() -> ToolEntry`
  (file crates/zc-core/src/tool/handlers/amend_workflow.rs)

### zc-dwf (crates/zc-dwf/src/index.rs)
- Typed graph vocabulary: `ScriptLoc`, `NamePattern`, `CausalityStep`, `CausalityRegion`, `OrderEdge`,
  `CausalityLane`, `CausalityPhase`, `CausalitySink`, `CausalityGraph`, `FlowNode`, `FlowEdge`, `FlowPhase`,
  `FlowHole`, `ControlFlowGraph`, `HandoffMember`, `HandoffParticipant`, `Handoff`, `HandoffGraph`,
  consts `FLOW_ENTRY`/`FLOW_SINK`/`FLOW_ABORT`/`UNPHASED`.
- Decoders `AnalyzeResult::{causality_graph, control_flow_graph, handoff_graph}() -> Option<..>`.
- Field order MEASURED: required keys sorted, optional keys after them in construction order (not
  fully sorted). Optional keys never seen in a probe answer (`labelPattern`, `lanes`, `source`,
  `fill` of a step; `namePattern` of a lane; `bound` of a region; `alongside`, `detached`, `member`,
  `back`, `tail`) are placed by reading, not measured.
- TEST SUPPORT `ANALYZE_PROBE_GRAPHS: [(script, causality, flow, handoff); 2]` (probe
  lanes/t14/analyze_probe.ts phases|fanout), round-trip test byte for byte.

### Files (all 26 done; tests in each new file)
- create_workflow_graph_bounds.rs: whole; 2 tests byte-identical to the original
  `boundCausalityGraph` (probe lanes/t14/graph_bounds_probe.ts) + 1 UTF-16 bound test.
- create_workflow_graph_fold.rs: whole. ONE GATE: `WAITS ON: reduceOrdering`
  (dynamic-workflow analysis/causality-reduce.ts, kept in JavaScript by R-T14-1); while absent every
  condensed phase edge is kept (a transitively implied phase edge stays drawn). REQUEST below.
- workflow_analysis_display.rs: gates removed, compiles.
- create_workflow_description.rs, create_workflow.rs, amend_workflow_description.rs,
  amend_workflow_source.rs, amend_workflow_retune.rs, amend_workflow_resolve.rs, amend_workflow.rs: whole.
- `WorkflowHostUnavailable` mapping: CreateWorkflow answers its `EXECUTION_UNAVAILABLE_NOTE` output
  (`ok: false`); AmendWorkflow answers `workflow_amend_unavailable` (code 21); both approval
  preparers proceed without a window.

### Not one to one (documented in each file head)
- Outputs are the contract struct `CreateWorkflowOutput`: `causalityGraph` serializes before
  `status`/`backgroundTaskId` (the original's literal puts it last on the backgrounded path).
- Absent optional port members are `implements(..) == false`; a failing `getTask`/`getScript`/
  `defaultConcurrency` reads as absent; parse/port errors become `CoreError`s.
- `resolveRetuneFallbackAmend`'s schema `parse` throw becomes a failure with code 21.
- Step `kind`/`repeat` outside the contract enums (never emitted) read as `ask` / absent.
- Expected strings of the create/amend/retune tests come from the original's source literals, not
  from a probe run (only graph bounds and the analyzer answers are probe-pinned).

### REQUEST
- R-T14-2: `reduceOrdering` (pure, ~100 lines, analysis/causality-reduce.ts) is needed by the
  display fold; under R-T14-1 it cannot be ported. Decide: allow porting it into zc-dwf, or expose
  it through the JS host like the analyzer.
PROBE OUTPUT IN THE REPO ROOT (could not be moved: the guard denies `mv`): `create-1796818614656/`,
`create-1796818625188/` (create_probe.ts, now fixed to write under lanes/t14/scratch), `saved-home/`,
`saved-proj/` (saved_probe.ts first run, now fixed). The coordinator must move them.

## Run 2 (2026-12-09): analyzer host surface (ruling R-T14-1), R2, R3 un-gated

### Analyzer host surface (crate `zc_dwf`, file crates/zc-dwf/src/index.rs; COMPILES)
- `pub struct AnalyzeResult { causality: Option<Value>, core: Option<Value>, declared_artifacts: Vec<DeclaredArtifact>, diagnostics: Vec<CompileDiagnostic>, flow: Option<Value>, graph: Option<Value>, handoff: Option<Value>, model_references: Vec<ModelReference>, ok: bool }` (Clone, PartialEq, serde camelCase; fields in the analyzer's emitted key order, which is sorted)
- `pub struct CompileDiagnostic { code, column, line: i64, message: String }`, `pub struct DeclaredArtifact { id, kind: String }`, `pub struct ModelReference { column, line: i64, name: String }`, `pub const MODEL_UNRESOLVED_CODE: i64 = 9011`
- `pub struct WorkflowHostUnavailable;` (Copy, Eq, Display, Error)
- `pub trait WorkflowScriptAnalyzer: Send + Sync { fn analyze_workflow_script(&self, script_text: &str) -> Result<AnalyzeResult, WorkflowHostUnavailable>; }`
- `pub fn install_workflow_script_analyzer(Arc<dyn WorkflowScriptAnalyzer>)`
- `pub fn analyze_workflow_script(script_text: &str) -> Result<AnalyzeResult, WorkflowHostUnavailable>`
- TEST SUPPORT (public): `pub fn install_scripted_workflow_script_analyzer(answers: Option<&[(&str, &str)]>) -> WorkflowScriptAnalyzerTestGuard` (holds a process lock for the guard's life; `None` installs no analyzer; the guard empties the slot on drop), `pub struct ScriptedWorkflowScriptAnalyzer`, `pub const ANALYZE_PROBE_ANSWERS: [(&str, &str); 2]` (script, original analyzer JSON; probe lanes/t14/analyze_probe.ts)
- `crate::tool::handlers::workflow_script_analysis::analyze_script(script: &str) -> Result<AnalyzeResult, WorkflowHostUnavailable>` (one-slot memo; COMPILES; for lanes t7 and t5)

### Un-gated in run 2
- workflow_script_models: all six analysis functions (with_script_model_bindings treats an unavailable analyzer as a script that does not compile).
- workflow_draft_read_state::record_authored_workflow_draft.
- saved_workflows/{frontmatter,args,store,index}.rs written whole (store option objects are named structs: `ResolveSavedWorkflowOptions`, `ListSavedWorkflowsOptions`, `SaveSavedWorkflowOptions` -> `Result<SavedWorkflowSaveResult, String>`, `SavedWorkflowLookupOptions`, `FindSavedWorkflowShadowingOptions`, `MoveSavedWorkflowOptions`; `SavedWorkflowResolveResult::{Ok(Box<ResolvedSavedWorkflow>), Failed(SavedWorkflowResolveFailure)}`).
- workflow_path_source::read_workflow_script_file, create_workflow_source::resolve_create_workflow_input.
- For the coordinator: crates/zc-core/src/index.rs line 30 gate (`saved_workflows::index` re-export) can open, except that list names `SavedWorkflowRootsOptions` etc. as they exist now (all 26 names exist).

## Shared workflow files: public paths and signatures (for lane t7)

All under `crate::tool::handlers::`. "gated" = inside `#[cfg(any())] mod unverified` with a
`WAITS ON`; see REQUESTS.md.

### workflow_script_models (compiles; analysis half gated on R1)
- `pub type ScriptModelBindings = Vec<(String, String)>` (name, canonical; insertion order)
- `pub fn script_model_binding<'a>(&'a ScriptModelBindings, name: &str) -> Option<&'a str>`
- `pub const SCRIPT_MODELS_UNAVAILABLE: &str`
- `pub fn resolve_script_model_bindings(names: &[String], catalog: Option<&dyn ModelCatalogPort>, inherited: Option<&ScriptModelBindings>) -> ScriptModelBindings`
- `pub fn read_script_model_bindings(input: &Value) -> ScriptModelBindings`
- `pub fn script_model_selections(&ScriptModelBindings) -> Result<Option<Vec<(String, ModelSelection)>>, ToolError>`
- `pub fn describe_script_model_bindings(&ScriptModelBindings) -> String`
- gated: `distinct_model_names`, `with_script_model_bindings(&Map, catalog, inherited) -> Map`,
  `with_script_model_bindings_resolved(ToolInputResolutionResult, ..)`, `all_script_models_bound`,
  `unresolved_script_model_diagnostics`, `bind_script_models -> Result<BoundScriptModels, ToolError>`

### workflow_settings_adjustment (compiles; apply gated on create_workflow_source)
- `pub fn workflow_adjustable_settings(&ToolInputResolutionContext) -> Option<WorkflowAdjustableSettings>`
- `pub fn with_workflow_adjustable_settings(ToolInputResolutionResult, &ToolInputResolutionContext, include_when: Option<WorkflowSettingsIncludeWhen<'_>>) -> ToolInputResolutionResult` (`pub type WorkflowSettingsIncludeWhen<'a> = &'a dyn Fn(&Map<String, Value>) -> bool`)
- `pub fn read_applied_workflow_settings(Option<&Value>) -> WorkflowSettingsAdjustment`
- `pub fn describe_workflow_settings_adjustment(&WorkflowSettingsAdjustment, default_concurrency: Option<i64>) -> String`
- `pub struct WorkflowRunSettingsDescription<'a> { applied, default_concurrency, describe_limit: &dyn Fn() -> String, describe_model, describe_script_models: Option<..> }`
- `pub fn describe_workflow_run_settings(WorkflowRunSettingsDescription<'_>) -> String`
- gated: `apply_workflow_settings_adjustments(input: &Value, adjustments: &Value, context, error_code: i64, schema: &Schema) -> ToolInputAdjustmentResult`

### workflow_run_introspection (compiles, complete)
- `pub fn workflow_introspection_unavailable_failure() -> ToolHandlerFailure`
- `pub fn workflow_run_not_found_failure(run_id: &str) -> ToolHandlerFailure`
- `pub const WORKFLOW_RUN_INTROSPECTION_STEERING: &str`
- `pub fn format_workflow_run_timestamp(f64) -> String`, `format_workflow_run_duration(f64) -> String`
- `pub fn format_relative_age(now: f64, at: Option<f64>) -> Option<String>`
- `pub fn format_workflow_run_instant(now: f64, at: f64) -> String`
- `pub fn format_workflow_run_count(f64) -> String`
- `pub enum WorkflowRunAttributeValue<'a> { Text(&'a str), Number(f64), Boolean(bool) }`
- `pub fn workflow_run_attribute(name: &str, WorkflowRunAttributeValue<'_>) -> String`
- `pub use escape_xml as escape_workflow_run_text`

### workflow_drafts (compiles, complete)
- `pub const WORKFLOW_DRAFT_FALLBACK_SLUG: &str`
- `pub struct WriteWorkflowDraftInput<'a> { cwd: Option<&'a str>, name: &'a str, source: &'a str }`
- `pub struct WrittenWorkflowDraft { path: String }`
- `pub fn write_workflow_draft(&WriteWorkflowDraftInput<'_>) -> Option<WrittenWorkflowDraft>`
- `pub fn resolve_workflow_draft_name(name: Option<&str>, phases: Option<&[CreateWorkflowPhase]>) -> String`
- `pub fn workflow_draft_slug(&str) -> String`

### workflow_script_path (compiles, complete)
- `pub fn describe_workflow_script_path(absolute_path: &str, cwd: Option<&str>) -> String`

### workflow_path_source (compiles; reader gated on R2)
- `pub struct WorkflowScriptFile { path, described, source, script: String, meta: Option<SavedWorkflowMeta>, body_line_offset: i64 }`
- `pub enum WorkflowScriptFileResult { Ok { file: Box<WorkflowScriptFile> }, Failed { message: String } }`
- `pub fn resolve_workflow_script_file_path(cwd: &str, input_path: &str) -> String`
- `pub fn describe_read_error(&std::io::Error, absolute: &str) -> String`
- `pub fn read_workflow_script_source(absolute: &str, described: &str) -> Result<String, String>`
- gated: `pub struct ReadWorkflowScriptFileOptions<'a> { cwd, input_path, parse_frontmatter: Option<bool> }`,
  `pub fn read_workflow_script_file(&ReadWorkflowScriptFileOptions<'_>) -> WorkflowScriptFileResult`

### workflow_script_analysis (written; whole body gated on R1)
- gated: `pub fn analyze_script(script: &str) -> AnalyzeResult`

### workflow_script_notes (compiles, complete)
- `pub enum WorkflowScriptLocationKind { Draft, Path }`
- `pub struct WorkflowScriptLocation { kind, described: String, line_offset: i64 }`
- `pub fn format_workflow_diagnostic_lines(&[CreateWorkflowDiagnostic], Option<&WorkflowScriptLocation>) -> Vec<String>`
- `pub fn workflow_script_file_note(&WorkflowScriptLocation) -> String`
- `pub struct WorkflowSavedDraftNoteOptions<'a> { saved_name, saved_path, draft: &'a str }`
- `pub fn workflow_saved_draft_note(&WorkflowSavedDraftNoteOptions<'_>) -> String`
- `pub fn workflow_launched_script_sentence(&WorkflowScriptLocation) -> String`
- `pub fn workflow_amended_script_sentence(&WorkflowScriptLocation) -> String`

### workflow_draft_read_state (compiles; function gated on R3)
- `pub enum WorkflowDraftAuthoringTool { CreateWorkflow, AmendWorkflow, FillWorkflowHole }`
- `pub struct AuthoredWorkflowDraft<'a> { path: &'a str, source: &'a str, tool_name }`
- gated: `pub fn record_authored_workflow_draft(&ToolExecutionContext, &AuthoredWorkflowDraft<'_>)`

### workflow_skill_gate (compiles, complete)
- `pub const WORKFLOW_SKILL_NOT_LOADED_CODE: i64 = 428`
- `pub fn is_dynamic_workflow_skill_loaded(&ToolInputResolutionContext) -> bool`
- `pub fn require_dynamic_workflow_skill(&ToolInputResolutionContext, tool_name: &str) -> Option<ToolHandlerFailure>`
- `pub fn create_workflow_needs_skill(&Value) -> bool`, `pub fn amend_workflow_needs_skill(&Value) -> bool`

### workflow_analysis_display (written; body gated on R1 + own graph bounds)
- gated: `bound_graph_of_analysis(&AnalyzeResult) -> Option<CreateWorkflowCausalityGraph>`,
  `display_of_analysis(&AnalyzeResult, tool_name: Option<&str>) -> Option<ToolResultDisplayPayload>`

### create_workflow_source (compiles; saved/path resolver gated on R2)
- `pub const CREATE_WORKFLOW_FAILURE_CODE: i64 = 400`
- `pub fn validate_create_workflow_source(&Value) -> Result<(), ToolHandlerFailure>`
- `pub fn normalize_workflow_max_concurrency(f64) -> f64`
- `pub const SUBAGENT_MODEL_UNAVAILABLE: &str`
- `pub fn describe_args_declaration(label: &str, Option<&SavedWorkflowArgsDeclaration>) -> String`
- gated: `pub fn resolve_create_workflow_input(&Value, cwd: &str, Option<&dyn ModelCatalogPort>) -> ToolInputResolutionResult`
- `workflow_settings_adjustment::apply_workflow_settings_adjustments` is now UN-GATED (compiles).

ENTRY READY: none yet (create_workflow / amend_workflow not written; both need R1).

## Files
| file | state |
|---|---|
| workflow_script_models | done except gated items (R1) |
| workflow_settings_adjustment | done |
| workflow_script_notes | done |
| workflow_draft_read_state | done except gated items (R3) |
| workflow_skill_gate | done |
| workflow_analysis_display | done except gated items (R1) |
| create_workflow_source | done except gated items (R2) |
| workflow_run_introspection | done |
| workflow_drafts | done |
| workflow_path_source | done except gated items (R2) |
| workflow_script_path | done |
| workflow_script_analysis | done except gated items (R1) |
| others | not written |

Probe: lanes/t14/shared_probe.ts (every expected value of the tests above).
