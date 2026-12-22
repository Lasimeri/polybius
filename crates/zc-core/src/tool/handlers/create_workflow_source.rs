//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/create-workflow-source.ts`
//! (338 lines): CreateWorkflow's three sources (`script`, `saved`, `path`) normalised into the
//! execution facts every later stage reads, the shared concurrency normalisation and the
//! subagent model resolution.
//!
//! Differences: `CreateWorkflowInputSchema.safeParse(..)` is `create_workflow_input_schema()
//! .parse(..)` and the "is the field present" checks read the parsed object (zod drops an absent
//! optional key). `normalizeWorkflowMaxConcurrency` takes and returns a JavaScript number
//! (`f64`). `JSON.stringify(spec.default)` is `zc_json::stringify::stringify`. The resolver of
//! the `saved` and `path` sources (`resolveCreateWorkflowInput`, `resolvePathSource`,
//! `describeResolveFailure`, `describeAvailableWorkflows`) calls `resolveSavedWorkflow`,
//! `validateWorkflowArgs` and `listSavedWorkflows` of `saved-workflows/index.ts` (not ported)
//! and `readWorkflowScriptFile` (gated on the same file): gated (lanes/t14/REQUESTS.md R2).

use serde_json::Value;
use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
use zc_contracts::tools::create_workflow::{
    CREATE_WORKFLOW_ARGS_WITHOUT_PATH_ERROR, CREATE_WORKFLOW_SOURCE_ERROR,
    create_workflow_input_schema,
};
use zc_contracts::tools::saved_workflow::SavedWorkflowArgsDeclaration;
use zc_json::maybe::Maybe;

use crate::tool::handlers::model_reference::{ModelReferenceResolution, resolve_model_reference};
use crate::tool::types::ToolHandlerFailure;

/// `CREATE_WORKFLOW_FAILURE_CODE`.
pub const CREATE_WORKFLOW_FAILURE_CODE: i64 = 400;

/// `failure(message)`.
fn failure(message: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: CREATE_WORKFLOW_FAILURE_CODE,
        message: message.to_string(),
    }
}

/// `validateCreateWorkflowSource(input)`: exactly one source, and `args` only with `path`; only
/// for the input the model sent. `Ok(())` is `{ result: true }`.
pub fn validate_create_workflow_source(input: &Value) -> Result<(), ToolHandlerFailure> {
    let Ok(parsed) = zc_schema::zod3::parse(&create_workflow_input_schema(), input) else {
        return Ok(());
    };
    let present = |key: &str| parsed.get(key).is_some_and(|value| !value.is_null());
    let sources = ["script", "saved", "path"]
        .into_iter()
        .filter(|key| present(key))
        .count();
    if sources != 1 {
        return Err(failure(CREATE_WORKFLOW_SOURCE_ERROR));
    }
    if present("args") && !present("path") {
        return Err(failure(CREATE_WORKFLOW_ARGS_WITHOUT_PATH_ERROR));
    }
    Ok(())
}

/// `normalizeWorkflowMaxConcurrency(value)`: floor, at least 1, no upper bound.
pub fn normalize_workflow_max_concurrency(value: f64) -> f64 {
    value.floor().max(1.0)
}

/// `SubagentModelResolution` (`{ result: true; canonical? } | ToolHandlerFailure`).
#[cfg_attr(not(any()), allow(dead_code))]
type SubagentModelResolution = Result<Option<String>, ToolHandlerFailure>;

/// `resolveCreateSubagentModel(requested, catalog)`.
#[cfg_attr(not(any()), allow(dead_code))]
fn resolve_create_subagent_model(
    requested: Option<&str>,
    catalog: Option<&dyn ModelCatalogPort>,
) -> SubagentModelResolution {
    let Some(requested) = requested else {
        return Ok(None);
    };
    let Some(catalog) = catalog else {
        return Err(failure(SUBAGENT_MODEL_UNAVAILABLE));
    };
    match resolve_model_reference(requested, &catalog.list_models()) {
        ModelReferenceResolution::Failed { message, .. } => Err(failure(&message)),
        ModelReferenceResolution::Ok { canonical, .. } => Ok(Some(canonical)),
    }
}

/// `SUBAGENT_MODEL_UNAVAILABLE`.
pub const SUBAGENT_MODEL_UNAVAILABLE: &str =
    "This host cannot choose a subagent model; omit subagent_model.";

/// `describeArgsDeclaration(label, args)`.
pub fn describe_args_declaration(
    label: &str,
    args: Option<&SavedWorkflowArgsDeclaration>,
) -> String {
    let declared: &[(String, _)] = args.map(|args| args.0.as_slice()).unwrap_or(&[]);
    if declared.is_empty() {
        return format!("{label} declares no arguments.");
    }
    let mut lines = vec![format!("{label} declares:")];
    for (key, spec) in declared {
        let mut notes: Vec<String> = Vec::new();
        if let Ok(Value::String(type_)) = serde_json::to_value(spec.type_) {
            notes.push(type_);
        }
        notes.push(if spec.required == Some(true) {
            "required".to_string()
        } else {
            "optional".to_string()
        });
        if let Maybe::Value(default) = &spec.default {
            notes.push(format!(
                "default {}",
                zc_json::stringify::stringify(default).unwrap_or_default()
            ));
        } else if let Maybe::Null = &spec.default {
            notes.push("default null".to_string());
        }
        let description = match &spec.description {
            None => String::new(),
            Some(description) => format!(": {description}"),
        };
        lines.push(format!("- {key} ({}){description}", notes.join(", ")));
    }
    lines.join("\n")
}

mod resolve {
    use serde_json::{Map, Value};
    use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
    use zc_contracts::tools::create_workflow::{CreateWorkflowInput, create_workflow_input_schema};
    use zc_contracts::tools::saved_workflow::SavedWorkflowScope;

    use super::*;
    use crate::tool::handlers::saved_workflows::index::{
        ListSavedWorkflowsOptions, ResolveSavedWorkflowOptions, SavedWorkflowResolveFailure,
        SavedWorkflowResolveResult, WorkflowArgsValidation, list_saved_workflows,
        resolve_saved_workflow, validate_workflow_args,
    };
    use crate::tool::handlers::workflow_drafts::{WriteWorkflowDraftInput, write_workflow_draft};
    use crate::tool::handlers::workflow_path_source::{
        ReadWorkflowScriptFileOptions, WorkflowScriptFileResult, read_workflow_script_file,
    };
    use crate::tool::types::ToolInputResolutionResult;

    fn resolved(input: Value) -> ToolInputResolutionResult {
        ToolInputResolutionResult::Resolved { input }
    }

    /// `resolveCreateWorkflowInput(input, cwd, catalog)`.
    pub fn resolve_create_workflow_input(
        input: &Value,
        cwd: &str,
        catalog: Option<&dyn ModelCatalogPort>,
    ) -> ToolInputResolutionResult {
        let Ok(parsed) = zc_schema::zod3::parse(&create_workflow_input_schema(), input) else {
            return resolved(input.clone());
        };
        let Ok(model) = serde_json::from_value::<CreateWorkflowInput>(parsed) else {
            return resolved(input.clone());
        };
        let requested = model.max_concurrency;

        let canonical =
            match resolve_create_subagent_model(model.subagent_model.as_deref(), catalog) {
                Err(failure) => return ToolInputResolutionResult::Failed(failure),
                Ok(canonical) => canonical,
            };
        let bound =
            requested.map(|requested| normalize_workflow_max_concurrency(requested as f64) as i64);

        if let Some(path) = model.path.as_deref() {
            return resolve_path_source(&model, path, cwd, bound, canonical.as_deref());
        }

        let Some(saved) = model.saved.as_ref() else {
            let raw_subagent_model = input.get("subagent_model").and_then(Value::as_str);
            if bound == requested && canonical.as_deref() == raw_subagent_model {
                return resolved(input.clone());
            }
            let mut next = model.clone();
            if bound.is_some() {
                next.max_concurrency = bound;
            }
            if canonical.is_some() {
                next.subagent_model = canonical;
            }
            return resolved(serde_json::to_value(next).unwrap_or(Value::Null));
        };

        let found = match resolve_saved_workflow(&ResolveSavedWorkflowOptions {
            cwd,
            name: &saved.name,
            scope: saved.scope,
            home_dir: None,
        }) {
            SavedWorkflowResolveResult::Failed(found) => {
                return ToolInputResolutionResult::Failed(describe_resolve_failure(
                    &saved.name,
                    &found,
                    cwd,
                    saved.scope,
                ));
            }
            SavedWorkflowResolveResult::Ok(found) => found,
        };

        let args = match validate_workflow_args(found.meta.args.as_ref(), saved.args.as_ref()) {
            WorkflowArgsValidation::Failed { errors } => {
                let mut lines = vec![format!(
                    "The arguments for saved workflow '{}' are not valid:",
                    saved.name
                )];
                lines.extend(errors.iter().map(|error| format!("- {error}")));
                lines.push(String::new());
                lines.push(describe_args_declaration(
                    &format!("'{}'", found.name),
                    found.meta.args.as_ref(),
                ));
                return ToolInputResolutionResult::Failed(failure(&lines.join("\n")));
            }
            WorkflowArgsValidation::Ok { args } => args,
        };

        let name = model.name.clone().unwrap_or_else(|| found.name.clone());
        let draft = write_workflow_draft(&WriteWorkflowDraftInput {
            cwd: Some(cwd),
            name: &name,
            source: &found.source,
        });

        let mut saved_out = Map::new();
        saved_out.insert("name".to_string(), Value::String(found.name.clone()));
        saved_out.insert("args".to_string(), Value::Object(args));
        saved_out.insert("path".to_string(), Value::String(found.path.clone()));
        saved_out.insert(
            "scope".to_string(),
            serde_json::to_value(found.scope).unwrap_or(Value::Null),
        );
        if let Some(draft) = draft {
            saved_out.insert("draft".to_string(), Value::String(draft.path));
        }
        let mut out = Map::new();
        out.insert("name".to_string(), Value::String(name));
        out.insert("script".to_string(), Value::String(found.script.clone()));
        out.insert("saved".to_string(), Value::Object(saved_out));
        if found.body_line_offset != 0 {
            out.insert(
                "script_line_offset".to_string(),
                Value::from(found.body_line_offset),
            );
        }
        if let Some(bound) = bound {
            out.insert("max_concurrency".to_string(), Value::from(bound));
        }
        if let Some(canonical) = canonical {
            out.insert("subagent_model".to_string(), Value::String(canonical));
        }
        resolved(Value::Object(out))
    }

    /// `resolvePathSource(model, inputPath, cwd, extraFields)`.
    fn resolve_path_source(
        model: &CreateWorkflowInput,
        input_path: &str,
        cwd: &str,
        max_concurrency: Option<i64>,
        subagent_model: Option<&str>,
    ) -> ToolInputResolutionResult {
        let file = match read_workflow_script_file(&ReadWorkflowScriptFileOptions {
            cwd,
            input_path,
            parse_frontmatter: None,
        }) {
            WorkflowScriptFileResult::Failed { message } => {
                return ToolInputResolutionResult::Failed(failure(&message));
            }
            WorkflowScriptFileResult::Ok { file } => file,
        };

        if file.meta.is_none() && model.args.is_some() {
            return ToolInputResolutionResult::Failed(failure(&format!(
                "The workflow script file {} declares no arguments (it has no `/* zcode-workflow` metadata block), so it takes none. Drop `args`, or add a block declaring them.",
                file.described
            )));
        }

        let declared = file.meta.as_ref().and_then(|meta| meta.args.as_ref());
        let args = match validate_workflow_args(declared, model.args.as_ref()) {
            WorkflowArgsValidation::Failed { errors } => {
                let mut lines = vec![format!(
                    "The arguments for the workflow script file {} are not valid:",
                    file.described
                )];
                lines.extend(errors.iter().map(|error| format!("- {error}")));
                lines.push(String::new());
                lines.push(describe_args_declaration(&file.described, declared));
                return ToolInputResolutionResult::Failed(failure(&lines.join("\n")));
            }
            WorkflowArgsValidation::Ok { args } => args,
        };

        let mut out = Map::new();
        if let Some(name) = &model.name {
            out.insert("name".to_string(), Value::String(name.clone()));
        }
        out.insert("script".to_string(), Value::String(file.script.clone()));
        out.insert("path".to_string(), Value::String(file.path.clone()));
        if !args.is_empty() {
            out.insert("args".to_string(), Value::Object(args));
        }
        if file.body_line_offset != 0 {
            out.insert(
                "script_line_offset".to_string(),
                Value::from(file.body_line_offset),
            );
        }
        if let Some(bound) = max_concurrency {
            out.insert("max_concurrency".to_string(), Value::from(bound));
        }
        if let Some(subagent_model) = subagent_model {
            out.insert(
                "subagent_model".to_string(),
                Value::String(subagent_model.to_string()),
            );
        }
        resolved(Value::Object(out))
    }

    /// `describeResolveFailure(name, found, cwd, scope)`.
    fn describe_resolve_failure(
        name: &str,
        found: &SavedWorkflowResolveFailure,
        cwd: &str,
        scope: Option<SavedWorkflowScope>,
    ) -> ToolHandlerFailure {
        match found {
            SavedWorkflowResolveFailure::InvalidName { detail } => {
                failure(&format!("'{name}' is not a usable workflow name: {detail}"))
            }
            SavedWorkflowResolveFailure::ParseError { path, detail } => failure(
                &[
                    format!("The saved workflow '{name}' at {path} could not be read: {detail}"),
                    String::new(),
                    "Its metadata block is malformed \u{2014} most likely hand-edited. Fix the file, or save the workflow again.".to_string(),
                ]
                .join("\n"),
            ),
            SavedWorkflowResolveFailure::ReadError { path, detail } => failure(&format!(
                "The saved workflow '{name}' at {path} could not be read: {detail}"
            )),
            SavedWorkflowResolveFailure::NotFound => {
                let headline = match scope {
                    None => format!("No saved workflow named '{name}' in this project or globally."),
                    Some(scope) => format!(
                        "No {} workflow named '{name}'.",
                        match scope {
                            SavedWorkflowScope::Project => "project",
                            SavedWorkflowScope::Global => "global",
                        }
                    ),
                };
                failure(&format!("{headline}\n\n{}", describe_available_workflows(cwd)))
            }
        }
    }

    /// `describeAvailableWorkflows(cwd)`.
    fn describe_available_workflows(cwd: &str) -> String {
        let project = list_saved_workflows(&ListSavedWorkflowsOptions {
            cwd,
            scope: Some(SavedWorkflowScope::Project),
            home_dir: None,
        })
        .entries;
        let global = list_saved_workflows(&ListSavedWorkflowsOptions {
            cwd,
            scope: Some(SavedWorkflowScope::Global),
            home_dir: None,
        })
        .entries;
        let mut tagged: Vec<String> = project
            .iter()
            .map(|entry| format!("{} (project)", entry.name))
            .collect();
        tagged.extend(
            global
                .iter()
                .map(|entry| format!("{} (global)", entry.name)),
        );
        if tagged.is_empty() {
            return "There are no saved workflows yet, in this project or globally. Use SaveWorkflow to create one, or pass an inline `script` instead.".to_string();
        }
        format!(
            "Available saved workflows: {}. Use ListSavedWorkflows for their descriptions.",
            tagged.join(", ")
        )
    }
}
pub use resolve::*;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// lanes/t14/create_probe.ts (source block).
    #[test]
    fn validates_and_describes_as_the_original() {
        assert_eq!(
            validate_create_workflow_source(&json!({ "script": "s" })),
            Ok(())
        );
        assert_eq!(
            validate_create_workflow_source(&json!({ "script": "s", "path": "p" })),
            Err(failure(CREATE_WORKFLOW_SOURCE_ERROR))
        );
        assert_eq!(
            validate_create_workflow_source(&json!({ "script": "s", "args": {} })),
            Err(failure(CREATE_WORKFLOW_ARGS_WITHOUT_PATH_ERROR))
        );
        assert_eq!(normalize_workflow_max_concurrency(3.7), 3.0);
        assert_eq!(normalize_workflow_max_concurrency(0.0), 1.0);
        assert_eq!(
            resolve_create_subagent_model(Some("m"), None),
            Err(failure(SUBAGENT_MODEL_UNAVAILABLE))
        );
        assert_eq!(
            describe_args_declaration("'w'", None),
            "'w' declares no arguments."
        );
        let args: SavedWorkflowArgsDeclaration = serde_json::from_value(json!({
            "repo": { "type": "string", "required": true, "description": "the repo" },
            "n": { "type": "number", "default": 3 }
        }))
        .unwrap();
        assert_eq!(
            describe_args_declaration("'w'", Some(&args)),
            "'w' declares:\n- repo (string, required): the repo\n- n (number, optional, default 3)"
        );
    }
}
