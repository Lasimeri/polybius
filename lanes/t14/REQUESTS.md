# Lane t14 requests

## R1 (coordinator / owner of crates/zc-dwf): a host surface for the workflow script analyzer

The originals call `analyzeWorkflowScript(script)` of `@zcode/dynamic-workflow` and read its
`AnalyzeResult` (`ok`, `modelReferences: ModelReference[]` with `name`, `line`, `column`,
diagnostics, the graph and personas) and the constant `MODEL_UNRESOLVED_CODE` (9011). Nothing in
the Rust tree names them today (grep of crates/ for `AnalyzeResult`, `ModelReference`,
`analyze_workflow_script`, `MODEL_UNRESOLVED`: no hit; zc-dwf/src/index.rs says the analyzer
stays JavaScript). Needed in zc-dwf (or a port in zc-contracts reached through the tool context):
- `AnalyzeResult` (Clone) with the fields of `analyzer/types.ts`, `ModelReference`,
  `MODEL_UNRESOLVED_CODE: i64`;
- `analyze_workflow_script(script: &str) -> AnalyzeResult` (or a port method returning it).
Gated until then, each with `WAITS ON: zc_dwf`:
- workflow_script_analysis.rs `analyze_script` (whole file body);
- workflow_script_models.rs `distinct_model_names`, `with_script_model_bindings(_resolved)`,
  `all_script_models_bound`, `unresolved_script_model_diagnostics`, `bind_script_models`.
Every analysis-driven part of CreateWorkflow / AmendWorkflow depends on this.

## R2 (owner of crates/zc-core/src/tool/handlers/saved_workflows/index.rs): saved workflow parser

`workflow_path_source::read_workflow_script_file` needs `SAVED_WORKFLOW_SENTINEL`,
`parse_saved_workflow(source: &str) -> SavedWorkflowParseResult` with
`Ok { script: String, meta: SavedWorkflowMeta, body_line_offset: i64 }` and
`Failed { reason: SavedWorkflowParseErrorReason (with as_str()), detail: String }`
(saved-workflows/index.ts + frontmatter.ts; skeletons today). Gated until then.

## R3 (owner of crates/zc-core/src/tool/types.rs): ReadFileStateTool variants

`ReadFileStateEntry.sourceTool` in the original is a tool name; `recordAuthoredWorkflowDraft`
writes `"CreateWorkflow" | "AmendWorkflow" | "FillWorkflowHole"`. `ReadFileStateTool` names only
Read, Write, Edit, Bash (`PersistedReadFileStateTool` already has the three). Please add
`CreateWorkflow`, `AmendWorkflow`, `FillWorkflowHole`. Gated until then:
workflow_draft_read_state.rs `record_authored_workflow_draft`.
