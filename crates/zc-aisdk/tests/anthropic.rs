//! Differential tests of `stream_text` / `generate_text` over the Anthropic messages provider
//! against the real AI SDK (`ai` 6.0.193, `@ai-sdk/anthropic` 3.0.81 with ZCodium's patch).
//!
//! Every case row was printed by `lanes/m1/probe_anthropic.mjs` (`./x js
//! lanes/m1/probe_anthropic.mjs stream|generate`): the input JSON (model id, provider settings,
//! call options, canned HTTP responses cut at the same byte boundaries) and what the SDK did
//! (the recorded HTTP requests, the provider-level call options and stream parts, the
//! `fullStream` parts, the aggregates or the `generateText` result). The runner is the one of
//! `tests/stream_text.rs` with the Anthropic provider in `setup()`; the conventions are the
//! probe's: `"$now"`, `"$body"`, default headers omitted, `{"$pending":true}`.
//!
//! Documented difference that the comparison normalizes: in `abort_mid_stream` the worker
//! thread has read one provider part more than the pull-driven SDK when the abort arrives (the
//! `fullStream` parts and aggregates still match), so its provider parts are not compared.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_aisdk::anthropic_messages::AnthropicMessagesLanguageModel;
use zc_aisdk::anthropic_provider::{AnthropicProviderSettings, create_anthropic_with_env};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_aisdk::generate_text::{
    GenerateTextOptions, GenerateTextResult, Include, StepResult, generate_text, request_json,
};
use zc_aisdk::output::Output;
use zc_aisdk::prompt::{CallSettings, ModelMessage, SystemPrompt};
use zc_aisdk::stream_text::{Settled, StreamTextOptions, StreamTextOutcome, stream_text};
use zc_aisdk::tools::{ToolKind, ToolSet, tool};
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
/// The reason of `AbortController.abort()` under bun.
const ABORT_REASON: &str = "The operation was aborted.";
/// The headers of a request without call headers and betas (`DEFAULT_HEADERS` of the probe).
const DEFAULT_HEADERS: &[(&str, &str)] = &[
    ("anthropic-version", "2023-06-01"),
    ("content-type", "application/json"),
    ("x-api-key", "test-key"),
    ("x-provider", "p1"),
];
/// Cases whose provider parts differ by design (the worker thread reads ahead).
const PROVIDER_PARTS_NOT_COMPARED: &[&str] = &["abort_mid_stream"];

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

struct Recorder {
    inner: AnthropicMessagesLanguageModel,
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

fn headers_json(headers: &[(String, String)]) -> Value {
    Value::Object(headers.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
}

fn generate_result_json(result: &GenerateResult) -> Value {
    let mut response = Map::new();
    if let Some(id) = &result.response.metadata.id {
        response.insert("id".into(), json!(id));
    }
    if let Some(model) = &result.response.metadata.model_id {
        response.insert("modelId".into(), json!(model));
    }
    if let Some(headers) = &result.response.headers {
        response.insert("headers".into(), headers_json(headers));
    }
    if let Some(body) = &result.response.body {
        response.insert("body".into(), body.clone());
    }
    let mut out = Map::new();
    let to = |v: Value| v;
    out.insert(
        "content".into(),
        to(serde_json::to_value(&result.content).expect("serializes")),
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
        *self.call.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(serde_json::to_value(&options).expect("serializes"));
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
        *self.call.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(serde_json::to_value(&options).expect("serializes"));
        self.parts.lock().unwrap_or_else(|p| p.into_inner()).clear();
        let result = self.inner.do_stream(options, cancel)?;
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

fn header_list(value: Option<&Value>) -> Option<HeaderList> {
    let map = value?.as_object()?;
    Some(
        map.iter()
            .map(|(k, v)| (k.clone(), v.as_str().map(str::to_string)))
            .collect(),
    )
}

fn canned(response: &Value) -> Canned {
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
        error_after_reads: None,
        error: None,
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
        if let Some(id) = def.get("provider").and_then(Value::as_str) {
            t = tool(None, json!({}));
            t.kind = ToolKind::Provider {
                id: id.to_string(),
                args: def["args"].as_object().cloned().unwrap_or_default(),
            };
        }
        t.strict = def.get("strict").and_then(Value::as_bool);
        t.provider_options = def["providerOptions"].as_object().cloned();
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

fn setup(input: &Value) -> (Arc<Recorder>, Arc<CannedFetch>) {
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
    let settings = AnthropicProviderSettings {
        base_url: provider["baseURL"].as_str().map(str::to_string),
        api_key: provider["apiKey"].as_str().map(str::to_string),
        headers: header_list(provider.get("headers")),
        fetch: Some(shared),
        generate_id: Some(counting_id_generator("src-")),
        runtime_user_agent: Some(RUNTIME_UA.into()),
        ..Default::default()
    };
    let inner = create_anthropic_with_env(settings, |_| None)
        .expect("valid settings")
        .language_model(input["model"].as_str().unwrap_or("mock-model"));
    let model = Arc::new(Recorder {
        inner,
        call: Mutex::new(None),
        parts: Arc::new(Mutex::new(Vec::new())),
        result: Mutex::new(None),
    });
    (model, fetch)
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

fn run(input: &Value) -> (Value, Vec<zc_aisdk::fetch::FetchRequest>) {
    let (model, fetch) = setup(input);
    let call = &input["call"];
    let clock: Arc<dyn Clock> = Arc::new(TestClock(SystemClock::new()));
    let mut expect = Map::new();
    let system = call["system"]
        .as_str()
        .map(|s| SystemPrompt::Text(s.into()));
    if input["mode"] == "stream" {
        let mut options = StreamTextOptions::new(model.clone(), messages(call));
        options.system = system;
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
        options.system = system;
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
    let call_json = model.call.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(call) = &call_json {
        expect.insert("providerCall".into(), call.clone());
    }
    if input["mode"] == "stream" && call_json.is_some() {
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
static NODES_TEXTS: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
    let rows: Vec<_> = include_str!("../../../lanes/t23/engine_errors_probe.out")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
        .filter(|row| row["file"] == "crates/zc-aisdk/tests/anthropic.rs")
        .map(|row| {
            let text = |key: &str| row[key].as_str().expect("a text").to_string();
            (text("input"), text("text"))
        })
        .collect();
    assert_eq!(rows.len(), 2);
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
        if PROVIDER_PARTS_NOT_COMPARED.contains(&name) && key == "providerParts" {
            continue;
        }
        let want = normalize(want, body.as_deref());
        let got = normalize(actual.get(key).unwrap_or(&Value::Null), body.as_deref());
        if !zc_json::merge::deep_equal(&want, &got) {
            failures.push(format!(
                "{name}: {key} differs\n{}",
                difference(&want, &got)
            ));
        }
    }
    failures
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
fn anthropic_stream_cases_match_the_sdk() {
    check_all(STREAM_CASES);
    assert_eq!(
        STREAM_CASES.len(),
        25,
        "every stream case of the probe is replayed"
    );
}

#[test]
fn anthropic_generate_cases_match_the_sdk() {
    check_all(GENERATE_CASES);
    assert_eq!(
        GENERATE_CASES.len(),
        7,
        "every generate case of the probe is replayed"
    );
}

/// `./x js lanes/m1/probe_anthropic.mjs stream`
const STREAM_CASES: &[(&str, &str, &str)] = &[
    (
        "text_basic",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: ping\ndata: {\"type\":\"ping\"}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"lo w\u00f6rld \ud834\udd1e\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"Hel"},{"type":"text-delta","id":"0","text":"lo w\u00f6rld \ud834\udd1e"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"aggregate":{"text":"Hello w\u00f6rld \ud834\udd1e","reasoning":[],"finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"warnings":[],"request":{"body":"$body"},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerCall":{"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"Hel"},{"type":"text-delta","id":"0","delta":"lo w\u00f6rld \ud834\udd1e"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "thinking_signature_redacted",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxOutputTokens":1000,"temperature":0.5,"topK":3,"providerOptions":{"anthropic":{"thinking":{"type":"enabled","budgetTokens":2048}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Let me\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\" think\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-abc\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"opaque-data\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"Answer\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":20}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":11}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[{"type":"unsupported","feature":"temperature","details":"temperature is not supported when thinking is enabled"},{"type":"unsupported","feature":"topK","details":"topK is not supported when thinking is enabled"}]},{"type":"reasoning-start","id":"0"},{"type":"reasoning-delta","id":"0","text":"Let me"},{"type":"reasoning-delta","id":"0","text":" think"},{"type":"reasoning-delta","id":"0","text":"","providerMetadata":{"anthropic":{"signature":"sig-abc"}}},{"type":"reasoning-end","id":"0"},{"type":"reasoning-start","id":"1","providerMetadata":{"anthropic":{"redactedData":"opaque-data"}}},{"type":"reasoning-end","id":"1"},{"type":"text-start","id":"2"},{"type":"text-delta","id":"2","text":"Answer"},{"type":"text-end","id":"2"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":20,"outputTokenDetails":{},"totalTokens":30,"raw":{"input_tokens":10,"output_tokens":20},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":20},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":20,"outputTokenDetails":{},"totalTokens":30,"cachedInputTokens":0}}],"aggregate":{"text":"Answer","reasoning":[{"type":"reasoning","text":"Let me think","providerMetadata":{"anthropic":{"signature":"sig-abc"}}},{"type":"reasoning","text":"","providerMetadata":{"anthropic":{"redactedData":"opaque-data"}}}],"finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":20,"outputTokenDetails":{},"totalTokens":30,"raw":{"input_tokens":10,"output_tokens":20},"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":20,"outputTokenDetails":{},"totalTokens":30,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":20},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"warnings":[{"type":"unsupported","feature":"temperature","details":"temperature is not supported when thinking is enabled"},{"type":"unsupported","feature":"topK","details":"topK is not supported when thinking is enabled"}],"request":{"body":"$body"},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":3048,\"thinking\":{\"type\":\"enabled\",\"budget_tokens\":2048},\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[{"type":"unsupported","feature":"temperature","details":"temperature is not supported when thinking is enabled"},{"type":"unsupported","feature":"topK","details":"topK is not supported when thinking is enabled"}]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"reasoning-start","id":"0"},{"type":"reasoning-delta","id":"0","delta":"Let me"},{"type":"reasoning-delta","id":"0","delta":" think"},{"type":"reasoning-delta","id":"0","delta":"","providerMetadata":{"anthropic":{"signature":"sig-abc"}}},{"type":"reasoning-end","id":"0"},{"type":"reasoning-start","id":"1","providerMetadata":{"anthropic":{"redactedData":"opaque-data"}}},{"type":"reasoning-end","id":"1"},{"type":"text-start","id":"2"},{"type":"text-delta","id":"2","delta":"Answer"},{"type":"text-end","id":"2"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":20},"raw":{"input_tokens":10,"output_tokens":20}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":20},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "thinking_without_budget",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"providerOptions":{"anthropic":{"thinking":{"type":"enabled"},"sendReasoning":false}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[{"type":"compatibility","feature":"extended thinking","details":"thinking budget is required when thinking is enabled. using default budget of 1024 tokens."}]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"ok"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":5120,\"thinking\":{\"type\":\"enabled\",\"budget_tokens\":1024},\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[{"type":"compatibility","feature":"extended thinking","details":"thinking budget is required when thinking is enabled. using default budget of 1024 tokens."}]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"ok"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "tool_one",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"get_weather":{"description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"get_weather\",\"input\":{}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"city\\\":\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"Paris\\\"}\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":5}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"toolu_1","toolName":"get_weather","dynamic":false},{"type":"tool-input-delta","id":"toolu_1","delta":"{\"city\":"},{"type":"tool-input-delta","id":"toolu_1","delta":"\"Paris\"}"},{"type":"tool-input-end","id":"toolu_1"},{"type":"tool-call","toolCallId":"toolu_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_use","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_use","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"name\":\"get_weather\",\"description\":\"Get the weather\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}},\"required\":[\"city\"],\"additionalProperties\":false},\"eager_input_streaming\":true}],\"tool_choice\":{\"type\":\"auto\"},\"stream\":true}"}],"providerCall":{"tools":[{"type":"function","name":"get_weather","description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}],"toolChoice":{"type":"auto"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"tool-input-start","id":"toolu_1","toolName":"get_weather"},{"type":"tool-input-delta","id":"toolu_1","delta":"{\"city\":"},{"type":"tool-input-delta","id":"toolu_1","delta":"\"Paris\"}"},{"type":"tool-input-end","id":"toolu_1"},{"type":"tool-call","toolCallId":"toolu_1","toolName":"get_weather","input":"{\"city\":\"Paris\"}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_use"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "tool_parallel",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Let me check.\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_a\",\"name\":\"read\",\"input\":{}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"a\\\"}\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_b\",\"name\":\"write\",\"input\":{}}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":3}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"Let me check."},{"type":"text-end","id":"0"},{"type":"tool-input-start","id":"toolu_a","toolName":"read","dynamic":false},{"type":"tool-input-delta","id":"toolu_a","delta":"{\"path\":\"a\"}"},{"type":"tool-input-end","id":"toolu_a"},{"type":"tool-call","toolCallId":"toolu_a","toolName":"read","input":{"path":"a"}},{"type":"tool-input-start","id":"toolu_b","toolName":"write","dynamic":false},{"type":"tool-input-end","id":"toolu_b"},{"type":"tool-call","toolCallId":"toolu_b","toolName":"write","input":{}},{"type":"finish-step","finishReason":"tool-calls","rawFinishReason":"tool_use","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","rawFinishReason":"tool_use","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"aggregate":{"text":"Let me check.","reasoning":[],"finishReason":"tool-calls","rawFinishReason":"tool_use","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0},"toolCalls":[{"type":"tool-call","toolCallId":"toolu_a","toolName":"read","input":{"path":"a"}},{"type":"tool-call","toolCallId":"toolu_b","toolName":"write","input":{}}],"toolResults":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"warnings":[],"request":{"body":"$body"},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"name\":\"read\",\"description\":\"Read a file\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}},\"eager_input_streaming\":true},{\"name\":\"write\",\"description\":\"Write\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}},\"eager_input_streaming\":true}],\"tool_choice\":{\"type\":\"auto\"},\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"Let me check."},{"type":"text-end","id":"0"},{"type":"tool-input-start","id":"toolu_a","toolName":"read"},{"type":"tool-input-delta","id":"toolu_a","delta":"{\"path\":\"a\"}"},{"type":"tool-input-end","id":"toolu_a"},{"type":"tool-call","toolCallId":"toolu_a","toolName":"read","input":"{\"path\":\"a\"}"},{"type":"tool-input-start","id":"toolu_b","toolName":"write"},{"type":"tool-input-end","id":"toolu_b"},{"type":"tool-call","toolCallId":"toolu_b","toolName":"write","input":"{}"},{"type":"finish","finishReason":{"unified":"tool-calls","raw":"tool_use"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "usage_cache_tokens",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":12,\"cache_creation_input_tokens\":100,\"cache_read_input_tokens\":50,\"output_tokens\":1,\"service_tier\":\"standard\"}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"cached\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":9,\"cache_read_input_tokens\":60}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"cached"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"length","rawFinishReason":"max_tokens","usage":{"inputTokens":172,"inputTokenDetails":{"noCacheTokens":12,"cacheReadTokens":60,"cacheWriteTokens":100},"outputTokens":9,"outputTokenDetails":{},"totalTokens":181,"raw":{"input_tokens":12,"cache_creation_input_tokens":100,"cache_read_input_tokens":60,"output_tokens":9,"service_tier":"standard"},"cachedInputTokens":60},"providerMetadata":{"anthropic":{"usage":{"input_tokens":12,"cache_creation_input_tokens":100,"cache_read_input_tokens":60,"output_tokens":9,"service_tier":"standard"},"cacheCreationInputTokens":100,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"length","rawFinishReason":"max_tokens","totalUsage":{"inputTokens":172,"inputTokenDetails":{"noCacheTokens":12,"cacheReadTokens":60,"cacheWriteTokens":100},"outputTokens":9,"outputTokenDetails":{},"totalTokens":181,"cachedInputTokens":60}}],"aggregate":{"text":"cached","reasoning":[],"finishReason":"length","rawFinishReason":"max_tokens","usage":{"inputTokens":172,"inputTokenDetails":{"noCacheTokens":12,"cacheReadTokens":60,"cacheWriteTokens":100},"outputTokens":9,"outputTokenDetails":{},"totalTokens":181,"raw":{"input_tokens":12,"cache_creation_input_tokens":100,"cache_read_input_tokens":60,"output_tokens":9,"service_tier":"standard"},"cachedInputTokens":60},"totalUsage":{"inputTokens":172,"inputTokenDetails":{"noCacheTokens":12,"cacheReadTokens":60,"cacheWriteTokens":100},"outputTokens":9,"outputTokenDetails":{},"totalTokens":181,"cachedInputTokens":60},"toolCalls":[],"toolResults":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":12,"cache_creation_input_tokens":100,"cache_read_input_tokens":60,"output_tokens":9,"service_tier":"standard"},"cacheCreationInputTokens":100,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"warnings":[],"request":{"body":"$body"},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"cached"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"length","raw":"max_tokens"},"usage":{"inputTokens":{"total":172,"noCache":12,"cacheRead":60,"cacheWrite":100},"outputTokens":{"total":9},"raw":{"input_tokens":12,"cache_creation_input_tokens":100,"cache_read_input_tokens":60,"output_tokens":9,"service_tier":"standard"}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":12,"cache_creation_input_tokens":100,"cache_read_input_tokens":60,"output_tokens":9,"service_tier":"standard"},"cacheCreationInputTokens":100,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "stop_sequence",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"stopSequences":["END"]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"x\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"stop_sequence\",\"stop_sequence\":\"END\"},\"usage\":{\"output_tokens\":2}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"x"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"stop_sequence","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":12,"raw":{"input_tokens":10,"output_tokens":2},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":"END","iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"stop_sequence","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":12,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"stop_sequences\":[\"END\"],\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"x"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"stop_sequence"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":2},"raw":{"input_tokens":10,"output_tokens":2}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":"END","iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "refusal_and_unknown_stop",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"no\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"no"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"content-filter","rawFinishReason":"refusal","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"content-filter","rawFinishReason":"refusal","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"no"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"content-filter","raw":"refusal"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "http_400_error",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":400,"statusText":"Bad Request","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"max_tokens: too large\"}}","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"max_tokens: too large","statusCode":400,"isRetryable":false,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","request-id":"req-1"},"responseBody":"{\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"max_tokens: too large\"}}","data":{"type":"error","error":{"type":"invalid_request_error","message":"max_tokens: too large"}}}}],"aggregate":{"text":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"reasoning":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"finishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"rawFinishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"usage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"totalUsage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolCalls":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolResults":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"providerMetadata":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"warnings":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"request":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"response":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}]}"#,
    ),
    (
        "http_529_overloaded",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":529,"statusText":"","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Overloaded","statusCode":529,"isRetryable":true,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","request-id":"req-1"},"responseBody":"{\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}","data":{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}]}"#,
    ),
    (
        "http_401_not_json",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":401,"statusText":"Unauthorized","headers":{"content-type":"text/plain"},"body":"denied","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Unauthorized","statusCode":401,"isRetryable":false,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"text/plain"},"responseBody":"denied"}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}]}"#,
    ),
    (
        "overloaded_first_event",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Overloaded","statusCode":529,"isRetryable":true,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"text/event-stream","request-id":"req-1"},"responseBody":"{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}"}}],"aggregate":{"text":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"reasoning":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"finishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"rawFinishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"usage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"totalUsage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolCalls":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolResults":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"providerMetadata":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"warnings":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"request":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"response":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}]}"#,
    ),
    (
        "api_error_first_event_raw",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0,"includeRawChunks":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"api_error\",\"message\":\"Internal\"}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Internal","statusCode":500,"isRetryable":false,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"text/event-stream","request-id":"req-1"},"responseBody":"{\"type\":\"api_error\",\"message\":\"Internal\"}"}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}]}"#,
    ),
    (
        "overloaded_mid_stream",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"par\"}}\n\nevent: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n","split":17}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"par"},{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}},{"type":"finish-step","finishReason":"error","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"error","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"aggregate":{"text":"par","reasoning":[],"finishReason":"error","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"warnings":[],"request":{"body":"$body"},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"par"},{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}]}"#,
    ),
    (
        "raw_chunks",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"includeRawChunks":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: ping\ndata: {\"type\":\"ping\"}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"r\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"raw","rawValue":{"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-test","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}}},{"type":"raw","rawValue":{"type":"ping"}},{"type":"raw","rawValue":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}},{"type":"text-start","id":"0"},{"type":"raw","rawValue":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"r"}}},{"type":"text-delta","id":"0","text":"r"},{"type":"raw","rawValue":{"type":"content_block_stop","index":0}},{"type":"text-end","id":"0"},{"type":"raw","rawValue":{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":5}}},{"type":"raw","rawValue":{"type":"message_stop"}},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"raw","rawValue":{"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-test","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}}},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"raw","rawValue":{"type":"ping"}},{"type":"raw","rawValue":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}},{"type":"text-start","id":"0"},{"type":"raw","rawValue":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"r"}}},{"type":"text-delta","id":"0","delta":"r"},{"type":"raw","rawValue":{"type":"content_block_stop","index":0}},{"type":"text-end","id":"0"},{"type":"raw","rawValue":{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":5}}},{"type":"raw","rawValue":{"type":"message_stop"}},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "malformed_chunk",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\ndata: {not json}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"a\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"error","error":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {not json}.\nError message: JSON Parse error: Expected '}'","text":"{not json}","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"a"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"error","error":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {not json}.\nError message: JSON Parse error: Expected '}'","text":"{not json}","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"a"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "web_search_provider_tool",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"web_search":{"provider":"anthropic.web_search_20260209","args":{"maxUses":8,"allowedDomains":["example.com"]}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"server_tool_use\",\"id\":\"srvtoolu_1\",\"name\":\"web_search\",\"input\":{}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"rust\\\"}\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"srvtoolu_1\",\"content\":[{\"type\":\"web_search_result\",\"url\":\"https://example.com/a\",\"title\":\"A\",\"encrypted_content\":\"enc-a\",\"page_age\":\"1 day\"},{\"type\":\"web_search_result\",\"url\":\"https://example.com/b\",\"title\":\"B\",\"encrypted_content\":\"enc-b\"}]}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"citations_delta\",\"citation\":{\"type\":\"web_search_result_location\",\"cited_text\":\"c\",\"url\":\"https://example.com/a\",\"title\":\"A\",\"encrypted_index\":\"ei\"}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"Rust is\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":30,\"server_tool_use\":{\"web_search_requests\":1}}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":23}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"srvtoolu_1","toolName":"web_search","providerExecuted":true,"dynamic":false},{"type":"tool-input-delta","id":"srvtoolu_1","delta":"{\"query\":\"rust\"}"},{"type":"tool-input-end","id":"srvtoolu_1"},{"type":"tool-call","toolCallId":"srvtoolu_1","toolName":"web_search","input":{"query":"rust"},"providerExecuted":true},{"type":"tool-result","toolCallId":"srvtoolu_1","toolName":"web_search","input":{"query":"rust"},"output":[{"url":"https://example.com/a","title":"A","pageAge":"1 day","encryptedContent":"enc-a","type":"web_search_result"},{"url":"https://example.com/b","title":"B","pageAge":null,"encryptedContent":"enc-b","type":"web_search_result"}],"providerExecuted":true},{"type":"source","sourceType":"url","id":"src-0","url":"https://example.com/a","title":"A","providerMetadata":{"anthropic":{"pageAge":"1 day"}}},{"type":"source","sourceType":"url","id":"src-1","url":"https://example.com/b","title":"B","providerMetadata":{"anthropic":{"pageAge":null}}},{"type":"text-start","id":"2"},{"type":"source","sourceType":"url","id":"src-2","url":"https://example.com/a","title":"A","providerMetadata":{"anthropic":{"citedText":"c","encryptedIndex":"ei"}}},{"type":"text-delta","id":"2","text":"Rust is"},{"type":"text-end","id":"2"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":30,"outputTokenDetails":{},"totalTokens":40,"raw":{"input_tokens":10,"output_tokens":30,"server_tool_use":{"web_search_requests":1}},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":30,"server_tool_use":{"web_search_requests":1}},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":30,"outputTokenDetails":{},"totalTokens":40,"cachedInputTokens":0}}],"aggregate":{"text":"Rust is","reasoning":[],"finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":30,"outputTokenDetails":{},"totalTokens":40,"raw":{"input_tokens":10,"output_tokens":30,"server_tool_use":{"web_search_requests":1}},"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":30,"outputTokenDetails":{},"totalTokens":40,"cachedInputTokens":0},"toolCalls":[{"type":"tool-call","toolCallId":"srvtoolu_1","toolName":"web_search","input":{"query":"rust"},"providerExecuted":true}],"toolResults":[{"type":"tool-result","toolCallId":"srvtoolu_1","toolName":"web_search","input":{"query":"rust"},"output":[{"url":"https://example.com/a","title":"A","pageAge":"1 day","encryptedContent":"enc-a","type":"web_search_result"},{"url":"https://example.com/b","title":"B","pageAge":null,"encryptedContent":"enc-b","type":"web_search_result"}],"providerExecuted":true}],"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":30,"server_tool_use":{"web_search_requests":1}},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"warnings":[],"request":{"body":"$body"},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"web_search_20260209\",\"name\":\"web_search\",\"max_uses\":8,\"allowed_domains\":[\"example.com\"]}],\"tool_choice\":{\"type\":\"auto\"},\"stream\":true}","headers":{"anthropic-beta":"code-execution-web-tools-2026-02-09","anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai-sdk/anthropic/3.0.81 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerCall":{"tools":[{"type":"provider","name":"web_search","id":"anthropic.web_search_20260209","args":{"maxUses":8,"allowedDomains":["example.com"]}}],"toolChoice":{"type":"auto"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"tool-input-start","id":"srvtoolu_1","toolName":"web_search","providerExecuted":true},{"type":"tool-input-delta","id":"srvtoolu_1","delta":"{\"query\":\"rust\"}"},{"type":"tool-input-end","id":"srvtoolu_1"},{"type":"tool-call","toolCallId":"srvtoolu_1","toolName":"web_search","input":"{\"query\":\"rust\"}","providerExecuted":true},{"type":"tool-result","toolCallId":"srvtoolu_1","toolName":"web_search","result":[{"url":"https://example.com/a","title":"A","pageAge":"1 day","encryptedContent":"enc-a","type":"web_search_result"},{"url":"https://example.com/b","title":"B","pageAge":null,"encryptedContent":"enc-b","type":"web_search_result"}]},{"type":"source","sourceType":"url","id":"src-0","url":"https://example.com/a","title":"A","providerMetadata":{"anthropic":{"pageAge":"1 day"}}},{"type":"source","sourceType":"url","id":"src-1","url":"https://example.com/b","title":"B","providerMetadata":{"anthropic":{"pageAge":null}}},{"type":"text-start","id":"2"},{"type":"source","sourceType":"url","id":"src-2","url":"https://example.com/a","title":"A","providerMetadata":{"anthropic":{"citedText":"c","encryptedIndex":"ei"}}},{"type":"text-delta","id":"2","delta":"Rust is"},{"type":"text-end","id":"2"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":30},"raw":{"input_tokens":10,"output_tokens":30,"server_tool_use":{"web_search_requests":1}}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":30,"server_tool_use":{"web_search_requests":1}},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "web_search_error_result",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"web_search":{"provider":"anthropic.web_search_20260209","args":{"maxUses":8,"allowedDomains":["example.com"]}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"server_tool_use\",\"id\":\"srvtoolu_2\",\"name\":\"web_search\",\"input\":{\"query\":\"q\"}}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"srvtoolu_2\",\"content\":{\"type\":\"web_search_tool_result_error\",\"error_code\":\"max_uses_exceeded\"}}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"tool-input-start","id":"srvtoolu_2","toolName":"web_search","providerExecuted":true,"dynamic":false},{"type":"tool-input-end","id":"srvtoolu_2"},{"type":"tool-call","toolCallId":"srvtoolu_2","toolName":"web_search","input":{"query":"q"},"providerExecuted":true},{"type":"tool-error","toolCallId":"srvtoolu_2","toolName":"web_search","input":{"query":"q"},"providerExecuted":true,"error":{"type":"web_search_tool_result_error","errorCode":"max_uses_exceeded"}},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"web_search_20260209\",\"name\":\"web_search\",\"max_uses\":8,\"allowed_domains\":[\"example.com\"]}],\"tool_choice\":{\"type\":\"auto\"},\"stream\":true}","headers":{"anthropic-beta":"code-execution-web-tools-2026-02-09","anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai-sdk/anthropic/3.0.81 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"tool-input-start","id":"srvtoolu_2","toolName":"web_search","providerExecuted":true},{"type":"tool-input-end","id":"srvtoolu_2"},{"type":"tool-call","toolCallId":"srvtoolu_2","toolName":"web_search","input":"{\"query\":\"q\"}","providerExecuted":true},{"type":"tool-result","toolCallId":"srvtoolu_2","toolName":"web_search","isError":true,"result":{"type":"web_search_tool_result_error","errorCode":"max_uses_exceeded"}},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "prompt_conversion",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"system":"System prompt","messages":[{"role":"system","content":"Cached system","providerOptions":{"anthropic":{"cacheControl":{"type":"ephemeral"}}}},{"role":"user","content":"plain"},{"role":"user","content":[{"type":"text","text":"look"},{"type":"image","image":"iVBORw0KGgoAAAANSUhEUg==","mediaType":"image/png"},{"type":"file","data":"JVBERi0xLjQ=","mediaType":"application/pdf","filename":"spec.pdf"},{"type":"file","data":"aGVsbG8gd29ybGQ=","mediaType":"text/plain"},{"type":"file","data":"AAAAGGZ0eXBtcDQy","mediaType":"video/mp4"},{"type":"text","text":"cached part","providerOptions":{"anthropic":{"cacheControl":{"type":"ephemeral","ttl":"1h"}}}}]},{"role":"assistant","content":[{"type":"reasoning","text":"thinking...","providerOptions":{"anthropic":{"signature":"sig-1"}}},{"type":"reasoning","text":"","providerOptions":{"anthropic":{"redactedData":"red-1"}}},{"type":"reasoning","text":"unsigned"},{"type":"text","text":"Calling tools"},{"type":"tool-call","toolCallId":"toolu_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"tool-call","toolCallId":"toolu_2","toolName":"get_weather","input":{"city":"Rome"}},{"type":"tool-call","toolCallId":"toolu_3","toolName":"get_weather","input":{"city":"Oslo"}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"toolu_1","toolName":"get_weather","output":{"type":"text","value":"sunny"}},{"type":"tool-result","toolCallId":"toolu_2","toolName":"get_weather","output":{"type":"json","value":{"t":21.5}}},{"type":"tool-result","toolCallId":"toolu_3","toolName":"get_weather","output":{"type":"content","value":[{"type":"text","text":"see image"},{"type":"image-data","data":"iVBORw0KGgo=","mediaType":"image/png"},{"type":"custom","providerOptions":{"anthropic":{"type":"tool-reference","toolName":"read"}}}]},"providerOptions":{"anthropic":{"cacheControl":{"type":"ephemeral"}}}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"toolu_4","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"toolu_4","toolName":"get_weather","output":{"type":"error-text","value":"boom"}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"toolu_5","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"toolu_5","toolName":"get_weather","output":{"type":"execution-denied"}}]},{"role":"user","content":"next"},{"role":"assistant","content":"prefill  "}],"allowSystemInMessages":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[{"type":"other","message":"unsupported reasoning metadata"}]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"ok"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"system\":[{\"type\":\"text\",\"text\":\"System prompt\"},{\"type\":\"text\",\"text\":\"Cached system\",\"cache_control\":{\"type\":\"ephemeral\"}}],\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"plain\"},{\"type\":\"text\",\"text\":\"look\"},{\"type\":\"image\",\"source\":{\"type\":\"base64\",\"media_type\":\"image/png\",\"data\":\"iVBORw0KGgoAAAANSUhEUg==\"}},{\"type\":\"document\",\"source\":{\"type\":\"base64\",\"media_type\":\"application/pdf\",\"data\":\"JVBERi0xLjQ=\"},\"title\":\"spec.pdf\"},{\"type\":\"document\",\"source\":{\"type\":\"text\",\"media_type\":\"text/plain\",\"data\":\"hello world\"}},{\"type\":\"video\",\"source\":{\"type\":\"base64\",\"media_type\":\"video/mp4\",\"data\":\"AAAAGGZ0eXBtcDQy\"}},{\"type\":\"text\",\"text\":\"cached part\",\"cache_control\":{\"type\":\"ephemeral\",\"ttl\":\"1h\"}}]},{\"role\":\"assistant\",\"content\":[{\"type\":\"thinking\",\"thinking\":\"thinking...\",\"signature\":\"sig-1\"},{\"type\":\"redacted_thinking\",\"data\":\"red-1\"},{\"type\":\"text\",\"text\":\"Calling tools\"},{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"get_weather\",\"input\":{\"city\":\"Paris\"}},{\"type\":\"tool_use\",\"id\":\"toolu_2\",\"name\":\"get_weather\",\"input\":{\"city\":\"Rome\"}},{\"type\":\"tool_use\",\"id\":\"toolu_3\",\"name\":\"get_weather\",\"input\":{\"city\":\"Oslo\"}}]},{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_1\",\"content\":\"sunny\"},{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_2\",\"content\":\"{\\\"t\\\":21.5}\"},{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_3\",\"content\":[{\"type\":\"text\",\"text\":\"see image\"},{\"type\":\"image\",\"source\":{\"type\":\"base64\",\"media_type\":\"image/png\",\"data\":\"iVBORw0KGgo=\"}},{\"type\":\"tool_reference\",\"tool_name\":\"read\"}],\"cache_control\":{\"type\":\"ephemeral\"}}]},{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\",\"id\":\"toolu_4\",\"name\":\"get_weather\",\"input\":{}}]},{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_4\",\"content\":\"boom\",\"is_error\":true}]},{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\",\"id\":\"toolu_5\",\"name\":\"get_weather\",\"input\":{}}]},{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_5\",\"content\":\"Tool execution denied.\"},{\"type\":\"text\",\"text\":\"next\"}]},{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"prefill\"}]}],\"stream\":true}","headers":{"anthropic-beta":"pdfs-2024-09-25","anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai-sdk/anthropic/3.0.81 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerCall":{"prompt":[{"role":"system","content":"System prompt"},{"role":"system","content":"Cached system","providerOptions":{"anthropic":{"cacheControl":{"type":"ephemeral"}}}},{"role":"user","content":[{"type":"text","text":"plain"}]},{"role":"user","content":[{"type":"text","text":"look"},{"type":"file","mediaType":"image/png","data":"iVBORw0KGgoAAAANSUhEUg=="},{"type":"file","mediaType":"application/pdf","filename":"spec.pdf","data":"JVBERi0xLjQ="},{"type":"file","mediaType":"text/plain","data":"aGVsbG8gd29ybGQ="},{"type":"file","mediaType":"video/mp4","data":"AAAAGGZ0eXBtcDQy"},{"type":"text","text":"cached part","providerOptions":{"anthropic":{"cacheControl":{"type":"ephemeral","ttl":"1h"}}}}]},{"role":"assistant","content":[{"type":"reasoning","text":"thinking...","providerOptions":{"anthropic":{"signature":"sig-1"}}},{"type":"reasoning","text":"","providerOptions":{"anthropic":{"redactedData":"red-1"}}},{"type":"reasoning","text":"unsigned"},{"type":"text","text":"Calling tools"},{"type":"tool-call","toolCallId":"toolu_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"tool-call","toolCallId":"toolu_2","toolName":"get_weather","input":{"city":"Rome"}},{"type":"tool-call","toolCallId":"toolu_3","toolName":"get_weather","input":{"city":"Oslo"}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"toolu_1","toolName":"get_weather","output":{"type":"text","value":"sunny"}},{"type":"tool-result","toolCallId":"toolu_2","toolName":"get_weather","output":{"type":"json","value":{"t":21.5}}},{"type":"tool-result","toolCallId":"toolu_3","toolName":"get_weather","output":{"type":"content","value":[{"type":"text","text":"see image"},{"type":"image-data","data":"iVBORw0KGgo=","mediaType":"image/png"},{"type":"custom","providerOptions":{"anthropic":{"type":"tool-reference","toolName":"read"}}}]},"providerOptions":{"anthropic":{"cacheControl":{"type":"ephemeral"}}}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"toolu_4","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"toolu_4","toolName":"get_weather","output":{"type":"error-text","value":"boom"}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"toolu_5","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"toolu_5","toolName":"get_weather","output":{"type":"execution-denied"}}]},{"role":"user","content":[{"type":"text","text":"next"}]},{"role":"assistant","content":[{"type":"text","text":"prefill  "}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[{"type":"other","message":"unsupported reasoning metadata"}]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"ok"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "settings_and_provider_options",
        r#"{"mode":"stream","model":"claude-sonnet-4-5","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxOutputTokens":512,"temperature":1.5,"topP":0.9,"topK":40,"presencePenalty":0.1,"frequencyPenalty":-0.2,"stopSequences":["END"],"seed":7,"headers":{"User-Agent":"ZCode/0.17.0","X-Session":"s1","anthropic-beta":"beta-a, Beta-B"},"providerOptions":{"anthropic":{"metadata":{"userId":"u-1"},"effort":"high","cacheControl":{"type":"ephemeral"},"anthropicBeta":["beta-c"],"disableParallelToolUse":true}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[{"type":"unsupported","feature":"frequencyPenalty"},{"type":"unsupported","feature":"presencePenalty"},{"type":"unsupported","feature":"seed"},{"type":"unsupported","feature":"temperature","details":"1.5 exceeds anthropic maximum of 1.0. clamped to 1.0"},{"type":"unsupported","feature":"topP","details":"topP is not supported when temperature is set. topP is ignored."}]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"ok"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"claude-sonnet-4-5\",\"max_tokens\":512,\"temperature\":1,\"top_k\":40,\"stop_sequences\":[\"END\"],\"output_config\":{\"effort\":\"high\"},\"cache_control\":{\"type\":\"ephemeral\"},\"metadata\":{\"user_id\":\"u-1\"},\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}","headers":{"anthropic-beta":"beta-a,beta-b,beta-c","anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ZCode/0.17.0 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1","x-session":"s1"}}],"providerCall":{"maxOutputTokens":512,"temperature":1.5,"topP":0.9,"topK":40,"presencePenalty":0.1,"frequencyPenalty":-0.2,"stopSequences":["END"],"seed":7,"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"providerOptions":{"anthropic":{"metadata":{"userId":"u-1"},"effort":"high","cacheControl":{"type":"ephemeral"},"anthropicBeta":["beta-c"],"disableParallelToolUse":true}},"headers":{"User-Agent":"ZCode/0.17.0","X-Session":"s1","anthropic-beta":"beta-a, Beta-B"},"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[{"type":"unsupported","feature":"frequencyPenalty"},{"type":"unsupported","feature":"presencePenalty"},{"type":"unsupported","feature":"seed"},{"type":"unsupported","feature":"temperature","details":"1.5 exceeds anthropic maximum of 1.0. clamped to 1.0"},{"type":"unsupported","feature":"topP","details":"topP is not supported when temperature is set. topP is ignored."}]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"ok"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "tool_choice_required_and_options",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":"required","tools":{"get_weather":{"description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false},"strict":true,"providerOptions":{"anthropic":{"eagerInputStreaming":false,"deferLoading":true,"cacheControl":{"type":"ephemeral"}}}},"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[{"type":"unsupported","feature":"strict","details":"Tool 'get_weather' has strict: true, but strict mode is not supported by this provider. The strict property will be ignored."}]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"ok"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"name\":\"get_weather\",\"description\":\"Get the weather\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}},\"required\":[\"city\"],\"additionalProperties\":false},\"cache_control\":{\"type\":\"ephemeral\"},\"defer_loading\":true},{\"name\":\"read\",\"description\":\"Read a file\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}},\"eager_input_streaming\":true}],\"tool_choice\":{\"type\":\"any\"},\"stream\":true}"}],"providerCall":{"tools":[{"type":"function","name":"get_weather","description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false},"providerOptions":{"anthropic":{"eagerInputStreaming":false,"deferLoading":true,"cacheControl":{"type":"ephemeral"}}},"strict":true},{"type":"function","name":"read","description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}}],"toolChoice":{"type":"required"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[{"type":"unsupported","feature":"strict","details":"Tool 'get_weather' has strict: true, but strict mode is not supported by this provider. The strict property will be ignored."}]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"ok"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "tool_choice_specific",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":{"type":"tool","toolName":"read"},"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"ok"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"name\":\"read\",\"description\":\"Read a file\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}},\"eager_input_streaming\":true},{\"name\":\"write\",\"description\":\"Write\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}},\"eager_input_streaming\":true}],\"tool_choice\":{\"type\":\"tool\",\"name\":\"read\"},\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"ok"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "tool_choice_none",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":"none","tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"ok"},{"type":"text-end","id":"0"},{"type":"finish-step","finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"raw":{"input_tokens":10,"output_tokens":5},"cachedInputTokens":0},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"response":{"id":"msg_1","timestamp":"$now","modelId":"claude-test","headers":{"content-type":"text/event-stream","request-id":"req-1"}}},{"type":"finish","finishReason":"stop","rawFinishReason":"end_turn","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":5,"outputTokenDetails":{},"totalTokens":15,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"ok"},{"type":"text-end","id":"0"},{"type":"finish","finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":5},"raw":{"input_tokens":10,"output_tokens":5}},"providerMetadata":{"anthropic":{"usage":{"input_tokens":10,"output_tokens":5},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}]}"#,
    ),
    (
        "invalid_provider_options",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0,"providerOptions":{"anthropic":{"thinking":{"type":"bogus"}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_InvalidArgumentError","message":"invalid anthropic provider options","argument":"providerOptions","cause":{"name":"AI_TypeValidationError","message":"Type validation failed: Value: {\"thinking\":{\"type\":\"bogus\"}}.\nError message: [\n  {\n    \"code\": \"invalid_union\",\n    \"errors\": [],\n    \"note\": \"No matching discriminator\",\n    \"discriminator\": \"type\",\n    \"options\": [\n      \"adaptive\",\n      \"enabled\",\n      \"disabled\"\n    ],\n    \"path\": [\n      \"thinking\",\n      \"type\"\n    ],\n    \"message\": \"Invalid discriminator value. Expected 'adaptive' | 'enabled' | 'disabled'\"\n  }\n]","value":{"thinking":{"type":"bogus"}},"cause":{"name":"ZodError","message":"[\n  {\n    \"code\": \"invalid_union\",\n    \"errors\": [],\n    \"note\": \"No matching discriminator\",\n    \"discriminator\": \"type\",\n    \"options\": [\n      \"adaptive\",\n      \"enabled\",\n      \"disabled\"\n    ],\n    \"path\": [\n      \"thinking\",\n      \"type\"\n    ],\n    \"message\": \"Invalid discriminator value. Expected 'adaptive' | 'enabled' | 'disabled'\"\n  }\n]"}}}}],"requests":[]}"#,
    ),
    (
        "abort_mid_stream",
        r#"{"mode":"stream","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","request-id":"req-1"},"body":"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"par\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"tial\"}}\n\n","split":6,"hang":true}],"abortAfterParts":4}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":"$body"},"warnings":[]},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","text":"par"},{"type":"abort","reason":"The operation was aborted."}],"aggregate":{"text":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"reasoning":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"finishReason":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"rawFinishReason":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"usage":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"totalUsage":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"toolCalls":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"toolResults":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"providerMetadata":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"warnings":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"request":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}},"response":{"$rejected":{"name":"AbortError","message":"The operation was aborted."}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"msg_1","modelId":"claude-test"},{"type":"text-start","id":"0"},{"type":"text-delta","id":"0","delta":"par"}]}"#,
    ),
];

/// `./x js lanes/m1/probe_anthropic.mjs generate`
const GENERATE_CASES: &[(&str, &str, &str)] = &[
    (
        "gen_text",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"id\":\"msg_9\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test-0613\",\"content\":[{\"type\":\"text\",\"text\":\"Hello!\"}],\"stop_reason\":\"end_turn\",\"stop_sequence\":null,\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}","split":0}]}"#,
        r#"{"result":{"text":"Hello!","reasoning":[],"content":[{"type":"text","text":"Hello!"}],"finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"request":{"body":"$body"},"response":{"id":"msg_9","timestamp":"$now","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"text","text":"Hello!"}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"output":"Hello!"},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}]}","headers":{"anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerCall":{"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"Hello!"}],"finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":2},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"msg_9","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"text","text":"Hello!"}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}}"#,
    ),
    (
        "gen_thinking_tools_cache",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"id\":\"msg_9\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test-0613\",\"content\":[{\"type\":\"thinking\",\"thinking\":\"need files\",\"signature\":\"sig-g\"},{\"type\":\"redacted_thinking\",\"data\":\"red-g\"},{\"type\":\"text\",\"text\":\"Reading.\"},{\"type\":\"tool_use\",\"id\":\"toolu_r\",\"name\":\"read\",\"input\":{\"path\":\"a\"}},{\"type\":\"tool_use\",\"id\":\"toolu_w\",\"name\":\"write\",\"input\":{\"x\":2}}],\"stop_reason\":\"tool_use\",\"stop_sequence\":null,\"usage\":{\"input_tokens\":50,\"output_tokens\":20,\"cache_creation_input_tokens\":30,\"cache_read_input_tokens\":10}}","split":0}]}"#,
        r#"{"result":{"text":"Reading.","reasoningText":"need files","reasoning":[{"type":"reasoning","text":"need files","providerMetadata":{"anthropic":{"signature":"sig-g"}}},{"type":"reasoning","text":"","providerMetadata":{"anthropic":{"redactedData":"red-g"}}}],"content":[{"type":"reasoning","text":"need files","providerMetadata":{"anthropic":{"signature":"sig-g"}}},{"type":"reasoning","text":"","providerMetadata":{"anthropic":{"redactedData":"red-g"}}},{"type":"text","text":"Reading."},{"type":"tool-call","toolCallId":"toolu_r","toolName":"read","input":{"path":"a"}},{"type":"tool-call","toolCallId":"toolu_w","toolName":"write","input":{"x":2}}],"finishReason":"tool-calls","rawFinishReason":"tool_use","usage":{"inputTokens":90,"inputTokenDetails":{"noCacheTokens":50,"cacheReadTokens":10,"cacheWriteTokens":30},"outputTokens":20,"outputTokenDetails":{},"totalTokens":110,"raw":{"input_tokens":50,"output_tokens":20,"cache_creation_input_tokens":30,"cache_read_input_tokens":10},"cachedInputTokens":10},"totalUsage":{"inputTokens":90,"inputTokenDetails":{"noCacheTokens":50,"cacheReadTokens":10,"cacheWriteTokens":30},"outputTokens":20,"outputTokenDetails":{},"totalTokens":110,"cachedInputTokens":10},"toolCalls":[{"type":"tool-call","toolCallId":"toolu_r","toolName":"read","input":{"path":"a"}},{"type":"tool-call","toolCallId":"toolu_w","toolName":"write","input":{"x":2}}],"toolResults":[],"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":50,"output_tokens":20,"cache_creation_input_tokens":30,"cache_read_input_tokens":10},"cacheCreationInputTokens":30,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"request":{"body":"$body"},"response":{"id":"msg_9","timestamp":"$now","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"thinking","thinking":"need files","signature":"sig-g"},{"type":"redacted_thinking","data":"red-g"},{"type":"text","text":"Reading."},{"type":"tool_use","id":"toolu_r","name":"read","input":{"path":"a"}},{"type":"tool_use","id":"toolu_w","name":"write","input":{"x":2}}],"stop_reason":"tool_use","stop_sequence":null,"usage":{"input_tokens":50,"output_tokens":20,"cache_creation_input_tokens":30,"cache_read_input_tokens":10}}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"name\":\"read\",\"description\":\"Read a file\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}},{\"name\":\"write\",\"description\":\"Write\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}],\"tool_choice\":{\"type\":\"auto\"}}","headers":{"anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerResult":{"content":[{"type":"reasoning","text":"need files","providerMetadata":{"anthropic":{"signature":"sig-g"}}},{"type":"reasoning","text":"","providerMetadata":{"anthropic":{"redactedData":"red-g"}}},{"type":"text","text":"Reading."},{"type":"tool-call","toolCallId":"toolu_r","toolName":"read","input":"{\"path\":\"a\"}"},{"type":"tool-call","toolCallId":"toolu_w","toolName":"write","input":"{\"x\":2}"}],"finishReason":{"unified":"tool-calls","raw":"tool_use"},"usage":{"inputTokens":{"total":90,"noCache":50,"cacheRead":10,"cacheWrite":30},"outputTokens":{"total":20},"raw":{"input_tokens":50,"output_tokens":20,"cache_creation_input_tokens":30,"cache_read_input_tokens":10}},"request":{"body":"$body"},"response":{"id":"msg_9","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"thinking","thinking":"need files","signature":"sig-g"},{"type":"redacted_thinking","data":"red-g"},{"type":"text","text":"Reading."},{"type":"tool_use","id":"toolu_r","name":"read","input":{"path":"a"}},{"type":"tool_use","id":"toolu_w","name":"write","input":{"x":2}}],"stop_reason":"tool_use","stop_sequence":null,"usage":{"input_tokens":50,"output_tokens":20,"cache_creation_input_tokens":30,"cache_read_input_tokens":10}}},"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":50,"output_tokens":20,"cache_creation_input_tokens":30,"cache_read_input_tokens":10},"cacheCreationInputTokens":30,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}}"#,
    ),
    (
        "gen_web_search",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"web_search":{"provider":"anthropic.web_search_20260209","args":{"maxUses":8,"allowedDomains":["example.com"]}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"id\":\"msg_9\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test-0613\",\"content\":[{\"type\":\"server_tool_use\",\"id\":\"srvtoolu_g\",\"name\":\"web_search\",\"input\":{\"query\":\"q\"}},{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"srvtoolu_g\",\"content\":[{\"type\":\"web_search_result\",\"url\":\"https://example.com/g\",\"title\":\"G\",\"encrypted_content\":\"enc-g\",\"page_age\":null}]},{\"type\":\"text\",\"text\":\"Found.\",\"citations\":[{\"type\":\"web_search_result_location\",\"cited_text\":\"g\",\"url\":\"https://example.com/g\",\"title\":\"G\",\"encrypted_index\":\"eg\"}]}],\"stop_reason\":\"end_turn\",\"stop_sequence\":null,\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}","split":0}]}"#,
        r#"{"result":{"text":"Found.","reasoning":[],"content":[{"type":"tool-call","toolCallId":"srvtoolu_g","toolName":"web_search","input":{"query":"q"},"providerExecuted":true},{"type":"tool-result","toolCallId":"srvtoolu_g","toolName":"web_search","input":{"query":"q"},"output":[{"url":"https://example.com/g","title":"G","pageAge":null,"encryptedContent":"enc-g","type":"web_search_result"}],"providerExecuted":true},{"type":"source","sourceType":"url","id":"src-0","url":"https://example.com/g","title":"G","providerMetadata":{"anthropic":{"pageAge":null}}},{"type":"text","text":"Found."},{"type":"source","sourceType":"url","id":"src-1","url":"https://example.com/g","title":"G","providerMetadata":{"anthropic":{"citedText":"g","encryptedIndex":"eg"}}}],"finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"cachedInputTokens":0},"toolCalls":[{"type":"tool-call","toolCallId":"srvtoolu_g","toolName":"web_search","input":{"query":"q"},"providerExecuted":true}],"toolResults":[{"type":"tool-result","toolCallId":"srvtoolu_g","toolName":"web_search","input":{"query":"q"},"output":[{"url":"https://example.com/g","title":"G","pageAge":null,"encryptedContent":"enc-g","type":"web_search_result"}],"providerExecuted":true}],"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"request":{"body":"$body"},"response":{"id":"msg_9","timestamp":"$now","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"server_tool_use","id":"srvtoolu_g","name":"web_search","input":{"query":"q"}},{"type":"web_search_tool_result","tool_use_id":"srvtoolu_g","content":[{"type":"web_search_result","url":"https://example.com/g","title":"G","encrypted_content":"enc-g","page_age":null}]},{"type":"text","text":"Found.","citations":[{"type":"web_search_result_location","cited_text":"g","url":"https://example.com/g","title":"G","encrypted_index":"eg"}]}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"output":"Found."},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"web_search_20260209\",\"name\":\"web_search\",\"max_uses\":8,\"allowed_domains\":[\"example.com\"]}],\"tool_choice\":{\"type\":\"auto\"}}","headers":{"anthropic-beta":"code-execution-web-tools-2026-02-09","anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerResult":{"content":[{"type":"tool-call","toolCallId":"srvtoolu_g","toolName":"web_search","input":"{\"query\":\"q\"}","providerExecuted":true},{"type":"tool-result","toolCallId":"srvtoolu_g","toolName":"web_search","result":[{"url":"https://example.com/g","title":"G","pageAge":null,"encryptedContent":"enc-g","type":"web_search_result"}]},{"type":"source","sourceType":"url","id":"src-0","url":"https://example.com/g","title":"G","providerMetadata":{"anthropic":{"pageAge":null}}},{"type":"text","text":"Found."},{"type":"source","sourceType":"url","id":"src-1","url":"https://example.com/g","title":"G","providerMetadata":{"anthropic":{"citedText":"g","encryptedIndex":"eg"}}}],"finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":2},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"msg_9","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"server_tool_use","id":"srvtoolu_g","name":"web_search","input":{"query":"q"}},{"type":"web_search_tool_result","tool_use_id":"srvtoolu_g","content":[{"type":"web_search_result","url":"https://example.com/g","title":"G","encrypted_content":"enc-g","page_age":null}]},{"type":"text","text":"Found.","citations":[{"type":"web_search_result_location","cited_text":"g","url":"https://example.com/g","title":"G","encrypted_index":"eg"}]}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}}"#,
    ),
    (
        "gen_http_529",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":529,"statusText":"","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Overloaded","statusCode":529,"isRetryable":true,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","request-id":"req-1"},"responseBody":"{\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}","data":{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}]}","headers":{"anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_invalid_json_response",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"content\": [","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Invalid JSON response","statusCode":200,"isRetryable":false,"url":"http://127.0.0.1:9/v1/messages","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","request-id":"req-1"},"responseBody":"{\"content\": [","cause":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {\"content\": [.\nError message: JSON Parse error: Unexpected EOF","text":"{\"content\": [","cause":{"name":"SyntaxError","message":"JSON Parse error: Unexpected EOF"}}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}]}","headers":{"anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_output_format",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"providerOptions":{"anthropic":{"structuredOutputMode":"outputFormat"}},"output":{"schema":{"type":"object","properties":{"a":{"type":"number","minimum":1},"d":{"type":"string","format":"date"}},"required":["a"]}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"id\":\"msg_9\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test-0613\",\"content\":[{\"type\":\"text\",\"text\":\"{\\\"a\\\":1}\"}],\"stop_reason\":\"end_turn\",\"stop_sequence\":null,\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}","split":0}]}"#,
        r#"{"result":{"text":"{\"a\":1}","reasoning":[],"content":[{"type":"text","text":"{\"a\":1}"}],"finishReason":"stop","rawFinishReason":"end_turn","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"request":{"body":"$body"},"response":{"id":"msg_9","timestamp":"$now","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"text","text":"{\"a\":1}"}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"output":{"a":1}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"output_config\":{\"format\":{\"type\":\"json_schema\",\"schema\":{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"number\",\"description\":\"minimum: 1.\"},\"d\":{\"type\":\"string\",\"format\":\"date\"}},\"additionalProperties\":false,\"required\":[\"a\"]}}},\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}]}","headers":{"anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerCall":{"responseFormat":{"type":"json","schema":{"type":"object","properties":{"a":{"type":"number","minimum":1},"d":{"type":"string","format":"date"}},"required":["a"]}},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"providerOptions":{"anthropic":{"structuredOutputMode":"outputFormat"}},"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"{\"a\":1}"}],"finishReason":{"unified":"stop","raw":"end_turn"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":2},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"msg_9","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"text","text":"{\"a\":1}"}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}}"#,
    ),
    (
        "gen_output_json_tool",
        r#"{"mode":"generate","model":"mock-model","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"output":{"schema":{"type":"object","properties":{"a":{"type":"number"}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","request-id":"req-1"},"body":"{\"id\":\"msg_9\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-test-0613\",\"content\":[{\"type\":\"tool_use\",\"id\":\"toolu_j\",\"name\":\"json\",\"input\":{\"a\":2}}],\"stop_reason\":\"tool_use\",\"stop_sequence\":null,\"usage\":{\"input_tokens\":5,\"output_tokens\":2}}","split":0}]}"#,
        r#"{"result":{"text":"{\"a\":2}","reasoning":[],"content":[{"type":"text","text":"{\"a\":2}"}],"finishReason":"stop","rawFinishReason":"tool_use","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0,"cacheWriteTokens":0},"outputTokens":2,"outputTokenDetails":{},"totalTokens":7,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}},"request":{"body":"$body"},"response":{"id":"msg_9","timestamp":"$now","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"tool_use","id":"toolu_j","name":"json","input":{"a":2}}],"stop_reason":"tool_use","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"output":{"a":2}},"requests":[{"url":"http://127.0.0.1:9/v1/messages","method":"POST","body":"{\"model\":\"mock-model\",\"max_tokens\":4096,\"messages\":[{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Hi\"}]}],\"tools\":[{\"name\":\"json\",\"description\":\"Respond with a JSON object.\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"number\"}}}}],\"tool_choice\":{\"type\":\"any\",\"disable_parallel_tool_use\":true}}","headers":{"anthropic-version":"2023-06-01","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-api-key":"test-key","x-provider":"p1"}}],"providerResult":{"content":[{"type":"text","text":"{\"a\":2}"}],"finishReason":{"unified":"stop","raw":"tool_use"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0,"cacheWrite":0},"outputTokens":{"total":2},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"msg_9","modelId":"claude-test-0613","headers":{"content-type":"application/json","request-id":"req-1"},"body":{"id":"msg_9","type":"message","role":"assistant","model":"claude-test-0613","content":[{"type":"tool_use","id":"toolu_j","name":"json","input":{"a":2}}],"stop_reason":"tool_use","stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":2}}},"warnings":[],"providerMetadata":{"anthropic":{"usage":{"input_tokens":5,"output_tokens":2},"cacheCreationInputTokens":null,"stopSequence":null,"iterations":null,"container":null,"contextManagement":null}}}}"#,
    ),
];
