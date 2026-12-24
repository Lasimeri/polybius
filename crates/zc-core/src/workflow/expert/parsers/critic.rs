//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/parsers/critic.ts` (114 lines).

use std::collections::HashSet;

use serde_json::{Map, Value};
use zc_contracts::workflow::index::{
    WorkflowCriticReopenProposal, WorkflowCriticResult, workflow_critic_reopen_proposal_schema,
    workflow_critic_result_schema,
};

use super::json::{WorkflowError, parse_planner_json, string_value};

pub fn parse_critic_result(response: &str) -> Result<WorkflowCriticResult, WorkflowError> {
    let raw = parse_planner_json(response)?;
    normalize_critic_candidate(&raw)
        .ok_or_else(|| WorkflowError::new("Workflow critic did not return JSON verdict data"))
}

pub fn dedupe_reopen_proposals(
    proposals: &[WorkflowCriticReopenProposal],
) -> Vec<WorkflowCriticReopenProposal> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut deduped = Vec::new();
    for proposal in proposals {
        if !seen.insert(proposal.node_id.as_str()) {
            continue;
        }
        deduped.push(proposal.clone());
    }
    deduped
}

fn critic_result(value: &Value) -> Option<WorkflowCriticResult> {
    let parsed = zc_schema::zod3::safe_parse(&workflow_critic_result_schema(), value);
    if !parsed.success {
        return None;
    }
    serde_json::from_value(parsed.data?).ok()
}

fn string_items(items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .filter_map(|item| string_value(Some(item)).map(Value::String))
        .collect()
}

fn normalize_critic_candidate(value: &Value) -> Option<WorkflowCriticResult> {
    let record = value.as_object()?;
    if !has_legacy_critic_fields(record)
        && let Some(direct) = critic_result(value)
    {
        return Some(direct);
    }

    let raw_verdict = record.get("verdict");
    let verdict = match raw_verdict.and_then(Value::as_str) {
        Some(text @ ("pass" | "fail")) => Some(text),
        _ => match record.get("passed") {
            Some(Value::Bool(passed)) => Some(if *passed { "pass" } else { "fail" }),
            _ => match record.get("overallVerdict").and_then(Value::as_str) {
                Some("approved" | "conditionallyApproved") => Some("pass"),
                Some(_) => Some("fail"),
                None => None,
            },
        },
    }?;

    let reasoning = string_value(record.get("reasoning"))
        .or_else(|| string_value(record.get("summary")))
        .unwrap_or_else(|| {
            raw_verdict
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        });

    let raw_proposals: Vec<Value> =
        if let Some(items) = record.get("reopenProposals").and_then(Value::as_array) {
            items.clone()
        } else if let Some(items) = record.get("reopen_proposals").and_then(Value::as_array) {
            items.clone()
        } else if let Some(items) = record.get("reopenNodes").and_then(Value::as_array) {
            let reason = if reasoning.is_empty() {
                "critic requested reopen"
            } else {
                reasoning.as_str()
            };
            items
                .iter()
                .map(|node_id| {
                    let mut proposal = Map::new();
                    proposal.insert("nodeId".into(), node_id.clone());
                    proposal.insert("reason".into(), Value::String(reason.to_string()));
                    Value::Object(proposal)
                })
                .collect()
        } else {
            Vec::new()
        };

    let reopen_proposals: Vec<Value> = raw_proposals
        .iter()
        .filter_map(normalize_critic_reopen_proposal)
        .collect();
    let acceptance_gaps =
        if let Some(items) = record.get("acceptanceGaps").and_then(Value::as_array) {
            string_items(items)
        } else if let Some(items) = record.get("acceptance_gaps").and_then(Value::as_array) {
            string_items(items)
        } else {
            Vec::new()
        };

    let mut candidate = Map::new();
    candidate.insert("acceptanceGaps".into(), Value::Array(acceptance_gaps));
    candidate.insert("reasoning".into(), Value::String(reasoning));
    candidate.insert("reopenProposals".into(), Value::Array(reopen_proposals));
    candidate.insert("verdict".into(), Value::String(verdict.to_string()));
    critic_result(&Value::Object(candidate))
}

fn has_legacy_critic_fields(value: &Map<String, Value>) -> bool {
    value.get("acceptance_gaps").is_some_and(Value::is_array)
        || value.get("overallVerdict").is_some_and(Value::is_string)
        || value.get("passed").is_some_and(Value::is_boolean)
        || value.get("reopenNodes").is_some_and(Value::is_array)
        || value.get("reopen_proposals").is_some_and(Value::is_array)
}

/// One `WorkflowCriticReopenProposal`, as the JSON value the schema returned.
fn normalize_critic_reopen_proposal(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let node_id = string_value(record.get("nodeId"))
        .or_else(|| string_value(record.get("node_id")))
        .or_else(|| string_value(record.get("nodeName")))
        .or_else(|| string_value(record.get("node_name")));
    let reason = string_value(record.get("reason")).or_else(|| string_value(record.get("issue")));
    let (node_id, reason) = (node_id?, reason?);
    let mut candidate = Map::new();
    candidate.insert("nodeId".into(), Value::String(node_id));
    candidate.insert("reason".into(), Value::String(reason));
    if let Some(severity @ ("critical" | "major" | "minor")) =
        record.get("severity").and_then(Value::as_str)
    {
        candidate.insert("severity".into(), Value::String(severity.to_string()));
    }
    let parsed = zc_schema::zod3::safe_parse(
        &workflow_critic_reopen_proposal_schema(),
        &Value::Object(candidate),
    );
    if parsed.success { parsed.data } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows `["critic", case, input, {"ok"|"err"}]` of `lanes/t19/parsers_probe.ts`.
    #[test]
    fn critic_matches_the_original() {
        let rows = include_str!("../../../../../../lanes/t19/parsers_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            if row[0] != "critic" {
                continue;
            }
            match (
                row[3].get("ok"),
                parse_critic_result(row[2].as_str().expect("input")),
            ) {
                (Some(expected), Ok(value)) => assert_eq!(
                    zc_json::stringify::to_string(&serde_json::to_value(value).expect("value")),
                    zc_json::stringify::to_string(expected),
                    "{line}"
                ),
                (None, Err(error)) => {
                    let message = row[3]["err"].as_str().expect("err");
                    assert_eq!(error.message, message, "{line}");
                }
                (_, other) => panic!("{line}: {other:?}"),
            }
            replayed += 1;
        }
        assert!(replayed > 0);
    }

    /// The rows `critic` of the two records of the callers of `JSON.parse`.
    #[test]
    fn a_text_that_does_not_parse_has_the_original_message() {
        crate::workflow::expert::parsers::json::probe::check_callers("critic", 3 + 9, |input| {
            parse_critic_result(input).map(|value| serde_json::to_value(value).expect("value"))
        });
    }

    #[test]
    fn dedupe_keeps_the_first() {
        let proposal = |id: &str, reason: &str| WorkflowCriticReopenProposal {
            node_id: id.into(),
            reason: reason.into(),
            severity: None,
        };
        let out =
            dedupe_reopen_proposals(&[proposal("a", "1"), proposal("a", "2"), proposal("b", "3")]);
        assert_eq!(out, [proposal("a", "1"), proposal("b", "3")]);
    }
}
