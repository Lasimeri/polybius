//! Differential tests of `stream_text` / `generate_text` over the OpenAI responses provider against
//! the real AI SDK (`ai` 6.0.193, `@ai-sdk/openai` 3.0.65).
//!
//! Every case row was printed by `lanes/m1/probe_openai_responses.mjs` (`./x js
//! lanes/m1/probe_openai_responses.mjs stream|generate`): the input JSON (model id, provider
//! settings, call options, canned HTTP responses cut at the same byte boundaries) and what the SDK
//! did (the recorded HTTP requests, the provider-level call options and stream parts, the
//! `fullStream` parts, the aggregates or the `generateText` result). The runner is the one of
//! `tests/anthropic.rs` with `createOpenAI(...).responses` in `setup()`; the conventions are the
//! probe's: `"$now"`, `"$body"`, default headers omitted, `{"$pending":true}`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_aisdk::generate_text::{
    GenerateTextOptions, GenerateTextResult, Include, StepResult, generate_text, request_json,
};
use zc_aisdk::openai_provider::{OpenAIProviderSettings, create_openai_with_env};
use zc_aisdk::openai_responses::OpenAIResponsesLanguageModel;
use zc_aisdk::output::Output;
use zc_aisdk::prompt::{CallSettings, ModelMessage, SystemPrompt};
use zc_aisdk::stream_text::{Settled, StreamTextOptions, StreamTextOutcome, stream_text};
use zc_aisdk::tools::{ToolSet, tool};
use zc_aisdk::types::{
    CallOptions, GenerateResult, HeaderList, LanguageModel, LanguageModelStream, StreamPart,
    StreamResult, ToolChoice,
};
use zc_aisdk::util::counting_id_generator;
use zc_rt::{CancelToken, Clock, Scheduled, SystemClock};

/// The user agent runtime part of bun 1.4.2, the runtime the probe ran under.
const RUNTIME_UA: &str = "runtime/bun/1.4.2";
/// The wall time of the test clock; timestamps equal to it print as `"$now"`.
const WALL_MS: i64 = 1_800_000_000_000;
/// The headers of a request without call headers (`DEFAULT_HEADERS` of the probe).
const DEFAULT_HEADERS: &[(&str, &str)] = &[
    ("authorization", "Bearer test-key"),
    ("content-type", "application/json"),
    ("x-provider", "p1"),
];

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
    inner: OpenAIResponsesLanguageModel,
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
    if let Some(ts) = result.response.metadata.timestamp {
        response.insert("timestamp".into(), json!(zc_json::date::to_iso(ts)));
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
    out.insert(
        "content".into(),
        serde_json::to_value(&result.content).expect("serializes"),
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
        hang: false,
    }
}

fn tool_set(value: Option<&Value>) -> Option<ToolSet> {
    let map = value?.as_object()?;
    let mut set = ToolSet::new();
    for (name, def) in map {
        let mut t = tool(def["description"].as_str(), def["inputSchema"].clone());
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
    let settings = OpenAIProviderSettings {
        base_url: provider["baseURL"].as_str().map(str::to_string),
        api_key: provider["apiKey"].as_str().map(str::to_string),
        headers: header_list(provider.get("headers")),
        fetch: Some(shared),
        runtime_user_agent: Some(RUNTIME_UA.into()),
        ..Default::default()
    };
    let inner = create_openai_with_env(settings, |_| None)
        .responses(input["model"].as_str().unwrap_or("gpt-test"));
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
        let mut result = stream_text(options).expect("stream_text starts");
        let mut parts = Vec::new();
        let cancel = CancelToken::new();
        loop {
            match result.next(&cancel) {
                Ok(Some(part)) => parts.push(part.to_json()),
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

/// The row `port` of engine_errors_probe.out for this file: a text that does not parse and node's
/// message, recorded under v26.15.0 (24.14.0, which the original's package names, is not measured).
static NODES_TEXTS: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
    let rows: Vec<_> = include_str!("../../../lanes/t23/engine_errors_probe.out")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
        .filter(|row| row["file"] == "crates/zc-aisdk/tests/openai_responses.rs")
        .map(|row| {
            let text = |key: &str| row[key].as_str().expect("a text").to_string();
            (text("input"), text("text"))
        })
        .collect();
    assert_eq!(rows.len(), 1);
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
fn openai_responses_stream_cases_match_the_sdk() {
    check_all(STREAM_CASES);
    assert_eq!(
        STREAM_CASES.len(),
        18,
        "every stream case of the probe is replayed"
    );
}

#[test]
fn openai_responses_generate_cases_match_the_sdk() {
    check_all(GENERATE_CASES);
    assert_eq!(
        GENERATE_CASES.len(),
        6,
        "every generate case of the probe is replayed"
    );
}

/// `./x js lanes/m1/probe_openai_responses.mjs stream`
const STREAM_CASES: &[(&str, &str, &str)] = &[
    (
        "text_basic",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"Hel\",\"logprobs\":[]}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"lo w\u00f6rld\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hello w\u00f6rld\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"Hel"},{"type":"text-delta","id":"msg_1","text":"lo w\u00f6rld"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"Hello w\u00f6rld","reasoning":[],"finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"providerMetadata":{"openai":{"responseId":"resp_1"}},"warnings":[],"request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerCall":{"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"Hel"},{"type":"text-delta","id":"msg_1","delta":"lo w\u00f6rld"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "reasoning_summary_store_false",
        r#"{"mode":"stream","model":"gpt-5","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"providerOptions":{"openai":{"store":false,"reasoningEffort":"high","reasoningSummary":"auto"}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"enc-1\",\"summary\":[]}}\n\nevent: response.reasoning_summary_part.added\ndata: {\"type\":\"response.reasoning_summary_part.added\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"part\":{\"type\":\"summary_text\",\"text\":\"\"}}\n\nevent: response.reasoning_summary_text.delta\ndata: {\"type\":\"response.reasoning_summary_text.delta\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"delta\":\"Plan\"}\n\nevent: response.reasoning_summary_part.done\ndata: {\"type\":\"response.reasoning_summary_part.done\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":0,\"part\":{\"type\":\"summary_text\",\"text\":\"Plan\"}}\n\nevent: response.reasoning_summary_part.added\ndata: {\"type\":\"response.reasoning_summary_part.added\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":1,\"part\":{\"type\":\"summary_text\",\"text\":\"\"}}\n\nevent: response.reasoning_summary_text.delta\ndata: {\"type\":\"response.reasoning_summary_text.delta\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":1,\"delta\":\"Then\"}\n\nevent: response.reasoning_summary_part.done\ndata: {\"type\":\"response.reasoning_summary_part.done\",\"item_id\":\"rs_1\",\"output_index\":0,\"summary_index\":1,\"part\":{\"type\":\"summary_text\",\"text\":\"Then\"}}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"enc-final\",\"summary\":[]}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"message\",\"id\":\"msg_2\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_2\",\"output_index\":1,\"content_index\":0,\"delta\":\"Answer\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"message\",\"id\":\"msg_2\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"Answer\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":20,\"input_tokens_details\":{\"cached_tokens\":4},\"output_tokens\":9,\"output_tokens_details\":{\"reasoning_tokens\":6},\"total_tokens\":29}}}\n\n","split":13}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-5","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"store":false,"include":["reasoning.encrypted_content"],"reasoning":{"effort":"high","summary":"auto"}}},"warnings":[]},{"type":"reasoning-start","id":"rs_1:0","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-1"}}},{"type":"reasoning-delta","id":"rs_1:0","text":"Plan","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning-end","id":"rs_1:0","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning-start","id":"rs_1:1","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-1"}}},{"type":"reasoning-delta","id":"rs_1:1","text":"Then","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning-end","id":"rs_1:1","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-final"}}},{"type":"text-start","id":"msg_2","providerMetadata":{"openai":{"itemId":"msg_2"}}},{"type":"text-delta","id":"msg_2","text":"Answer"},{"type":"text-end","id":"msg_2","providerMetadata":{"openai":{"itemId":"msg_2"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":3,"reasoningTokens":6},"totalTokens":29,"raw":{"input_tokens":20,"input_tokens_details":{"cached_tokens":4},"output_tokens":9,"output_tokens_details":{"reasoning_tokens":6}},"reasoningTokens":6,"cachedInputTokens":4},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":3,"reasoningTokens":6},"totalTokens":29,"reasoningTokens":6,"cachedInputTokens":4}}],"aggregate":{"text":"Answer","reasoning":[{"type":"reasoning","text":"Plan","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning","text":"Then","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-final"}}}],"finishReason":"stop","usage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":3,"reasoningTokens":6},"totalTokens":29,"raw":{"input_tokens":20,"input_tokens_details":{"cached_tokens":4},"output_tokens":9,"output_tokens_details":{"reasoning_tokens":6}},"reasoningTokens":6,"cachedInputTokens":4},"totalUsage":{"inputTokens":20,"inputTokenDetails":{"noCacheTokens":16,"cacheReadTokens":4},"outputTokens":9,"outputTokenDetails":{"textTokens":3,"reasoningTokens":6},"totalTokens":29,"reasoningTokens":6,"cachedInputTokens":4},"toolCalls":[],"toolResults":[],"providerMetadata":{"openai":{"responseId":"resp_1"}},"warnings":[],"request":{"body":{"model":"gpt-5","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"store":false,"include":["reasoning.encrypted_content"],"reasoning":{"effort":"high","summary":"auto"}}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-5\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"store\":false,\"include\":[\"reasoning.encrypted_content\"],\"reasoning\":{\"effort\":\"high\",\"summary\":\"auto\"},\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"reasoning-start","id":"rs_1:0","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-1"}}},{"type":"reasoning-delta","id":"rs_1:0","delta":"Plan","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning-end","id":"rs_1:0","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning-start","id":"rs_1:1","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-1"}}},{"type":"reasoning-delta","id":"rs_1:1","delta":"Then","providerMetadata":{"openai":{"itemId":"rs_1"}}},{"type":"reasoning-end","id":"rs_1:1","providerMetadata":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"enc-final"}}},{"type":"text-start","id":"msg_2","providerMetadata":{"openai":{"itemId":"msg_2"}}},{"type":"text-delta","id":"msg_2","delta":"Answer"},{"type":"text-end","id":"msg_2","providerMetadata":{"openai":{"itemId":"msg_2"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":20,"noCache":16,"cacheRead":4},"outputTokens":{"total":9,"text":3,"reasoning":6},"raw":{"input_tokens":20,"input_tokens_details":{"cached_tokens":4},"output_tokens":9,"output_tokens_details":{"reasoning_tokens":6}}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "tool_one",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"get_weather":{"description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"get_weather\",\"arguments\":\"\",\"status\":\"in_progress\"}}\n\nevent: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"output_index\":0,\"delta\":\"{\\\"city\\\":\"}\n\nevent: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"output_index\":0,\"delta\":\"\\\"Paris\\\"}\"}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_1\",\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\",\"status\":\"completed\"}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":9}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"tools":[{"type":"function","name":"get_weather","description":"Get the weather","parameters":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}],"tool_choice":"auto"}},"warnings":[]},{"type":"tool-input-start","id":"call_1","toolName":"get_weather","dynamic":false},{"type":"tool-input-delta","id":"call_1","delta":"{\"city\":"},{"type":"tool-input-delta","id":"call_1","delta":"\"Paris\"}"},{"type":"tool-input-end","id":"call_1"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":{"city":"Paris"},"providerMetadata":{"openai":{"itemId":"fc_1"}}},{"type":"finish-step","finishReason":"tool-calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"function\",\"name\":\"get_weather\",\"description\":\"Get the weather\",\"parameters\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}},\"required\":[\"city\"],\"additionalProperties\":false}}],\"tool_choice\":\"auto\",\"stream\":true}"}],"providerCall":{"tools":[{"type":"function","name":"get_weather","description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false}}],"toolChoice":{"type":"auto"},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"tool-input-start","id":"call_1","toolName":"get_weather"},{"type":"tool-input-delta","id":"call_1","delta":"{\"city\":"},{"type":"tool-input-delta","id":"call_1","delta":"\"Paris\"}"},{"type":"tool-input-end","id":"call_1"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":"{\"city\":\"Paris\"}","providerMetadata":{"openai":{"itemId":"fc_1"}}},{"type":"finish","finishReason":{"unified":"tool-calls"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "reasoning_summary_store_true",
        r#"{"mode":"stream","model":"o4-mini","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"providerOptions":{"openai":{"reasoningSummary":"detailed"}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_2\",\"summary\":[]}}\n\nevent: response.reasoning_summary_text.delta\ndata: {\"type\":\"response.reasoning_summary_text.delta\",\"item_id\":\"rs_2\",\"output_index\":0,\"summary_index\":0,\"delta\":\"A\"}\n\nevent: response.reasoning_summary_part.done\ndata: {\"type\":\"response.reasoning_summary_part.done\",\"item_id\":\"rs_2\",\"output_index\":0,\"summary_index\":0,\"part\":{\"type\":\"summary_text\",\"text\":\"A\"}}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"reasoning\",\"id\":\"rs_2\",\"summary\":[]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"o4-mini","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"reasoning":{"summary":"detailed"}}},"warnings":[]},{"type":"reasoning-start","id":"rs_2:0","providerMetadata":{"openai":{"itemId":"rs_2","reasoningEncryptedContent":null}}},{"type":"reasoning-delta","id":"rs_2:0","text":"A","providerMetadata":{"openai":{"itemId":"rs_2"}}},{"type":"reasoning-end","id":"rs_2:0","providerMetadata":{"openai":{"itemId":"rs_2","reasoningEncryptedContent":null}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"o4-mini\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"reasoning\":{\"summary\":\"detailed\"},\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"reasoning-start","id":"rs_2:0","providerMetadata":{"openai":{"itemId":"rs_2","reasoningEncryptedContent":null}}},{"type":"reasoning-delta","id":"rs_2:0","delta":"A","providerMetadata":{"openai":{"itemId":"rs_2"}}},{"type":"reasoning-end","id":"rs_2:0","providerMetadata":{"openai":{"itemId":"rs_2","reasoningEncryptedContent":null}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "tool_parallel",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"Let me check.\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"Let me check.\",\"annotations\":[]}]}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_a\",\"call_id\":\"call_a\",\"name\":\"read\",\"arguments\":\"\",\"status\":\"in_progress\"}}\n\nevent: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_a\",\"output_index\":1,\"delta\":\"{\\\"path\\\":\\\"a\\\"}\"}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":2,\"item\":{\"type\":\"function_call\",\"id\":\"fc_b\",\"call_id\":\"call_b\",\"name\":\"write\",\"arguments\":\"\",\"status\":\"in_progress\"}}\n\nevent: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_b\",\"output_index\":2,\"delta\":\"{\\\"x\\\":1}\"}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"id\":\"fc_a\",\"call_id\":\"call_a\",\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"a\\\"}\",\"status\":\"completed\"}}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":2,\"item\":{\"type\":\"function_call\",\"id\":\"fc_b\",\"call_id\":\"call_b\",\"name\":\"write\",\"arguments\":\"{\\\"x\\\":1}\",\"status\":\"completed\"}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":11}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"tools":[{"type":"function","name":"read","description":"Read a file","parameters":{"type":"object","properties":{"path":{"type":"string"}}}},{"type":"function","name":"write","description":"Write","parameters":{"type":"object","properties":{"x":{"type":"number"}}}}],"tool_choice":"auto"}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"Let me check."},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"tool-input-start","id":"call_a","toolName":"read","dynamic":false},{"type":"tool-input-delta","id":"call_a","delta":"{\"path\":\"a\"}"},{"type":"tool-input-start","id":"call_b","toolName":"write","dynamic":false},{"type":"tool-input-delta","id":"call_b","delta":"{\"x\":1}"},{"type":"tool-input-end","id":"call_a"},{"type":"tool-call","toolCallId":"call_a","toolName":"read","input":{"path":"a"},"providerMetadata":{"openai":{"itemId":"fc_a"}}},{"type":"tool-input-end","id":"call_b"},{"type":"tool-call","toolCallId":"call_b","toolName":"write","input":{"x":1},"providerMetadata":{"openai":{"itemId":"fc_b"}}},{"type":"finish-step","finishReason":"tool-calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"tool-calls","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"Let me check.","reasoning":[],"finishReason":"tool-calls","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[{"type":"tool-call","toolCallId":"call_a","toolName":"read","input":{"path":"a"},"providerMetadata":{"openai":{"itemId":"fc_a"}}},{"type":"tool-call","toolCallId":"call_b","toolName":"write","input":{"x":1},"providerMetadata":{"openai":{"itemId":"fc_b"}}}],"toolResults":[],"providerMetadata":{"openai":{"responseId":"resp_1"}},"warnings":[],"request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"tools":[{"type":"function","name":"read","description":"Read a file","parameters":{"type":"object","properties":{"path":{"type":"string"}}}},{"type":"function","name":"write","description":"Write","parameters":{"type":"object","properties":{"x":{"type":"number"}}}}],"tool_choice":"auto"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"function\",\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}},{\"type\":\"function\",\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}],\"tool_choice\":\"auto\",\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"Let me check."},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"tool-input-start","id":"call_a","toolName":"read"},{"type":"tool-input-delta","id":"call_a","delta":"{\"path\":\"a\"}"},{"type":"tool-input-start","id":"call_b","toolName":"write"},{"type":"tool-input-delta","id":"call_b","delta":"{\"x\":1}"},{"type":"tool-input-end","id":"call_a"},{"type":"tool-call","toolCallId":"call_a","toolName":"read","input":"{\"path\":\"a\"}","providerMetadata":{"openai":{"itemId":"fc_a"}}},{"type":"tool-input-end","id":"call_b"},{"type":"tool-call","toolCallId":"call_b","toolName":"write","input":"{\"x\":1}","providerMetadata":{"openai":{"itemId":"fc_b"}}},{"type":"finish","finishReason":{"unified":"tool-calls"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "incomplete_max_tokens",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"x\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"x\",\"annotations\":[]}]}}\n\nevent: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"id\":\"resp_1\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13},\"service_tier\":\"default\"}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"x"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"length","rawFinishReason":"max_output_tokens","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1","serviceTier":"default"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"length","rawFinishReason":"max_output_tokens","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"x"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"length","raw":"max_output_tokens"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1","serviceTier":"default"}}}]}"#,
    ),
    (
        "response_failed",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"id\":\"resp_1\",\"error\":{\"code\":\"server_error\",\"message\":\"boom\"},\"incomplete_details\":null,\"usage\":null}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[]},{"type":"finish-step","finishReason":"error","rawFinishReason":"error","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"error","rawFinishReason":"error","totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}}}],"aggregate":{"text":"","reasoning":[],"finishReason":"error","rawFinishReason":"error","usage":{"inputTokenDetails":{},"outputTokenDetails":{}},"totalUsage":{"inputTokenDetails":{},"outputTokenDetails":{}},"toolCalls":[],"toolResults":[],"providerMetadata":{"openai":{"responseId":"resp_1"}},"warnings":[],"request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"finish","finishReason":{"unified":"error","raw":"error"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "error_event_mid_stream",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"a\",\"logprobs\":[]}\n\nevent: error\ndata: {\"type\":\"error\",\"sequence_number\":4,\"error\":{\"type\":\"server_error\",\"code\":\"server_error\",\"message\":\"Overloaded\",\"param\":null}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":17}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"a"},{"type":"error","error":{"type":"error","sequence_number":4,"error":{"type":"server_error","code":"server_error","message":"Overloaded","param":null}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"aggregate":{"text":"a","reasoning":[],"finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"providerMetadata":{"openai":{"responseId":"resp_1"}},"warnings":[],"request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"a"},{"type":"error","error":{"type":"error","sequence_number":4,"error":{"type":"server_error","code":"server_error","message":"Overloaded","param":null}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "unknown_chunk_and_malformed",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.in_progress\ndata: {\"type\":\"response.in_progress\",\"response\":{\"id\":\"resp_1\"}}\n\ndata: {not json}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"a\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"a\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[]},{"type":"error","error":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {not json}.\nError message: JSON Parse error: Expected '}'","text":"{not json}","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"a"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"error","error":{"name":"AI_JSONParseError","message":"JSON parsing failed: Text: {not json}.\nError message: JSON Parse error: Expected '}'","text":"{not json}","cause":{"name":"SyntaxError","message":"JSON Parse error: Expected '}'"}}},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"a"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "http_400_error",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":400,"statusText":"Bad Request","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"error\":{\"message\":\"Invalid input\",\"type\":\"invalid_request_error\",\"param\":\"input\",\"code\":\"invalid_value\"}}","split":0}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"error","error":{"name":"AI_APICallError","message":"Invalid input","statusCode":400,"isRetryable":false,"url":"http://127.0.0.1:9/v1/responses","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"error\":{\"message\":\"Invalid input\",\"type\":\"invalid_request_error\",\"param\":\"input\",\"code\":\"invalid_value\"}}","data":{"error":{"message":"Invalid input","type":"invalid_request_error","param":"input","code":"invalid_value"}}}}],"aggregate":{"text":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"reasoning":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"finishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"rawFinishReason":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"usage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"totalUsage":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolCalls":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"toolResults":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"providerMetadata":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"warnings":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"request":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}},"response":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated. Check the stream for errors."}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}]}"#,
    ),
    (
        "raw_chunks",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"includeRawChunks":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"r\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"r\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":40}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[]},{"type":"raw","rawValue":{"type":"response.created","sequence_number":0,"response":{"id":"resp_1","object":"response","created_at":1700000000,"model":"gpt-test-0613","status":"in_progress"}}},{"type":"raw","rawValue":{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg_1","status":"in_progress","role":"assistant","content":[]}}},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"raw","rawValue":{"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"r","logprobs":[]}},{"type":"text-delta","id":"msg_1","text":"r"},{"type":"raw","rawValue":{"type":"response.output_item.done","output_index":0,"item":{"type":"message","id":"msg_1","status":"completed","role":"assistant","content":[{"type":"output_text","text":"r","annotations":[]}]}}},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"raw","rawValue":{"type":"response.completed","response":{"id":"resp_1","status":"completed","usage":{"input_tokens":10,"output_tokens":3,"total_tokens":13}}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"raw","rawValue":{"type":"response.created","sequence_number":0,"response":{"id":"resp_1","object":"response","created_at":1700000000,"model":"gpt-test-0613","status":"in_progress"}}},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"raw","rawValue":{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"msg_1","status":"in_progress","role":"assistant","content":[]}}},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"raw","rawValue":{"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":"r","logprobs":[]}},{"type":"text-delta","id":"msg_1","delta":"r"},{"type":"raw","rawValue":{"type":"response.output_item.done","output_index":0,"item":{"type":"message","id":"msg_1","status":"completed","role":"assistant","content":[{"type":"output_text","text":"r","annotations":[]}]}}},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"raw","rawValue":{"type":"response.completed","response":{"id":"resp_1","status":"completed","usage":{"input_tokens":10,"output_tokens":3,"total_tokens":13}}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "prompt_conversion",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"system":"System prompt","messages":[{"role":"user","content":[{"type":"text","text":"look"},{"type":"image","image":"iVBORw0KGgoAAAANSUhEUg==","mediaType":"image/png","providerOptions":{"openai":{"imageDetail":"low"}}},{"type":"file","data":"JVBERi0xLjQ=","mediaType":"application/pdf","filename":"spec.pdf"},{"type":"file","data":"JVBERi0xLjQ=","mediaType":"application/pdf"},{"type":"file","data":"file-abc123","mediaType":"application/pdf"}]},{"role":"assistant","content":[{"type":"reasoning","text":"thinking","providerOptions":{"openai":{"itemId":"rs_9","reasoningEncryptedContent":"enc"}}},{"type":"text","text":"stored answer","providerOptions":{"openai":{"itemId":"msg_9"}}},{"type":"text","text":"fresh answer"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"tool-call","toolCallId":"call_2","toolName":"get_weather","input":{"city":"Rome"}},{"type":"tool-call","toolCallId":"call_3","toolName":"get_weather","input":{"city":"Oslo"}},{"type":"reasoning","text":"unsigned"}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_1","toolName":"get_weather","output":{"type":"text","value":"sunny"}},{"type":"tool-result","toolCallId":"call_2","toolName":"get_weather","output":{"type":"json","value":{"t":21.5}}},{"type":"tool-result","toolCallId":"call_3","toolName":"get_weather","output":{"type":"content","value":[{"type":"text","text":"see image"},{"type":"image-data","data":"iVBORw0KGgo=","mediaType":"image/png"},{"type":"file-data","data":"JVBERi0=","mediaType":"application/pdf","filename":"r.pdf"}]}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"call_4","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_4","toolName":"get_weather","output":{"type":"error-text","value":"boom"}}]},{"role":"user","content":"next"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"system","content":"System prompt"},{"role":"user","content":[{"type":"input_text","text":"look"},{"type":"input_image","image_url":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==","detail":"low"},{"type":"input_file","filename":"spec.pdf","file_data":"data:application/pdf;base64,JVBERi0xLjQ="},{"type":"input_file","filename":"part-3.pdf","file_data":"data:application/pdf;base64,JVBERi0xLjQ="},{"type":"input_file","file_id":"file-abc123"}]},{"type":"item_reference","id":"rs_9"},{"type":"item_reference","id":"msg_9"},{"role":"assistant","content":[{"type":"output_text","text":"fresh answer"}]},{"type":"function_call","call_id":"call_1","name":"get_weather","arguments":"{\"city\":\"Paris\"}"},{"type":"function_call","call_id":"call_2","name":"get_weather","arguments":"{\"city\":\"Rome\"}"},{"type":"function_call","call_id":"call_3","name":"get_weather","arguments":"{\"city\":\"Oslo\"}"},{"type":"function_call_output","call_id":"call_1","output":"sunny"},{"type":"function_call_output","call_id":"call_2","output":"{\"t\":21.5}"},{"type":"function_call_output","call_id":"call_3","output":[{"type":"input_text","text":"see image"},{"type":"input_image","image_url":"data:image/png;base64,iVBORw0KGgo="},{"type":"input_file","filename":"r.pdf","file_data":"data:application/pdf;base64,JVBERi0="}]},{"type":"function_call","call_id":"call_4","name":"get_weather","arguments":"{}"},{"type":"function_call_output","call_id":"call_4","output":"boom"},{"role":"user","content":[{"type":"input_text","text":"next"}]}]}},"warnings":[{"type":"other","message":"Non-OpenAI reasoning parts are not supported. Skipping reasoning part: {\"type\":\"reasoning\",\"text\":\"unsigned\"}."}]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"system\",\"content\":\"System prompt\"},{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"look\"},{\"type\":\"input_image\",\"image_url\":\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==\",\"detail\":\"low\"},{\"type\":\"input_file\",\"filename\":\"spec.pdf\",\"file_data\":\"data:application/pdf;base64,JVBERi0xLjQ=\"},{\"type\":\"input_file\",\"filename\":\"part-3.pdf\",\"file_data\":\"data:application/pdf;base64,JVBERi0xLjQ=\"},{\"type\":\"input_file\",\"file_id\":\"file-abc123\"}]},{\"type\":\"item_reference\",\"id\":\"rs_9\"},{\"type\":\"item_reference\",\"id\":\"msg_9\"},{\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"fresh answer\"}]},{\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\"},{\"type\":\"function_call\",\"call_id\":\"call_2\",\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Rome\\\"}\"},{\"type\":\"function_call\",\"call_id\":\"call_3\",\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Oslo\\\"}\"},{\"type\":\"function_call_output\",\"call_id\":\"call_1\",\"output\":\"sunny\"},{\"type\":\"function_call_output\",\"call_id\":\"call_2\",\"output\":\"{\\\"t\\\":21.5}\"},{\"type\":\"function_call_output\",\"call_id\":\"call_3\",\"output\":[{\"type\":\"input_text\",\"text\":\"see image\"},{\"type\":\"input_image\",\"image_url\":\"data:image/png;base64,iVBORw0KGgo=\"},{\"type\":\"input_file\",\"filename\":\"r.pdf\",\"file_data\":\"data:application/pdf;base64,JVBERi0=\"}]},{\"type\":\"function_call\",\"call_id\":\"call_4\",\"name\":\"get_weather\",\"arguments\":\"{}\"},{\"type\":\"function_call_output\",\"call_id\":\"call_4\",\"output\":\"boom\"},{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"next\"}]}],\"stream\":true}"}],"providerCall":{"prompt":[{"role":"system","content":"System prompt"},{"role":"user","content":[{"type":"text","text":"look"},{"type":"file","mediaType":"image/png","data":"iVBORw0KGgoAAAANSUhEUg==","providerOptions":{"openai":{"imageDetail":"low"}}},{"type":"file","mediaType":"application/pdf","filename":"spec.pdf","data":"JVBERi0xLjQ="},{"type":"file","mediaType":"application/pdf","data":"JVBERi0xLjQ="},{"type":"file","mediaType":"application/pdf","data":"file-abc123"}]},{"role":"assistant","content":[{"type":"reasoning","text":"thinking","providerOptions":{"openai":{"itemId":"rs_9","reasoningEncryptedContent":"enc"}}},{"type":"text","text":"stored answer","providerOptions":{"openai":{"itemId":"msg_9"}}},{"type":"text","text":"fresh answer"},{"type":"tool-call","toolCallId":"call_1","toolName":"get_weather","input":{"city":"Paris"}},{"type":"tool-call","toolCallId":"call_2","toolName":"get_weather","input":{"city":"Rome"}},{"type":"tool-call","toolCallId":"call_3","toolName":"get_weather","input":{"city":"Oslo"}},{"type":"reasoning","text":"unsigned"}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_1","toolName":"get_weather","output":{"type":"text","value":"sunny"}},{"type":"tool-result","toolCallId":"call_2","toolName":"get_weather","output":{"type":"json","value":{"t":21.5}}},{"type":"tool-result","toolCallId":"call_3","toolName":"get_weather","output":{"type":"content","value":[{"type":"text","text":"see image"},{"type":"image-data","data":"iVBORw0KGgo=","mediaType":"image/png"},{"type":"file-data","data":"JVBERi0=","mediaType":"application/pdf","filename":"r.pdf"}]}}]},{"role":"assistant","content":[{"type":"tool-call","toolCallId":"call_4","toolName":"get_weather","input":{}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"call_4","toolName":"get_weather","output":{"type":"error-text","value":"boom"}}]},{"role":"user","content":[{"type":"text","text":"next"}]}],"includeRawChunks":false},"providerParts":[{"type":"stream-start","warnings":[{"type":"other","message":"Non-OpenAI reasoning parts are not supported. Skipping reasoning part: {\"type\":\"reasoning\",\"text\":\"unsigned\"}."}]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "store_false_previous_response",
        r#"{"mode":"stream","model":"gpt-5","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"q"},{"role":"assistant","content":[{"type":"reasoning","text":"first","providerOptions":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"e1"}}},{"type":"reasoning","text":"second","providerOptions":{"openai":{"itemId":"rs_1","reasoningEncryptedContent":"e2"}}},{"type":"reasoning","text":"orphan","providerOptions":{"openai":{"reasoningEncryptedContent":"e3"}}},{"type":"text","text":"a","providerOptions":{"openai":{"itemId":"msg_1"}}}]},{"role":"user","content":"again"}],"providerOptions":{"openai":{"store":false,"previousResponseId":"resp_prev","user":"u-1","parallelToolCalls":false,"instructions":"be brief","metadata":{"k":"v"},"promptCacheKey":"pck","truncation":"auto","textVerbosity":"low","reasoningEffort":"low","serviceTier":"flex","safetyIdentifier":"sid","maxToolCalls":3}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-5","input":[{"role":"user","content":[{"type":"input_text","text":"q"}]},{"type":"reasoning","encrypted_content":"e3","summary":[{"type":"summary_text","text":"orphan"}]},{"role":"assistant","content":[{"type":"output_text","text":"a"}],"id":"msg_1"},{"role":"user","content":[{"type":"input_text","text":"again"}]}],"text":{"verbosity":"low"},"max_tool_calls":3,"metadata":{"k":"v"},"parallel_tool_calls":false,"previous_response_id":"resp_prev","store":false,"user":"u-1","instructions":"be brief","service_tier":"flex","include":["reasoning.encrypted_content"],"prompt_cache_key":"pck","safety_identifier":"sid","truncation":"auto","reasoning":{"effort":"low"}}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-5\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"q\"}]},{\"type\":\"reasoning\",\"encrypted_content\":\"e3\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"orphan\"}]},{\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"a\"}],\"id\":\"msg_1\"},{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"again\"}]}],\"text\":{\"verbosity\":\"low\"},\"max_tool_calls\":3,\"metadata\":{\"k\":\"v\"},\"parallel_tool_calls\":false,\"previous_response_id\":\"resp_prev\",\"store\":false,\"user\":\"u-1\",\"instructions\":\"be brief\",\"service_tier\":\"flex\",\"include\":[\"reasoning.encrypted_content\"],\"prompt_cache_key\":\"pck\",\"safety_identifier\":\"sid\",\"truncation\":\"auto\",\"reasoning\":{\"effort\":\"low\"},\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "settings_warnings",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxOutputTokens":512,"temperature":0.5,"topP":0.9,"topK":40,"presencePenalty":0.1,"frequencyPenalty":-0.2,"stopSequences":["END"],"seed":7,"headers":{"User-Agent":"ZCode/0.17.0","X-Session":"s1"},"providerOptions":{"openai":{"reasoningEffort":"high","serviceTier":"priority","conversation":"conv_1","previousResponseId":"resp_x"}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"temperature":0.5,"top_p":0.9,"max_output_tokens":512,"conversation":"conv_1","previous_response_id":"resp_x"}},"warnings":[{"type":"unsupported","feature":"topK"},{"type":"unsupported","feature":"seed"},{"type":"unsupported","feature":"presencePenalty"},{"type":"unsupported","feature":"frequencyPenalty"},{"type":"unsupported","feature":"stopSequences"},{"type":"unsupported","feature":"conversation","details":"conversation and previousResponseId cannot be used together"},{"type":"unsupported","feature":"reasoningEffort","details":"reasoningEffort is not supported for non-reasoning models"},{"type":"unsupported","feature":"serviceTier","details":"priority processing is only available for supported models (gpt-4, gpt-5, gpt-5-mini, o3, o4-mini) and requires Enterprise access. gpt-5-nano is not supported"}]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"temperature\":0.5,\"top_p\":0.9,\"max_output_tokens\":512,\"conversation\":\"conv_1\",\"previous_response_id\":\"resp_x\",\"stream\":true}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ZCode/0.17.0 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1","x-session":"s1"}}],"providerParts":[{"type":"stream-start","warnings":[{"type":"unsupported","feature":"topK"},{"type":"unsupported","feature":"seed"},{"type":"unsupported","feature":"presencePenalty"},{"type":"unsupported","feature":"frequencyPenalty"},{"type":"unsupported","feature":"stopSequences"},{"type":"unsupported","feature":"conversation","details":"conversation and previousResponseId cannot be used together"},{"type":"unsupported","feature":"reasoningEffort","details":"reasoningEffort is not supported for non-reasoning models"},{"type":"unsupported","feature":"serviceTier","details":"priority processing is only available for supported models (gpt-4, gpt-5, gpt-5-mini, o3, o4-mini) and requires Enterprise access. gpt-5-nano is not supported"}]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "reasoning_model_drops_sampling",
        r#"{"mode":"stream","model":"o3-mini","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"system","content":"sys"},{"role":"user","content":"Hi"}],"temperature":0.5,"topP":0.9,"allowSystemInMessages":true},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"o3-mini","input":[{"role":"developer","content":"sys"},{"role":"user","content":[{"type":"input_text","text":"Hi"}]}]}},"warnings":[{"type":"unsupported","feature":"temperature","details":"temperature is not supported for reasoning models"},{"type":"unsupported","feature":"topP","details":"topP is not supported for reasoning models"}]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"o3-mini\",\"input\":[{\"role\":\"developer\",\"content\":\"sys\"},{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[{"type":"unsupported","feature":"temperature","details":"temperature is not supported for reasoning models"},{"type":"unsupported","feature":"topP","details":"topP is not supported for reasoning models"}]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "tool_choice_required_strict",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":"required","tools":{"get_weather":{"description":"Get the weather","inputSchema":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false},"strict":true}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"tools":[{"type":"function","name":"get_weather","description":"Get the weather","parameters":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"],"additionalProperties":false},"strict":true}],"tool_choice":"required"}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"function\",\"name\":\"get_weather\",\"description\":\"Get the weather\",\"parameters\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}},\"required\":[\"city\"],\"additionalProperties\":false},\"strict\":true}],\"tool_choice\":\"required\",\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "tool_choice_specific",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":{"type":"tool","toolName":"read"},"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"tools":[{"type":"function","name":"read","description":"Read a file","parameters":{"type":"object","properties":{"path":{"type":"string"}}}},{"type":"function","name":"write","description":"Write","parameters":{"type":"object","properties":{"x":{"type":"number"}}}}],"tool_choice":{"type":"function","name":"read"}}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"function\",\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}},{\"type\":\"function\",\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}],\"tool_choice\":{\"type\":\"function\",\"name\":\"read\"},\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
    (
        "tool_choice_none",
        r#"{"mode":"stream","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"toolChoice":"none","tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"text/event-stream","x-request-id":"req-1"},"body":"event: response.created\ndata: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":1700000000,\"model\":\"gpt-test-0613\",\"status\":\"in_progress\"}}\n\nevent: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"in_progress\",\"role\":\"assistant\",\"content\":[]}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"ok\",\"logprobs\":[]}\n\nevent: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\",\"status\":\"completed\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"ok\",\"annotations\":[]}]}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":10,\"output_tokens\":3,\"total_tokens\":13}}}\n\n","split":7}]}"#,
        r#"{"parts":[{"type":"start"},{"type":"start-step","request":{"body":{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"tools":[{"type":"function","name":"read","description":"Read a file","parameters":{"type":"object","properties":{"path":{"type":"string"}}}},{"type":"function","name":"write","description":"Write","parameters":{"type":"object","properties":{"x":{"type":"number"}}}}],"tool_choice":"none"}},"warnings":[]},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","text":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish-step","finishReason":"stop","usage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"input_tokens":10,"output_tokens":3},"reasoningTokens":0,"cachedInputTokens":0},"providerMetadata":{"openai":{"responseId":"resp_1"}},"response":{"id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613","headers":{"content-type":"text/event-stream","x-request-id":"req-1"}}},{"type":"finish","finishReason":"stop","totalUsage":{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"reasoningTokens":0,"cachedInputTokens":0}}],"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"function\",\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}},{\"type\":\"function\",\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}],\"tool_choice\":\"none\",\"stream\":true}"}],"providerParts":[{"type":"stream-start","warnings":[]},{"type":"response-metadata","id":"resp_1","timestamp":"2023-11-14T22:13:20.000Z","modelId":"gpt-test-0613"},{"type":"text-start","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"text-delta","id":"msg_1","delta":"ok"},{"type":"text-end","id":"msg_1","providerMetadata":{"openai":{"itemId":"msg_1"}}},{"type":"finish","finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":10,"noCache":10,"cacheRead":0},"outputTokens":{"total":3,"text":3,"reasoning":0},"raw":{"input_tokens":10,"output_tokens":3}},"providerMetadata":{"openai":{"responseId":"resp_1"}}}]}"#,
    ),
];

/// `./x js lanes/m1/probe_openai_responses.mjs generate`
const GENERATE_CASES: &[(&str, &str, &str)] = &[
    (
        "gen_text",
        r#"{"mode":"generate","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"resp_9\",\"object\":\"response\",\"created_at\":1700000001,\"model\":\"gpt-test-0613\",\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"id\":\"msg_9\",\"role\":\"assistant\",\"status\":\"completed\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hello!\",\"annotations\":[]}]}],\"usage\":{\"input_tokens\":5,\"output_tokens\":2,\"total_tokens\":7}}","split":0}]}"#,
        r#"{"result":{"text":"Hello!","reasoning":[],"content":[{"type":"text","text":"Hello!","providerMetadata":{"openai":{"itemId":"msg_9"}}}],"finishReason":"stop","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"openai":{"responseId":"resp_9"}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[{"type":"message","id":"msg_9","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Hello!","annotations":[]}]}],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7}}},"output":"Hello!"},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}]}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1"}}],"providerCall":{"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"Hello!","providerMetadata":{"openai":{"itemId":"msg_9"}}}],"finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0},"outputTokens":{"total":2,"text":2,"reasoning":0},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[{"type":"message","id":"msg_9","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Hello!","annotations":[]}]}],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7}}},"providerMetadata":{"openai":{"responseId":"resp_9"}},"warnings":[]}}"#,
    ),
    (
        "gen_reasoning_tools",
        r#"{"mode":"generate","model":"gpt-5","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"tools":{"read":{"description":"Read a file","inputSchema":{"type":"object","properties":{"path":{"type":"string"}}}},"write":{"description":"Write","inputSchema":{"type":"object","properties":{"x":{"type":"number"}}}}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"resp_9\",\"object\":\"response\",\"created_at\":1700000001,\"model\":\"gpt-test-0613\",\"status\":\"completed\",\"output\":[{\"type\":\"reasoning\",\"id\":\"rs_9\",\"encrypted_content\":\"enc-9\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"need files\"}]},{\"type\":\"reasoning\",\"id\":\"rs_10\",\"summary\":[]},{\"type\":\"function_call\",\"id\":\"fc_r\",\"call_id\":\"call_r\",\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"a\\\"}\",\"status\":\"completed\"},{\"type\":\"function_call\",\"id\":\"fc_w\",\"call_id\":\"call_w\",\"name\":\"write\",\"arguments\":\"{\\\"x\\\":2}\",\"status\":\"completed\"}],\"usage\":{\"input_tokens\":50,\"input_tokens_details\":{\"cached_tokens\":30},\"output_tokens\":20,\"output_tokens_details\":{\"reasoning_tokens\":5},\"total_tokens\":70},\"service_tier\":\"default\"}","split":0}]}"#,
        r#"{"result":{"text":"","reasoningText":"need files","reasoning":[{"type":"reasoning","text":"need files","providerMetadata":{"openai":{"itemId":"rs_9","reasoningEncryptedContent":"enc-9"}}},{"type":"reasoning","text":"","providerMetadata":{"openai":{"itemId":"rs_10","reasoningEncryptedContent":null}}}],"content":[{"type":"reasoning","text":"need files","providerMetadata":{"openai":{"itemId":"rs_9","reasoningEncryptedContent":"enc-9"}}},{"type":"reasoning","text":"","providerMetadata":{"openai":{"itemId":"rs_10","reasoningEncryptedContent":null}}},{"type":"tool-call","toolCallId":"call_r","toolName":"read","input":{"path":"a"},"providerMetadata":{"openai":{"itemId":"fc_r"}}},{"type":"tool-call","toolCallId":"call_w","toolName":"write","input":{"x":2},"providerMetadata":{"openai":{"itemId":"fc_w"}}}],"finishReason":"tool-calls","usage":{"inputTokens":50,"inputTokenDetails":{"noCacheTokens":20,"cacheReadTokens":30},"outputTokens":20,"outputTokenDetails":{"textTokens":15,"reasoningTokens":5},"totalTokens":70,"raw":{"input_tokens":50,"input_tokens_details":{"cached_tokens":30},"output_tokens":20,"output_tokens_details":{"reasoning_tokens":5}},"reasoningTokens":5,"cachedInputTokens":30},"totalUsage":{"inputTokens":50,"inputTokenDetails":{"noCacheTokens":20,"cacheReadTokens":30},"outputTokens":20,"outputTokenDetails":{"textTokens":15,"reasoningTokens":5},"totalTokens":70,"reasoningTokens":5,"cachedInputTokens":30},"toolCalls":[{"type":"tool-call","toolCallId":"call_r","toolName":"read","input":{"path":"a"},"providerMetadata":{"openai":{"itemId":"fc_r"}}},{"type":"tool-call","toolCallId":"call_w","toolName":"write","input":{"x":2},"providerMetadata":{"openai":{"itemId":"fc_w"}}}],"toolResults":[],"warnings":[],"providerMetadata":{"openai":{"responseId":"resp_9","serviceTier":"default"}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[{"type":"reasoning","id":"rs_9","encrypted_content":"enc-9","summary":[{"type":"summary_text","text":"need files"}]},{"type":"reasoning","id":"rs_10","summary":[]},{"type":"function_call","id":"fc_r","call_id":"call_r","name":"read","arguments":"{\"path\":\"a\"}","status":"completed"},{"type":"function_call","id":"fc_w","call_id":"call_w","name":"write","arguments":"{\"x\":2}","status":"completed"}],"usage":{"input_tokens":50,"input_tokens_details":{"cached_tokens":30},"output_tokens":20,"output_tokens_details":{"reasoning_tokens":5},"total_tokens":70},"service_tier":"default"}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-5\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"tools\":[{\"type\":\"function\",\"name\":\"read\",\"description\":\"Read a file\",\"parameters\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"}}}},{\"type\":\"function\",\"name\":\"write\",\"description\":\"Write\",\"parameters\":{\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"number\"}}}}],\"tool_choice\":\"auto\"}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"reasoning","text":"need files","providerMetadata":{"openai":{"itemId":"rs_9","reasoningEncryptedContent":"enc-9"}}},{"type":"reasoning","text":"","providerMetadata":{"openai":{"itemId":"rs_10","reasoningEncryptedContent":null}}},{"type":"tool-call","toolCallId":"call_r","toolName":"read","input":"{\"path\":\"a\"}","providerMetadata":{"openai":{"itemId":"fc_r"}}},{"type":"tool-call","toolCallId":"call_w","toolName":"write","input":"{\"x\":2}","providerMetadata":{"openai":{"itemId":"fc_w"}}}],"finishReason":{"unified":"tool-calls"},"usage":{"inputTokens":{"total":50,"noCache":20,"cacheRead":30},"outputTokens":{"total":20,"text":15,"reasoning":5},"raw":{"input_tokens":50,"input_tokens_details":{"cached_tokens":30},"output_tokens":20,"output_tokens_details":{"reasoning_tokens":5}}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[{"type":"reasoning","id":"rs_9","encrypted_content":"enc-9","summary":[{"type":"summary_text","text":"need files"}]},{"type":"reasoning","id":"rs_10","summary":[]},{"type":"function_call","id":"fc_r","call_id":"call_r","name":"read","arguments":"{\"path\":\"a\"}","status":"completed"},{"type":"function_call","id":"fc_w","call_id":"call_w","name":"write","arguments":"{\"x\":2}","status":"completed"}],"usage":{"input_tokens":50,"input_tokens_details":{"cached_tokens":30},"output_tokens":20,"output_tokens_details":{"reasoning_tokens":5},"total_tokens":70},"service_tier":"default"}},"providerMetadata":{"openai":{"responseId":"resp_9","serviceTier":"default"}},"warnings":[]}}"#,
    ),
    (
        "gen_body_error",
        r#"{"mode":"generate","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"resp_9\",\"object\":\"response\",\"created_at\":1700000001,\"model\":\"gpt-test-0613\",\"status\":\"completed\",\"output\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":2,\"total_tokens\":7},\"error\":{\"message\":\"Bad thing\",\"type\":\"server_error\",\"param\":null,\"code\":\"server_error\"}}","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Bad thing","statusCode":400,"isRetryable":false,"url":"http://127.0.0.1:9/v1/responses","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7},"error":{"message":"Bad thing","type":"server_error","param":null,"code":"server_error"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}]}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_http_429",
        r#"{"mode":"generate","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"maxRetries":0},"responses":[{"status":429,"statusText":"Too Many Requests","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"error\":{\"message\":\"Rate limited\",\"type\":\"rate_limit\",\"code\":\"rate_limit_exceeded\"}}","split":0}]}"#,
        r#"{"thrown":{"name":"AI_APICallError","message":"Rate limited","statusCode":429,"isRetryable":true,"url":"http://127.0.0.1:9/v1/responses","requestBodyValues":"$body","responseHeaders":{"content-type":"application/json","x-request-id":"req-1"},"responseBody":"{\"error\":{\"message\":\"Rate limited\",\"type\":\"rate_limit\",\"code\":\"rate_limit_exceeded\"}}","data":{"error":{"message":"Rate limited","type":"rate_limit","code":"rate_limit_exceeded"}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}]}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1"}}]}"#,
    ),
    (
        "gen_output_json_schema",
        r#"{"mode":"generate","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}],"output":{"schema":{"type":"object","properties":{"a":{"type":"number"}},"required":["a"]}}},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"resp_9\",\"object\":\"response\",\"created_at\":1700000001,\"model\":\"gpt-test-0613\",\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"id\":\"msg_9\",\"role\":\"assistant\",\"status\":\"completed\",\"content\":[{\"type\":\"output_text\",\"text\":\"{\\\"a\\\":1}\",\"annotations\":[]}]}],\"usage\":{\"input_tokens\":5,\"output_tokens\":2,\"total_tokens\":7}}","split":0}]}"#,
        r#"{"result":{"text":"{\"a\":1}","reasoning":[],"content":[{"type":"text","text":"{\"a\":1}","providerMetadata":{"openai":{"itemId":"msg_9"}}}],"finishReason":"stop","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"openai":{"responseId":"resp_9"}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[{"type":"message","id":"msg_9","role":"assistant","status":"completed","content":[{"type":"output_text","text":"{\"a\":1}","annotations":[]}]}],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7}}},"output":{"a":1}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}],\"text\":{\"format\":{\"type\":\"json_schema\",\"strict\":true,\"name\":\"response\",\"schema\":{\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"number\"}},\"required\":[\"a\"]}}}}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1"}}],"providerCall":{"responseFormat":{"type":"json","schema":{"type":"object","properties":{"a":{"type":"number"}},"required":["a"]}},"prompt":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"headers":{"user-agent":"ai/6.0.193"}},"providerResult":{"content":[{"type":"text","text":"{\"a\":1}","providerMetadata":{"openai":{"itemId":"msg_9"}}}],"finishReason":{"unified":"stop"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0},"outputTokens":{"total":2,"text":2,"reasoning":0},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"completed","output":[{"type":"message","id":"msg_9","role":"assistant","status":"completed","content":[{"type":"output_text","text":"{\"a\":1}","annotations":[]}]}],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7}}},"providerMetadata":{"openai":{"responseId":"resp_9"}},"warnings":[]}}"#,
    ),
    (
        "gen_incomplete",
        r#"{"mode":"generate","model":"gpt-test","provider":{"baseURL":"http://127.0.0.1:9/v1","apiKey":"test-key","headers":{"X-Provider":"p1"}},"call":{"messages":[{"role":"user","content":"Hi"}]},"responses":[{"status":200,"statusText":"OK","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":"{\"id\":\"resp_9\",\"object\":\"response\",\"created_at\":1700000001,\"model\":\"gpt-test-0613\",\"status\":\"incomplete\",\"output\":[{\"type\":\"message\",\"id\":\"msg_9\",\"role\":\"assistant\",\"status\":\"incomplete\",\"content\":[{\"type\":\"output_text\",\"text\":\"par\",\"annotations\":[]}]}],\"usage\":{\"input_tokens\":5,\"output_tokens\":2,\"total_tokens\":7},\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}","split":0}]}"#,
        r#"{"result":{"text":"par","reasoning":[],"content":[{"type":"text","text":"par","providerMetadata":{"openai":{"itemId":"msg_9"}}}],"finishReason":"length","rawFinishReason":"max_output_tokens","usage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"raw":{"input_tokens":5,"output_tokens":2},"reasoningTokens":0,"cachedInputTokens":0},"totalUsage":{"inputTokens":5,"inputTokenDetails":{"noCacheTokens":5,"cacheReadTokens":0},"outputTokens":2,"outputTokenDetails":{"textTokens":2,"reasoningTokens":0},"totalTokens":7,"reasoningTokens":0,"cachedInputTokens":0},"toolCalls":[],"toolResults":[],"warnings":[],"providerMetadata":{"openai":{"responseId":"resp_9"}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"incomplete","output":[{"type":"message","id":"msg_9","role":"assistant","status":"incomplete","content":[{"type":"output_text","text":"par","annotations":[]}]}],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7},"incomplete_details":{"reason":"max_output_tokens"}}},"output":{"$rejected":{"name":"AI_NoOutputGeneratedError","message":"No output generated."}}},"requests":[{"url":"http://127.0.0.1:9/v1/responses","method":"POST","body":"{\"model\":\"gpt-test\",\"input\":[{\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Hi\"}]}]}","headers":{"authorization":"Bearer test-key","content-type":"application/json","user-agent":"ai/6.0.193 ai-sdk/provider-utils/4.0.27 runtime/bun/1.4.2","x-provider":"p1"}}],"providerResult":{"content":[{"type":"text","text":"par","providerMetadata":{"openai":{"itemId":"msg_9"}}}],"finishReason":{"unified":"length","raw":"max_output_tokens"},"usage":{"inputTokens":{"total":5,"noCache":5,"cacheRead":0},"outputTokens":{"total":2,"text":2,"reasoning":0},"raw":{"input_tokens":5,"output_tokens":2}},"request":{"body":"$body"},"response":{"id":"resp_9","timestamp":"2023-11-14T22:13:21.000Z","modelId":"gpt-test-0613","headers":{"content-type":"application/json","x-request-id":"req-1"},"body":{"id":"resp_9","object":"response","created_at":1700000001,"model":"gpt-test-0613","status":"incomplete","output":[{"type":"message","id":"msg_9","role":"assistant","status":"incomplete","content":[{"type":"output_text","text":"par","annotations":[]}]}],"usage":{"input_tokens":5,"output_tokens":2,"total_tokens":7},"incomplete_details":{"reason":"max_output_tokens"}}},"providerMetadata":{"openai":{"responseId":"resp_9"}},"warnings":[]}}"#,
    ),
];
