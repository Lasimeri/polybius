//! Port of `apps/zcode-cli/packages/core/src/tool/search/local-projection.ts` (31 lines): the
//! texts Local tool search puts into a tool result (rendered definitions, loading guidance).
//!
//! Differences from the original:
//! - The renderer's cache is keyed by object identity in the original (`Map<ModelToolContract,
//!   string>`); here it is keyed by the contract's address, which is the same identity for the
//!   lifetime of one request's borrowed tool list.
//! - `wrapSystemReminderForSource` returns a `Result`; both sources here are provider-visible and
//!   both bodies are non-empty, so the error branch cannot be taken (an `expect` documents it).

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Map, Value};
use zc_contracts::model::index::ModelToolContract;
use zc_contracts::tools::deferred_tool_call::DEFERRED_TOOL_CALL_NAME;

use crate::system_reminder::source::{SystemReminderSource, wrap_system_reminder_for_source};

/// `createLocalToolDefinitionRenderer`: the encoding is reused only inside one request; the next
/// request must read the current definitions.
pub fn create_local_tool_definition_renderer() -> impl Fn(&ModelToolContract) -> String {
    let definitions: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
    move |tool: &ModelToolContract| {
        let key = std::ptr::from_ref(tool) as usize;
        if let Some(definition) = definitions.borrow().get(&key) {
            return definition.clone();
        }
        let mut object = Map::new();
        object.insert(
            "description".to_string(),
            Value::String(tool.description.clone().unwrap_or_default()),
        );
        object.insert("name".to_string(), Value::String(tool.name.clone()));
        object.insert(
            "parameters".to_string(),
            Value::Object(tool.input_schema.clone()),
        );
        let definition = format!("<function>{}</function>", Value::Object(object));
        definitions.borrow_mut().insert(key, definition.clone());
        definition
    }
}

fn tool_result_warning(body: &str) -> String {
    wrap_system_reminder_for_source(SystemReminderSource::ToolResultWarning, body)
        .expect("tool_result_warning is provider-visible and the body is not empty")
}

/// `localToolsAlreadyLoadedReminder`: the guidance belongs to the current tool result and is
/// wrapped inline.
pub fn local_tools_already_loaded_reminder(names: &[String]) -> String {
    tool_result_warning(&format!(
        "Tool definitions already available in this conversation: {}. Use \
         {DEFERRED_TOOL_CALL_NAME} with {{name, input}} to execute these tools. Searching again \
         does not execute them.",
        names.join(", ")
    ))
}

/// `localToolsLoadedReminder`
pub fn local_tools_loaded_reminder(names: &[String]) -> String {
    let action = if names.len() == 1 {
        "Call it now"
    } else {
        "Call them now"
    };
    tool_result_warning(&format!(
        "Loaded: {}. {action} with {DEFERRED_TOOL_CALL_NAME} \
         {{\"name\":\"<tool name>\",\"input\":{{...}}}}, using the exact tool name and filling \
         input according to its schema above. No additional ToolSearch is needed before calling \
         these tools.",
        names.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn contract(name: &str, description: Option<&str>, schema: Value) -> ModelToolContract {
        serde_json::from_value(json!({
            "name": name,
            "description": description,
            "inputSchema": schema,
        }))
        .expect("contract")
    }

    // Pinned by `lanes/t8/step8_probe.ts` (lines `render`, `render_nodesc`).
    #[test]
    fn renders_definitions_once_per_contract() {
        let render = create_local_tool_definition_renderer();
        let grep = contract(
            "Grep",
            Some("find"),
            json!({"type": "object", "properties": {"q": {"type": "string"}}}),
        );
        let expected = "<function>{\"description\":\"find\",\"name\":\"Grep\",\"parameters\":\
                        {\"type\":\"object\",\"properties\":{\"q\":{\"type\":\"string\"}}}}\
                        </function>";
        assert_eq!(render(&grep), expected);
        assert_eq!(render(&grep), expected);
        let bare = contract("X", None, json!({"type": "object"}));
        assert_eq!(
            render(&bare),
            "<function>{\"description\":\"\",\"name\":\"X\",\"parameters\":{\"type\":\"object\"}}\
             </function>"
        );
    }

    // Pinned by `lanes/t8/step8_probe.ts` (lines `loaded1`, `loaded2`, `already`).
    #[test]
    fn reminders_match_the_original() {
        let a = vec!["A".to_string()];
        let ab = vec!["A".to_string(), "B".to_string()];
        let tail = " with DeferredToolCall {\"name\":\"<tool name>\",\"input\":{...}}, using the \
                    exact tool name and filling input according to its schema above. No \
                    additional ToolSearch is needed before calling these tools.\n</system-reminder>";
        assert_eq!(
            local_tools_loaded_reminder(&a),
            format!("<system-reminder>\nLoaded: A. Call it now{tail}")
        );
        assert_eq!(
            local_tools_loaded_reminder(&ab),
            format!("<system-reminder>\nLoaded: A, B. Call them now{tail}")
        );
        assert_eq!(
            local_tools_already_loaded_reminder(&ab),
            "<system-reminder>\nTool definitions already available in this conversation: A, B. \
             Use DeferredToolCall with {name, input} to execute these tools. Searching again does \
             not execute them.\n</system-reminder>"
        );
    }
}
