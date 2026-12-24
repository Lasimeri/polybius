//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/parsers/planner-result.ts`
//! (41 lines).

use serde_json::{Map, Value};
use zc_contracts::workflow::index::{
    WorkflowGraphPlannerResult, workflow_graph_planner_result_schema,
};

use super::graph_seed::{normalize_workflow_graph_seed_candidate, put, put_str};
use super::json::{
    PLANNER_JSON_ERROR, WorkflowError, parse_planner_json, read_loose_boolean,
    read_loose_string_array, string_value,
};

fn planner_result(value: &Value) -> Option<WorkflowGraphPlannerResult> {
    let parsed = zc_schema::zod3::safe_parse(&workflow_graph_planner_result_schema(), value);
    if !parsed.success {
        return None;
    }
    serde_json::from_value(parsed.data?).ok()
}

pub fn parse_workflow_planner_result(
    response: &str,
    default_phase: &str,
) -> Result<WorkflowGraphPlannerResult, WorkflowError> {
    let raw = parse_planner_json(response)?;
    if let Some(direct) = planner_result(&raw) {
        return Ok(direct);
    }
    let Some(record) = raw.as_object() else {
        return Err(WorkflowError::new(PLANNER_JSON_ERROR));
    };
    let seed = normalize_workflow_graph_seed_candidate(&raw, default_phase);
    let collection_node_ids = read_loose_string_array(
        record,
        &[
            "collectionNodeIds",
            "collection_node_ids",
            "collectionUpdates",
            "collection_updates",
        ],
    )
    .or_else(|| {
        seed.as_ref().map(|seed| {
            seed.collections
                .iter()
                .flat_map(|collection| collection.node_ids.iter().cloned())
                .collect()
        })
    });
    let mut candidate = Map::new();
    put(
        &mut candidate,
        "collectionNodeIds",
        collection_node_ids.map(|ids| Value::Array(ids.into_iter().map(Value::String).collect())),
    );
    candidate.insert(
        "edges".into(),
        seed.as_ref()
            .map(|seed| serde_json::to_value(&seed.edges))
            .transpose()
            .map_err(|error| WorkflowError::new(error.to_string()))?
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    put(
        &mut candidate,
        "exhausted",
        read_loose_boolean(record, &["exhausted"]).map(Value::Bool),
    );
    candidate.insert(
        "nodes".into(),
        seed.as_ref()
            .map(|seed| serde_json::to_value(&seed.nodes))
            .transpose()
            .map_err(|error| WorkflowError::new(error.to_string()))?
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    put_str(
        &mut candidate,
        "reasoning",
        string_value(record.get("reasoning")),
    );
    planner_result(&Value::Object(candidate)).ok_or_else(|| WorkflowError::new(PLANNER_JSON_ERROR))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows `["planner", case, input, phase, {"ok"|"err"}]` of `lanes/t19/parsers_probe.ts`.
    #[test]
    fn planner_result_matches_the_original() {
        let rows = include_str!("../../../../../../lanes/t19/parsers_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            if row[0] != "planner" {
                continue;
            }
            let got = parse_workflow_planner_result(
                row[2].as_str().expect("input"),
                row[3].as_str().expect("phase"),
            );
            match (row[4].get("ok"), got) {
                (Some(expected), Ok(value)) => assert_eq!(
                    zc_json::stringify::to_string(&serde_json::to_value(value).expect("value")),
                    zc_json::stringify::to_string(expected),
                    "{line}"
                ),
                (None, Err(error)) => {
                    let message = row[4]["err"].as_str().expect("err");
                    assert_eq!(error.message, message, "{line}");
                }
                (_, other) => panic!("{line}: {other:?}"),
            }
            replayed += 1;
        }
        assert!(replayed > 0);
    }

    /// The rows `planner-result` of the two records of the callers of `JSON.parse`.
    #[test]
    fn a_text_that_does_not_parse_has_the_original_message() {
        let parse = |input: &str| {
            parse_workflow_planner_result(input, "phase")
                .map(|value| serde_json::to_value(value).expect("value"))
        };
        crate::workflow::expert::parsers::json::probe::check_callers(
            "planner-result",
            3 + 9,
            parse,
        );
    }
}
