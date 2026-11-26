//! Port of `packages/shared/src/zcode-protocol-v4/workflow-artifact.ts`: the text of any script
//! value of a workflow run, for the model or a reader.
//!
//! Differences from the TypeScript:
//! - A JSON value has no function, symbol, cycle or BigInt, so the two fallbacks of the
//!   TypeScript (`JSON.stringify` returning `undefined` and `JSON.stringify` throwing, both
//!   answered with `String(value)`) cannot happen here; the value is always printed with
//!   `JSON.stringify(value, null, 2)`.
//! - `unknown` is `Option<&Value>`: `None` is `undefined`.

use serde_json::Value;

/// Any **script value** of a workflow run (the top-level return product, an item of
/// `report(item)`) as text for the model or a reader. Rules: a string is returned as is; any
/// other value is `JSON.stringify(v, null, 2)`; `undefined` stays `undefined` (the caller makes
/// the whole field absent from it).
///
/// It lived in contracts (`dynamic-workflow-run.port.ts`) because its three cross-package
/// consumers had to give byte-identical text: the `<result>` / `<reports>` of the completion
/// notice (core), the `resultText` of the runtime task entry (core, the only source of
/// TaskOutput), and `workflowRuns.reports[].preview` (the v4 projection, one line of the Results
/// area of the detail page). A fourth consumer moved it here: the reduction of
/// `reports[].preview` sank into this package with the shared reducer
/// (workflow-runs-reducer.ts), and the dependency direction is contracts -> shared, so this
/// package cannot import contracts. Contracts keeps a re-export in place, and the consumers in
/// core change not a line.
///
/// There is deliberately no length bound here: the notice end has a 120k cut, the TaskOutput end
/// has an artifact budget, the projection end has `maxReportPreviewLength`, and each bound
/// belongs to its own boundary.
///
/// The shape of a product is not constrained (a record, array, string, number or null are all
/// legal), so there is no `isRecord` gate (the original implementation read `output.response`
/// of the legacy `Workflow`, which was the cause of the desktop bug seen in practice).
pub fn serialize_workflow_artifact(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        other => Some(zc_json::stringify::to_string_pretty(other, 2)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn strings_pass_through_and_undefined_stays_undefined() {
        assert_eq!(serialize_workflow_artifact(None), None);
        assert_eq!(
            serialize_workflow_artifact(Some(&json!("plain \"text\"\n"))),
            Some("plain \"text\"\n".to_owned())
        );
        assert_eq!(
            serialize_workflow_artifact(Some(&json!(""))),
            Some(String::new())
        );
    }

    #[test]
    fn other_values_are_pretty_json_with_two_spaces() {
        let cases = [
            (json!(null), "null"),
            (json!(true), "true"),
            (json!(14), "14"),
            (json!([]), "[]"),
            (json!({}), "{}"),
            (json!([1, "a"]), "[\n  1,\n  \"a\"\n]"),
            (
                json!({"b": [], "a": {"c": null}}),
                "{\n  \"b\": [],\n  \"a\": {\n    \"c\": null\n  }\n}",
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(
                serialize_workflow_artifact(Some(&value)).as_deref(),
                Some(expected),
                "{value}"
            );
        }
    }
}
