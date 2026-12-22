//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/amend-workflow-resolve.ts` (300 lines).
//!
//! `resolveInput` of AmendWorkflow: the predecessor's facts, the in-place retune route, the
//! subagent model (requested or inherited), the script of the three sources, the "file not
//! edited" pre-check, the concurrency bound and the providers the revision introduces.
//!
//! Differences: the resolved input is built on the schema-parsed JSON object, so its keys keep
//! the parsed order with replaced values in place and new keys appended (the original's object
//! spread order). A port whose `getTask` fails reads as "no such run".

use std::collections::{BTreeSet, HashSet};

use serde_json::{Map, Value};
use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
use zc_contracts::tools::amend_workflow::{AmendWorkflowInput, amend_workflow_input_schema};
use zc_contracts::tools::contract::True;
use zc_json::Maybe;

use crate::tool::handlers::amend_workflow_retune::{
    ConcurrencyRetuneRouteOptions, resolve_concurrency_retune_route,
};
use crate::tool::handlers::amend_workflow_source::{
    AmendScriptFields, RefuseUnchangedScriptOptions, ResolveAmendScriptOptions,
    describe_predecessor, refuse_unchanged_script, resolve_amend_script,
};
pub use crate::tool::handlers::amend_workflow_source::{
    amend_workflow_error_code, resolve_amend_max_concurrency, script_unavailable_failure,
    validate_amend_workflow_source,
};
use crate::tool::handlers::create_workflow_source::SUBAGENT_MODEL_UNAVAILABLE;
use crate::tool::handlers::model_reference::{ModelReferenceResolution, resolve_model_reference};
use crate::tool::handlers::workflow_run_introspection::workflow_run_not_found_failure;
use crate::tool::handlers::workflow_script_models::{
    ScriptModelBindings, with_script_model_bindings,
};
use crate::tool::types::{
    ToolHandlerFailure, ToolInputResolutionContext, ToolInputResolutionResult,
};

const CANONICAL_PROVIDER_SEPARATOR: char = '/';

/// `predecessorNotFoundFailure(runId)`.
pub fn predecessor_not_found_failure(run_id: &str) -> ToolHandlerFailure {
    let base = workflow_run_not_found_failure(run_id);
    ToolHandlerFailure {
        message: format!(
            "{} Nothing was stopped or created: `run_id` pointed at a run that does not exist \u{2014} pass an existing run's ID (see ListWorkflowRuns), or start a fresh run with CreateWorkflow.",
            base.message
        ),
        ..base
    }
}

/// The parsed input without the fields resolution owns (`predecessor`, `max_concurrency`,
/// `subagent_model`, `script_line_offset`).
fn rest_of(parsed: &Map<String, Value>) -> Map<String, Value> {
    let mut rest = parsed.clone();
    for key in [
        "predecessor",
        "max_concurrency",
        "subagent_model",
        "script_line_offset",
    ] {
        rest.shift_remove(key);
    }
    rest
}

fn spread_script_fields(target: &mut Map<String, Value>, fields: &AmendScriptFields) {
    target.insert("script".to_string(), Value::String(fields.script.clone()));
    if let Some(path) = &fields.path {
        target.insert("path".to_string(), Value::String(path.clone()));
    }
    if let Some(offset) = fields.script_line_offset {
        target.insert("script_line_offset".to_string(), Value::from(offset));
    }
}

fn failed(failure: ToolHandlerFailure) -> ToolInputResolutionResult {
    ToolInputResolutionResult::Failed(failure)
}

/// `resolveAmendWorkflowInput(input, context)`.
pub fn resolve_amend_workflow_input(
    input: &Value,
    context: &ToolInputResolutionContext,
) -> ToolInputResolutionResult {
    let unchanged = || ToolInputResolutionResult::Resolved {
        input: input.clone(),
    };
    let Ok(parsed_value) = zc_schema::zod3::parse(&amend_workflow_input_schema(), input) else {
        return unchanged();
    };
    let (Some(parsed_map), Ok(parsed)) = (
        parsed_value.as_object(),
        serde_json::from_value::<AmendWorkflowInput>(parsed_value.clone()),
    ) else {
        return unchanged();
    };
    let cwd = context.working_directory.as_deref().unwrap_or(".");
    let catalog = context.model_catalog_port.as_deref();
    let Some(port) = context.dynamic_workflow_run_port.as_deref() else {
        // Unwired host: no predecessor to read; a forged `predecessor` is dropped, a numeric
        // `max_concurrency` passes through.
        let mut rest = rest_of(parsed_map);
        let subagent_model =
            match resolve_amend_subagent_model(parsed.subagent_model.as_ref(), None, catalog) {
                Ok(field) => field,
                Err(failure) => return failed(failure),
            };
        let script = match resolve_amend_script(&ResolveAmendScriptOptions {
            model: &parsed,
            cwd,
            port: None,
            predecessor_script_path: None,
        }) {
            Ok(script) => script,
            Err(failure) => return failed(failure),
        };
        spread_script_fields(&mut rest, &script.fields);
        if let Some(requested) = parsed_map
            .get("max_concurrency")
            .filter(|value| value.is_number())
        {
            rest.insert("max_concurrency".to_string(), requested.clone());
        }
        if let Some(model) = subagent_model {
            rest.insert("subagent_model".to_string(), Value::String(model));
        }
        return ToolInputResolutionResult::Resolved {
            input: Value::Object(with_script_model_bindings(&rest, catalog, None)),
        };
    };
    let snapshot = port.get_task(&parsed.run_id).ok().flatten();
    let Some(snapshot) = snapshot else {
        return failed(predecessor_not_found_failure(&parsed.run_id));
    };
    let predecessor = describe_predecessor(&snapshot, context.session_id.as_deref());
    if let Some(retune) = resolve_concurrency_retune_route(&ConcurrencyRetuneRouteOptions {
        model: &parsed,
        port,
        predecessor: &predecessor,
        inherited: snapshot.max_concurrency,
    }) {
        return match retune {
            Ok(input) => ToolInputResolutionResult::Resolved { input },
            Err(failure) => failed(failure),
        };
    }
    let subagent_model = match resolve_amend_subagent_model(
        parsed.subagent_model.as_ref(),
        snapshot.subagent_model.as_deref(),
        catalog,
    ) {
        Ok(field) => field,
        Err(failure) => return failed(failure),
    };
    let script = match resolve_amend_script(&ResolveAmendScriptOptions {
        model: &parsed,
        cwd,
        port: Some(port),
        predecessor_script_path: snapshot.script_path.as_deref(),
    }) {
        Ok(script) => script,
        Err(failure) => return failed(failure),
    };
    if let Some(refused) = refuse_unchanged_script(&RefuseUnchangedScriptOptions {
        port,
        model: &parsed,
        resolved_script: &script.fields.script,
        described: script.described.as_deref(),
    }) {
        return failed(refused);
    }
    let mut resolved = rest_of(parsed_map);
    spread_script_fields(&mut resolved, &script.fields);
    let requested = match parsed.max_concurrency {
        Maybe::Absent => Maybe::Absent,
        Maybe::Null => Maybe::Null,
        Maybe::Value(value) => Maybe::Value(value as f64),
    };
    if let Some(limit) = resolve_amend_max_concurrency(
        requested,
        snapshot.max_concurrency.map(|limit| limit as f64),
    ) {
        resolved.insert("max_concurrency".to_string(), Value::from(limit as i64));
    }
    if let Some(model) = subagent_model {
        resolved.insert("subagent_model".to_string(), Value::String(model));
    }
    let mut predecessor = predecessor;
    if script.inherited {
        predecessor.script_inherited = Some(True);
    }
    resolved.insert(
        "predecessor".to_string(),
        serde_json::to_value(&predecessor).unwrap_or(Value::Null),
    );
    let inherited_bindings: Option<ScriptModelBindings> =
        snapshot.model_bindings.as_ref().map(|bindings| {
            bindings
                .iter()
                .map(|(name, canonical)| (name.clone(), canonical.clone()))
                .collect()
        });
    let mut bound = with_script_model_bindings(&resolved, catalog, inherited_bindings.as_ref());
    let snapshot_models: Vec<&str> = snapshot
        .subagent_model
        .as_deref()
        .into_iter()
        .chain(
            snapshot
                .model_bindings
                .iter()
                .flat_map(|bindings| bindings.values().map(String::as_str)),
        )
        .collect();
    let introduced = introduced_providers(&bound, &snapshot_models, catalog);
    if !introduced.is_empty() {
        predecessor.introduces_providers = Some(introduced);
        bound.insert(
            "predecessor".to_string(),
            serde_json::to_value(&predecessor).unwrap_or(Value::Null),
        );
    }
    ToolInputResolutionResult::Resolved {
        input: Value::Object(bound),
    }
}

/// `introducedProviders(input, snapshot, catalog)`: providers the revision's models name that
/// neither the session model nor the predecessor's models used; sorted.
fn introduced_providers(
    input: &Map<String, Value>,
    snapshot_models: &[&str],
    catalog: Option<&dyn ModelCatalogPort>,
) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    if let Some(session_provider) = catalog.and_then(|catalog| {
        catalog
            .list_models()
            .into_iter()
            .find(|entry| entry.current)
            .map(|entry| entry.provider_id)
    }) {
        used.insert(session_provider);
    }
    for model in snapshot_models {
        if let Some(provider) = provider_of_canonical(model) {
            used.insert(provider.to_string());
        }
    }
    let mut next: Vec<&Value> = Vec::new();
    if let Some(model) = input.get("subagent_model") {
        next.push(model);
    }
    if let Some(Value::Object(bindings)) = input.get("model_bindings") {
        next.extend(bindings.values());
    }
    let introduced: BTreeSet<String> = next
        .into_iter()
        .filter_map(Value::as_str)
        .filter_map(provider_of_canonical)
        .filter(|provider| !used.contains(*provider))
        .map(str::to_string)
        .collect();
    // JavaScript's default sort compares UTF-16 code units; provider ids are ASCII, where that
    // order equals the byte order of a BTreeSet.
    introduced.into_iter().collect()
}

/// `providerOfCanonical(model)`.
fn provider_of_canonical(model: &str) -> Option<&str> {
    match model.find(CANONICAL_PROVIDER_SEPARATOR) {
        Some(separator) if separator > 0 => Some(&model[..separator]),
        _ => None,
    }
}

/// `resolveAmendSubagentModel(requested, inherited, catalog)`: `Ok(None)` no field.
fn resolve_amend_subagent_model(
    requested: Maybe<&String>,
    inherited: Option<&str>,
    catalog: Option<&dyn ModelCatalogPort>,
) -> Result<Option<String>, ToolHandlerFailure> {
    match resolve_amend_subagent_model_choice(requested, inherited, catalog) {
        AmendSubagentModelChoice::Ok { canonical } => Ok(canonical),
        AmendSubagentModelChoice::Failed {
            inherited,
            text,
            message,
        } => Err(subagent_model_failure(&if inherited {
            format!(
                "This amend inherited the predecessor run's subagent model (`{text}`), which is no longer usable. {message}\n\nPass `subagent_model: null` to run the revision on the session model instead."
            )
        } else {
            message
        })),
    }
}

/// The answer of `resolveAmendSubagentModelChoice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmendSubagentModelChoice {
    Ok {
        canonical: Option<String>,
    },
    Failed {
        inherited: bool,
        text: String,
        message: String,
    },
}

/// `resolveAmendSubagentModelChoice(requested, inherited, catalog)`.
pub fn resolve_amend_subagent_model_choice(
    requested: Maybe<&String>,
    inherited: Option<&str>,
    catalog: Option<&dyn ModelCatalogPort>,
) -> AmendSubagentModelChoice {
    let requested = match requested {
        Maybe::Null => return AmendSubagentModelChoice::Ok { canonical: None },
        Maybe::Value(value) => Some(value.as_str()),
        Maybe::Absent => None,
    };
    let Some(text) = requested.or(inherited) else {
        return AmendSubagentModelChoice::Ok { canonical: None };
    };
    let Some(catalog) = catalog else {
        return if requested.is_none() {
            AmendSubagentModelChoice::Ok {
                canonical: Some(text.to_string()),
            }
        } else {
            AmendSubagentModelChoice::Failed {
                inherited: false,
                text: text.to_string(),
                message: SUBAGENT_MODEL_UNAVAILABLE.to_string(),
            }
        };
    };
    match resolve_model_reference(text, &catalog.list_models()) {
        ModelReferenceResolution::Ok { canonical, .. } => AmendSubagentModelChoice::Ok {
            canonical: Some(canonical),
        },
        ModelReferenceResolution::Failed { message, .. } => AmendSubagentModelChoice::Failed {
            inherited: requested.is_none(),
            text: text.to_string(),
            message,
        },
    }
}

/// `subagentModelFailure(message)`.
fn subagent_model_failure(message: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::SUBAGENT_MODEL,
        message: format!(
            "workflow_subagent_model_unresolved: {message} Nothing was stopped or created."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_come_from_the_canonical_prefix() {
        assert_eq!(provider_of_canonical("anthropic/claude"), Some("anthropic"));
        assert_eq!(provider_of_canonical("/x"), None);
        assert_eq!(provider_of_canonical("plain"), None);
    }

    #[test]
    fn a_null_model_clears_and_an_absent_one_inherits_without_a_catalog() {
        assert_eq!(
            resolve_amend_subagent_model_choice(Maybe::Null, Some("a/b"), None),
            AmendSubagentModelChoice::Ok { canonical: None }
        );
        assert_eq!(
            resolve_amend_subagent_model_choice(Maybe::Absent, Some("a/b"), None),
            AmendSubagentModelChoice::Ok {
                canonical: Some("a/b".to_string())
            }
        );
        let requested = "a/b".to_string();
        assert!(matches!(
            resolve_amend_subagent_model_choice(Maybe::Value(&requested), None, None),
            AmendSubagentModelChoice::Failed {
                inherited: false,
                ..
            }
        ));
    }

    #[test]
    fn an_unwired_host_drops_a_forged_predecessor() {
        // `withScriptModelBindings` analyzes the script: hold the analyzer slot (empty).
        let _guard = zc_dwf::install_scripted_workflow_script_analyzer(None);
        let context = ToolInputResolutionContext::default();
        let input = serde_json::json!({
            "run_id": "r",
            "script": "return 1;\n",
            "predecessor": { "status": "running", "owned_by_this_session": true },
        });
        let ToolInputResolutionResult::Resolved { input } =
            resolve_amend_workflow_input(&input, &context)
        else {
            panic!("resolved");
        };
        assert!(input.get("predecessor").is_none());
        assert_eq!(input["script"], "return 1;\n");
    }
}
