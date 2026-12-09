//! Port of `apps/zcode-cli/packages/core/src/tool/executor/workflow-observation-display.ts`
//! (335 lines): the result card displays of the workflow tools: the five observation tools
//! (GetWorkflowRun, ListWorkflowRuns, EvalWorkflowSnippet, ListSavedWorkflows, ListModels) and the
//! ResumeWorkflowRun card. Its own file rather than inside result-display.ts (already 500
//! lines): these builders share one skeleton ("safeParse the output schema, bound the display on
//! its own, mark `truncated` beyond a limit"), the family of createCreateWorkflowDisplay.
//!
//! Differences: each `XOutputSchema.safeParse` is the contracts' zod 3 schema; each payload is
//! built as a JSON object in the TypeScript's key order and typed through
//! [`ToolResultDisplayPayload`] (an object the contracts type would refuse cannot come from a
//! parsed output; it gives `None`). `message.slice(0, n)` counts UTF-16 units; `Object.keys`
//! enumerates in JavaScript order (`zc_json::stringify::js_entries`).

use serde_json::{Map, Value};
use zc_contracts::tools::create_workflow::{
    CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS, CREATE_WORKFLOW_DISPLAY_MAX_MESSAGE_CHARS,
};
use zc_contracts::tools::eval_workflow_snippet::{
    EVAL_WORKFLOW_SNIPPET_TOOL_NAME, eval_workflow_snippet_output_schema,
};
use zc_contracts::tools::get_workflow_run::{
    GET_WORKFLOW_RUN_TOOL_NAME, get_workflow_run_output_schema,
};
use zc_contracts::tools::list_models::{LIST_MODELS_TOOL_NAME, list_models_output_schema};
use zc_contracts::tools::list_saved_workflows::{
    LIST_SAVED_WORKFLOWS_TOOL_NAME, list_saved_workflows_output_schema,
};
use zc_contracts::tools::list_workflow_runs::{
    LIST_WORKFLOW_RUNS_TOOL_NAME, list_workflow_runs_output_schema,
};
use zc_contracts::tools::resume_workflow_run::{
    RESUME_WORKFLOW_RUN_TOOL_NAME, resume_workflow_run_output_schema,
};
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tools::workflow_observation_display::{
    WORKFLOW_OBSERVATION_DISPLAY_MAX_ACTORS, WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS,
    WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES, WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS,
    WORKFLOW_OBSERVATION_DISPLAY_MAX_MODELS, WORKFLOW_OBSERVATION_DISPLAY_MAX_PHASES,
    WORKFLOW_OBSERVATION_DISPLAY_MAX_RESULT_CHARS, WORKFLOW_OBSERVATION_DISPLAY_MAX_SUBAGENTS,
};

use super::display_text::bound_display_text;

/// `createWorkflowObservationDisplay(toolName, output)`.
pub fn create_workflow_observation_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    create_get_workflow_run_display(tool_name, output)
        .or_else(|| create_list_workflow_runs_display(tool_name, output))
        .or_else(|| create_eval_workflow_snippet_display(tool_name, output))
        .or_else(|| create_saved_workflow_list_display(tool_name, output))
        .or_else(|| create_list_models_display(tool_name, output))
        .or_else(|| create_resume_workflow_run_display(tool_name, output))
}

fn array_of<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn copy(target: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(value) = value {
        target.insert(key.into(), value.clone());
    }
}

fn typed(payload: Map<String, Value>) -> Option<ToolResultDisplayPayload> {
    serde_json::from_value(Value::Object(payload)).ok()
}

fn create_get_workflow_run_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name != GET_WORKFLOW_RUN_TOOL_NAME {
        return None;
    }
    let data = zc_schema::zod3::parse(&get_workflow_run_output_schema(), output).ok()?;
    let mut truncated = false;

    let all_actors = array_of(&data, "actors");
    let actors: Vec<Value> = all_actors
        .iter()
        .take(WORKFLOW_OBSERVATION_DISPLAY_MAX_ACTORS)
        .cloned()
        .collect();
    if actors.len() < all_actors.len() {
        truncated = true;
    }

    // Take the tail: the value of logTail is the latest progress; cut the head, not the tail.
    let all_log_tail = array_of(&data, "logTail");
    let dropped_log_entries = all_log_tail
        .len()
        .saturating_sub(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES);
    let log_tail: Vec<Value> = all_log_tail[dropped_log_entries..]
        .iter()
        .map(|entry| {
            let bounded = bound_display_text(
                entry
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS,
            );
            if bounded.truncated {
                truncated = true;
            }
            // `at` goes onto the card as it is (present when present): the log ages on the card
            // use the same ruler as the model's `<log_tail>`.
            let mut line = Map::new();
            copy(&mut line, "sequence", entry.get("sequence"));
            line.insert("message".into(), Value::String(bounded.value));
            copy(&mut line, "at", entry.get("at"));
            Value::Object(line)
        })
        .collect();
    if dropped_log_entries > 0 {
        truncated = true;
    }

    let mut result: Option<String> = None;
    if let Some(data_result) = data.get("result").and_then(Value::as_str) {
        let bounded =
            bound_display_text(data_result, WORKFLOW_OBSERVATION_DISPLAY_MAX_RESULT_CHARS);
        if bounded.truncated {
            truncated = true;
        }
        result = Some(bounded.value);
    }

    // The error on the card carries only code and message. The output's `providerStop` is a
    // diagnostic detail of the model channel and stays in the tool text and the output: the
    // renderer validates every frame strictly against the mirror schema of packages/shared, and
    // one extra key on the display rejects the whole row. This once passed data.error through
    // and left a desktop session stuck on fault.subscription.recoveryFailed; the display also
    // lands in the tool part metadata, so one mistake replays on every cold start.
    let error = data.get("error").map(|error| {
        let mut card = Map::new();
        copy(&mut card, "code", error.get("code"));
        copy(&mut card, "message", error.get("message"));
        Value::Object(card)
    });

    // The situation cut: the phase table and the roster each have their own bound on the card
    // (the display does not pass the result budget); a cut merges into the same truncated mark,
    // since the card should carry only the rows it really draws. These fields are optional in
    // the schema (so old payloads persisted before the situation view still validate), but the
    // builder fills them every time: optional is a door for reading old data, not a gap for new
    // calls.
    let phases: Option<Vec<Value>> = data.get("phases").and_then(Value::as_array).map(|all| {
        all.iter()
            .take(WORKFLOW_OBSERVATION_DISPLAY_MAX_PHASES)
            .cloned()
            .collect()
    });
    if let Some(phases) = &phases
        && phases.len() < array_of(&data, "phases").len()
    {
        truncated = true;
    }
    let all_subagents = array_of(&data, "subagents");
    let subagents: Vec<Value> = all_subagents
        .iter()
        .take(WORKFLOW_OBSERVATION_DISPLAY_MAX_SUBAGENTS)
        .cloned()
        .collect();
    if subagents.len() < all_subagents.len()
        || data.get("subagentsTruncated") == Some(&Value::Bool(true))
    {
        truncated = true;
    }

    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("get_workflow_run".into()));
    copy(&mut payload, "runId", data.get("runId"));
    copy(&mut payload, "label", data.get("label"));
    copy(&mut payload, "status", data.get("status"));
    copy(&mut payload, "stopReason", data.get("stopReason"));
    if data.get("possiblyInterrupted") == Some(&Value::Bool(true)) {
        payload.insert("possiblyInterrupted".into(), Value::Bool(true));
    }
    copy(&mut payload, "summary", data.get("summary"));
    copy(&mut payload, "generatedAt", data.get("generatedAt"));
    copy(&mut payload, "usage", data.get("usage"));
    if let Some(phases) = phases.filter(|phases| !phases.is_empty()) {
        payload.insert("phases".into(), Value::Array(phases));
    }
    payload.insert(
        "subagents".into(),
        Value::Array(subagents.iter().map(to_display_subagent).collect()),
    );
    copy(&mut payload, "health", data.get("health"));
    payload.insert("actors".into(), Value::Array(actors));
    payload.insert("logTail".into(), Value::Array(log_tail));
    if let Some(result) = result {
        payload.insert("result".into(), Value::String(result));
    }
    if let Some(error) = error {
        payload.insert("error".into(), error);
    }
    if truncated {
        payload.insert("truncated".into(), Value::Bool(true));
    }
    typed(payload)
}

/// The tool's nested subagent becomes the card's flat row. The parts of `currentAsk` are the
/// second half of the row; the free text of the wait reason does not go onto the card (the card
/// needs only "waiting for a slot / backing off" and how long); every other field is absent when
/// absent: `0 tool calls` and "unknown" are two different things.
fn to_display_subagent(subagent: &Value) -> Value {
    let ask = subagent.get("currentAsk");
    let ask_field = |key: &str| ask.and_then(|ask| ask.get(key));
    let mut row = Map::new();
    copy(&mut row, "siteId", subagent.get("siteId"));
    copy(&mut row, "ordinal", subagent.get("ordinal"));
    copy(&mut row, "name", subagent.get("name"));
    copy(&mut row, "state", subagent.get("state"));
    copy(&mut row, "phaseName", subagent.get("phaseName"));
    copy(&mut row, "instructionsHead", ask_field("instructionsHead"));
    copy(&mut row, "startedAt", ask_field("startedAt"));
    copy(&mut row, "turn", ask_field("turn"));
    copy(&mut row, "toolCalls", ask_field("toolCalls"));
    copy(&mut row, "lastTool", ask_field("lastTool"));
    if let Some(wait) = subagent.get("wait") {
        copy(&mut row, "waitCause", wait.get("cause"));
        copy(&mut row, "retryAfterMs", wait.get("retryAfterMs"));
        copy(&mut row, "waitSince", wait.get("since"));
    }
    copy(&mut row, "parkedOn", subagent.get("parkedOn"));
    copy(&mut row, "stepsSettled", subagent.get("stepsSettled"));
    copy(&mut row, "stepsFailed", subagent.get("stepsFailed"));
    copy(&mut row, "tokens", subagent.get("tokens"));
    copy(&mut row, "lastProgressAt", subagent.get("lastProgressAt"));
    Value::Object(row)
}

fn create_list_workflow_runs_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name != LIST_WORKFLOW_RUNS_TOOL_NAME {
        return None;
    }
    let data = zc_schema::zod3::parse(&list_workflow_runs_output_schema(), output).ok()?;

    // Every field of a run row is a small number or an already bounded short text (label at
    // most 80, name at most 64), and the limit caps the rows at 50: pass them through; the
    // output's own truncated says whether rows were cut.
    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("list_workflow_runs".into()));
    copy(&mut payload, "runs", data.get("runs"));
    if data.get("truncated") == Some(&Value::Bool(true)) {
        payload.insert("truncated".into(), Value::Bool(true));
    }
    typed(payload)
}

fn create_eval_workflow_snippet_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name != EVAL_WORKFLOW_SNIPPET_TOOL_NAME {
        return None;
    }
    let data = zc_schema::zod3::parse(&eval_workflow_snippet_output_schema(), output).ok()?;
    let mut truncated = false;

    // Diagnostics are bounded as in createCreateWorkflowDisplay: a count slice and a character
    // cut of each message.
    let all_diagnostics = array_of(&data, "diagnostics");
    let diagnostics: Vec<Value> = all_diagnostics
        .iter()
        .take(CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS)
        .map(|diagnostic| {
            let mut bounded = Map::new();
            for key in ["line", "column", "code"] {
                copy(&mut bounded, key, diagnostic.get(key));
            }
            bounded.insert(
                "message".into(),
                Value::String(zc_json::utf16::slice(
                    diagnostic
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    0,
                    CREATE_WORKFLOW_DISPLAY_MAX_MESSAGE_CHARS as i64,
                )),
            );
            Value::Object(bounded)
        })
        .collect();
    if diagnostics.len() < all_diagnostics.len() {
        truncated = true;
    }

    // Logs take the tail: a snippet's logs are in arrival order, the latest at the end.
    let all_logs = array_of(&data, "logs");
    let dropped_logs = all_logs
        .len()
        .saturating_sub(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES);
    let logs: Vec<Value> = all_logs[dropped_logs..]
        .iter()
        .map(|entry| {
            let bounded = bound_display_text(
                entry.as_str().unwrap_or_default(),
                WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS,
            );
            if bounded.truncated {
                truncated = true;
            }
            Value::String(bounded.value)
        })
        .collect();
    if dropped_logs > 0 {
        truncated = true;
    }

    let bounded_response = bound_display_text(
        data.get("response")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        WORKFLOW_OBSERVATION_DISPLAY_MAX_RESULT_CHARS,
    );
    if bounded_response.truncated {
        truncated = true;
    }

    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("eval_workflow_snippet".into()));
    copy(&mut payload, "ok", data.get("ok"));
    payload.insert("diagnostics".into(), Value::Array(diagnostics));
    payload.insert("logs".into(), Value::Array(logs));
    payload.insert("response".into(), Value::String(bounded_response.value));
    copy(&mut payload, "durationMs", data.get("durationMs"));
    if truncated {
        payload.insert("truncated".into(), Value::Bool(true));
    }
    typed(payload)
}

fn create_saved_workflow_list_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name != LIST_SAVED_WORKFLOWS_TOOL_NAME {
        return None;
    }
    let data = zc_schema::zod3::parse(&list_saved_workflows_output_schema(), output).ok()?;
    let mut truncated = false;

    let mut bound_meta = |value: Option<&Value>| -> Option<Value> {
        let value = value?.as_str()?;
        let bounded = bound_display_text(value, WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS);
        if bounded.truncated {
            truncated = true;
        }
        Some(Value::String(bounded.value))
    };

    let workflows: Vec<Value> = array_of(&data, "workflows")
        .iter()
        .map(|entry| {
            let mut row = Map::new();
            copy(&mut row, "name", entry.get("name"));
            copy(
                &mut row,
                "description",
                bound_meta(entry.get("description")).as_ref(),
            );
            copy(
                &mut row,
                "whenToUse",
                bound_meta(entry.get("whenToUse")).as_ref(),
            );
            copy(&mut row, "scope", entry.get("scope"));
            copy(&mut row, "path", entry.get("path"));
            // Only the names of args: the declaration details (type, description, default)
            // belong to the save confirmation, the list card does not repeat them.
            let arg_names: Vec<Value> = match entry.get("args").and_then(Value::as_object) {
                Some(args) => zc_json::stringify::js_entries(args)
                    .into_iter()
                    .map(|(name, _)| Value::String(name.clone()))
                    .collect(),
                None => Vec::new(),
            };
            row.insert("argNames".into(), Value::Array(arg_names));
            Value::Object(row)
        })
        .collect();

    let invalid: Option<Vec<Value>> = data.get("invalid").and_then(Value::as_array).map(|all| {
        all.iter()
            .map(|entry| {
                let mut row = Map::new();
                copy(&mut row, "path", entry.get("path"));
                copy(&mut row, "reason", bound_meta(entry.get("reason")).as_ref());
                Value::Object(row)
            })
            .collect()
    });

    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("saved_workflow_list".into()));
    payload.insert("workflows".into(), Value::Array(workflows));
    if let Some(invalid) = invalid.filter(|invalid| !invalid.is_empty()) {
        payload.insert("invalid".into(), Value::Array(invalid));
    }
    if truncated {
        payload.insert("truncated".into(), Value::Bool(true));
    }
    typed(payload)
}

/// The ListModels result card.
///
/// The catalog rows are short ids and small numbers and pass through; providerLabel and
/// disabledReason are free text from the registry and go through boundDisplayText. The rows are
/// capped at 100: the tool's model channel has its 24k budget, the display channel has none, and
/// a machine with an aggregating provider can list thousands of rows. A cut says "not all
/// shown", never a number: the only numbers on the catalog card are the rows it really draws.
fn create_list_models_display(tool_name: &str, output: &Value) -> Option<ToolResultDisplayPayload> {
    if tool_name != LIST_MODELS_TOOL_NAME {
        return None;
    }
    let data = zc_schema::zod3::parse(&list_models_output_schema(), output).ok()?;
    let mut truncated = false;

    let mut bound_meta = |value: Option<&Value>| -> Option<Value> {
        let value = value?.as_str()?;
        let bounded = bound_display_text(value, WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS);
        if bounded.truncated {
            truncated = true;
        }
        Some(Value::String(bounded.value))
    };

    let all_models = array_of(&data, "models");
    let models: Vec<Value> = all_models
        .iter()
        .take(WORKFLOW_OBSERVATION_DISPLAY_MAX_MODELS)
        .map(|model| {
            let provider_label = bound_meta(model.get("providerLabel"));
            let disabled_reason = bound_meta(model.get("disabledReason"));
            let mut row = Map::new();
            copy(&mut row, "id", model.get("id"));
            copy(&mut row, "providerId", model.get("providerId"));
            copy(&mut row, "modelId", model.get("modelId"));
            copy(&mut row, "providerLabel", provider_label.as_ref());
            copy(&mut row, "reasoningLevels", model.get("reasoningLevels"));
            copy(
                &mut row,
                "defaultReasoningLevel",
                model.get("defaultReasoningLevel"),
            );
            copy(&mut row, "contextWindow", model.get("contextWindow"));
            copy(&mut row, "disabledReason", disabled_reason.as_ref());
            Value::Object(row)
        })
        .collect();
    if models.len() < all_models.len() {
        truncated = true;
    }

    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("list_models".into()));
    // Absent when no catalog row is marked current (as in the tool output: the session's choice
    // may point at a provider that was removed).
    copy(&mut payload, "current", data.get("current"));
    payload.insert("models".into(), Value::Array(models));
    if truncated {
        payload.insert("truncated".into(), Value::Bool(true));
    }
    typed(payload)
}

/// The ResumeWorkflowRun result card. The payload is deliberately minimal, `{runId}`: the card
/// says which run continues in the background; the guiding response text belongs to the model
/// channel and the UI has its own localized vocabulary; an unbounded surface has no truncated
/// semantics.
fn create_resume_workflow_run_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name != RESUME_WORKFLOW_RUN_TOOL_NAME {
        return None;
    }
    let data = zc_schema::zod3::parse(&resume_workflow_run_output_schema(), output).ok()?;
    let mut payload = Map::new();
    payload.insert("kind".into(), Value::String("resume_workflow_run".into()));
    copy(&mut payload, "runId", data.get("runId"));
    typed(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::executor::create_workflow_display::tests::shown;
    use serde_json::json;

    fn run() -> Value {
        json!({
            "runId": "run-1",
            "label": "label",
            "labelSource": "name",
            "status": "completed",
            "ownedByThisSession": true,
            "possiblyInterrupted": true,
            "createdAt": 1,
            "updatedAt": 2,
            "spentTokens": 3,
        })
    }

    fn parse(text: &str) -> Value {
        serde_json::from_str(text).expect("the probe output is JSON")
    }

    #[test]
    fn the_get_workflow_run_card_matches_the_original() {
        // Pinned by lanes/t7/batch2_probe.ts ("get run").
        let mut get_run = run();
        let object = get_run.as_object_mut().expect("the run is an object");
        object.remove("spentTokens");
        let extra = json!({
            "stopReason": "provider",
            "summary": "s",
            "generatedAt": 10,
            "usage": { "spentTokens": 3, "nodesObserved": 4, "nodesRunning": 0,
                "nodesCompleted": 4, "nodesFailed": 0 },
            "actors": (0..33).map(|i| json!({ "siteId": format!("a{i}"), "ordinal": i,
                "name": format!("n{i}") })).collect::<Vec<_>>(),
            "logTail": (0..41).map(|i| {
                let mut entry = json!({ "sequence": i, "message": if i == 40 {
                    "x".repeat(1100) } else { format!("m{i}") } });
                if i == 39 {
                    entry["at"] = json!(5);
                }
                entry
            }).collect::<Vec<_>>(),
            "subagents": [
                { "siteId": "s1", "ordinal": 0, "name": "sub", "state": "executing",
                  "phaseName": "p", "currentAsk": { "siteId": "s1", "ordinal": 0,
                  "instructionsHead": "h", "startedAt": 1, "turn": 2, "toolCalls": 3,
                  "lastTool": { "name": "Read", "target": "f", "at": 6 } },
                  "wait": { "cause": "slot", "retryAfterMs": 4, "since": 5 }, "parkedOn": "q",
                  "stepsSettled": 1, "stepsFailed": 0, "tokens": 9, "lastProgressAt": 7 },
                { "siteId": "s2", "ordinal": 1, "state": "done", "stepsSettled": 2,
                  "stepsFailed": 1, "tokens": 0 }
            ],
            "phases": [],
            "health": { "lastProgressAt": 1, "consecutiveFailures": 0, "cachedSteps": 0,
                "leftoverRunning": 1, "pendingQuestionsKnown": true },
            "result": "y".repeat(4100),
            "error": { "code": "E", "message": "boom",
                "providerStop": { "kind": "other", "reason": "why" } },
        });
        if let Value::Object(extra) = extra {
            object.extend(extra);
        }
        let mut expected = parse(
            "{\"kind\":\"get_workflow_run\",\"runId\":\"run-1\",\"label\":\"label\",\
             \"status\":\"completed\",\"stopReason\":\"provider\",\"possiblyInterrupted\":true,\
             \"summary\":\"s\",\"generatedAt\":10,\"usage\":{\"spentTokens\":3,\
             \"nodesObserved\":4,\"nodesRunning\":0,\"nodesCompleted\":4,\"nodesFailed\":0},\
             \"subagents\":[{\"siteId\":\"s1\",\"ordinal\":0,\"name\":\"sub\",\
             \"state\":\"executing\",\"phaseName\":\"p\",\"instructionsHead\":\"h\",\
             \"startedAt\":1,\"turn\":2,\"toolCalls\":3,\"lastTool\":{\"name\":\"Read\",\
             \"target\":\"f\",\"at\":6},\"waitCause\":\"slot\",\"retryAfterMs\":4,\
             \"waitSince\":5,\"parkedOn\":\"q\",\"stepsSettled\":1,\"stepsFailed\":0,\
             \"tokens\":9,\"lastProgressAt\":7},{\"siteId\":\"s2\",\"ordinal\":1,\
             \"state\":\"done\",\"stepsSettled\":2,\"stepsFailed\":1,\"tokens\":0}],\
             \"health\":{\"lastProgressAt\":1,\"consecutiveFailures\":0,\"cachedSteps\":0,\
             \"leftoverRunning\":1,\"pendingQuestionsKnown\":true},\
             \"result\":\"<len=4000 tail=y\\n...[truncated]>\",\
             \"error\":{\"code\":\"E\",\"message\":\"boom\"},\"truncated\":true}",
        );
        expected["actors"] = (0..32)
            .map(|i| json!({ "siteId": format!("a{i}"), "ordinal": i, "name": format!("n{i}") }))
            .collect();
        expected["logTail"] = (1..41)
            .map(|i| match i {
                39 => json!({ "sequence": 39, "message": "m39", "at": 5 }),
                40 => json!({ "sequence": 40, "message": "<len=1024 tail=x\n...[truncated]>" }),
                _ => json!({ "sequence": i, "message": format!("m{i}") }),
            })
            .collect();
        assert_eq!(
            shown(create_workflow_observation_display(
                "GetWorkflowRun",
                &get_run
            )),
            expected
        );
    }

    #[test]
    fn the_other_cards_match_the_original() {
        // Pinned by lanes/t7/batch2_probe.ts ("# observation displays").
        let list_runs = json!({ "runs": [run()], "truncated": true });
        assert_eq!(
            shown(create_workflow_observation_display(
                "ListWorkflowRuns",
                &list_runs
            )),
            parse(
                "{\"kind\":\"list_workflow_runs\",\"runs\":[{\"runId\":\"run-1\",\
                 \"label\":\"label\",\"labelSource\":\"name\",\"status\":\"completed\",\
                 \"ownedByThisSession\":true,\"possiblyInterrupted\":true,\"createdAt\":1,\
                 \"updatedAt\":2,\"spentTokens\":3}],\"truncated\":true}"
            )
        );

        let eval_snippet = json!({
            "ok": false,
            "diagnostics": [{ "code": 1, "column": 2, "line": 3, "message": "m" }],
            "logs": (0..42).map(|i| format!("l{i}")).collect::<Vec<_>>(),
            "response": "resp",
            "durationMs": 12,
        });
        let mut expected = parse(
            "{\"kind\":\"eval_workflow_snippet\",\"ok\":false,\"diagnostics\":[{\"line\":3,\
             \"column\":2,\"code\":1,\"message\":\"m\"}],\"response\":\"resp\",\
             \"durationMs\":12,\"truncated\":true}",
        );
        expected["logs"] = (2..42).map(|i| format!("l{i}")).collect();
        assert_eq!(
            shown(create_workflow_observation_display(
                "EvalWorkflowSnippet",
                &eval_snippet
            )),
            expected
        );

        let saved = json!({
            "workflows": [
                { "name": "w", "description": "d".repeat(2100), "scope": "project",
                  "path": "/p/w.dwf.ts", "args": { "b": { "type": "string" },
                  "10": { "type": "string" }, "a": { "type": "string" },
                  "2": { "type": "string" } } },
                { "name": "v", "description": "dv", "scope": "global", "path": "/u/v.dwf.ts" }
            ],
            "invalid": [{ "path": "/p/bad.dwf.ts", "reason": "bad" }],
        });
        let saved_display = shown(create_workflow_observation_display(
            "ListSavedWorkflows",
            &saved,
        ));
        assert_eq!(
            saved_display,
            parse(
                "{\"kind\":\"saved_workflow_list\",\"workflows\":[{\"name\":\"w\",\
                 \"description\":\"<len=2048 tail=d\\n...[truncated]>\",\"scope\":\"project\",\
                 \"path\":\"/p/w.dwf.ts\",\"argNames\":[\"2\",\"10\",\"b\",\"a\"]},\
                 {\"name\":\"v\",\"description\":\"dv\",\"scope\":\"global\",\
                 \"path\":\"/u/v.dwf.ts\",\"argNames\":[]}],\"invalid\":[{\"path\":\
                 \"/p/bad.dwf.ts\",\"reason\":\"bad\"}],\"truncated\":true}"
            )
        );

        let models: Vec<Value> = (0..101)
            .map(|i| {
                let mut model = json!({ "id": format!("p/m{i}"), "providerId": "p",
                    "modelId": format!("m{i}"), "reasoningLevels": ["low", "high"] });
                if i == 0 {
                    model["providerLabel"] = json!("L".repeat(2100));
                    model["defaultReasoningLevel"] = json!("high");
                    model["contextWindow"] = json!(1000);
                    model["disabledReason"] = json!("off");
                }
                model
            })
            .collect();
        let list_models = shown(create_workflow_observation_display(
            "ListModels",
            &json!({ "current": "a/b", "models": models }),
        ));
        let shown_models = list_models["models"]
            .as_array()
            .cloned()
            .expect("the card has models");
        assert_eq!(shown_models.len(), 100);
        assert_eq!(
            shown_models[99],
            json!({"id":"p/m99","providerId":"p","modelId":"m99","reasoningLevels":["low","high"]})
        );
        let mut head = list_models.clone();
        head["models"] = Value::Array(shown_models[..2].to_vec());
        assert_eq!(
            head,
            parse(
                "{\"kind\":\"list_models\",\"current\":\"a/b\",\"models\":[{\"id\":\"p/m0\",\
                 \"providerId\":\"p\",\"modelId\":\"m0\",\
                 \"providerLabel\":\"<len=2048 tail=L\\n...[truncated]>\",\
                 \"reasoningLevels\":[\"low\",\"high\"],\"defaultReasoningLevel\":\"high\",\
                 \"contextWindow\":1000,\"disabledReason\":\"off\"},{\"id\":\"p/m1\",\
                 \"providerId\":\"p\",\"modelId\":\"m1\",\"reasoningLevels\":[\"low\",\
                 \"high\"]}],\"truncated\":true}"
            )
        );

        let resume = json!({ "ok": true, "status": "backgrounded", "backgroundTaskId": "task-1",
            "runId": "run-9", "response": "resumed" });
        assert_eq!(
            shown(create_workflow_observation_display(
                "ResumeWorkflowRun",
                &resume
            )),
            json!({"kind":"resume_workflow_run","runId":"run-9"})
        );
        assert_eq!(create_workflow_observation_display("Read", &resume), None);
    }
}
