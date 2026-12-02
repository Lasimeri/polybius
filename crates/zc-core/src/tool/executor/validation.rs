//! Port of `apps/zcode-cli/packages/core/src/tool/executor/validation.ts` (116 lines): the
//! schema checks of a tool's input and output and the model content of the first input
//! validation failure.
//!
//! Compiled now: `INITIAL_INPUT_VALIDATION_MODEL_CONTENT_KEY` and
//! [`get_initial_input_validation_model_content`] (lane t5's executor errors.rs and events.rs
//! read it). Kept in their place inside `#[cfg(any())]` until these items of other lanes exist
//! (each a one-line skeleton on 2026-12-02):
//! - `validateJsonSchemaValue` (`crate::tool::json_schema::validate_json_schema_value`, ported
//!   from tool/json-schema.ts): `validateOutput`, `validateInput`,
//!   `validateInitialModelToolInput`;
//! - `createInitialInputValidationModelContent`
//!   (`crate::tool::input_validation_model_content`) and `RuntimeInputValidationIssue`
//!   (`crate::tool::input_normalization`): `validateInitialModelToolInput`;
//! - `validateRuntimeSchema` and `createInputValidationError` have no other user, so they wait
//!   with them (they would be dead code alone).
//!
//! Differences: `isSafeParseSchema` (a duck-typed zod check) is the `Option<Schema>` of
//! `entry.runtime_output_schema`; `error: Error` is `&(dyn Error + 'static)`, and
//! `isCoreError(error)` is a downcast to `CoreError`.

use std::error::Error;

use zc_contracts::errors::index::{CoreError, CoreErrorType};

const INITIAL_INPUT_VALIDATION_MODEL_CONTENT_KEY: &str = "initialInputValidationModelContent";

#[cfg(any())]
mod waiting_on_json_schema {
    /// `validateOutput`: the output against the tool's runtime output schema when it has one,
    /// else against its JSON output schema.
    pub fn validate_output(output: &Value, entry: &ToolEntry) -> Result<(), ToolError> {
        let runtime_schema_validation =
            validate_runtime_schema(output, entry.runtime_output_schema.as_ref());
        match runtime_schema_validation {
            Some(RuntimeSchemaValidation::Valid) => return Ok(()),
            Some(RuntimeSchemaValidation::Issues(errors)) => {
                return Err(Box::new(create_core_error(
                    CoreErrorType::ToolExecutionFailed,
                    "Tool output failed runtimeOutputSchema validation",
                    Some(CreateCoreErrorOptions {
                        context: Some(context([
                            (
                                "errors",
                                json!(errors.into_iter().take(20).collect::<Vec<_>>()),
                            ),
                            ("toolName", json!(entry.metadata.name)),
                        ])),
                        recoverable: Some(false),
                        ..CreateCoreErrorOptions::default()
                    }),
                )));
            }
            None => {}
        }

        let validation = validate_json_schema_value(
            output,
            &Value::Object(entry.declaration.output_schema.clone()),
        );
        if validation.valid {
            return Ok(());
        }

        Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Tool output failed outputSchema validation",
            Some(CreateCoreErrorOptions {
                context: Some(context([
                    (
                        "errors",
                        json!(validation.errors.into_iter().take(20).collect::<Vec<_>>()),
                    ),
                    ("toolName", json!(entry.metadata.name)),
                ])),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )))
    }

    /// What `validateRuntimeSchema` returns: `true` or the issue messages.
    enum RuntimeSchemaValidation {
        Valid,
        Issues(Vec<String>),
    }

    fn validate_runtime_schema(
        output: &Value,
        schema: Option<&Schema>,
    ) -> Option<RuntimeSchemaValidation> {
        let schema = schema?;
        let parsed = schema.safe_parse(output);
        if parsed.success {
            return Some(RuntimeSchemaValidation::Valid);
        }
        Some(RuntimeSchemaValidation::Issues(
            parsed
                .error
                .map(|error| {
                    error
                        .issues
                        .into_iter()
                        .map(|issue| issue.message)
                        .collect()
                })
                .unwrap_or_default(),
        ))
    }

    /// `validateInput`: the input against the tool's JSON input schema.
    pub fn validate_input(input: &Value, entry: &ToolEntry) -> Option<ToolError> {
        let validation = validate_json_schema_value(
            input,
            &Value::Object(entry.declaration.input_schema.clone()),
        );
        if validation.valid {
            return None;
        }

        Some(create_input_validation_error(
            entry,
            validation.errors,
            None,
        ))
    }

    /// `validateInitialModelToolInput`: like [`validate_input`] for the model's original
    /// arguments, with the provider-visible content of the first failure attached.
    pub fn validate_initial_model_tool_input(
        input: &Value,
        entry: &ToolEntry,
        runtime_validation_issues: Option<&[RuntimeInputValidationIssue]>,
    ) -> Option<ToolError> {
        let validation = validate_json_schema_value(
            input,
            &Value::Object(entry.declaration.input_schema.clone()),
        );
        if validation.valid {
            return None;
        }

        // The first schema failure of the model's original arguments must return the concrete
        // problems to the model; an input changed by a hook or a permission answer belongs to
        // another lifecycle and must not reuse this provider-visible content.
        let model_content = create_initial_input_validation_model_content(
            entry,
            &validation.issues,
            runtime_validation_issues,
        );
        Some(create_input_validation_error(
            entry,
            validation.errors,
            Some(model_content),
        ))
    }
}

/// `getInitialInputValidationModelContent`: the provider-visible content that the first input
/// validation failure of a model's arguments carries, if `error` is that failure.
pub fn get_initial_input_validation_model_content(error: &(dyn Error + 'static)) -> Option<String> {
    let error = error.downcast_ref::<CoreError>()?;
    if error.type_ != CoreErrorType::ToolExecutionFailed {
        return None;
    }
    let model_content = error
        .context
        .as_ref()?
        .get(INITIAL_INPUT_VALIDATION_MODEL_CONTENT_KEY)?;
    model_content.as_str().map(str::to_string)
}

#[cfg(any())]
mod waiting_on_json_schema_users {
    fn create_input_validation_error(
        entry: &ToolEntry,
        errors: Vec<String>,
        model_content: Option<String>,
    ) -> ToolError {
        let mut fields = vec![
            (
                "errors",
                json!(errors.into_iter().take(20).collect::<Vec<_>>()),
            ),
            ("toolName", json!(entry.metadata.name)),
        ];
        if let Some(model_content) = model_content {
            fields.push((
                INITIAL_INPUT_VALIDATION_MODEL_CONTENT_KEY,
                json!(model_content),
            ));
        }
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Tool input failed inputSchema validation",
            Some(CreateCoreErrorOptions {
                context: Some(context(fields)),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};
    use zc_contracts::errors::index::{CreateCoreErrorOptions, create_core_error};

    fn failure(type_: CoreErrorType, content: Option<serde_json::Value>) -> CoreError {
        let mut context = Map::new();
        context.insert("errors".to_string(), json!(["e"]));
        if let Some(content) = content {
            context.insert(
                INITIAL_INPUT_VALIDATION_MODEL_CONTENT_KEY.to_string(),
                content,
            );
        }
        create_core_error(
            type_,
            "Tool input failed inputSchema validation",
            Some(CreateCoreErrorOptions {
                context: Some(context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )
    }

    // The five answers were printed by the original (lanes/t7/validation_probe.ts).
    #[test]
    fn only_a_tool_execution_failure_with_string_content_yields_it() {
        let with_content = failure(CoreErrorType::ToolExecutionFailed, Some(json!("fix x")));
        assert_eq!(
            get_initial_input_validation_model_content(&with_content),
            Some("fix x".to_string())
        );
        let other_type = failure(CoreErrorType::ToolTimeout, Some(json!("fix x")));
        assert_eq!(
            get_initial_input_validation_model_content(&other_type),
            None
        );
        let not_a_string = failure(CoreErrorType::ToolExecutionFailed, Some(json!(1)));
        assert_eq!(
            get_initial_input_validation_model_content(&not_a_string),
            None
        );
        let absent = failure(CoreErrorType::ToolExecutionFailed, None);
        assert_eq!(get_initial_input_validation_model_content(&absent), None);
        let plain = std::io::Error::other("not a core error");
        assert_eq!(get_initial_input_validation_model_content(&plain), None);
    }
}
