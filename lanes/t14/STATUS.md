# Lane t14 status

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
