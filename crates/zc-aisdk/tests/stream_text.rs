//! Differential tests of `stream_text` / `generate_text` over the OpenAI-compatible chat
//! provider against the real AI SDK (`ai` 6.0.193, `@ai-sdk/openai-compatible` 2.0.60).
//!
//! Every case row was printed by `lanes/m1/probe_compat.mjs` (`./x js lanes/m1/probe_compat.mjs
//! stream|generate`): the input JSON (provider settings, call options, canned HTTP responses cut
//! at the same byte boundaries) and what the SDK did (the recorded HTTP requests, the call
//! options and stream parts at the provider level, the `fullStream` parts, the aggregates or the
//! `generateText` result). The runner replays the input through `CannedFetch` and compares:
//! request URL, method, body and headers byte for byte; parts and results as JSON values (key
//! order of in-memory objects is not observable). Conventions shared with the probe: timestamps
//! of "now" print as `"$now"`, a value equal to the first request body prints as `"$body"`, the
//! default header set is omitted, aggregates that never settle print as `{"$pending":true}`.
//!
//! The rows were taken under bun; where one holds bun's message of `JSON.parse`, node's stands in
//! its place (see `with_nodes_texts`).
//!
//! Documented differences that the comparison normalizes: the `cause` of `AI_JSONParseError` is
//! left out (the JSON of the port's error has none); the position of tool results of `execute` relative to other parts is not compared (see
//! `TOOL_OUTPUT_ORDER_NOT_COMPARED`); in the `body_stream_error` and
//! `tool_late_name_missing` cases the SDK's stream pipeline drops parts still queued when the
//! stream errors, while this port delivers them, so only the error and the aggregates are compared
//! there; in `abort_mid_stream` the worker thread has read one provider part more than the
//! pull-driven SDK when the abort arrives (the `fullStream` parts and aggregates still match).

use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_aisdk::compat_chat::OpenAICompatibleChatLanguageModel;
use zc_aisdk::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
use zc_aisdk::error::{AiError, NamedError};
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_aisdk::generate_text::{
    GenerateTextOptions, GenerateTextResult, Include, StepResult, generate_text, request_json,
};
use zc_aisdk::output::Output;
use zc_aisdk::prompt::{CallSettings, ModelMessage, SystemPrompt};
use zc_aisdk::stream_text::{Settled, StreamTextOptions, StreamTextOutcome, stream_text};
use zc_aisdk::tools::{ToolSet, tool};
use zc_aisdk::types::{
    CallOptions, GenerateResult, HeaderList, LanguageModel, LanguageModelStream, StreamPart,
    StreamResult, ToolChoice,
};
use zc_aisdk::util::counting_id_generator;
use zc_rt::{CancelReason, CancelToken, Clock, Scheduled, SystemClock};

/// The user agent runtime part of bun 1.4.2, the runtime the probe ran under.
const RUNTIME_UA: &str = "runtime/bun/1.4.2";
/// The wall time of the test clock; timestamps equal to it print as `"$now"`.
const WALL_MS: i64 = 1_800_000_000_000;
/// The reason of `AbortController.abort()` without an argument under bun (Node words it
/// "This operation was aborted"); the port prints the `CancelReason` text.
const ABORT_REASON: &str = "The operation was aborted.";
/// The headers of a request without call headers (`DEFAULT_HEADERS` of the probe).
const DEFAULT_HEADERS: &[(&str, &str)] = &[
    ("authorization", "Bearer sk-test"),
    ("content-type", "application/json"),
    ("x-provider", "p1"),
];
/// Cases whose part sequence differs by design (see the module comment).
const PARTS_NOT_COMPARED: &[&str] = &["body_stream_error", "tool_late_name_missing"];
/// Cases whose provider parts differ by design: the worker thread reads ahead of the caller, so
/// after an abort it may have taken one more provider part than the pull-driven SDK.
const PROVIDER_PARTS_NOT_COMPARED: &[&str] = &["abort_mid_stream"];
/// Cases where the position of `tool-result` / `tool-error` parts differs by design: the SDK
/// merges the results of `execute` into the stream when their promises settle (here one part
/// after the call), the port runs `execute` inline right after the `tool-call` part.
const TOOL_OUTPUT_ORDER_NOT_COMPARED: &[&str] = &["tool_execute_and_approval"];

/// Real time for retry delays, a fixed wall clock for timestamps.
struct TestClock(SystemClock);

impl Clock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.now_ms()
    }
    fn wall_ms(&self) -> i64 {
        WALL_MS
    }
    fn sleep(&self, duration: Duration, cancel: &CancelToken) -> zc_rt::RtResult<()> {
        self.0.sleep(duration, cancel)
    }
    fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
        self.0.schedule(after, task)
    }
}

/// A model that records the call options and the provider parts, like `recordingModel` of the
/// probe.
struct Recorder {
    inner: OpenAICompatibleChatLanguageModel,
    call: Mutex<Option<Value>>,
    parts: Arc<Mutex<Vec<Value>>>,
    result: Mutex<Option<Value>>,
}

struct RecordingStream {
    inner: Box<dyn LanguageModelStream>,
    parts: Arc<Mutex<Vec<Value>>>,
}

impl LanguageModelStream for RecordingStream {
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<StreamPart>, AiError> {
        let part = self.inner.next(cancel)?;
        if let Some(part) = &part {
            self.parts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(part.to_json());
        }
        Ok(part)
    }
}

fn call_json(options: &CallOptions) -> Value {
    serde_json::to_value(options).expect("call options serialize")
}

fn generate_result_json(result: &GenerateResult) -> Value {
    let mut response = Map::new();
    if let Some(id) = &result.response.metadata.id {
        response.insert("id".into(), json!(id));
    }
    if let Some(model) = &result.response.metadata.model_id {
        response.insert("modelId".into(), json!(model));
    }
    if let Some(ts) = result.response.metadata.timestamp {
        response.insert("timestamp".into(), json!(zc_json::date::to_iso(ts)));
    }
    if let Some(headers) = &result.response.headers {
        response.insert("headers".into(), headers_json(headers));
    }
    if let Some(body) = &result.response.body {
        response.insert("body".into(), body.clone());
    }
    let mut out = Map::new();
    out.insert(
        "content".into(),
        serde_json::to_value(&result.content).expect("content serializes"),
    );
    out.insert(
        "finishReason".into(),
        serde_json::to_value(&result.finish_reason).expect("serializes"),
    );
    out.insert(
        "usage".into(),
        serde_json::to_value(&result.usage).expect("serializes"),
    );
    if let Some(meta) = &result.provider_metadata {
        out.insert("providerMetadata".into(), Value::Object(meta.clone()));
    }
    out.insert("request".into(), request_json(&result.request));
    out.insert("response".into(), Value::Object(response));
    out.insert(
        "warnings".into(),
        serde_json::to_value(&result.warnings).expect("serializes"),
    );
    Value::Object(out)
}

impl LanguageModel for Recorder {
    fn provider(&self) -> &str {
        self.inner.provider()
    }
    fn model_id(&self) -> &str {
        self.inner.model_id()
    }
    fn do_generate(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<GenerateResult, AiError> {
        *self.call.lock().unwrap_or_else(|p| p.into_inner()) = Some(call_json(&options));
        let result = self.inner.do_generate(options, cancel)?;
        *self.result.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(generate_result_json(&result));
        Ok(result)
    }
    fn do_stream(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<StreamResult, AiError> {
        *self.call.lock().unwrap_or_else(|p| p.into_inner()) = Some(call_json(&options));
        let result = self.inner.do_stream(options, cancel)?;
        self.parts.lock().unwrap_or_else(|p| p.into_inner()).clear();
        Ok(StreamResult {
            stream: Box::new(RecordingStream {
                inner: result.stream,
                parts: self.parts.clone(),
            }),
            request: result.request,
            response: result.response,
        })
    }
}

fn headers_json(headers: &[(String, String)]) -> Value {
    let mut map = Map::new();
    for (k, v) in headers {
        map.insert(k.clone(), json!(v));
    }
    Value::Object(map)
}

fn header_list(value: Option<&Value>) -> Option<HeaderList> {
    let map = value?.as_object()?;
    Some(
        map.iter()
            .map(|(k, v)| (k.clone(), v.as_str().map(str::to_string)))
            .collect(),
    )
}

fn canned(response: &Value) -> Canned {
    if let Some(throws) = response.get("throws") {
        let name = throws["name"].as_str().unwrap_or_default().to_string();
        if name == "TypeError" {
            return Canned::NetworkFailure {
                cause: throws["cause"].as_str().unwrap_or_default().to_string(),
            };
        }
        return Canned::Throw {
            name,
            message: throws["message"].as_str().unwrap_or_default().to_string(),
        };
    }
    let headers = response["headers"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default();
    Canned::Response {
        status: response["status"].as_u64().unwrap_or(200) as u16,
        status_text: response["statusText"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        headers,
        body: response["body"]
            .as_str()
            .unwrap_or_default()
            .as_bytes()
            .to_vec(),
        split: response["split"].as_u64().unwrap_or(0) as usize,
        error_after_reads: response
            .get("errorAfterChunks")
            .and_then(Value::as_u64)
            .map(|n| n as usize),
        error: response.get("error").map(|e| {
            (
                e["name"].as_str().unwrap_or_default().to_string(),
                e["message"].as_str().unwrap_or_default().to_string(),
            )
        }),
        hang: response
            .get("hang")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

fn tool_set(value: Option<&Value>) -> Option<ToolSet> {
    let map = value?.as_object()?;
    let mut set = ToolSet::new();
    for (name, def) in map {
        let mut t = tool(def["description"].as_str(), def["inputSchema"].clone());
        t.strict = def.get("strict").and_then(Value::as_bool);
        t.needs_approval = def.get("needsApproval").and_then(Value::as_bool);
        if let Some(output) = def.get("execute").cloned() {
            t.execute = Some(Arc::new(move |_, _| Ok(output.clone())));
        }
        if let Some(message) = def
            .get("executeError")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            t.execute = Some(Arc::new(move |_, _| {
                Err(AiError::custom(NamedError::new("Error", message.clone())))
            }));
        }
        set.push((name.clone(), t));
    }
    Some(set)
}

fn tool_choice(value: Option<&Value>) -> Option<ToolChoice> {
    match value? {
        Value::String(s) if s == "auto" => Some(ToolChoice::Auto),
        Value::String(s) if s == "none" => Some(ToolChoice::None),
        Value::String(s) if s == "required" => Some(ToolChoice::Required),
        Value::Object(o) => Some(ToolChoice::Tool {
            tool_name: o["toolName"].as_str().unwrap_or_default().into(),
        }),
        _ => None,
    }
}

struct Setup {
    model: Arc<Recorder>,
    fetch: Arc<CannedFetch>,
}

fn setup(input: &Value) -> Setup {
    let provider = &input["provider"];
    let fetch = CannedFetch::new(
        input["responses"]
            .as_array()
            .expect("responses")
            .iter()
            .map(canned)
            .collect(),
    );
    let shared: SharedFetch = fetch.clone();
    let settings = OpenAICompatibleProviderSettings {
        base_url: provider["baseURL"].as_str().unwrap_or_default().into(),
        name: provider["name"].as_str().unwrap_or_default().into(),
        api_key: provider["apiKey"].as_str().map(str::to_string),
        headers: header_list(provider.get("headers")),
        fetch: Some(shared),
        include_usage: provider["includeUsage"].as_bool(),
        supports_structured_outputs: provider["supportsStructuredOutputs"].as_bool(),
        runtime_user_agent: Some(RUNTIME_UA.into()),
    };
    let inner = create_openai_compatible(settings).chat_model("mock-model");
    let model = Arc::new(Recorder {
        inner,
        call: Mutex::new(None),
        parts: Arc::new(Mutex::new(Vec::new())),
        result: Mutex::new(None),
    });
    Setup { model, fetch }
}

fn include(call: &Value) -> Include {
    let value = call.get("experimental_include");
    Include {
        request_body: value
            .and_then(|v| v.get("requestBody"))
            .and_then(Value::as_bool),
        response_body: value
            .and_then(|v| v.get("responseBody"))
            .and_then(Value::as_bool),
    }
}

fn messages(call: &Value) -> Vec<ModelMessage> {
    serde_json::from_value(call["messages"].clone()).expect("messages deserialize")
}

fn settings(call: &Value) -> CallSettings {
    serde_json::from_value(call.clone()).expect("settings deserialize")
}

fn settled<T>(value: &Settled<T>, f: impl FnOnce(&T) -> Option<Value>) -> Option<Value> {
    match value {
        Settled::Resolved(v) => f(v),
        Settled::Rejected(error) => Some(json!({ "$rejected": error.to_json() })),
        Settled::Pending => Some(json!({ "$pending": true })),
    }
}

fn reasoning_json(step: &StepResult) -> Value {
    Value::Array(step.reasoning().iter().map(|r| r.to_json()).collect())
}

fn aggregate_json(outcome: &StreamTextOutcome) -> Value {
    let step = outcome.final_step();
    let mut out = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            out.insert(key.into(), value);
        }
    };
    put("text", settled(&step, |s| Some(json!(s.text()))));
    put("reasoning", settled(&step, |s| Some(reasoning_json(s))));
    put(
        "finishReason",
        settled(&outcome.finish_reason, |r| Some(json!(r.as_str()))),
    );
    put(
        "rawFinishReason",
        settled(&outcome.raw_finish_reason, |r| r.clone().map(Value::String)),
    );
    put(
        "usage",
        settled(&step, |s| serde_json::to_value(&s.usage).ok()),
    );
    put(
        "totalUsage",
        settled(&outcome.total_usage, |u| serde_json::to_value(u).ok()),
    );
    put(
        "toolCalls",
        settled(&step, |s| {
            Some(Value::Array(
                s.tool_calls().iter().map(|c| c.to_json()).collect(),
            ))
        }),
    );
    put(
        "toolResults",
        settled(&step, |s| {
            Some(Value::Array(
                s.tool_results().iter().map(|c| c.to_json()).collect(),
            ))
        }),
    );
    put(
        "providerMetadata",
        settled(&step, |s| s.provider_metadata.clone().map(Value::Object)),
    );
    put(
        "warnings",
        settled(&step, |s| serde_json::to_value(&s.warnings).ok()),
    );
    put(
        "request",
        settled(&step, |s| Some(request_json(&s.request))),
    );
    put("response", settled(&step, |s| Some(s.response.to_json())));
    Value::Object(out)
}

fn generate_json(result: &GenerateTextResult) -> Value {
    let step = result.final_step();
    let mut out = Map::new();
    out.insert("text".into(), json!(step.text()));
    if let Some(text) = step.reasoning_text() {
        out.insert("reasoningText".into(), json!(text));
    }
    out.insert("reasoning".into(), reasoning_json(step));
    out.insert(
        "content".into(),
        Value::Array(step.content.iter().map(|c| c.to_json()).collect()),
    );
    out.insert("finishReason".into(), json!(step.finish_reason.as_str()));
    if let Some(raw) = &step.raw_finish_reason {
        out.insert("rawFinishReason".into(), json!(raw));
    }
    out.insert(
        "usage".into(),
        serde_json::to_value(&step.usage).expect("serializes"),
    );
    out.insert(
        "totalUsage".into(),
        serde_json::to_value(&result.total_usage).expect("serializes"),
    );
    out.insert(
        "toolCalls".into(),
        Value::Array(step.tool_calls().iter().map(|c| c.to_json()).collect()),
    );
    out.insert(
        "toolResults".into(),
        Value::Array(step.tool_results().iter().map(|c| c.to_json()).collect()),
    );
    out.insert(
        "warnings".into(),
        serde_json::to_value(&step.warnings).expect("serializes"),
    );
    if let Some(meta) = &step.provider_metadata {
        out.insert("providerMetadata".into(), Value::Object(meta.clone()));
    }
    out.insert("request".into(), request_json(&step.request));
    out.insert("response".into(), step.response.to_json());
    out.insert(
        "output".into(),
        match result.output() {
            Ok(value) => value.clone(),
            Err(error) => json!({ "$rejected": error.to_json() }),
        },
    );
    Value::Object(out)
}

/// The run of one case, as the JSON object the probe prints.
fn run(input: &Value) -> (Value, Vec<zc_aisdk::fetch::FetchRequest>) {
    let Setup { model, fetch } = setup(input);
    let call = &input["call"];
    let clock: Arc<dyn Clock> = Arc::new(TestClock(SystemClock::new()));
    let mut expect = Map::new();
    if input["mode"] == "stream" {
        let mut options = StreamTextOptions::new(model.clone(), messages(call));
        options.system = call["system"]
            .as_str()
            .map(|s| SystemPrompt::Text(s.into()));
        options.allow_system_in_messages = call["allowSystemInMessages"].as_bool();
        options.tools = tool_set(call.get("tools"));
        options.tool_choice = tool_choice(call.get("toolChoice"));
        options.settings = settings(call);
        options.max_retries = call["maxRetries"].as_f64();
        options.headers = header_list(call.get("headers"));
        options.provider_options = call["providerOptions"].as_object().cloned();
        options.include_raw_chunks = call["includeRawChunks"].as_bool().unwrap_or(false);
        options.include = include(call);
        options.clock = clock;
        options.generate_id = Some(counting_id_generator("id-"));
        let abort = options.abort.clone();
        let abort_after = input["abortAfterParts"].as_u64();
        let mut result = stream_text(options).expect("stream_text starts");
        let mut parts = Vec::new();
        let cancel = CancelToken::new();
        loop {
            match result.next(&cancel) {
                Ok(Some(part)) => {
                    parts.push(part.to_json());
                    if abort_after == Some(parts.len() as u64) {
                        abort.cancel(CancelReason::Other(ABORT_REASON.into()));
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    expect.insert("thrown".into(), error.to_json());
                    break;
                }
            }
        }
        expect.insert("parts".into(), Value::Array(parts));
        let outcome = result.outcome().expect("the stream ended");
        expect.insert("aggregate".into(), aggregate_json(outcome));
    } else {
        let mut options = GenerateTextOptions::new(model.clone(), messages(call));
        options.system = call["system"]
            .as_str()
            .map(|s| SystemPrompt::Text(s.into()));
        options.allow_system_in_messages = call["allowSystemInMessages"].as_bool();
        options.tools = tool_set(call.get("tools"));
        options.tool_choice = tool_choice(call.get("toolChoice"));
        options.settings = settings(call);
        options.max_retries = call["maxRetries"].as_f64();
        options.headers = header_list(call.get("headers"));
        options.provider_options = call["providerOptions"].as_object().cloned();
        options.output = call
            .get("output")
            .map(|o| Output::object(o["schema"].clone()));
        options.include = include(call);
        options.clock = clock;
        options.generate_id = Some(counting_id_generator("id-"));
        match generate_text(options) {
            Ok(result) => {
                expect.insert("result".into(), generate_json(&result));
            }
            Err(error) => {
                expect.insert("thrown".into(), error.to_json());
            }
        }
    }
    if let Some(call) = model.call.lock().unwrap_or_else(|p| p.into_inner()).clone() {
        expect.insert("providerCall".into(), call);
    }
    if input["mode"] == "stream"
        && model
            .call
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    {
        let parts = model
            .parts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        expect.insert("providerParts".into(), Value::Array(parts));
    }
    if let Some(result) = model
        .result
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
    {
        expect.insert("providerResult".into(), result);
    }
    (Value::Object(expect), fetch.requests())
}

/// The normalizations of the module comment, applied to expected and actual values alike.
fn normalize(value: &Value, body: Option<&str>) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(|v| normalize(v, body)).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            let is_json_parse =
                map.get("name").and_then(Value::as_str) == Some("AI_JSONParseError");
            for (key, item) in map {
                if is_json_parse && key == "cause" {
                    continue;
                }
                let substituted = (key == "body" || key == "requestBodyValues")
                    && item.is_object()
                    && body.is_some_and(|b| zc_json::stringify::to_string(item) == b);
                let normalized = if substituted {
                    json!("$body")
                } else {
                    normalize(item, body)
                };
                out.insert(key.clone(), normalized);
            }
            Value::Object(out)
        }
        Value::String(text) if *text == zc_json::date::to_iso(WALL_MS) => json!("$now"),
        other => other.clone(),
    }
}

/// The rows `port` of engine_errors_probe.out for this file: a text that does not parse and node's
/// message, recorded under v26.15.0 (24.14.0, which the original's package names, is not measured).
static NODES_TEXTS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let rows: Vec<_> = include_str!("../../../lanes/t23/engine_errors_probe.out")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
        .filter(|row| row["file"] == "crates/zc-aisdk/tests/stream_text.rs")
        .map(|row| {
            let text = |key: &str| row[key].as_str().expect("a text").to_string();
            (text("input"), text("text"))
        })
        .collect();
    assert_eq!(rows.len(), 4);
    rows
});

/// Puts node's messages of `JSON.parse` for bun's into a recorded value.
fn with_nodes_texts(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(with_nodes_texts),
        Value::Object(fields) => fields.values_mut().for_each(with_nodes_texts),
        Value::String(text) => {
            for (input, nodes) in NODES_TEXTS.iter() {
                let head = format!("JSON parsing failed: Text: {input}.\nError message: ");
                if let Some(at) = text.find(&head) {
                    let end = at + head.len();
                    assert!(text[end..].starts_with("JSON Parse error: "), "{input}");
                    text.replace_range(end.., nodes);
                }
            }
        }
        _ => {}
    }
}

/// The parts with every `tool-result` / `tool-error` moved to the end, keeping their order.
fn tool_outputs_last(parts: &Value) -> Value {
    let Some(items) = parts.as_array() else {
        return parts.clone();
    };
    let is_output = |p: &&Value| matches!(p["type"].as_str(), Some("tool-result" | "tool-error"));
    let mut out: Vec<Value> = items.iter().filter(|p| !is_output(p)).cloned().collect();
    out.extend(items.iter().filter(is_output).cloned());
    Value::Array(out)
}

/// Takes the SDK's own parts out of every recorded `user-agent`, as they are not sent here (the
/// deviation in `src/http.rs`); a header made of nothing else goes.
fn without_sdk_user_agent(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(without_sdk_user_agent),
        Value::Object(fields) => {
            if let Some(agent) = fields.get("user-agent").and_then(Value::as_str) {
                let own = |part: &&str| {
                    !["ai/", "ai-sdk/", "runtime/"]
                        .iter()
                        .any(|sdk| part.starts_with(sdk))
                };
                let kept: Vec<&str> = agent.split(' ').filter(own).collect();
                let kept = kept.join(" ");
                if kept.is_empty() {
                    fields.shift_remove("user-agent");
                } else {
                    fields.insert("user-agent".into(), Value::from(kept));
                }
            }
            fields.values_mut().for_each(without_sdk_user_agent);
        }
        _ => {}
    }
}

fn check(name: &str, input_text: &str, expect_text: &str) -> Vec<String> {
    let input: Value = serde_json::from_str(input_text).expect("valid input JSON");
    let mut expect: Value = serde_json::from_str(expect_text).expect("valid expect JSON");
    without_sdk_user_agent(&mut expect);
    with_nodes_texts(&mut expect);
    let (actual, requests) = run(&input);
    let body = requests.first().and_then(|r| r.body.clone());
    let mut failures = Vec::new();
    let expected_requests = expect["requests"].as_array().cloned().unwrap_or_default();
    if expected_requests.len() != requests.len() {
        failures.push(format!(
            "{name}: {} requests, expected {}",
            requests.len(),
            expected_requests.len()
        ));
    }
    for (index, (want, got)) in expected_requests.iter().zip(&requests).enumerate() {
        let want_headers: Vec<(String, String)> =
            match want.get("headers").and_then(Value::as_object) {
                Some(map) => map
                    .iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().into()))
                    .collect(),
                None => DEFAULT_HEADERS
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            };
        let checks = [
            ("url", want["url"].as_str() == Some(got.url.as_str())),
            (
                "method",
                want["method"].as_str() == Some(got.method.as_str()),
            ),
            ("body", want["body"].as_str() == got.body.as_deref()),
            ("headers", want_headers == got.headers),
        ];
        for (what, ok) in checks {
            if !ok {
                failures.push(format!(
                    "{name}: request {index} {what} differs\n  expected: {}\n  actual:   url={} body={:?} headers={:?}",
                    zc_json::stringify::to_string(want),
                    got.url,
                    got.body,
                    got.headers
                ));
            }
        }
    }
    for key in [
        "thrown",
        "parts",
        "aggregate",
        "providerCall",
        "providerParts",
        "providerResult",
        "result",
    ] {
        let Some(want) = expect.get(key) else {
            if key == "thrown" && actual.get(key).is_some() {
                failures.push(format!("{name}: unexpected thrown {}", actual[key]));
            }
            continue;
        };
        if PARTS_NOT_COMPARED.contains(&name) && (key == "parts" || key == "providerParts") {
            continue;
        }
        if PROVIDER_PARTS_NOT_COMPARED.contains(&name) && key == "providerParts" {
            continue;
        }
        let mut want = normalize(want, body.as_deref());
        let mut got = normalize(actual.get(key).unwrap_or(&Value::Null), body.as_deref());
        if TOOL_OUTPUT_ORDER_NOT_COMPARED.contains(&name) && key == "parts" {
            want = tool_outputs_last(&want);
            got = tool_outputs_last(&got);
        }
        if !zc_json::merge::deep_equal(&want, &got) {
            failures.push(format!(
                "{name}: {key} differs\n{}",
                difference(&want, &got)
            ));
        }
    }
    failures
}

/// The two values from shortly before their first difference on, cut short.
fn difference(want: &Value, got: &Value) -> String {
    let want: Vec<char> = zc_json::stringify::to_string(want).chars().collect();
    let got: Vec<char> = zc_json::stringify::to_string(got).chars().collect();
    let same = want.iter().zip(&got).take_while(|(a, b)| a == b).count();
    let cut = |text: &[char]| -> String {
        let from = same.saturating_sub(40).min(text.len());
        text[from..].iter().take(140).collect()
    };
    format!("  expected: {}\n  actual:   {}", cut(&want), cut(&got))
}

fn check_all(cases: &[(&str, &str, &str)]) {
    let mut failures = Vec::new();
    for (name, input, expect) in cases {
        failures.extend(check(name, input, expect));
    }
    let shown = failures.iter().take(5).cloned().collect::<Vec<_>>();
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        shown.join("\n")
    );
}

#[test]
fn stream_cases_match_the_sdk() {
    assert_eq!(
        STREAM_CASES.len(),
        39,
        "every stream case of the probe is replayed"
    );
    check_all(STREAM_CASES);
}

#[test]
fn generate_cases_match_the_sdk() {
    assert_eq!(
        GENERATE_CASES.len(),
        12,
        "every generate case of the probe is replayed"
    );
    check_all(GENERATE_CASES);
}

/// `./x js lanes/m1/probe_compat.mjs stream`
const STREAM_CASES: &[(&str, &str, &str)] = &[
    (
        "text_basic",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hel\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo wörld 𝄞\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"Hel"},{"type":"text-delta","id":"txt-0","text":"lo wörld 𝄞"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"Hello wörld 𝄞","reasoning":[],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"providerMetadata":{"mock":{}},"warnings":[],"request":{"body":"$body"},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerCall":{"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"Hel"},{"type":"text-delta","id":"txt-0","delta":"lo wörld 𝄞"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "reasoning_then_text",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"reasoning_content\":\"Let me\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\" think\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\" more\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Answer\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":20,\"completion_tokens\":9,\"total_tokens\":29,\"prompt_tokens_details\":{\"cached_tokens\":4},\"completion_tokens_details\":{\"reasoning_tokens\":2,\"accepted_prediction_tokens\":1,\"rejected_prediction_tokens\":0}}}\n\ndata: [DONE]\n\n","split":11}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"reasoning-start","id":"reasoning-0"},{"type":"reasoning-delta","id":"reasoning-0","text":"Let me"},{"type":"reasoning-delta","id":"reasoning-0","text":" think"},{"type":"reasoning-delta","id":"reasoning-0","text":" more"},{"type":"reasoning-end","id":"reasoning-0"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"Answer"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":7,"reasoningTokens":2},"totalTokens":29,"raw":{"prompt_tokens":20,"completion_tokens":9,"total_tokens":29,"prompt_tokens_details":{"cached_tokens":4},"completion_tokens_details":{"reasoning_tokens":2,"accepted_prediction_tokens":1,"rejected_prediction_tokens":0}},"reasoningTokens":2,"cachedInputTokens":4},"providerMetadata":{"mock":{"acceptedPredictionTokens":1,"rejectedPredictionTokens":0}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":7,"reasoningTokens":2},"totalTokens":29,"reasoningTokens":2,"cachedInputTokens":4}}],"aggregate":{"text":"Answer","reasoning":[{"type":"reasoning","text":"Let me think more"}],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":7,"reasoningTokens":2},"totalTokens":29,"raw":{"prompt_tokens":20,"completion_tokens":9,"total_tokens":29,"prompt_tokens_details":{"cached_tokens":4},"completion_tokens_details":{"reasoning_tokens":2,"accepted_prediction_tokens":1,"rejected_prediction_tokens":0}},"reasoningTokens":2,"cachedInputTokens":4},"totalUsage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":7,"reasoningTokens":2},"totalTokens":29,"reasoningTokens":2,"cachedInputTokens":4},"toolCalls":[],"toolResults":[],"providerMetadata":{"mock":{"acceptedPredictionTokens":1,"rejectedPredictionTokens":0}},"warnings":[],"request":{"body":"$body"},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"reasoning-start","id":"reasoning-0"},{"type":"reasoning-delta","id":"reasoning-0","delta":"Let me"},{"type":"reasoning-delta","id":"reasoning-0","delta":" think"},{"type":"reasoning-delta","id":"reasoning-0","delta":" more"},{"type":"reasoning-end","id":"reasoning-0"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"Answer"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":20,"noCache":16,"cacheRead":4},"outputTokens":{"total":9,"text":7,"reasoning":2},"raw":{"prompt_tokens":20,"completion_tokens":9,"total_tokens":29,"prompt_tokens_details":{"cached_tokens":4},"completion_tokens_details":{"reasoning_tokens":2,"accepted_prediction_tokens":1,"rejected_prediction_tokens":0}}},"providerMetadata":{"mock":{"acceptedPredictionTokens":1,"rejectedPredictionTokens":0}}}]}"#,
    ),
    (
        "tool_one",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"get_weather":{"description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":5}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"call_1","toolName":"get_weather","dynamic":false},{"type":"tool-input-delta","id":"call_1","delta":"{\"city\":\"Paris\"}"},{"type":"tool-input-end","id":"call_1"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"description\":\"Get the weather\",\"parameters\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}},\"required\":[\"city\"],\"additionalProperties\":false}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerCall":{"tools":[{"type":"function","name":"get_weather","description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}],"toolChoice":{"type":"auto"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"call_1","toolName":"get_weather"},{"type":"tool-input-delta","id":"call_1","delta":"{\"city\":\"Paris\"}"},{"type":"tool-input-end","id":"call_1"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":"{\"city\":\"Paris\"}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_parallel_split",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"reasoning_content\":\"plan\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Let me check.\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"pa\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_b\",\"type\":\"function\",\"function\":{\"name\":\"write\",\"arguments\":\"{\\\"x\\\":\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"th\\\":\\\"a\\\"}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"1}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":3}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"reasoning-start","id":"reasoning-0"},{"type":"reasoning-delta","id":"reasoning-0","text":"plan"},{"type":"reasoning-end","id":"reasoning-0"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"Let me check."},{"type":"tool-input-start","id":"call_a","toolName":"read","dynamic":false},{"type":"tool-input-delta","id":"call_a","delta":"{\"pa"},{"type":"tool-input-start","id":"call_b","toolName":"write","dynamic":false},{"type":"tool-input-delta","id":"call_b","delta":"{\"x\":"},{"type":"tool-input-delta","id":"call_a","delta":"th\":\"a\"}"},{"type":"tool-input-delta","id":"call_b","delta":"1}"},{"type":"text-end","id":"txt-0"},{"type":"tool-input-end","id":"call_a"},{"type":"tool-call","toolCallId":"call_a","toolName":"read","input":{"path":"a"}},{"type":"tool-input-end","id":"call_b"},{"type":"tool-call","toolCallId":"call_b","toolName":"write","input":{"x":1}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"Let me check.","reasoning":[{"type":"reasoning","text":"plan"}],"finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[{"type":"tool-call","toolCallId":"call_a","toolName":"read","input":{"path":"a"}},{"type":"tool-call","toolCallId":"call_b","toolName":"write","input":{"x":1}}],"toolResults":[],"providerMetadata":{"mock":{}},"warnings":[],"request":{"body":"$body"},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"reasoning-start","id":"reasoning-0"},{"type":"reasoning-delta","id":"reasoning-0","delta":"plan"},{"type":"reasoning-end","id":"reasoning-0"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"Let me check."},{"type":"tool-input-start","id":"call_a","toolName":"read"},{"type":"tool-input-delta","id":"call_a","delta":"{\"pa"},{"type":"tool-input-start","id":"call_b","toolName":"write"},{"type":"tool-input-delta","id":"call_b","delta":"{\"x\":"},{"type":"tool-input-delta","id":"call_a","delta":"th\":\"a\"}"},{"type":"tool-input-delta","id":"call_b","delta":"1}"},{"type":"text-end","id":"txt-0"},{"type":"tool-input-end","id":"call_a"},{"type":"tool-call","toolCallId":"call_a","toolName":"read","input":"{\"path\":\"a\"}"},{"type":"tool-input-end","id":"call_b"},{"type":"tool-call","toolCallId":"call_b","toolName":"write","input":"{\"x\":1}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_name_arrives_late",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"path\\\"\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_late\",\"function\":{\"arguments\":\":\\\"b\\\"\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"read\",\"arguments\":\"}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n","split":9}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"call_late","toolName":"read","dynamic":false},{"type":"tool-input-delta","id":"call_late","delta":"{\"path\":\"b\"}"},{"type":"tool-input-end","id":"call_late"},{"type":"tool-call","toolCallId":"call_late","toolName":"read","input":{"path":"b"}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"call_late","toolName":"read"},{"type":"tool-input-delta","id":"call_late","delta":"{\"path\":\"b\"}"},{"type":"tool-input-end","id":"call_late"},{"type":"tool-call","toolCallId":"call_late","toolName":"read","input":"{\"path\":\"b\"}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_without_index",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"id\":\"call_g1\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"c\\\"}\"},\"extra_content\":{\"google\":{\"thought_signature\":\"sig-1\"}}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"id\":\"call_g2\",\"function\":{\"name\":\"write\",\"arguments\":\"{}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n","split":13}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"call_g1","toolName":"read","dynamic":false},{"type":"tool-input-delta","id":"call_g1","delta":"{\"path\":\"c\"}"},{"type":"tool-input-start","id":"call_g2","toolName":"write","dynamic":false},{"type":"tool-input-delta","id":"call_g2","delta":"{}"},{"type":"tool-input-end","id":"call_g1"},{"type":"tool-call","toolCallId":"call_g1","toolName":"read","input":{"path":"c"},"providerMetadata":{"mock":{"thoughtSignature":"sig-1"}}},{"type":"tool-input-end","id":"call_g2"},{"type":"tool-call","toolCallId":"call_g2","toolName":"write","input":{}},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"call_g1","toolName":"read"},{"type":"tool-input-delta","id":"call_g1","delta":"{\"path\":\"c\"}"},{"type":"tool-input-start","id":"call_g2","toolName":"write"},{"type":"tool-input-delta","id":"call_g2","delta":"{}"},{"type":"tool-input-end","id":"call_g1"},{"type":"tool-call","toolCallId":"call_g1","toolName":"read","input":"{\"path\":\"c\"}","providerMetadata":{"mock":{"thoughtSignature":"sig-1"}}},{"type":"tool-input-end","id":"call_g2"},{"type":"tool-call","toolCallId":"call_g2","toolName":"write","input":"{}"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_late_name_missing",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_x\",\"function\":{\"arguments\":\"{}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n","split":50}]}"#,
        r#"{"thrown":{"name":"AI_InvalidResponseDataError","message":"Expected 'function.name' to be a string.","data":{"index":0,"id":"call_x","function":{"arguments":"{}"}}},"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"}]}"#,
    ),
    (
        "finish_length",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"length","rawFinishReason":"length","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"length","rawFinishReason":"length","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"length","raw":"length"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "finish_content_filter",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"content_filter\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"content-filter","rawFinishReason":"content_filter","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"content-filter","rawFinishReason":"content_filter","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"content-filter","raw":"content_filter"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "finish_function_call",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"function_call\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"function_call","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"function_call","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"function_call"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "finish_unknown",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"weird\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"other","rawFinishReason":"weird","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"other","rawFinishReason":"weird","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"other","raw":"weird"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "finish_missing",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":null}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"other","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"other","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"x"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"other"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "error_chunk_mid_stream",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"a\"},\"finish_reason\":null}]}\n\ndata: {\"error\":{\"message\":\"Overloaded\",\"type\":\"server_error\",\"code\":529}}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"b\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n","split":17}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"a"},{"type":"error","error":"Overloaded"},{"type":"text-delta","id":"txt-0","text":"b"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"aggregate":{"text":"ab","reasoning":[],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"providerMetadata":{"mock":{}},"warnings":[],"request":{"body":"$body"},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"a"},{"type":"error","error":"Overloaded"},{"type":"text-delta","id":"txt-0","delta":"b"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "malformed_json_chunk",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"a\"},\"finish_reason\":null}]}\n\ndata: {not json}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n","split":17}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"a"},{"type":"error","error":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {not json}.\nError message: JSON Parse error: Expected '}'","text":"{not json}","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"a"},{"type":"error","error":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {not json}.\nError message: JSON Parse error: Expected '}'","text":"{not json}","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "invalid_schema_chunk",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"a\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":\"nope\"}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n","split":17}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"a"},{"type":"error","error":{"name":"AI_TypeValidationError","message":"Type validation failed: Value: {\"choices\":\"nope\"}.\nError message: [\n  {\n    \"code\": \"invalid_union\",\n    \"errors\": [\n      [\n        {\n          \"expected\": \"array\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"choices\"\n          ],\n          \"message\": \"Invalid input: expected array, received string\"\n        }\n      ],\n      [\n        {\n          \"expected\": \"object\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"error\"\n          ],\n          \"message\": \"Invalid input: expected object, received undefined\"\n        }\n      ]\n    ],\n    \"path\": [],\n    \"message\": \"Invalid input\"\n  }\n]","value":{"choices":"nope"},"cause":{"name":"ZodError","message":"[\n  {\n    \"code\": \"invalid_union\",\n    \"errors\": [\n      [\n        {\n          \"expected\": \"array\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"choices\"\n          ],\n          \"message\": \"Invalid input: expected array, received string\"\n        }\n      ],\n      [\n        {\n          \"expected\": \"object\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"error\"\n          ],\n          \"message\": \"Invalid input: expected object, received undefined\"\n        }\n      ]\n    ],\n    \"path\": [],\n    \"message\": \"Invalid input\"\n  }\n]"}}},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"a"},{"type":"error","error":{"name":"AI_TypeValidationError","message":"Type validation failed: Value: {\"choices\":\"nope\"}.\nError message: [\n  {\n    \"code\": \"invalid_union\",\n    \"errors\": [\n      [\n        {\n          \"expected\": \"array\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"choices\"\n          ],\n          \"message\": \"Invalid input: expected array, received string\"\n        }\n      ],\n      [\n        {\n          \"expected\": \"object\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"error\"\n          ],\n          \"message\": \"Invalid input: expected object, received undefined\"\n        }\n      ]\n    ],\n    \"path\": [],\n    \"message\": \"Invalid input\"\n  }\n]","value":{"choices":"nope"},"cause":{"name":"ZodError","message":"[\n  {\n    \"code\": \"invalid_union\",\n    \"errors\": [\n      [\n        {\n          \"expected\": \"array\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"choices\"\n          ],\n          \"message\": \"Invalid input: expected array, received string\"\n        }\n      ],\n      [\n        {\n          \"expected\": \"object\",\n          \"code\": \"invalid_type\",\n          \"path\": [\n            \"error\"\n          ],\n          \"message\": \"Invalid input: expected object, received undefined\"\n        }\n      ]\n    ],\n    \"path\": [],\n    \"message\": \"Invalid input\"\n  }\n]"}}},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "stream_ends_without_done",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"a\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\n","split":9}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"a"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"a"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "stream_ends_without_finish",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"a\"},\"finish_reason\":null}]}\n\n","split":9}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"a"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"other","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"other","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"aggregate":{"text":"a","reasoning":[],"finishReason":"other","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"providerMetadata":{"mock":{}},"warnings":[],"request":{"body":"$body"},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"a"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"other"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "empty_stream",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"","split":9}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"finish-step","finishReason":"other","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"other","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"aggregate":{"text":"","reasoning":[],"finishReason":"other","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"providerMetadata":{"mock":{}},"warnings":[],"request":{"body":"$body"},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"finish","finishReason":{"unified":"other"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "http_400_json",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":400,"statusText":"Bad Request","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"error\":{\"message\":\"Invalid model\",\"type\":\"invalid_request_error\",\"param\":null,\"code\":\"model_not_found\"}}","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Invalid model","statusCode":400,"isRetryable":false,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"error\":{\"message\":\"Invalid model\",\"type\":\"invalid_request_error\",\"param\":null,\"code\":\"model_not_found\"}}","data":{"error":{"message":"Invalid model","type":"invalid_request_error","param":null,"code":"model_not_found"}}}}],"aggregate":{"text":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"reasoning":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"finishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"rawFinishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"usage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"totalUsage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolCalls":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolResults":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"providerMetadata":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"warnings":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"request":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"response":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}]}"#,
    ),
    (
        "http_400_not_json",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":400,"statusText":"Bad Request","headers":{"content-type":"text/plain"},"body":"upstream exploded","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Bad Request","statusCode":400,"isRetryable":false,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"content-type":"text/plain"},"responseBody":"upstream exploded"}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}]}"#,
    ),
    (
        "http_429_retry_after",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":429,"statusText":"Too Many Requests","headers":{"content-type":"application/json","retry-after":"0"},"body":"{\"error\":{\"message\":\"Rate limited\"}}","split":0},{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"},{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "http_500_then_ok",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":500,"statusText":"Internal Server Error","headers":{"retry-after-ms":"1"},"body":"","split":0},{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"},{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "http_500_exhausted",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":1},"responses":[{"status":500,"statusText":"Internal Server Error","headers":{"retry-after-ms":"1"},"body":"","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_RetryError","message":"Failed after 2 attempts. Last error: Internal Server Error","reason":"maxRetriesExceeded","errors":[{"name":"AI_APICallError","message":"Internal Server Error","statusCode":500,"isRetryable":true,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"retry-after-ms":"1"},"responseBody":""},{"name":"AI_APICallError","message":"Internal Server Error","statusCode":500,"isRetryable":true,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"retry-after-ms":"1"},"responseBody":""}]}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"},{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}]}"#,
    ),
    (
        "http_401_not_retried",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":2},"responses":[{"status":401,"statusText":"Unauthorized","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"error\":{\"message\":\"Bad key\",\"code\":401}}","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Bad key","statusCode":401,"isRetryable":false,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"error\":{\"message\":\"Bad key\",\"code\":401}}","data":{"error":{"message":"Bad key","code":401}}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}]}"#,
    ),
    (
        "abort_mid_stream",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"par\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"tial\"},\"finish_reason\":null}]}\n\n","split":6,"hang":true}],"abortAfterParts":4}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"par"},{"type":"abort","reason":"The operation was aborted."}],"aggregate":{"text":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"reasoning":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"finishReason":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"rawFinishReason":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"usage":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"totalUsage":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"toolCalls":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"toolResults":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"providerMetadata":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"warnings":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"request":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"response":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"par"}]}"#,
    ),
    (
        "fetch_throws_custom",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"throws":{"name":"ProviderBusinessError","message":"Quota exceeded"}}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"ProviderBusinessError","message":"Quota exceeded"}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}]}"#,
    ),
    (
        "fetch_throws_network",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"throws":{"name":"TypeError","message":"fetch failed","cause":"connect ECONNREFUSED 127.0.0.1:9"}}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Cannot connect to API: connect ECONNREFUSED 127.0.0.1:9","isRetryable":true,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","cause":{"name":"Error","message":"connect ECONNREFUSED 127.0.0.1:9"}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}]}"#,
    ),
    (
        "body_stream_error",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"a\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"b\"},\"finish_reason\":null}]}\n\n","split":1000,"errorAfterChunks":1,"error":{"name":"ProviderBusinessError","message":"stream rejected"}}]}"#,
        r#"{"thrown":{"name":"ProviderBusinessError","message":"stream rejected"},"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]}],"aggregate":{"text":{"$pending":true},"reasoning":{"$pending":true},"finishReason":{"$pending":true},"rawFinishReason":{"$pending":true},"usage":{"$pending":true},"totalUsage":{"$pending":true},"toolCalls":{"$pending":true},"toolResults":{"$pending":true},"providerMetadata":{"$pending":true},"warnings":{"$pending":true},"request":{"$pending":true},"response":{"$pending":true}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"}]}"#,
    ),
    (
        "raw_chunks",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"includeRawChunks":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"r\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"raw","rawValue":{"id":"c1","created":1700000000,"model":"m","choices":[{"index":0,"delta":{"content":"r"},"finish_reason":null}]}},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"r"},{"type":"raw","rawValue":{"id":"c1","created":1700000000,"model":"m","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}},{"type":"raw","rawValue":{"id":"c1","created":1700000000,"model":"m","choices":[],"usage":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}}},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"raw","rawValue":{"id":"c1","created":1700000000,"model":"m","choices":[{"index":0,"delta":{"content":"r"},"finish_reason":null}]}},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"r"},{"type":"raw","rawValue":{"id":"c1","created":1700000000,"model":"m","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}},{"type":"raw","rawValue":{"id":"c1","created":1700000000,"model":"m","choices":[],"usage":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}}},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "prompt_conversion",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"system":"System prompt","messages":[{"role":"system","content":"Second system","providerOptions":{"openaiCompatible":{"cache":"s"}}},{"role":"user","content":"plain"},{"role":"user","content":[{"type":"text","text":"only text","providerOptions":{"openaiCompatible":{"x":1}}}]},{"role":"user","content":[{"type":"text","text":"look"},{"type":"text","text":""},{"type":"image","image":"iVBORw0KGgoAAAANSUhEUg==","mediaType":"image/jpeg"},{"type":"image","image":"/9j/4AAQSkZJRg=="},{"type":"file","data":"JVBERi0xLjQ=","mediaType":"application/pdf"},{"type":"file","data":"JVBERi0xLjQ=","mediaType":"application/pdf","filename":"spec.pdf"},{"type":"file","data":"aGVsbG8gd29ybGQ=","mediaType":"text/plain"},{"type":"file","data":"AAAAGGZ0eXBtcDQy","mediaType":"video/mp4"},{"type":"file","data":"UklGRg==","mediaType":"audio/wav"},{"type":"file","data":"SUQz","mediaType":"audio/mpeg","providerOptions":{"openaiCompatible":{"tag":"a"}}}],"providerOptions":{"openaiCompatible":{"name":"u1"}}},{"role":"assistant","content":"plain answer"},{"role":"assistant","content":[{"type":"reasoning","text":"thinking..."},{"type":"text","text":"Calling tools"},{"type":"text","text":""},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"tool-call","toolCallId":"call_2","toolName":"get_weather","input":{"city":"Rome"},"providerOptions":{"google":{"thoughtSignature":"sig"}}},{"type":"tool-call","toolCallId":"call_3","toolName":"get_weather","input":{"city":"Oslo"}},{"type":"tool-call","toolCallId":"call_4","toolName":"get_weather","input":{"city":"Bern"}},{"type":"tool-call","toolCallId":"call_5","toolName":"get_weather","input":null}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_1","toolName":"get_weather","output":{"type":"text","value":"sunny"}},{"type":"tool-result","toolCallId":"call_2","toolName":"get_weather","output":{"type":"json","value":{"t":21.5,"ok":true}},"providerOptions":{"openaiCompatible":{"k":"v"}}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_3","toolName":"get_weather","output":{"type":"content","value":[{"type":"text","text":"see image"},{"type":"image-data","data":"iVBORw0KGgo=","mediaType":"image/png"},{"type":"media","data":"AAAA","mediaType":"image/gif"},{"type":"media","data":"BBBB","mediaType":"application/zip"}]}},{"type":"tool-result","toolCallId":"call_4","toolName":"get_weather","output":{"type":"error-text","value":"boom"}},{"type":"tool-result","toolCallId":"call_5","toolName":"get_weather","output":{"type":"execution-denied"}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"call_6","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_6","toolName":"get_weather","output":{"type":"error-json","value":{"e":1}}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"call_7","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_7","toolName":"get_weather","output":{"type":"execution-denied","reason":"user said no"}}]},{"role":"user","content":"next"}],"allowSystemInMessages":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"system\",\"content\":\"System prompt\"},{\"role\":\"system\",\"content\":\"Second system\",\"cache\":\"s\"},{\"role\":\"user\",\"content\":\"plain\"},{\"role\":\"user\",\"content\":\"only text\",\"x\":1},{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"look\"},{\"type\":\"image_url\",\"image_url\":{\"url\":\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==\"}},{\"type\":\"image_url\",\"image_url\":{\"url\":\"data:image/jpeg;base64,/9j/4AAQSkZJRg==\"}},{\"type\":\"file\",\"file\":{\"filename\":\"document.pdf\",\"file_data\":\"data:application/pdf;base64,JVBERi0xLjQ=\"}},{\"type\":\"file\",\"file\":{\"filename\":\"spec.pdf\",\"file_data\":\"data:application/pdf;base64,JVBERi0xLjQ=\"}},{\"type\":\"text\",\"text\":\"hello world\"},{\"type\":\"video_url\",\"video_url\":{\"url\":\"data:video/mp4;base64,AAAAGGZ0eXBtcDQy\"}},{\"type\":\"input_audio\",\"input_audio\":{\"data\":\"UklGRg==\",\"format\":\"wav\"}},{\"type\":\"input_audio\",\"input_audio\":{\"data\":\"SUQz\",\"format\":\"mp3\"},\"tag\":\"a\"}],\"name\":\"u1\"},{\"role\":\"assistant\",\"content\":\"plain answer\"},{\"role\":\"assistant\",\"content\":\"Calling tools\",\"reasoning_content\":\"thinking...\",\"tool_calls\":[{\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\"}},{\"id\":\"call_2\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Rome\\\"}\"},\"extra_content\":{\"google\":{\"thought_signature\":\"sig\"}}},{\"id\":\"call_3\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Oslo\\\"}\"}},{\"id\":\"call_4\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Bern\\\"}\"}},{\"id\":\"call_5\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"null\"}}]},{\"role\":\"tool\",\"tool_call_id\":\"call_1\",\"content\":\"sunny\"},{\"role\":\"tool\",\"tool_call_id\":\"call_2\",\"content\":\"{\\\"t\\\":21.5,\\\"ok\\\":true}\",\"k\":\"v\"},{\"role\":\"tool\",\"tool_call_id\":\"call_3\",\"content\":\"[{\\\"type\\\":\\\"text\\\",\\\"text\\\":\\\"see image\\\"},{\\\"type\\\":\\\"image-data\\\",\\\"data\\\":\\\"iVBORw0KGgo=\\\",\\\"mediaType\\\":\\\"image/png\\\"},{\\\"type\\\":\\\"image-data\\\",\\\"data\\\":\\\"AAAA\\\",\\\"mediaType\\\":\\\"image/gif\\\"},{\\\"type\\\":\\\"file-data\\\",\\\"data\\\":\\\"BBBB\\\",\\\"mediaType\\\":\\\"application/zip\\\"}]\"},{\"role\":\"tool\",\"tool_call_id\":\"call_4\",\"content\":\"boom\"},{\"role\":\"tool\",\"tool_call_id\":\"call_5\",\"content\":\"Tool call execution denied.\"},{\"role\":\"assistant\",\"content\":null,\"tool_calls\":[{\"id\":\"call_6\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{}\"}}]},{\"role\":\"tool\",\"tool_call_id\":\"call_6\",\"content\":\"{\\\"e\\\":1}\"},{\"role\":\"assistant\",\"content\":null,\"tool_calls\":[{\"id\":\"call_7\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{}\"}}]},{\"role\":\"tool\",\"tool_call_id\":\"call_7\",\"content\":\"user said no\"},{\"role\":\"user\",\"content\":\"next\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerCall":{"prompt":[{"role":"system","content":"System prompt"},{"role":"system","content":"Second system","providerOptions":{"openaiCompatible":{"cache":"s"}}},{"role":"user","content":[{"type":"text","text":"plain"}]},{"role":"user","content":[{"type":"text","text":"only text","providerOptions":{"openaiCompatible":{"x":1}}}]},{"role":"user","content":[{"type":"text","text":"look"},{"type":"file","mediaType":"image/png","data":"iVBORw0KGgoAAAANSUhEUg=="},{"type":"file","mediaType":"image/jpeg","data":"/9j/4AAQSkZJRg=="},{"type":"file","mediaType":"application/pdf","data":"JVBERi0xLjQ="},{"type":"file","mediaType":"application/pdf","filename":"spec.pdf","data":"JVBERi0xLjQ="},{"type":"file","mediaType":"text/plain","data":"aGVsbG8gd29ybGQ="},{"type":"file","mediaType":"video/mp4","data":"AAAAGGZ0eXBtcDQy"},{"type":"file","mediaType":"audio/wav","data":"UklGRg=="},{"type":"file","mediaType":"audio/mpeg","data":"SUQz","providerOptions":{"openaiCompatible":{"tag":"a"}}}],"providerOptions":{"openaiCompatible":{"name":"u1"}}},{"role":"assistant","content":[{"type":"text","text":"plain answer"}]},{"role":"assistant","content":[{"type":"reasoning","text":"thinking..."},{"type":"text","text":"Calling tools"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"tool-call","toolCallId":"call_2","toolName":"get_weather","input":{"city":"Rome"},"providerOptions":{"google":{"thoughtSignature":"sig"}}},{"type":"tool-call","toolCallId":"call_3","toolName":"get_weather","input":{"city":"Oslo"}},{"type":"tool-call","toolCallId":"call_4","toolName":"get_weather","input":{"city":"Bern"}},{"type":"tool-call","toolCallId":"call_5","toolName":"get_weather","input":null}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_1","toolName":"get_weather","output":{"type":"text","value":"sunny"}},{"type":"tool-result","toolCallId":"call_2","toolName":"get_weather","output":{"type":"json","value":{"t":21.5,"ok":true}},"providerOptions":{"openaiCompatible":{"k":"v"}}},{"type":"tool-result","toolCallId":"call_3","toolName":"get_weather","output":{"type":"content","value":[{"type":"text","text":"see image"},{"type":"image-data","data":"iVBORw0KGgo=","mediaType":"image/png"},{"type":"image-data","data":"AAAA","mediaType":"image/gif"},{"type":"file-data","data":"BBBB","mediaType":"application/zip"}]}},{"type":"tool-result","toolCallId":"call_4","toolName":"get_weather","output":{"type":"error-text","value":"boom"}},{"type":"tool-result","toolCallId":"call_5","toolName":"get_weather","output":{"type":"execution-denied"}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"call_6","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_6","toolName":"get_weather","output":{"type":"error-json","value":{"e":1}}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"call_7","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_7","toolName":"get_weather","output":{"type":"execution-denied","reason":"user said no"}}]},{"role":"user","content":[{"type":"text","text":"next"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "settings_and_provider_options",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxOutputTokens":512,"temperature":0.5,"topP":0.9,"topK":40,"presencePenalty":0.1,"frequencyPenalty":-0.2,"stopSequences":["END"],"seed":7,"headers":{"User-Agent":"ZCode/0.17.0","X-Session":"s1","x-provider":"override"},"providerOptions":{"apiFormat":"openai-chat-completions","mock":{"user":"u-1","reasoningEffort":"high","thinking":{"type":"enabled"},"extra_body_field":1.5},"openaiCompatible":{"textVerbosity":"low","strictJsonSchema":false}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[{"type":"unsupported","feature":"topK"}]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"user\":\"u-1\",\"max_tokens\":512,\"temperature\":0.5,\"top_p\":0.9,\"frequency_penalty\":-0.2,\"presence_penalty\":0.1,\"stop\":[\"END\"],\"seed\":7,\"thinking\":{\"type\":\"enabled\"},\"extra_body_field\":1.5,\"reasoning_effort\":\"high\",\"verbosity\":\"low\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ZCode/0.17.0 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"override","x-session":"s1"}}],"providerCall":{"maxOutputTokens":512,"temperature":0.5,"topP":0.9,"topK":40,"presencePenalty":0.1,"frequencyPenalty":-0.2,"stopSequences":["END"],"seed":7,"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"providerOptions":{"apiFormat":"openai-chat-completions","mock":{"user":"u-1","reasoningEffort":"high","thinking":{"type":"enabled"},"extra_body_field":1.5},"openaiCompatible":{"textVerbosity":"low","strictJsonSchema":false}},"headers":{"User-Agent":"ZCode/0.17.0","X-Session":"s1","x-provider":"override"},"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[{"type":"unsupported","feature":"topK"}]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_choice_required_strict",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":"required","tools":{"get_weather":{"description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false},"strict":true}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"description\":\"Get the weather\",\"parameters\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}},\"required\":[\"city\"],\"additionalProperties\":false},\"strict\":true}}],\"tool_choice\":\"required\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerCall":{"tools":[{"type":"function","name":"get_weather","description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false},"strict":true}],"toolChoice":{"type":"required"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_choice_specific",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":{"type":"tool","toolName":"read"},"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":{\"type\":\"function\",\"function\":{\"name\":\"read\"}},\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerCall":{"tools":[{"type":"function","name":"read","description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},{"type":"function","name":"write","description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}],"toolChoice":{"type":"tool","toolName":"read"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_choice_none",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":"none","tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"none\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerCall":{"tools":[{"type":"function","name":"read","description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},{"type":"function","name":"write","description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}],"toolChoice":{"type":"none"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_unknown_name",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_u\",\"function\":{\"name\":\"nope\",\"arguments\":\"{\\\"a\\\":1}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"call_u","toolName":"nope","dynamic":false},{"type":"tool-input-delta","id":"call_u","delta":"{\"a\":1}"},{"type":"tool-input-end","id":"call_u"},{"type":"tool-call","toolCallId":"call_u","toolName":"nope","input":{"a":1},"dynamic":true,"invalid":true,"error":{"name":"AI_NoSuchToolError","message":"Model tried to call unavailable tool 'nope'. Available tools: read, write.","toolName":"nope","availableTools":["read","write"]}},{"type":"tool-error","toolCallId":"call_u","toolName":"nope","input":{"a":1},"error":"Model tried to call unavailable tool 'nope'. Available tools: read, write.","dynamic":true},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"call_u","toolName":"nope"},{"type":"tool-input-delta","id":"call_u","delta":"{\"a\":1}"},{"type":"tool-input-end","id":"call_u"},{"type":"tool-call","toolCallId":"call_u","toolName":"nope","input":"{\"a\":1}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_bad_json",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_b\",\"function\":{\"name\":\"read\",\"arguments\":\"{bad\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"call_b","toolName":"read","dynamic":false},{"type":"tool-input-delta","id":"call_b","delta":"{bad"},{"type":"tool-input-end","id":"call_b"},{"type":"tool-call","toolCallId":"call_b","toolName":"read","input":"{bad","dynamic":true,"invalid":true,"error":{"name":"AI_InvalidToolInputError","message":"Invalid input for tool read: JSON parsing failed: Text: {bad.\nError message: JSON Parse error: Expected '}'","toolName":"read","toolInput":"{bad","cause":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {bad.\nError message: JSON Parse error: Expected '}'","text":"{bad","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}}},{"type":"tool-error","toolCallId":"call_b","toolName":"read","input":"{bad","error":"Invalid input for tool read: JSON parsing failed: Text: {bad.\nError message: JSON Parse error: Expected '}'","dynamic":true},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"call_b","toolName":"read"},{"type":"tool-input-delta","id":"call_b","delta":"{bad"},{"type":"tool-input-end","id":"call_b"},{"type":"tool-call","toolCallId":"call_b","toolName":"read","input":"{bad"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_empty_args",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_e\",\"function\":{\"name\":\"read\",\"arguments\":\"\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"call_e","toolName":"read","dynamic":false},{"type":"tool-input-end","id":"call_e"},{"type":"tool-call","toolCallId":"call_e","toolName":"read","input":{}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"call_e","toolName":"read"},{"type":"tool-input-end","id":"call_e"},{"type":"tool-call","toolCallId":"call_e","toolName":"read","input":""},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "tool_execute_and_approval",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"run":{"description":"Run","inputSchema":{"type":"object"},"execute":{"ok":true,"n":2}},"fail":{"description":"Fail","inputSchema":{"type":"object"},"executeError":"tool failed"},"ask":{"description":"Ask","inputSchema":{"type":"object"},"needsApproval":true}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c_run\",\"function\":{\"name\":\"run\",\"arguments\":\"{}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"c_fail\",\"function\":{\"name\":\"fail\",\"arguments\":\"{}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":2,\"id\":\"c_ask\",\"function\":{\"name\":\"ask\",\"arguments\":\"{\\\"q\\\":1}\"}}]},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"c_run","toolName":"run","dynamic":false},{"type":"tool-input-delta","id":"c_run","delta":"{}"},{"type":"tool-input-start","id":"c_fail","toolName":"fail","dynamic":false},{"type":"tool-input-delta","id":"c_fail","delta":"{}"},{"type":"tool-input-start","id":"c_ask","toolName":"ask","dynamic":false},{"type":"tool-input-delta","id":"c_ask","delta":"{\"q\":1}"},{"type":"tool-input-end","id":"c_run"},{"type":"tool-call","toolCallId":"c_run","toolName":"run","input":{}},{"type":"tool-input-end","id":"c_fail"},{"type":"tool-result","toolCallId":"c_run","toolName":"run","input":{},"output":{"ok":true,"n":2},"dynamic":false},{"type":"tool-call","toolCallId":"c_fail","toolName":"fail","input":{}},{"type":"tool-input-end","id":"c_ask"},{"type":"tool-error","toolCallId":"c_fail","toolName":"fail","input":{},"error":{"name":"Error","message":"tool failed"},"dynamic":false},{"type":"tool-call","toolCallId":"c_ask","toolName":"ask","input":{"q":1}},{"type":"tool-approval-request","approvalId":"id-3","toolCall":{"type":"tool-call","toolCallId":"c_ask","toolName":"ask","input":{"q":1}}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_calls","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"","reasoning":[],"finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[{"type":"tool-call","toolCallId":"c_run","toolName":"run","input":{}},{"type":"tool-call","toolCallId":"c_fail","toolName":"fail","input":{}},{"type":"tool-call","toolCallId":"c_ask","toolName":"ask","input":{"q":1}}],"toolResults":[{"type":"tool-result","toolCallId":"c_run","toolName":"run","input":{},"output":{"ok":true,"n":2},"dynamic":false}],"providerMetadata":{"mock":{}},"warnings":[],"request":{"body":"$body"},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"run\",\"description\":\"Run\",\"parameters\":{\"type\":\"object\"}}},{\"type\":\"function\",\"function\":{\"name\":\"fail\",\"description\":\"Fail\",\"parameters\":{\"type\":\"object\"}}},{\"type\":\"function\",\"function\":{\"name\":\"ask\",\"description\":\"Ask\",\"parameters\":{\"type\":\"object\"}}}],\"tool_choice\":\"auto\",\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"tool-input-start","id":"c_run","toolName":"run"},{"type":"tool-input-delta","id":"c_run","delta":"{}"},{"type":"tool-input-start","id":"c_fail","toolName":"fail"},{"type":"tool-input-delta","id":"c_fail","delta":"{}"},{"type":"tool-input-start","id":"c_ask","toolName":"ask"},{"type":"tool-input-delta","id":"c_ask","delta":"{\"q\":1}"},{"type":"tool-input-end","id":"c_run"},{"type":"tool-call","toolCallId":"c_run","toolName":"run","input":"{}"},{"type":"tool-input-end","id":"c_fail"},{"type":"tool-call","toolCallId":"c_fail","toolName":"fail","input":"{}"},{"type":"tool-input-end","id":"c_ask"},{"type":"tool-call","toolCallId":"c_ask","toolName":"ask","input":"{\"q\":1}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
    (
        "include_request_body_false",
        r#"{"mode":"stream","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"experimental_include":{"requestBody":false}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"data: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3,\"total_tokens\":13}}\n\ndata: [DONE]\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{},"warnings":[]},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","text":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"mock":{}},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"ok","reasoning":[],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"providerMetadata":{"mock":{}},"warnings":[],"request":{},"response":{"id":"c1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"m","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"stream\":true,\"stream_options\":{\"include_usage\":true}}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"c1","modelId":"m","timestamp":"2023-11-14T22:13:20.000Z"},{"type":"text-start","id":"txt-0"},{"type":"text-delta","id":"txt-0","delta":"ok"},{"type":"text-end","id":"txt-0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}},"providerMetadata":{"mock":{}}}]}"#,
    ),
];

/// `./x js lanes/m1/probe_compat.mjs generate`
const GENERATE_CASES: &[(&str, &str, &str)] = &[
    (
        "gen_text",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"chatcmpl-9\",\"object\":\"chat.completion\",\"created\":1700000001,\"model\":\"mock-model-0613\",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":\"Hello!\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2,\"total_tokens\":7}}","split":0}]}"#,
        r#"{"result":{"text":"Hello!","reasoning":[],"content":[{"type":"text","text":"Hello!"}],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"raw":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"chatcmpl-9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"mock-model-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"chatcmpl-9","object":"chat.completion","created":1700000001,"model":"mock-model-0613","choices":[{"index":0,"message":{"role":"assistant","content":"Hello!"},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7}}},"output":"Hello!"},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerCall":{"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"Hello!"}],"finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0},"outputTokens":{"total":2,"text":2,"reasoning":0},"raw":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"chatcmpl-9","modelId":"mock-model-0613","timestamp":"2023-11-14T22:13:21.000Z","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"chatcmpl-9","object":"chat.completion","created":1700000001,"model":"mock-model-0613","choices":[{"index":0,"message":{"role":"assistant","content":"Hello!"},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7}}},"warnings":[]}}"#,
    ),
    (
        "gen_reasoning_tools",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"chatcmpl-10\",\"created\":1700000002,\"model\":\"mock-model\",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":null,\"reasoning_content\":\"need files\",\"tool_calls\":[{\"id\":\"call_r\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"a\\\"}\"}},{\"id\":\"call_w\",\"type\":\"function\",\"function\":{\"name\":\"write\",\"arguments\":\"{\\\"x\\\":2}\"},\"extra_content\":{\"google\":{\"thought_signature\":\"ts\"}}}]},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":20,\"total_tokens\":70,\"prompt_tokens_details\":{\"cached_tokens\":30},\"completion_tokens_details\":{\"reasoning_tokens\":5,\"accepted_prediction_tokens\":2,\"rejected_prediction_tokens\":1}}}","split":0}]}"#,
        r#"{"result":{"text":"","reasoningText":"need files","reasoning":[{"type":"reasoning","text":"need files"}],"content":[{"type":"reasoning","text":"need files"},{"type":"tool-call","toolCallId":"call_r","toolName":"read","input":{"path":"a"}},{"type":"tool-call","toolCallId":"call_w","toolName":"write","input":{"x":2},"providerMetadata":{"mock":{"thoughtSignature":"ts"}}}],"finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokens":50,"inputTokenDetails":{"noCacheTokens":20,"cacheReadTokens":30},"outputTokens":20,"outputTokenDetails":{"textTokens":15,"reasoningTokens":5},"totalTokens":70,"raw":{"prompt_tokens":50,"completion_tokens":20,"total_tokens":70,"prompt_tokens_details":{"cached_tokens":30},"completion_tokens_details":{"reasoning_tokens":5,"accepted_prediction_tokens":2,"rejected_prediction_tokens":1}},"reasoningTokens":5,"cachedInputTokens":30},"totalUsage":{"inputTokens":50,"inputTokenDetails":{"noCacheTokens":20,"cacheReadTokens":30},"outputTokens":20,"outputTokenDetails":{"textTokens":15,"reasoningTokens":5},"totalTokens":70,"reasoningTokens":5,"cachedInputTokens":30},"toolCalls":[{"type":"tool-call","toolCallId":"call_r","toolName":"read","input":{"path":"a"}},{"type":"tool-call","toolCallId":"call_w","toolName":"write","input":{"x":2},"providerMetadata":{"mock":{"thoughtSignature":"ts"}}}],"toolResults":[],"warnings":[],"providerMetadata":{"mock":{"acceptedPredictionTokens":2,"rejectedPredictionTokens":1}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\"}"},"response":{"id":"chatcmpl-10","timestamp":"2023-11-14T22:13:22.000Z","modelId":"mock-model","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"chatcmpl-10","created":1700000002,"model":"mock-model","choices":[{"index":0,"message":{"role":"assistant","content":null,"reasoning_content":"need files","tool_calls":[{"id":"call_r","type":"function","function":{"name":"read","arguments":"{\"path\":\"a\"}"}},{"id":"call_w","type":"function","function":{"name":"write","arguments":"{\"x\":2}"},"extra_content":{"google":{"thought_signature":"ts"}}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":50,"completion_tokens":20,"total_tokens":70,"prompt_tokens_details":{"cached_tokens":30},"completion_tokens_details":{"reasoning_tokens":5,"accepted_prediction_tokens":2,"rejected_prediction_tokens":1}}}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\"}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"reasoning","text":"need files"},{"type":"tool-call","toolCallId":"call_r","toolName":"read","input":"{\"path\":\"a\"}"},{"type":"tool-call","toolCallId":"call_w","toolName":"write","input":"{\"x\":2}","providerMetadata":{"mock":{"thoughtSignature":"ts"}}}],"finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{"total":50,"noCache":20,"cacheRead":30},"outputTokens":{"total":20,"text":15,"reasoning":5},"raw":{"prompt_tokens":50,"completion_tokens":20,"total_tokens":70,"prompt_tokens_details":{"cached_tokens":30},"completion_tokens_details":{"reasoning_tokens":5,"accepted_prediction_tokens":2,"rejected_prediction_tokens":1}}},"providerMetadata":{"mock":{"acceptedPredictionTokens":2,"rejectedPredictionTokens":1}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}}},{\"type\":\"function\",\"function\":{\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}}],\"tool_choice\":\"auto\"}"},"response":{"id":"chatcmpl-10","modelId":"mock-model","timestamp":"2023-11-14T22:13:22.000Z","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"chatcmpl-10","created":1700000002,"model":"mock-model","choices":[{"index":0,"message":{"role":"assistant","content":null,"reasoning_content":"need files","tool_calls":[{"id":"call_r","type":"function","function":{"name":"read","arguments":"{\"path\":\"a\"}"}},{"id":"call_w","type":"function","function":{"name":"write","arguments":"{\"x\":2}"},"extra_content":{"google":{"thought_signature":"ts"}}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":50,"completion_tokens":20,"total_tokens":70,"prompt_tokens_details":{"cached_tokens":30},"completion_tokens_details":{"reasoning_tokens":5,"accepted_prediction_tokens":2,"rejected_prediction_tokens":1}}}},"warnings":[]}}"#,
    ),
    (
        "gen_no_usage_no_id",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":\"\"},\"finish_reason\":null}]}","split":0}]}"#,
        r#"{"result":{"text":"","reasoning":[],"content":[],"finishReason":"other","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":""},"finish_reason":null}]}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[],"finishReason":{"unified":"other"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":""},"finish_reason":null}]}},"warnings":[]}}"#,
    ),
    (
        "gen_http_400",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":400,"statusText":"Bad Request","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"error\":{\"message\":\"Context too long\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}}","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Context too long","statusCode":400,"isRetryable":false,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"error\":{\"message\":\"Context too long\",\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\"}}","data":{"error":{"message":"Context too long","type":"invalid_request_error","code":"context_length_exceeded"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_invalid_json_response",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\": [","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Invalid JSON response","statusCode":200,"isRetryable":false,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"choices\": [","cause":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {\"choices\": [.\nError message: JSON Parse error: Unexpected EOF","text":"{\"choices\": [","cause":{"name":"SyntaxError","message":"JSON Parse error: Unexpected EOF"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_schema_mismatch_response",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":5}}]}","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Invalid JSON response","statusCode":200,"isRetryable":false,"url":"http://127.0.0.1:9/v1/chat/completions","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"choices\":[{\"message\":{\"content\":5}}]}","cause":{"name":"AI_TypeValidationError","message":"Type validation failed: Value: {\"choices\":[{\"message\":{\"content\":5}}]}.\nError message: [\n  {\n    \"expected\": \"string\",\n    \"code\": \"invalid_type\",\n    \"path\": [\n      \"choices\",\n      0,\n      \"message\",\n      \"content\"\n    ],\n    \"message\": \"Invalid input: expected string, received number\"\n  }\n]","value":{"choices":[{"message":{"content":5}}]},"cause":{"name":"ZodError","message":"[\n  {\n    \"expected\": \"string\",\n    \"code\": \"invalid_type\",\n    \"path\": [\n      \"choices\",\n      0,\n      \"message\",\n      \"content\"\n    ],\n    \"message\": \"Invalid input: expected string, received number\"\n  }\n]"}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_429_then_ok",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":429,"statusText":"Too Many Requests","headers":{"retry-after":"0.001"},"body":"","split":0},{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"x\",\"created\":1,\"model\":\"m\",\"choices\":[{\"message\":{\"content\":\"late\"},\"finish_reason\":\"stop\"}]}","split":0}]}"#,
        r#"{"result":{"text":"late","reasoning":[],"content":[{"type":"text","text":"late"}],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"x","timestamp":"1970-01-01T00:00:01.000Z","modelId":"m","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"x","created":1,"model":"m","choices":[{"message":{"content":"late"},"finish_reason":"stop"}]}},"output":"late"},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}},{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"text","text":"late"}],"finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"x","modelId":"m","timestamp":"1970-01-01T00:00:01.000Z","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"x","created":1,"model":"m","choices":[{"message":{"content":"late"},"finish_reason":"stop"}]}},"warnings":[]}}"#,
    ),
    (
        "gen_output_object_structured",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":true,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"output":{"schema":{"type":"object","properties":{"a":{"type":"number"}},"required":["a"]}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":\"{\\\"a\\\":1}\"},\"finish_reason\":\"stop\"}]}","split":0}]}"#,
        r#"{"result":{"text":"{\"a\":1}","reasoning":[],"content":[{"type":"text","text":"{\"a\":1}"}],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_schema\",\"json_schema\":{\"schema\":{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"number\"}},\"required\":[\"a\"]},\"strict\":true,\"name\":\"response\"}},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"{\"a\":1}"},"finish_reason":"stop"}]}},"output":{"a":1}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_schema\",\"json_schema\":{\"schema\":{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"number\"}},\"required\":[\"a\"]},\"strict\":true,\"name\":\"response\"}},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerCall":{"responseFormat":{"type":"json","schema":{"type":"object","properties":{"a":{"type":"number"}},"required":["a"]}},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"{\"a\":1}"}],"finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_schema\",\"json_schema\":{\"schema\":{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"number\"}},\"required\":[\"a\"]},\"strict\":true,\"name\":\"response\"}},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"{\"a\":1}"},"finish_reason":"stop"}]}},"warnings":[]}}"#,
    ),
    (
        "gen_output_object_json_mode",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"output":{"schema":{"type":"object","properties":{"a":{"type":"number"}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":\"{\\\"a\\\":2}\"},\"finish_reason\":\"stop\"}]}","split":0}]}"#,
        r#"{"result":{"text":"{\"a\":2}","reasoning":[],"content":[{"type":"text","text":"{\"a\":2}"}],"finishReason":"stop","rawFinishReason":"stop","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"warnings":[{"type":"unsupported","feature":"responseFormat","details":"JSON response format schema is only supported with structuredOutputs"}],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"{\"a\":2}"},"finish_reason":"stop"}]}},"output":{"a":2}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerCall":{"responseFormat":{"type":"json","schema":{"type":"object","properties":{"a":{"type":"number"}}}},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"{\"a\":2}"}],"finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"{\"a\":2}"},"finish_reason":"stop"}]}},"warnings":[{"type":"unsupported","feature":"responseFormat","details":"JSON response format schema is only supported with structuredOutputs"}]}}"#,
    ),
    (
        "gen_output_object_not_json",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"output":{"schema":{"type":"object"}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":\"not json\"},\"finish_reason\":\"stop\"}]}","split":0}]}"#,
        r#"{"thrown":{"name":"AI_NoObjectGeneratedError","message":"No object generated: could not parse the response.","text":"not json","cause":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: not json.\nError message: JSON Parse error: Unexpected identifier \"not\"","text":"not json","cause":{"name":"SyntaxError","message":"JSON Parse error: Unexpected identifier \"not\""}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"text","text":"not json"}],"finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"not json"},"finish_reason":"stop"}]}},"warnings":[{"type":"unsupported","feature":"responseFormat","details":"JSON response format schema is only supported with structuredOutputs"}]}}"#,
    ),
    (
        "gen_output_object_length",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"output":{"schema":{"type":"object"}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":\"{\\\"a\\\"\"},\"finish_reason\":\"length\"}]}","split":0}]}"#,
        r#"{"result":{"text":"{\"a\"","reasoning":[],"content":[{"type":"text","text":"{\"a\""}],"finishReason":"length","rawFinishReason":"length","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"warnings":[{"type":"unsupported","feature":"responseFormat","details":"JSON response format schema is only supported with structuredOutputs"}],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"{\"a\""},"finish_reason":"length"}]}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"text","text":"{\"a\""}],"finishReason":{"unified":"length","raw":"length"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"response_format\":{\"type\":\"json_object\"},\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}]}"},"response":{"headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"{\"a\""},"finish_reason":"length"}]}},"warnings":[{"type":"unsupported","feature":"responseFormat","details":"JSON response format schema is only supported with structuredOutputs"}]}}"#,
    ),
    (
        "gen_execute_tool",
        r#"{"mode":"generate","provider":{"name":"mock","baseURL":"http://127.0.0.1:9/v1/","apiKey":"sk-test","includeUsage":true,"supportsStructuredOutputs":false,"headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"run":{"description":"Run","inputSchema":{"type":"object"},"execute":"done"}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"choices\":[{\"message\":{\"content\":\"running\",\"tool_calls\":[{\"id\":\"c1\",\"function\":{\"name\":\"run\",\"arguments\":\"{\\\"a\\\":1}\"}}]},\"finish_reason\":\"tool_calls\"}]}","split":0}]}"#,
        r#"{"result":{"text":"running","reasoning":[],"content":[{"type":"text","text":"running"},{"type":"tool-call","toolCallId":"c1","toolName":"run","input":{"a":1}},{"type":"tool-result","toolCallId":"c1","toolName":"run","input":{"a":1},"output":"done","dynamic":false}],"finishReason":"tool-calls","rawFinishReason":"tool_calls","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[{"type":"tool-call","toolCallId":"c1","toolName":"run","input":{"a":1}}],"toolResults":[{"type":"tool-result","toolCallId":"c1","toolName":"run","input":{"a":1},"output":"done","dynamic":false}],"warnings":[],"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"run\",\"description\":\"Run\",\"parameters\":{\"type\":\"object\"}}}],\"tool_choice\":\"auto\"}"},"response":{"id":"id-0","timestamp":"$now","modelId":"mock-model","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"running","tool_calls":[{"id":"c1","function":{"name":"run","arguments":"{\"a\":1}"}}]},"finish_reason":"tool_calls"}]}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/chat/completions","method":"POST","body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"run\",\"description\":\"Run\",\"parameters\":{\"type\":\"object\"}}}],\"tool_choice\":\"auto\"}","headers":{"authorization":"Bearer sk-test","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.39 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"text","text":"running"},{"type":"tool-call","toolCallId":"c1","toolName":"run","input":"{\"a\":1}"}],"finishReason":{"unified":"tool-calls","raw":"tool_calls"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"mock":{}},"request":{"body":"{\"model\":\"mock-model\",\"messages\":[{\"role\":\"user\",\"content\":\"Hi\"}],\"tools\":[{\"type\":\"function\",\"function\":{\"name\":\"run\",\"description\":\"Run\",\"parameters\":{\"type\":\"object\"}}}],\"tool_choice\":\"auto\"}"},"response":{"headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"choices":[{"message":{"content":"running","tool_calls":[{"id":"c1","function":{"name":"run","arguments":"{\"a\":1}"}}]},"finish_reason":"tool_calls"}]}},"warnings":[]}}"#,
    ),
];
