//! `chat_client`: the endpoint side of the chat screen (`polybius chat`) that is not a model
//! request: the endpoint and sampling settings, `GET <base>/models` (model ids, llama.cpp
//! detection, context window), the events the worker threads report to the screen, and the
//! parser of a raw stream chunk, which the agent loop uses for the llama.cpp fields the SDK does
//! not read (`prompt_progress`, `timings`).
//!
//! The model requests themselves go through zc-aisdk (`chat_agent`); no sampling parameter the
//! user did not set is sent, so the server's own defaults apply.

use std::thread;

use serde_json::Value;
use zc_net::client::{Client, ClientOptions};
use zc_net::fetch::{FetchRequest, fetch};
use zc_rt::{CancelToken, Sender};

use crate::chat_approval::ApprovalEvent;
use crate::chat_parts::{CompactionEntry, PartChange};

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

/// What a `/compact` command turn reports (`chat_agent::run_compact_command`).
#[derive(Clone, Debug, PartialEq)]
pub enum CompactionEvent {
    /// The command's entry changed status (started, retrying, completed, skipped, failed,
    /// interrupted); it carries the history once completed.
    Progress(Box<CompactionEntry>),
    /// The command turn is over: the line it answers (`Compacted`, the skip text, `Compact
    /// failed`; none when interrupted), the notice of a failed save, and how it ended.
    Ended {
        /// The answer line.
        answer: Option<String>,
        /// The notice of a failed save (saving stopped).
        notice: Option<String>,
        /// How it ended.
        end: TurnEnd,
    },
}

/// What the worker threads report to the screen. Every `millis` of a turn counts from the
/// start of the turn's current model request.
#[derive(Clone, Debug, PartialEq)]
pub enum NetEvent {
    /// The answer to the model list request.
    Models(Result<Vec<ModelInfo>, String>),
    /// The response head of the current request arrived after `millis`.
    Head {
        /// The turn the event belongs to.
        turn: u64,
        /// Milliseconds since the request was sent.
        millis: u64,
    },
    /// A piece of the current request's stream.
    Delta {
        /// The turn the event belongs to.
        turn: u64,
        /// Milliseconds since the request was sent.
        millis: u64,
        /// The piece.
        delta: Delta,
    },
    /// The turn sends its next model request (a step after the first: tool results or a
    /// continuation prompt went in).
    StepStarted {
        /// The turn the event belongs to.
        turn: u64,
        /// Characters of all messages of the request.
        sent_chars: u64,
    },
    /// A change to the reply's parts that is not a stream piece (a tool call, its state and
    /// result, the end of a step's stream, a continuation prompt).
    Part {
        /// The turn the event belongs to.
        turn: u64,
        /// The change.
        change: PartChange,
    },
    /// The guard stopped a request (R27: the context is full and may not compact); the turn
    /// ends next with `TurnEnd::Failed(text)`. `first_request`: it was the first request of a
    /// prompt turn, so the prompt was never sent: the screen takes it out of the conversation,
    /// shows `text` as an error line and puts the prompt back into the input box.
    ContextFull {
        /// The turn the event belongs to.
        turn: u64,
        /// The guard's line (`chat_compact::context_full_text`).
        text: String,
        /// The prompt of the turn was not sent.
        first_request: bool,
    },
    /// A turn is over.
    Ended {
        /// The turn the event belongs to.
        turn: u64,
        /// Milliseconds since the current request was sent.
        millis: u64,
        /// How it ended.
        end: TurnEnd,
    },
    /// A `/compact` command turn (it has no reply): its separator row changed status, or it
    /// ended.
    Compaction(CompactionEvent),
    /// The built-in memory recalled earlier turns for the turn's prompt (the block XKS-Memory
    /// hands to a harness; its first line is its heading).
    Recalled {
        /// The turn the event belongs to.
        turn: u64,
        /// The block.
        block: String,
    },
    /// A text for the transcript that the model does not see (a `/memory` answer, a failed
    /// write of the session store). One that comes while a reply streams is shown after it.
    Notice {
        /// The text.
        text: String,
        /// Shown as an error.
        error: bool,
    },
    /// A background command's completion notice was queued (the wake of
    /// `ExecPorts::set_background_task_notice_wake`, from the tracker's thread): when no turn
    /// runs the screen starts a notice turn (`chat::begin_idle_notice_turn`).
    TaskNotice,
    /// A tool call of the turn waits for the user, or stopped waiting (the approval queue and
    /// status of the permission requester, `chat_approval`).
    Approval {
        /// The turn the event belongs to.
        turn: u64,
        /// The change.
        event: ApprovalEvent,
    },
    /// A subagent of the turn started or ended (`chat_subagent`; the sidebar's section).
    Subagent {
        /// The turn the event belongs to.
        turn: u64,
        /// The change.
        change: crate::chat_subagent::SubagentChange,
    },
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

fn authorised(request: FetchRequest, endpoint: &Endpoint) -> FetchRequest {
    match &endpoint.api_key {
        Some(key) => request.header("authorization", &format!("Bearer {key}")),
        None => request,
    }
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
    use serde_json::json;

    #[test]
    fn endpoint_is_normalised_and_shows_its_host() {
        let endpoint = Endpoint::new(" http://127.0.0.1:8080/v1/ ", Some(String::new()));
        assert_eq!(endpoint.base_url, "http://127.0.0.1:8080/v1");
        assert_eq!(endpoint.api_key, None);
        assert_eq!(endpoint.host(), "127.0.0.1:8080");
        assert_eq!(Endpoint::new("localhost:1/v1", None).host(), "localhost:1");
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
