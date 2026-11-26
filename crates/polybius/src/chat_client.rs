//! `chat_client`: the network side of the interim chat screen (`polybius chat`).
//!
//! It speaks the OpenAI chat-completions wire format to one endpoint: `GET <base>/models` to
//! learn the model ids and `POST <base>/chat/completions` with `stream: true`. Every request
//! runs on its own thread and reports through a mailbox, so the screen never blocks on the
//! network. This is a direct client for the time before the ported agent runtime exists; it
//! sends no sampling parameter the caller did not set, so the server's own defaults apply.

use std::thread;
use std::time::Instant;

use serde_json::{Map, Value, json};
use zc_net::client::{Client, ClientOptions};
use zc_net::fetch::{FetchBody, FetchRequest, fetch};
use zc_net::sse::SseStream;
use zc_rt::{CancelToken, Sender};

/// Where the requests go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The API root without a trailing slash, for example `http://127.0.0.1:8080/v1`.
    pub base_url: String,
    /// Sent as a bearer token when present.
    pub api_key: Option<String>,
}

impl Endpoint {
    /// Normalises the base URL (no trailing slash).
    pub fn new(base_url: &str, api_key: Option<String>) -> Endpoint {
        Endpoint {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: api_key.filter(|key| !key.is_empty()),
        }
    }

    /// The host and port part of the base URL, for display.
    pub fn host(&self) -> &str {
        let rest = self
            .base_url
            .split_once("://")
            .map_or(self.base_url.as_str(), |(_, rest)| rest);
        rest.split('/').next().unwrap_or(rest)
    }
}

/// Request settings the user set explicitly. `None` leaves the server's default in force.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sampling {
    /// `temperature`.
    pub temperature: Option<f64>,
    /// `top_p`.
    pub top_p: Option<f64>,
    /// `max_completion_tokens`.
    pub max_tokens: Option<u64>,
}

/// One message of the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireMessage {
    /// `system`, `user` or `assistant`.
    pub role: &'static str,
    /// The text.
    pub content: String,
}

/// One piece of information from a stream chunk.
#[derive(Clone, Debug, PartialEq)]
pub enum Delta {
    /// Thinking text (`reasoning_content` or `reasoning`).
    Reasoning(String),
    /// Answer text.
    Text(String),
    /// Token counts from the `usage` object.
    Usage {
        /// Tokens of the prompt.
        prompt_tokens: u64,
        /// Tokens generated.
        completion_tokens: u64,
    },
    /// Prompt processing progress (`prompt_progress` of a llama.cpp server).
    Progress(Progress),
    /// The server's own measurements so far (`timings` of a llama.cpp server).
    Timings(Timings),
    /// The finish reason of the choice.
    Finish(String),
    /// An error object sent inside the stream.
    ServerError(String),
}

/// How far the server is with the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Tokens of the whole prompt.
    pub total: u64,
    /// Tokens the server already had in its cache.
    pub cache: u64,
    /// Tokens done so far, the cached ones included.
    pub processed: u64,
    /// Milliseconds spent processing.
    pub time_ms: u64,
}

/// The server's measurements of a turn, as of the chunk that carried them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timings {
    /// Prompt tokens the server processed itself (the cached ones are not counted).
    pub prompt_tokens: u64,
    /// Prompt tokens per second.
    pub prompt_speed: f64,
    /// Tokens generated so far.
    pub predicted_tokens: u64,
    /// Generated tokens per second.
    pub speed: f64,
    /// Draft tokens proposed and accepted, when the server decodes speculatively.
    pub draft: Option<(u64, u64)>,
}

/// One model of the endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    /// The id requests name.
    pub id: String,
    /// The server is llama.cpp (`owned_by` says so): it understands the progress and timing
    /// request fields.
    pub llama_cpp: bool,
    /// The context window in tokens, when the server tells (`meta.n_ctx`).
    pub context_window: Option<u64>,
}

/// How a turn ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TurnEnd {
    /// The stream ran to its end.
    Complete,
    /// The user stopped it.
    Stopped,
    /// The request or the stream failed.
    Failed(String),
}

/// What the network threads report to the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum NetEvent {
    /// The answer to the model list request.
    Models(Result<Vec<ModelInfo>, String>),
    /// The response head of a turn arrived after `millis`.
    Head {
        /// The turn the event belongs to.
        turn: u64,
        /// Milliseconds since the request was sent.
        millis: u64,
    },
    /// A piece of a turn's stream.
    Delta {
        /// The turn the event belongs to.
        turn: u64,
        /// Milliseconds since the request was sent.
        millis: u64,
        /// The piece.
        delta: Delta,
    },
    /// A turn is over.
    Ended {
        /// The turn the event belongs to.
        turn: u64,
        /// Milliseconds since the request was sent.
        millis: u64,
        /// How it ended.
        end: TurnEnd,
    },
}

/// The body of a streamed chat completion request. Keys are in a fixed order. `live_stats`
/// asks a llama.cpp server for prompt progress and per-token timings in the stream.
pub fn request_body(
    model: &str,
    messages: &[WireMessage],
    sampling: &Sampling,
    live_stats: bool,
) -> Value {
    let mut body = Map::new();
    body.insert("model".to_string(), json!(model));
    body.insert(
        "messages".to_string(),
        Value::Array(
            messages
                .iter()
                .map(|message| json!({ "role": message.role, "content": message.content }))
                .collect(),
        ),
    );
    body.insert("stream".to_string(), json!(true));
    body.insert(
        "stream_options".to_string(),
        json!({ "include_usage": true }),
    );
    if live_stats {
        body.insert("timings_per_token".to_string(), json!(true));
        body.insert("return_progress".to_string(), json!(true));
    }
    if let Some(temperature) = sampling.temperature {
        body.insert("temperature".to_string(), json!(temperature));
    }
    if let Some(top_p) = sampling.top_p {
        body.insert("top_p".to_string(), json!(top_p));
    }
    if let Some(max_tokens) = sampling.max_tokens {
        body.insert("max_completion_tokens".to_string(), json!(max_tokens));
    }
    Value::Object(body)
}

/// The pieces of one `data:` payload of the stream. `Err` when the payload is not JSON.
pub fn parse_chunk(data: &str) -> Result<Vec<Delta>, String> {
    let chunk: Value = serde_json::from_str(data)
        .map_err(|err| format!("stream chunk is not JSON ({err}): {}", excerpt(data, 120)))?;
    let mut out = Vec::new();
    if let Some(error) = chunk.get("error").filter(|error| !error.is_null()) {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .map_or_else(|| error.to_string(), str::to_string);
        out.push(Delta::ServerError(message));
        return Ok(out);
    }
    let choice = &chunk["choices"][0];
    for key in ["reasoning_content", "reasoning"] {
        if let Some(piece) = choice["delta"][key]
            .as_str()
            .filter(|piece| !piece.is_empty())
        {
            out.push(Delta::Reasoning(piece.to_string()));
            break;
        }
    }
    if let Some(piece) = choice["delta"]["content"]
        .as_str()
        .filter(|piece| !piece.is_empty())
    {
        out.push(Delta::Text(piece.to_string()));
    }
    if let Some(reason) = choice["finish_reason"].as_str() {
        out.push(Delta::Finish(reason.to_string()));
    }
    if let Some(usage) = chunk.get("usage").filter(|usage| usage.is_object()) {
        out.push(Delta::Usage {
            prompt_tokens: usage["prompt_tokens"].as_u64().unwrap_or(0),
            completion_tokens: usage["completion_tokens"].as_u64().unwrap_or(0),
        });
    }
    if let Some(progress) = chunk
        .get("prompt_progress")
        .filter(|value| value.is_object())
    {
        out.push(Delta::Progress(Progress {
            total: progress["total"].as_u64().unwrap_or(0),
            cache: progress["cache"].as_u64().unwrap_or(0),
            processed: progress["processed"].as_u64().unwrap_or(0),
            time_ms: progress["time_ms"].as_u64().unwrap_or(0),
        }));
    }
    if let Some(timings) = chunk.get("timings").filter(|value| value.is_object()) {
        let rate = |key: &str| {
            timings[key]
                .as_f64()
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(0.0)
        };
        out.push(Delta::Timings(Timings {
            prompt_tokens: timings["prompt_n"].as_u64().unwrap_or(0),
            prompt_speed: rate("prompt_per_second"),
            predicted_tokens: timings["predicted_n"].as_u64().unwrap_or(0),
            speed: rate("predicted_per_second"),
            draft: timings["draft_n"]
                .as_u64()
                .zip(timings["draft_n_accepted"].as_u64()),
        }));
    }
    Ok(out)
}

/// The models of a `GET /models` answer (`data[]`).
pub fn parse_models(body: &Value) -> Vec<ModelInfo> {
    body["data"]
        .as_array()
        .map(|models| {
            models
                .iter()
                .filter_map(|model| {
                    Some(ModelInfo {
                        id: model["id"].as_str()?.to_string(),
                        llama_cpp: model["owned_by"].as_str() == Some("llamacpp"),
                        context_window: model["meta"]["n_ctx"].as_u64().filter(|n| *n > 0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Asks the endpoint for its models on a new thread; the answer is one [`NetEvent::Models`].
pub fn spawn_models(endpoint: Endpoint, tx: Sender<NetEvent>) {
    thread::spawn(move || {
        let _ = tx.send(NetEvent::Models(fetch_models(&endpoint)));
    });
}

/// One blocking model list request.
pub fn fetch_models(endpoint: &Endpoint) -> Result<Vec<ModelInfo>, String> {
    let client = Client::new(ClientOptions::default());
    let cancel = CancelToken::new();
    let url = format!("{}/models", endpoint.base_url);
    let response = fetch(
        &client,
        authorised(FetchRequest::get(&url), endpoint),
        &cancel,
    )
    .map_err(|err| format!("cannot reach {url}: {err}"))?;
    let status = response.status;
    if status != 200 {
        let text = response.text().unwrap_or_default();
        return Err(format!(
            "{url} answered HTTP {status}: {}",
            excerpt(&text, 200)
        ));
    }
    let body = response
        .json()
        .map_err(|err| format!("{url} did not answer with JSON: {err}"))?;
    let models = parse_models(&body);
    if models.is_empty() {
        return Err(format!("{url} lists no model"));
    }
    Ok(models)
}

/// Runs one streamed chat completion on a new thread. Every event carries `turn`; the last one
/// is always [`NetEvent::Ended`]. Cancelling `cancel` ends the turn as [`TurnEnd::Stopped`].
pub fn spawn_turn(
    endpoint: Endpoint,
    body: Value,
    turn: u64,
    cancel: CancelToken,
    tx: Sender<NetEvent>,
) {
    thread::spawn(move || {
        let started = Instant::now();
        let end = run_turn(&endpoint, &body, turn, &cancel, &tx, started);
        let end = match end {
            Err(_) if cancel.is_cancelled() => TurnEnd::Stopped,
            Err(message) => TurnEnd::Failed(message),
            Ok(()) => TurnEnd::Complete,
        };
        let _ = tx.send(NetEvent::Ended {
            turn,
            millis: millis_since(started),
            end,
        });
    });
}

fn run_turn(
    endpoint: &Endpoint,
    body: &Value,
    turn: u64,
    cancel: &CancelToken,
    tx: &Sender<NetEvent>,
    started: Instant,
) -> Result<(), String> {
    // A long prompt can keep the server silent for minutes before the first token, so there
    // is no idle limit here; the user ends a turn with Escape.
    let client = Client::new(ClientOptions {
        idle_timeout: None,
        ..ClientOptions::default()
    });
    let url = format!("{}/chat/completions", endpoint.base_url);
    let request = authorised(
        FetchRequest::post(&url, FetchBody::Text(body.to_string()))
            .header("content-type", "application/json")
            .header("accept", "text/event-stream"),
        endpoint,
    );
    let response =
        fetch(&client, request, cancel).map_err(|err| format!("request to {url} failed: {err}"))?;
    let status = response.status;
    if status != 200 {
        let text = response.text().unwrap_or_default();
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| value["error"]["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| excerpt(&text, 300));
        return Err(format!("HTTP {status}: {detail}"));
    }
    let _ = tx.send(NetEvent::Head {
        turn,
        millis: millis_since(started),
    });
    let mut stream = SseStream::new(response.into_body());
    while let Some(event) = stream
        .next(cancel)
        .map_err(|err| format!("stream failed: {err}"))?
    {
        if event.data == "[DONE]" {
            break;
        }
        if event.data.is_empty() {
            continue;
        }
        for delta in parse_chunk(&event.data)? {
            if let Delta::ServerError(message) = delta {
                return Err(message);
            }
            let _ = tx.send(NetEvent::Delta {
                turn,
                millis: millis_since(started),
                delta,
            });
        }
    }
    Ok(())
}

fn authorised(request: FetchRequest, endpoint: &Endpoint) -> FetchRequest {
    match &endpoint.api_key {
        Some(key) => request.header("authorization", &format!("Bearer {key}")),
        None => request,
    }
}

fn millis_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn excerpt(text: &str, max_chars: usize) -> String {
    let flat = text.replace(['\n', '\r'], " ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let mut cut: String = flat.chars().take(max_chars).collect();
        cut.push_str("...");
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_is_normalised_and_shows_its_host() {
        let endpoint = Endpoint::new(" http://127.0.0.1:8080/v1/ ", Some(String::new()));
        assert_eq!(endpoint.base_url, "http://127.0.0.1:8080/v1");
        assert_eq!(endpoint.api_key, None);
        assert_eq!(endpoint.host(), "127.0.0.1:8080");
        assert_eq!(Endpoint::new("localhost:1/v1", None).host(), "localhost:1");
    }

    #[test]
    fn request_body_has_a_fixed_key_order_and_no_unset_sampling() {
        let messages = [
            WireMessage {
                role: "system",
                content: "be brief".to_string(),
            },
            WireMessage {
                role: "user",
                content: "hi".to_string(),
            },
        ];
        let plain = request_body("m", &messages, &Sampling::default(), false);
        assert_eq!(
            plain.to_string(),
            r#"{"model":"m","messages":[{"role":"system","content":"be brief"},{"role":"user","content":"hi"}],"stream":true,"stream_options":{"include_usage":true}}"#
        );
        let tuned = request_body(
            "m",
            &messages[1..],
            &Sampling {
                temperature: Some(0.5),
                top_p: Some(0.95),
                max_tokens: Some(64),
            },
            true,
        );
        assert_eq!(
            tuned.to_string(),
            r#"{"model":"m","messages":[{"role":"user","content":"hi"}],"stream":true,"stream_options":{"include_usage":true},"timings_per_token":true,"return_progress":true,"temperature":0.5,"top_p":0.95,"max_completion_tokens":64}"#
        );
    }

    #[test]
    fn chunks_yield_reasoning_text_finish_usage_and_speed() {
        assert_eq!(
            parse_chunk(r#"{"choices":[{"delta":{"role":"assistant","content":null}}]}"#),
            Ok(vec![])
        );
        assert_eq!(
            parse_chunk(r#"{"choices":[{"delta":{"reasoning_content":"hm"}}]}"#),
            Ok(vec![Delta::Reasoning("hm".to_string())])
        );
        assert_eq!(
            parse_chunk(r#"{"choices":[{"delta":{"reasoning":"hm","content":"A"}}]}"#),
            Ok(vec![
                Delta::Reasoning("hm".to_string()),
                Delta::Text("A".to_string())
            ])
        );
        assert_eq!(
            parse_chunk(
                r#"{"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":34},"timings":{"predicted_per_second":48.25}}"#
            ),
            Ok(vec![
                Delta::Finish("stop".to_string()),
                Delta::Usage {
                    prompt_tokens: 12,
                    completion_tokens: 34
                },
                Delta::Timings(Timings {
                    prompt_tokens: 0,
                    prompt_speed: 0.0,
                    predicted_tokens: 0,
                    speed: 48.25,
                    draft: None
                }),
            ])
        );
        assert_eq!(
            parse_chunk(r#"{"choices":[],"usage":{"prompt_tokens":1,"completion_tokens":2}}"#),
            Ok(vec![Delta::Usage {
                prompt_tokens: 1,
                completion_tokens: 2
            }])
        );
    }

    #[test]
    fn error_objects_and_broken_chunks_are_reported() {
        assert_eq!(
            parse_chunk(r#"{"error":{"message":"context too long","code":400}}"#),
            Ok(vec![Delta::ServerError("context too long".to_string())])
        );
        assert_eq!(
            parse_chunk(r#"{"error":"boom"}"#),
            Ok(vec![Delta::ServerError("\"boom\"".to_string())])
        );
        let broken = parse_chunk("{not json").unwrap_err();
        assert!(broken.starts_with("stream chunk is not JSON"), "{broken}");
    }

    #[test]
    fn model_ids_are_read_from_the_list() {
        let body: Value = serde_json::from_str(
            r#"{"object":"list","data":[{"id":"a"},{"name":"x"},{"id":"b"}]}"#,
        )
        .unwrap();
        let models = parse_models(&body);
        assert!(!models[0].llama_cpp && models[0].context_window.is_none());
        let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert!(parse_models(&json!({})).is_empty());
    }

    #[test]
    fn excerpts_are_flattened_and_cut() {
        assert_eq!(excerpt("a\nb", 10), "a b");
        assert_eq!(excerpt("abcdef", 3), "abc...");
    }
}
