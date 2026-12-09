//! Port of `apps/zcode-cli/packages/core/src/tool/executor/create-workflow-display.ts` (72
//! lines): the display of the CreateWorkflow result card. Split out of result-display.ts (the
//! 400-line discipline); the same family as workflow-observation-display.ts: dispatch by tool
//! name, `safeParse` the output schema, bound the display on its own.
//!
//! Differences: `CreateWorkflowOutputSchema.safeParse` is the contracts' zod 3 schema; the
//! payload is built as a JSON object in the TypeScript's key order and typed through
//! [`ToolResultDisplayPayload`] (an object the contracts type would refuse cannot come from a
//! parsed output; it gives `None`). `message.slice(0, n)` counts UTF-16 units.
//!
//! Deviation: the `fill` block does not reach the payload. The contracts schema
//! `createWorkflowToolResultDisplayPayloadSchema` is strict and has no `fill` key, so the
//! TypeScript object carries a key its own type does not declare (a spread passes the type
//! check); the Rust payload is the contracts type and cannot hold it (probe
//! `lanes/t7/batch2_probe.ts` shows `fill` on the JavaScript object).

use serde_json::{Map, Value};
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::create_workflow::{
    CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS, CREATE_WORKFLOW_DISPLAY_MAX_MESSAGE_CHARS,
    CREATE_WORKFLOW_TOOL_NAME, create_workflow_output_schema,
};
use zc_contracts::tools::fill_workflow_hole::FILL_WORKFLOW_HOLE_TOOL_NAME;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;

/// The three tools that share the `create_workflow` display: the two launch tools, plus the hole
/// fill, whose output is a CreateWorkflowOutput and whose graph is the effective script's; the
/// UI's one row renderer recognises the fill by the tool name
/// (docs/dynamic-workflow/presentation.md, "Holes on the timeline", "The fill row").
const CREATE_WORKFLOW_DISPLAY_TOOL_NAMES: [&str; 3] = [
    CREATE_WORKFLOW_TOOL_NAME,
    AMEND_WORKFLOW_TOOL_NAME,
    FILL_WORKFLOW_HOLE_TOOL_NAME,
];

/// `createCreateWorkflowDisplay(toolName, output)`.
///
/// The field set of this projection is frozen (the contracts schema comment says why). Facts
/// that belong to the gate alone, such as the origin of a saved run and the script it resolved,
/// always go through the tool input channel, never onto the display.
pub fn create_create_workflow_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    // The two launch tools share one display kind: the graph, the draft pen and the
    // diagnostics card have one implementation on the UI side.
    if !CREATE_WORKFLOW_DISPLAY_TOOL_NAMES.contains(&tool_name) {
        return None;
    }
    let data = zc_schema::zod3::parse(&create_workflow_output_schema(), output).ok()?;
    // Retuning the parallelism in place has no display
    // (docs/dynamic-workflow/launch.md, "Changing only the parallelism of a live run"): that path
    // compiled no script line, and the `ok` of a `create_workflow` payload reads as "compiled" in
    // the UI. The test is the explicit `retuned` block, not the shape: "ok without a status" has
    // another origin on this tool ("no run port, typecheck only"). The tool card then falls back
    // to the response text.
    if data.get("retuned").is_some() {
        return None;
    }

    let causality_graph = data.get("causalityGraph");
    let diagnostics = data
        .get("diagnostics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let fill = data.get("fill");
    let ok = data.get("ok").cloned().unwrap_or(Value::Bool(false));
    // The display does not pass through the tool result budget: the number of diagnostics and
    // the length of each message are bounded here, before they enter live events and persisted
    // metadata, so that type errors cannot grow continuous or replayable messages without bound.
    // causalityGraph is already bounded at the tool output boundary (the handler's
    // boundCausalityGraph and the output schema) and passes through.
    let error_count = diagnostics.len();
    let bounded: Vec<Value> = diagnostics
        .iter()
        .take(CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS)
        .map(bound_diagnostic)
        .collect();
    let truncated = error_count > bounded.len();

    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("create_workflow".into()));
    payload.insert("ok".into(), ok);
    payload.insert("errorCount".into(), Value::from(error_count));
    payload.insert("diagnostics".into(), Value::Array(bounded));
    if let Some(causality_graph) = causality_graph {
        payload.insert("causalityGraph".into(), causality_graph.clone());
    }
    if truncated {
        payload.insert("truncated".into(), Value::Bool(true));
    }
    // The block in which the fill row names itself (contracts' CreateWorkflowOutputSchema.fill
    // says why it goes through the display).
    if let Some(fill) = fill {
        payload.insert("fill".into(), fill.clone());
    }
    serde_json::from_value(Value::Object(payload)).ok()
}

/// The `.map((diagnostic) => ({ line, column, code, message: message.slice(0, n) }))` step.
fn bound_diagnostic(diagnostic: &Value) -> Value {
    let message = diagnostic
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut bounded = Map::new();
    for key in ["line", "column", "code"] {
        bounded.insert(
            key.into(),
            diagnostic.get(key).cloned().unwrap_or(Value::Null),
        );
    }
    bounded.insert(
        "message".into(),
        Value::String(zc_json::utf16::slice(
            message,
            0,
            CREATE_WORKFLOW_DISPLAY_MAX_MESSAGE_CHARS as i64,
        )),
    );
    Value::Object(bounded)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// Strings longer than 64 UTF-16 units become `<len=N tail=LAST16>`, as the probe prints
    /// them.
    pub(crate) fn compact(value: Value) -> Value {
        match value {
            Value::String(text) => {
                let length = zc_json::utf16::len(&text);
                if length > 64 {
                    Value::String(format!(
                        "<len={length} tail={}>",
                        zc_json::utf16::slice_from(&text, length as i64 - 16)
                    ))
                } else {
                    Value::String(text)
                }
            }
            Value::Array(items) => Value::Array(items.into_iter().map(compact).collect()),
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .map(|(key, value)| (key, compact(value)))
                    .collect(),
            ),
            other => other,
        }
    }

    pub(crate) fn shown(payload: Option<ToolResultDisplayPayload>) -> Value {
        compact(serde_json::to_value(payload).expect("a display payload serializes"))
    }

    fn created() -> Value {
        let diagnostics: Vec<Value> = (0..101)
            .map(|index| {
                json!({
                    "code": 2304,
                    "column": index + 1,
                    "line": 2,
                    "message": if index == 0 {
                        "\u{e9}".repeat(2050)
                    } else {
                        format!("d{index}")
                    },
                })
            })
            .collect();
        json!({
            "diagnostics": diagnostics,
            "ok": false,
            "response": "r",
            "fill": { "siteId": "hole#1", "name": "n", "line": 3 },
        })
    }

    #[test]
    fn displays_match_the_original() {
        // Pinned by lanes/t7/batch2_probe.ts ("# create workflow display").
        assert_eq!(create_create_workflow_display("Bash", &created()), None);
        assert_eq!(
            create_create_workflow_display("CreateWorkflow", &json!({ "ok": true })),
            None
        );
        let retuned = json!({
            "diagnostics": [],
            "ok": true,
            "response": "r",
            "retuned": {
                "runId": "run-1",
                "maxConcurrency": 2,
                "previous": 1,
                "defaultConcurrency": 4
            },
        });
        assert_eq!(
            create_create_workflow_display("CreateWorkflow", &retuned),
            None
        );

        let fill = shown(create_create_workflow_display(
            "FillWorkflowHole",
            &created(),
        ));
        let diagnostics = fill["diagnostics"]
            .as_array()
            .cloned()
            .expect("the display has diagnostics");
        assert_eq!(diagnostics.len(), 100);
        assert_eq!(
            diagnostics[99],
            json!({"line":2,"column":100,"code":2304,"message":"d99"})
        );
        let mut head = fill.clone();
        head["diagnostics"] = Value::Array(diagnostics[..2].to_vec());
        let expected: Value = serde_json::from_str(
            "{\"kind\":\"create_workflow\",\"ok\":false,\"errorCount\":101,\"diagnostics\":[\
             {\"line\":2,\"column\":1,\"code\":2304,\"message\":\"<len=2048 tail=\
             \u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\
             \u{e9}\u{e9}>\"},{\"line\":2,\"column\":2,\"code\":2304,\"message\":\"d1\"}],\
             \"truncated\":true,\"fill\":{\"siteId\":\"hole#1\",\"name\":\"n\",\"line\":3}}",
        )
        .expect("the probe output is JSON");
        // The contracts payload has no `fill` key (module notes): the probe's `fill` is dropped.
        let mut expected = expected;
        if let Some(object) = expected.as_object_mut() {
            object.remove("fill");
        }
        assert_eq!(head, expected);

        let amend = json!({
            "diagnostics": [{ "code": 1, "column": 2, "line": 3, "message": "m" }],
            "ok": true,
            "response": "x",
        });
        assert_eq!(
            shown(create_create_workflow_display("AmendWorkflow", &amend)),
            json!({"kind":"create_workflow","ok":true,"errorCount":1,
                "diagnostics":[{"line":3,"column":2,"code":1,"message":"m"}]})
        );
    }
}
