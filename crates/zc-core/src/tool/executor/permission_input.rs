//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-input.ts`: the input of a
//! call as the permission stage hands it on after an answer changed it (AskUserQuestion's
//! answers, an input the user edited).
//!
//! Differences: `snapshotPermissionInput` deep-freezes a copy in the TypeScript; a Rust value is
//! owned, so the snapshot is a copy. `normalizeToolExecutionInput` (tool/input-normalization.ts)
//! and the executor's JSON Schema check (executor/validation.ts) are not ported yet: the input is
//! normalized and checked by the tool's runtime schema (the zod schema the JSON Schema is
//! generated from), and a top-level JSON string is not decoded first. A rejected input fails with
//! the executor's text, `Tool input failed inputSchema validation`.

use serde_json::{Map, Value};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};

use crate::tool::types::ToolEntry;

/// A copy of the input that later changes cannot reach.
pub fn snapshot_permission_input(input: &Value) -> Value {
    input.clone()
}

/// The input normalized by the tool's runtime schema (its defaults and transforms applied),
/// or the executor's validation error.
pub fn prepare_permission_input(input: &Value, entry: &ToolEntry) -> Result<Value, Box<CoreError>> {
    let Some(schema) = &entry.runtime_input_schema else {
        return Ok(input.clone());
    };
    match schema.parse(input) {
        Ok(normalized) => Ok(normalized),
        Err(error) => {
            let errors: Vec<Value> = error
                .issues
                .iter()
                .map(|issue| Value::from(issue.message.as_str()))
                .collect();
            let mut context = Map::new();
            context.insert("errors".to_string(), Value::Array(errors));
            context.insert(
                "toolName".to_string(),
                Value::from(entry.metadata.name.as_str()),
            );
            Err(Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                "Tool input failed inputSchema validation",
                Some(CreateCoreErrorOptions {
                    context: Some(context),
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::ask_user_question::ask_user_question_tool_entry;
    use serde_json::json;

    /// An answered AskUserQuestion input comes back in the schema's key order; a wrong answer
    /// type is refused (lanes/t3/block_a_probe.ts, `modify` lines).
    #[test]
    fn an_answered_input_is_normalized_and_a_bad_one_refused() {
        let entry = ask_user_question_tool_entry();
        let questions = json!([{"question": "Which database should we use?", "header": "Database", "multiSelect": false, "options": [{"label": "SQLite (Recommended)", "description": "One file, no server"}, {"label": "Postgres", "description": "A server", "preview": "docker run postgres"}]}]);
        let prepared = prepare_permission_input(
            &json!({"annotations": {}, "answers": {"Which database should we use?": "Postgres"}, "questions": questions}),
            &entry,
        )
        .unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&prepared),
            r#"{"questions":[{"question":"Which database should we use?","header":"Database","options":[{"label":"SQLite (Recommended)","description":"One file, no server"},{"label":"Postgres","description":"A server","preview":"docker run postgres"}],"multiSelect":false}],"answers":{"Which database should we use?":"Postgres"},"annotations":{}}"#
        );
        let refused =
            prepare_permission_input(&json!({"questions": questions, "answers": 5}), &entry)
                .unwrap_err();
        assert_eq!(refused.message, "Tool input failed inputSchema validation");
    }
}
