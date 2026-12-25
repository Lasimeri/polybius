//! Port of `packages/services/src/subagents/subagentModelSelection.ts` (13 lines): the model
//! selection of a subagent as it is stored.
//!
//! An empty reasoning level is left out; one of blanks alone is an error, as in the original (rows
//! `empty-level` and `blank-level`).
//!
//! No type of its own.
//!
//! Proven by the 11 `selection` rows of lanes/t26/group_m_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use serde_json::json;
use zc_schema::typed::parse_as;
use zc_shared::errors::SharedError;
use zc_shared::model_selection::{ModelSelection, model_selection_schema};

/// The selection with its blanks removed and its reasoning level as the only option.
pub fn normalize_subagent_model_selection(
    selection: Option<&ModelSelection>,
) -> Result<Option<ModelSelection>, SharedError> {
    let Some(selection) = selection else {
        return Ok(None);
    };
    let mut candidate = json!({
        "providerId": selection.provider_id,
        "modelId": selection.model_id,
    });
    let level = selection
        .options
        .as_ref()
        .and_then(|options| options.reasoning_level.as_deref())
        .filter(|level| !level.is_empty());
    if let Some(level) = level {
        candidate["options"] = json!({ "reasoningLevel": level });
    }
    Ok(Some(parse_as(&model_selection_schema(), &candidate)?))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_m_probe.out");

    #[test]
    fn a_selection_is_normalized_as_in_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "selection")
            .collect();
        assert_eq!(rows.len(), 11);
        for row in rows {
            let name = &row["name"];
            let shape = |value: &Value| {
                serde_json::from_value::<Option<ModelSelection>>(value.clone())
                    .expect("the shared shape")
            };
            let selection = shape(&row["selection"]);
            match normalize_subagent_model_selection(selection.as_ref()) {
                Ok(got) => {
                    assert!(row["answer"]["error"].is_null(), "{name}");
                    assert!(got == shape(&row["answer"]["value"]), "{name}");
                }
                Err(error) => {
                    let same = row["answer"]["error"]["message"] == error.to_string();
                    assert!(same, "{name}");
                }
            }
        }
    }
}
