//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/args.ts` (101
//! lines): argument validation of a saved workflow. Validation happens before the approval
//! prompt: wrong arguments leave nothing for the user to decide.
//!
//! Differences: `Record<string, unknown>` is a JSON object map (insertion order); a declared
//! `default` is `Maybe<Value>` (absent is `undefined`, `null` is `null`). A JSON number is
//! always finite, so `Number.isFinite` holds for every number value.

use serde_json::{Map, Value};
use zc_contracts::tools::saved_workflow::{
    SavedWorkflowArgDeclaration, SavedWorkflowArgType, SavedWorkflowArgsDeclaration,
};
use zc_json::Maybe;

/// `WorkflowArgsValidation`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkflowArgsValidation {
    Ok { args: Map<String, Value> },
    Failed { errors: Vec<String> },
}

/// `validateWorkflowArgs(declaration, provided)`: checks the caller's arguments against the
/// declaration and fills in defaults. Every violation is collected before returning. A workflow
/// that declares no arguments rejects every argument.
pub fn validate_workflow_args(
    declaration: Option<&SavedWorkflowArgsDeclaration>,
    provided: Option<&Map<String, Value>>,
) -> WorkflowArgsValidation {
    let empty_declaration = SavedWorkflowArgsDeclaration(Vec::new());
    let declared = declaration.unwrap_or(&empty_declaration);
    let empty_given = Map::new();
    let given = provided.unwrap_or(&empty_given);
    let mut errors: Vec<String> = Vec::new();
    let mut args: Map<String, Value> = Map::new();

    let declared_names: Vec<&str> = declared.0.iter().map(|(name, _)| name.as_str()).collect();
    for key in given.keys() {
        if declared.get(key).is_some() {
            continue;
        }
        errors.push(if declared_names.is_empty() {
            format!("unknown argument '{key}': this workflow declares no arguments")
        } else {
            format!(
                "unknown argument '{key}' (declared: {})",
                declared_names.join(", ")
            )
        });
    }

    for (key, spec) in &declared.0 {
        let supplied = given.get(key);
        // Absent and explicit undefined are the same thing (JSON has no undefined).
        let Some(supplied) = supplied else {
            let default = match &spec.default {
                Maybe::Absent => None,
                Maybe::Null => Some(Value::Null),
                Maybe::Value(value) => Some(value.clone()),
            };
            if let Some(default) = default {
                // The default goes through the same type check as a passed value.
                match type_mismatch(key, spec, &default, "default value") {
                    None => {
                        args.insert(key.clone(), default);
                    }
                    Some(failure) => errors.push(failure),
                }
                continue;
            }
            if spec.required == Some(true) {
                errors.push(format!("missing required argument '{key}'"));
            }
            continue;
        };

        match type_mismatch(key, spec, supplied, "value") {
            None => {
                args.insert(key.clone(), supplied.clone());
            }
            Some(failure) => errors.push(failure),
        }
    }

    if !errors.is_empty() {
        WorkflowArgsValidation::Failed { errors }
    } else {
        WorkflowArgsValidation::Ok { args }
    }
}

/// `typeMismatch(key, spec, value, what)`: the explanation when the type does not match,
/// `None` when it does. `json` accepts everything, `null` included.
fn type_mismatch(
    key: &str,
    spec: &SavedWorkflowArgDeclaration,
    value: &Value,
    what: &str,
) -> Option<String> {
    let describe = |expected: &str| -> String {
        format!(
            "argument '{key}': expected {expected}, got {} ({what})",
            describe_value(value)
        )
    };

    match spec.type_ {
        SavedWorkflowArgType::String => {
            if value.is_string() {
                None
            } else {
                Some(describe("a string"))
            }
        }
        SavedWorkflowArgType::Number => {
            if value.as_f64().is_some_and(f64::is_finite) {
                None
            } else {
                Some(describe("a finite number"))
            }
        }
        SavedWorkflowArgType::Boolean => {
            if value.is_boolean() {
                None
            } else {
                Some(describe("a boolean"))
            }
        }
        SavedWorkflowArgType::Json => None,
    }
}

/// `describeValue(value)`: `null`, `an array`, or `a <typeof value>`.
fn describe_value(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Array(_) => "an array".to_string(),
        Value::String(_) => "a string".to_string(),
        Value::Number(_) => "a number".to_string(),
        Value::Bool(_) => "a boolean".to_string(),
        Value::Object(_) => "a object".to_string(),
    }
}
