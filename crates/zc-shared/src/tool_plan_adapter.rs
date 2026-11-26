//! Port of `packages/shared/src/tool-plan-adapter.ts`: reading the plan steps of TodoWrite-like
//! tools from their input or output.
//!
//! Differences from the TypeScript: the rest parameter of `isMainAgentToolProjectionSource` is a
//! slice of optional JSON values; the parameter objects are [`PlanToolInput`] and
//! [`PlanToolOutput`].

use std::sync::LazyLock;

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;

use crate::zcode_task_types_core::{ZCodePlanStep, ZCodePlanStepStatus};

static TODO_TOOL_NAME_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(
        r"(?:^|[_\s-])(?:todo[_\s-]*(?:read|write)|update[_\s-]*plan)(?:$|[_\s-])",
        "i",
    )
    .expect("the constant pattern is a valid JavaScript expression")
});
const PLAN_COLLECTION_KEYS: [&str; 4] = ["todos", "plan", "steps", "items"];

fn read_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => {
            let trimmed = text.trim_matches(is_js_whitespace);
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        _ => None,
    }
}

fn normalize_plan_status(value: Option<&Value>) -> Option<ZCodePlanStepStatus> {
    let status = read_string(value)?.replace('-', "_").to_lowercase();
    match status.as_str() {
        "pending" => Some(ZCodePlanStepStatus::Pending),
        "in_progress" => Some(ZCodePlanStepStatus::InProgress),
        "completed" => Some(ZCodePlanStepStatus::Completed),
        _ => None,
    }
}

fn parse_plan_step(value: &Value, index: usize) -> Option<ZCodePlanStep> {
    match value {
        Value::String(text) => {
            let title = text.trim_matches(is_js_whitespace);
            (!title.is_empty()).then(|| ZCodePlanStep {
                id: title.to_string(),
                title: title.to_string(),
                status: if index == 0 {
                    ZCodePlanStepStatus::InProgress
                } else {
                    ZCodePlanStepStatus::Pending
                },
            })
        }
        Value::Object(record) => {
            let title = ["content", "step", "title", "text", "activeForm"]
                .iter()
                .find_map(|key| read_string(record.get(*key)))?;
            let status = normalize_plan_status(record.get("status"))?;
            Some(ZCodePlanStep {
                id: read_string(record.get("id")).unwrap_or_else(|| title.clone()),
                title,
                status,
            })
        }
        _ => None,
    }
}

fn parse_json_value(value: &str) -> Option<Value> {
    serde_json::from_str(value).ok()
}

fn read_plan_collection(input: &Value) -> Option<Vec<Value>> {
    let parsed;
    let value = match input {
        Value::String(text) => {
            parsed = parse_json_value(text)?;
            &parsed
        }
        other => other,
    };
    let Value::Object(record) = value else {
        return None;
    };
    PLAN_COLLECTION_KEYS
        .iter()
        .find_map(|key| match record.get(*key) {
            Some(Value::Array(collection)) => Some(collection.clone()),
            _ => None,
        })
}

fn extract_plan_steps_from_value(value: &Value) -> Option<Vec<ZCodePlanStep>> {
    let collection = read_plan_collection(value).filter(|collection| !collection.is_empty())?;
    let steps: Vec<ZCodePlanStep> = collection
        .iter()
        .enumerate()
        .filter_map(|(index, item)| parse_plan_step(item, index))
        .collect();
    (steps.len() == collection.len()).then_some(steps)
}

fn collect_output_candidates(output: &Value) -> Vec<Value> {
    let mut candidates = vec![output.clone()];
    if let Value::String(text) = output
        && let Some(parsed_output) = parse_json_value(text)
    {
        candidates.push(parsed_output);
    }

    if let Value::Object(record) = output {
        for key in ["content", "output", "result"] {
            let value = record.get(key).cloned().unwrap_or(Value::Null);
            if let Value::String(text) = &value {
                let parsed_value = parse_json_value(text);
                candidates.push(value.clone());
                if let Some(parsed_value) = parsed_value {
                    candidates.push(parsed_value);
                }
            } else {
                candidates.push(value);
            }
        }
    }

    candidates
}

/// `isTodoPlanToolName`.
pub fn is_todo_plan_tool_name(value: Option<&str>) -> bool {
    value.is_some_and(|value| TODO_TOOL_NAME_PATTERN.is_match(value.trim_matches(is_js_whitespace)))
}

fn read_claude_parent_tool_use_id(value: &Map<String, Value>) -> Option<String> {
    let Some(Value::Object(meta)) = value.get("_meta") else {
        return None;
    };
    let Some(Value::Object(claude_code)) = meta.get("claudeCode") else {
        return None;
    };
    read_string(claude_code.get("parentToolUseId"))
}

/// `isMainAgentToolProjectionSource`.
pub fn is_main_agent_tool_projection_source(candidates: &[Option<&Value>]) -> bool {
    for candidate in candidates {
        let Some(Value::Object(candidate)) = candidate else {
            continue;
        };
        // A subagent / workflow mirrors its child tools into the parent session; those TodoWrite
        // calls belong only to the corresponding parent tool tree and must not overwrite the
        // main task's top todo summary.
        if read_string(candidate.get("source")).as_deref() == Some("subagent") {
            return false;
        }
        if read_string(candidate.get("parentToolCallId")).is_some()
            || read_string(candidate.get("parentToolUseId")).is_some()
            || read_claude_parent_tool_use_id(candidate).is_some()
        {
            return false;
        }
    }
    true
}

/// The input of [`extract_plan_steps_from_tool_input`].
#[derive(Debug, Clone, Copy)]
pub struct PlanToolInput<'a> {
    /// The tool title.
    pub title: Option<&'a str>,
    /// The tool kind.
    pub kind: Option<&'a str>,
    /// The tool input.
    pub input: &'a Value,
}

/// The input of [`extract_plan_steps_from_tool_output`].
#[derive(Debug, Clone, Copy)]
pub struct PlanToolOutput<'a> {
    /// The tool title.
    pub title: Option<&'a str>,
    /// The tool kind.
    pub kind: Option<&'a str>,
    /// The tool output.
    pub output: &'a Value,
}

fn fingerprint(title: Option<&str>, kind: Option<&str>) -> String {
    [title, kind]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `extractPlanStepsFromToolInput`.
pub fn extract_plan_steps_from_tool_input(params: PlanToolInput<'_>) -> Option<Vec<ZCodePlanStep>> {
    if !is_todo_plan_tool_name(Some(&fingerprint(params.title, params.kind))) {
        return None;
    }
    extract_plan_steps_from_value(params.input)
}

/// `extractPlanStepsFromToolOutput`.
pub fn extract_plan_steps_from_tool_output(
    params: PlanToolOutput<'_>,
) -> Option<Vec<ZCodePlanStep>> {
    if !is_todo_plan_tool_name(Some(&fingerprint(params.title, params.kind))) {
        return None;
    }
    collect_output_candidates(params.output)
        .iter()
        .find_map(extract_plan_steps_from_value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn extracts_plan_steps() {
        assert!(is_todo_plan_tool_name(Some("TodoWrite")));
        assert!(is_todo_plan_tool_name(Some("mcp_update_plan")));
        assert!(!is_todo_plan_tool_name(Some("Read")));
        let steps = extract_plan_steps_from_tool_input(PlanToolInput {
            title: Some("todo_write"),
            kind: None,
            input: &json!({"todos": [{"content": "a", "status": "in-progress"},
                {"content": "b", "status": "pending", "id": "x"}]}),
        })
        .expect("steps");
        assert_eq!(steps[0].status, ZCodePlanStepStatus::InProgress);
        assert_eq!(steps[1].id, "x");
        let from_output = extract_plan_steps_from_tool_output(PlanToolOutput {
            title: None,
            kind: Some("update_plan"),
            output: &json!({"result": "{\"plan\": [\"first\", \"second\"]}"}),
        })
        .expect("steps");
        assert_eq!(from_output[0].status, ZCodePlanStepStatus::InProgress);
        assert_eq!(from_output[1].status, ZCodePlanStepStatus::Pending);
        assert!(
            extract_plan_steps_from_tool_input(PlanToolInput {
                title: Some("TodoWrite"),
                kind: None,
                input: &json!({"todos": [{"content": "a", "status": "unknown"}]}),
            })
            .is_none()
        );
        let sub = json!({"source": "subagent"});
        assert!(!is_main_agent_tool_projection_source(&[None, Some(&sub)]));
        assert!(is_main_agent_tool_projection_source(&[Some(&json!({}))]));
    }
}
