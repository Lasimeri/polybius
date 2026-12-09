//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-script-models.ts`
//! (227 lines): the models a workflow script names, resolved into a binding table; a name that
//! does not resolve is reported as a 9011 diagnostic (shared by CreateWorkflow, AmendWorkflow,
//! the direct launch and the GUI configuration). See docs/dynamic-workflow/launch.md "Models
//! the script names".
//!
//! Differences: `ScriptModelBindings` (`Record<string, string>`) is an ordered list of
//! `(name, canonical)` pairs (insertion order, as `Object.entries`), read with
//! [`script_model_binding`]; `Record<string, ModelSelection>` is likewise an ordered list. The
//! `throw new Error(.., { cause })` of `scriptModelSelections` is an `Err` with the same message.
//! The functions that take the analyzer's `AnalyzeResult` / `ModelReference` (or call
//! `analyzeScript`) are gated: those types have no Rust surface yet (lanes/t14/REQUESTS.md).

use serde_json::Value;
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
use zc_shared::model_selection::{ModelSelection, parse_model_picker_value};

use crate::tool::handlers::model_reference::{ModelReferenceResolution, resolve_model_reference};
use crate::tool::types::ToolError;

/// Name to canonical `providerId/modelId[$level]` (`ScriptModelBindings`), in insertion order.
pub type ScriptModelBindings = Vec<(String, String)>;

/// `bindings[name]`.
pub fn script_model_binding<'a>(bindings: &'a ScriptModelBindings, name: &str) -> Option<&'a str> {
    bindings
        .iter()
        .find(|(bound, _)| bound == name)
        .map(|(_, canonical)| canonical.as_str())
}

/// `bindings[name] = canonical` (an existing key keeps its position).
fn set_script_model_binding(bindings: &mut ScriptModelBindings, name: &str, canonical: String) {
    match bindings.iter_mut().find(|(bound, _)| bound == name) {
        Some(entry) => entry.1 = canonical,
        None => bindings.push((name.to_string(), canonical)),
    }
}

/// `SCRIPT_MODELS_UNAVAILABLE`: the 9011 text of every name when the host has no model catalog
/// (the script-side fix, not the parameter-side one).
pub const SCRIPT_MODELS_UNAVAILABLE: &str = "This host cannot choose models; remove `model` from the personas (the subagents then run on the run's subagent model).";

/// `NameResolution`.
enum NameResolution {
    Ok {
        canonical: String,
    },
    // Read only by the gated `unresolved_script_model_diagnostics` today.
    #[allow(dead_code)]
    Failed {
        message: String,
    },
}

/// `resolveName(name, catalog, inherited)`.
fn resolve_name(
    name: &str,
    catalog: Option<&dyn ModelCatalogPort>,
    inherited: Option<&ScriptModelBindings>,
) -> NameResolution {
    let Some(catalog) = catalog else {
        return NameResolution::Failed {
            message: SCRIPT_MODELS_UNAVAILABLE.to_string(),
        };
    };
    let entries = catalog.list_models();
    let previous = inherited.and_then(|inherited| script_model_binding(inherited, name));
    if let Some(previous) = previous {
        // A binding kept from the predecessor resolves the canonical string it recorded, not
        // the name itself.
        return match resolve_model_reference(previous, &entries) {
            ModelReferenceResolution::Ok { canonical, .. } => NameResolution::Ok { canonical },
            ModelReferenceResolution::Failed { message, .. } => NameResolution::Failed {
                message: format!(
                    "\"{name}\" keeps the model the amended run bound it to, {previous}, which cannot be used now. {message}"
                ),
            },
        };
    }
    match resolve_model_reference(name, &entries) {
        ModelReferenceResolution::Ok { canonical, .. } => NameResolution::Ok { canonical },
        ModelReferenceResolution::Failed { message, .. } => NameResolution::Failed {
            message: format!("The model \"{name}\" named in the script cannot be used: {message}"),
        },
    }
}

/// `resolveScriptModelBindings(names, catalog, inherited)`: only the names that resolve enter
/// the table.
pub fn resolve_script_model_bindings(
    names: &[String],
    catalog: Option<&dyn ModelCatalogPort>,
    inherited: Option<&ScriptModelBindings>,
) -> ScriptModelBindings {
    let mut bindings = ScriptModelBindings::new();
    for name in names {
        let resolution = resolve_name(name, catalog, inherited);
        if let NameResolution::Ok { canonical } = resolution {
            set_script_model_binding(&mut bindings, name, canonical);
        }
    }
    bindings
}

/// `readScriptModelBindings(input)`: the table `resolveInput` wrote; a shape a hook broke reads
/// as none.
pub fn read_script_model_bindings(input: &Value) -> ScriptModelBindings {
    let mut bindings = ScriptModelBindings::new();
    let Some(raw) = input.get("model_bindings").and_then(Value::as_object) else {
        return bindings;
    };
    for (name, canonical) in raw {
        if let Some(canonical) = canonical.as_str() {
            set_script_model_binding(&mut bindings, name, canonical.to_string());
        }
    }
    bindings
}

/// `scriptModelSelections(bindings)`: an unparseable canonical string is a wiring fault.
pub fn script_model_selections(
    bindings: &ScriptModelBindings,
) -> Result<Option<Vec<(String, ModelSelection)>>, ToolError> {
    if bindings.is_empty() {
        return Ok(None);
    }
    let mut selections: Vec<(String, ModelSelection)> = Vec::new();
    for (name, canonical) in bindings {
        match parse_model_picker_value(canonical) {
            Ok(selection) => selections.push((name.clone(), selection)),
            Err(_cause) => {
                return Err(Box::new(create_core_error(
                    CoreErrorType::ToolExecutionFailed,
                    &format!(
                        "workflow model_bindings reached the handler un-canonicalised: {name}"
                    ),
                    None::<CreateCoreErrorOptions>,
                )));
            }
        }
    }
    Ok(Some(selections))
}

/// `describeScriptModelBindings(bindings)`: the sentence of the result text; empty for an empty
/// table, otherwise led by a space.
pub fn describe_script_model_bindings(bindings: &ScriptModelBindings) -> String {
    if bindings.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = bindings
        .iter()
        .map(|(name, canonical)| format!("\"{name}\" = {canonical}"))
        .collect();
    format!(" Models named in the script: {}.", pairs.join("; "))
}

// WAITS ON: zc_dwf (`AnalyzeResult`, `ModelReference`, `MODEL_UNRESOLVED_CODE`) and
// crate::tool::handlers::workflow_script_analysis::analyze_script.
#[cfg(any())]
mod unverified {
    use serde_json::{Map, Value};
    use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
    use zc_contracts::tools::create_workflow::CreateWorkflowDiagnostic;
    use zc_dwf::{AnalyzeResult, MODEL_UNRESOLVED_CODE, ModelReference};
    use zc_shared::model_selection::ModelSelection;

    use super::*;
    use crate::tool::handlers::workflow_script_analysis::analyze_script;
    use crate::tool::types::{ToolError, ToolInputResolutionResult};

    /// `distinctModelNames(references)`: first-occurrence order.
    pub fn distinct_model_names(references: &[ModelReference]) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for reference in references {
            if !names.contains(&reference.name) {
                names.push(reference.name.clone());
            }
        }
        names
    }

    /// `withScriptModelBindings(input, catalog, inherited)`: overwrites the model's value
    /// unconditionally; the key is absent when the script does not compile or names no model.
    pub fn with_script_model_bindings(
        input: &Map<String, Value>,
        catalog: Option<&dyn ModelCatalogPort>,
        inherited: Option<&ScriptModelBindings>,
    ) -> Map<String, Value> {
        let mut rest = input.clone();
        rest.shift_remove("model_bindings");
        let Some(script) = rest.get("script").and_then(Value::as_str) else {
            return rest;
        };
        let analysis = analyze_script(script);
        if !analysis.ok {
            return rest;
        }
        let names = distinct_model_names(&analysis.model_references);
        if names.is_empty() {
            return rest;
        }
        let bindings = resolve_script_model_bindings(&names, catalog, inherited);
        if bindings.is_empty() {
            return rest;
        }
        let table: Map<String, Value> = bindings
            .into_iter()
            .map(|(name, canonical)| (name, Value::String(canonical)))
            .collect();
        rest.insert("model_bindings".to_string(), Value::Object(table));
        rest
    }

    /// `withScriptModelBindingsResolved(resolution, catalog, inherited)`.
    pub fn with_script_model_bindings_resolved(
        resolution: ToolInputResolutionResult,
        catalog: Option<&dyn ModelCatalogPort>,
        inherited: Option<&ScriptModelBindings>,
    ) -> ToolInputResolutionResult {
        let ToolInputResolutionResult::Resolved { input } = &resolution else {
            return resolution;
        };
        let Some(object) = input.as_object() else {
            return resolution;
        };
        ToolInputResolutionResult::Resolved {
            input: Value::Object(with_script_model_bindings(object, catalog, inherited)),
        }
    }

    /// `allScriptModelsBound(analysis, bindings)`.
    pub fn all_script_models_bound(
        analysis: &AnalyzeResult,
        bindings: &ScriptModelBindings,
    ) -> bool {
        analysis
            .model_references
            .iter()
            .all(|reference| script_model_binding(bindings, &reference.name).is_some())
    }

    /// `unresolvedScriptModelDiagnostics(analysis, bindings, catalog, inherited)`: one 9011 per
    /// unbound name, at its first occurrence.
    pub fn unresolved_script_model_diagnostics(
        analysis: &AnalyzeResult,
        bindings: &ScriptModelBindings,
        catalog: Option<&dyn ModelCatalogPort>,
        inherited: Option<&ScriptModelBindings>,
    ) -> Vec<CreateWorkflowDiagnostic> {
        let mut diagnostics: Vec<CreateWorkflowDiagnostic> = Vec::new();
        let mut reported: Vec<&str> = Vec::new();
        for reference in &analysis.model_references {
            if script_model_binding(bindings, &reference.name).is_some()
                || reported.contains(&reference.name.as_str())
            {
                continue;
            }
            reported.push(&reference.name);
            let resolution = resolve_name(&reference.name, catalog, inherited);
            diagnostics.push(CreateWorkflowDiagnostic {
                code: MODEL_UNRESOLVED_CODE,
                line: reference.line,
                column: reference.column,
                message: match resolution {
                    NameResolution::Ok { .. } => format!(
                        "The model \"{}\" became available only after this call was checked; submit the script again.",
                        reference.name
                    ),
                    NameResolution::Failed { message } => message,
                },
            });
        }
        diagnostics
    }

    /// The result of `bindScriptModels`.
    pub struct BoundScriptModels {
        pub selections: Option<Vec<(String, ModelSelection)>>,
        pub unbound: Vec<CreateWorkflowDiagnostic>,
    }

    /// `bindScriptModels(analysis, catalog, inherited)`.
    pub fn bind_script_models(
        analysis: &AnalyzeResult,
        catalog: Option<&dyn ModelCatalogPort>,
        inherited: Option<&ScriptModelBindings>,
    ) -> Result<BoundScriptModels, ToolError> {
        let bindings = resolve_script_model_bindings(
            &distinct_model_names(&analysis.model_references),
            catalog,
            inherited,
        );
        let unbound = unresolved_script_model_diagnostics(analysis, &bindings, catalog, inherited);
        let selections = if !unbound.is_empty() {
            None
        } else {
            script_model_selections(&bindings)?
        };
        Ok(BoundScriptModels {
            selections,
            unbound,
        })
    }
}
#[cfg(any())]
pub use unverified::*;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn bindings_read_describe_and_select_as_the_original() {
        let bindings = read_script_model_bindings(
            &json!({ "model_bindings": { "fast": "p/m", "bad": 3, "deep": "p/n$high" } }),
        );
        assert_eq!(
            bindings,
            vec![
                ("fast".to_string(), "p/m".to_string()),
                ("deep".to_string(), "p/n$high".to_string())
            ]
        );
        assert!(read_script_model_bindings(&json!({ "model_bindings": [] })).is_empty());
        assert_eq!(
            describe_script_model_bindings(&bindings),
            " Models named in the script: \"fast\" = p/m; \"deep\" = p/n$high."
        );
        assert_eq!(describe_script_model_bindings(&Vec::new()), "");
        assert_eq!(script_model_selections(&Vec::new()).unwrap(), None);
        let names = vec!["x".to_string()];
        assert!(resolve_script_model_bindings(&names, None, None).is_empty());
    }
}
