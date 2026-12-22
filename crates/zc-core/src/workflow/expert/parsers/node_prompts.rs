//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/parsers/node-prompts.ts`
//! (106 lines).
//!
//! The anonymous result type `{ nodes, reasoning? }` is `WorkflowNodePromptUpdateSet` of the
//! contracts: the same two fields, produced by the same schema.

use serde_json::{Map, Value};
use zc_contracts::workflow::index::{
    WorkflowNodePromptUpdateSet, workflow_node_prompt_update_schema,
    workflow_node_prompt_update_set_schema,
};
use zc_json::stringify::js_entries;

use super::graph_seed::put_str;
use super::json::{
    parse_planner_json, read_loose_array, read_loose_string, read_loose_value, string_value,
};

pub fn parse_workflow_node_prompt_update_set(
    response: &str,
) -> Option<WorkflowNodePromptUpdateSet> {
    let raw = parse_planner_json(response).ok()?;
    normalize_workflow_node_prompt_update_set_candidate(&raw)
}

fn update_set(value: &Value) -> Option<WorkflowNodePromptUpdateSet> {
    let parsed = zc_schema::zod3::safe_parse(&workflow_node_prompt_update_set_schema(), value);
    if !parsed.success {
        return None;
    }
    serde_json::from_value(parsed.data?).ok()
}

fn normalize_workflow_node_prompt_update_set_candidate(
    value: &Value,
) -> Option<WorkflowNodePromptUpdateSet> {
    if value.is_array() {
        let mut wrapped = Map::new();
        wrapped.insert("nodes".into(), value.clone());
        return normalize_workflow_node_prompt_update_set_candidate(&Value::Object(wrapped));
    }

    let record = value.as_object()?;
    if let Some(direct) = update_set(value)
        && !direct.nodes.is_empty()
    {
        return Some(direct);
    }

    let node_candidates = read_loose_array(
        record,
        &[
            "nodes",
            "nodePrompts",
            "node_prompts",
            "nodeInstructions",
            "node_instructions",
        ],
    );
    let keyed_candidates = normalize_workflow_node_prompt_update_map(read_loose_value(
        record,
        &[
            "nodePrompts",
            "node_prompts",
            "nodeInstructions",
            "node_instructions",
            "prompts",
        ],
    ));
    let nodes: Vec<Value> = node_candidates
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .chain(keyed_candidates.iter())
        .filter_map(normalize_workflow_node_prompt_update)
        .collect();
    let mut candidate = Map::new();
    candidate.insert("nodes".into(), Value::Array(nodes));
    put_str(
        &mut candidate,
        "reasoning",
        string_value(record.get("reasoning")),
    );
    update_set(&Value::Object(candidate))
}

fn normalize_workflow_node_prompt_update_map(value: Option<&Value>) -> Vec<Value> {
    let Some(record) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    js_entries(record)
        .into_iter()
        .map(|(id, entry)| {
            let mut out = Map::new();
            out.insert("id".into(), Value::String(id.clone()));
            match entry {
                Value::String(prompt) => {
                    out.insert("prompt".into(), Value::String(prompt.clone()));
                }
                Value::Object(fields) => {
                    for (key, field) in js_entries(fields) {
                        out.insert(key.clone(), field.clone());
                    }
                }
                _ => {}
            }
            Value::Object(out)
        })
        .collect()
}

/// One `WorkflowNodePromptUpdate`, as the JSON value the schema returned.
fn normalize_workflow_node_prompt_update(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let id = read_loose_string(
        record,
        &["id", "name", "nodeId", "node_id", "nodeName", "node_name"],
    )?;
    let prompt = read_loose_string(
        record,
        &[
            "prompt",
            "instructions",
            "instruction",
            "rules",
            "metaPrompt",
            "meta_prompt",
            "nodePrompt",
            "node_prompt",
        ],
    );
    let description = read_loose_string(record, &["description", "objective", "goal", "summary"]);
    let title = read_loose_string(record, &["title"]);
    let mut candidate = Map::new();
    put_str(&mut candidate, "description", description);
    candidate.insert("id".into(), Value::String(id));
    put_str(&mut candidate, "prompt", prompt);
    put_str(&mut candidate, "title", title);
    let parsed = zc_schema::zod3::safe_parse(
        &workflow_node_prompt_update_schema(),
        &Value::Object(candidate),
    );
    if parsed.success { parsed.data } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows `["prompts", case, input, output]` of `lanes/t19/parsers_probe.ts`.
    #[test]
    fn node_prompts_match_the_original() {
        let rows = include_str!("../../../../../../lanes/t19/parsers_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            if row[0] != "prompts" {
                continue;
            }
            let got = parse_workflow_node_prompt_update_set(row[2].as_str().expect("input"));
            assert_eq!(
                zc_json::stringify::to_string(&serde_json::to_value(got).expect("value")),
                zc_json::stringify::to_string(&row[3]),
                "{line}"
            );
            replayed += 1;
        }
        assert!(replayed > 0);
    }
}
