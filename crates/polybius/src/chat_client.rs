//! `chat_client`: the endpoint side of the chat screen (`polybius chat`) that is not a model
//! request: the endpoint and sampling settings, `GET <base>/models` (model ids, llama.cpp
//! detection, context window), the events the worker threads report to the screen, and the
//! parser of a raw stream chunk, which the agent loop uses for the llama.cpp fields the SDK does
//! not read (`prompt_progress`, `timings`).
//!
//! The model requests themselves go through zc-aisdk (`chat_agent`); no sampling parameter the
//! user did not set is sent, so the server's own defaults apply.
//!
//! The refusals of the model list name the endpoint's address without its user name, its
//! password and the content of its query. ON PURPOSE the refusal of a status shows up to 200
//! characters of the answer: the user's own endpoint tells the user why it failed, on the
//! offline notice of the screen and in the error of `polybius chat --check`; a search found no
//! writer of either to a file. ON PURPOSE the error of [`parse_chunk`] shows up to 120
//! characters of a chunk that is not JSON: its one caller outside tests drops that error.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use serde_json::Value;
use zc_aisdk::error::{AiError, NamedError};
use zc_aisdk::fetch::{
    Fetch, FetchFailed, FetchRequest as ModelFetchRequest, FetchResponse, ResponseBody, SharedFetch,
};
use zc_aisdk::types::HeaderList;
use zc_net::client::{Client, ClientOptions};
use zc_net::error::{NetError, Phase};
use zc_net::fetch::{FetchRequest, fetch};
use zc_net::proxy::ProxyConfig;
use zc_net::tls::TlsConfig;
use zc_option_map::{
    CompiledModelOptionMaps, ModelOptionMapSpec, ModelOptionMapSpecs, ModelOptionValues,
    compile_model_option_maps,
};
use zc_rt::{CancelToken, Sender};

use crate::chat_approval::ApprovalEvent;
use crate::chat_config::{ReasoningRule, ScreenEndpoint, presence};
use crate::chat_parts::{CompactionEntry, PartChange};
use crate::chat_session::PROVIDER_ID;

/// The length of a text that can hold a secret, for a debug text.
struct Length(usize);

impl std::fmt::Debug for Length {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// The names of headers with the length of each value, for a debug text.
struct HeaderLengths<'a>(&'a [(String, String)]);

impl std::fmt::Debug for HeaderLengths<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lengths = self.0.iter();
        f.debug_map()
            .entries(lengths.map(|(name, value)| (name, Length(value.len()))))
            .finish()
    }
}

/// Where the requests go. The debug text says of the API key only whether it is there, cuts the
/// address and names the values of the headers by their lengths.
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The API root without a trailing slash, for example `http://127.0.0.1:8080/v1`.
    pub base_url: String,
    /// Sent as a bearer token when present.
    pub api_key: Option<String>,
    /// The provider: `polybius` for the screen's own endpoint (`--base-url`, the variables, the
    /// build's default), which is asked for its models; a configured provider's id otherwise
    /// (R-CFG-5), which is never asked for a list.
    pub provider_id: String,
    /// The provider's own request headers (`api.headers` of the user's declaration), in
    /// declaration order. The original's identifying headers are never sent (answer 5 of
    /// `lanes/t4/BRIEF-2.md`).
    pub headers: Vec<(String, String)>,
    /// The reasoning rule of a configured model: its option maps patch the body of every turn
    /// request, as the original's `createModelOptionMapFetch` does ([`Endpoint::option_map_fetch`]).
    pub reasoning: Option<ReasoningRule>,
    /// The output budget a configured model declares (`optionSpecs.maxOutputTokens.max`).
    pub max_output_tokens: Option<u64>,
    /// Every turn fails with this text before any request (the configuration names models and
    /// none can run: the original's `Model creation failed`).
    pub refusal: Option<String>,
    /// The configuration's network settings of the model requests (R-CFG-9).
    pub network: EndpointNetwork,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field(
                "base_url",
                &zc_net::url::address_for_message(&self.base_url),
            )
            .field("api_key", &presence(&self.api_key))
            .field("provider_id", &self.provider_id)
            .field("headers", &HeaderLengths(&self.headers))
            .field("reasoning", &self.reasoning)
            .field("max_output_tokens", &self.max_output_tokens)
            .field("refusal", &self.refusal)
            .field("network", &self.network)
            .finish()
    }
}

/// The network settings of the model requests from the loaded configuration (R-CFG-9). All
/// empty without a configuration, so that the requests go out exactly as before: no idle limit
/// on a stream (a long prompt can keep a server silent for minutes), no proxy, the bundled trust
/// roots. The debug text cuts the proxy's address and names the certificates by their length.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EndpointNetwork {
    /// `modelStream.idleTimeoutMs`, only when a configuration layer sets it (the original's
    /// default of 600,000 ms is not applied: the screen had no idle limit before it read the
    /// configuration): a turn's stream that brings nothing for this long fails with the
    /// original's text ([`EndpointNetwork::stalled_text`]).
    pub idle_timeout_ms: Option<u64>,
    /// `network.httpProxy` (also `ZCODE_HTTP_PROXY`).
    pub http_proxy: Option<String>,
    /// `network.noProxy` (also `ZCODE_NO_PROXY`).
    pub no_proxy: Option<String>,
    /// The PEM text of `network.caCertFile` (also `ZCODE_AGENT_CA_CERT`), trusted besides the
    /// bundled roots.
    pub ca_certificates: Option<Vec<u8>>,
}

impl std::fmt::Debug for EndpointNetwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let http_proxy = self.http_proxy.as_deref();
        let ca_certificates = self.ca_certificates.as_ref();
        f.debug_struct("EndpointNetwork")
            .field("idle_timeout_ms", &self.idle_timeout_ms)
            .field(
                "http_proxy",
                &http_proxy.map(zc_net::url::address_for_message),
            )
            .field("no_proxy", &self.no_proxy)
            .field(
                "ca_certificates",
                &ca_certificates.map(|pem| Length(pem.len())),
            )
            .finish()
    }
}

impl EndpointNetwork {
    /// The client of a model request: the idle limit on a streamed turn request only, the
    /// configured proxy and extra trust roots on every one.
    pub fn client_options(&self, streamed: bool) -> ClientOptions {
        ClientOptions {
            idle_timeout: if streamed {
                self.idle_timeout_ms.map(std::time::Duration::from_millis)
            } else {
                None
            },
            proxy: (self.http_proxy.is_some() || self.no_proxy.is_some()).then(|| {
                ProxyConfig::from_settings(self.http_proxy.as_deref(), self.no_proxy.as_deref())
            }),
            tls: self
                .ca_certificates
                .as_deref()
                .and_then(|pem| TlsConfig::new(Some(pem)).ok()),
            ..ClientOptions::default()
        }
    }

    /// The original's error of a stalled stream (adapters `ModelStreamIdleTimeoutError`, pinned
    /// by `lanes/t3/stream_idle_probe.ts`: `Model stream stalled: no event received for 1000ms.`).
    pub fn stalled_text(&self) -> Option<String> {
        self.idle_timeout_ms
            .map(|ms| format!("Model stream stalled: no event received for {ms}ms."))
    }
}

/// A transport that notes whether a request ended on the client's idle limit (no response
/// headers, or no further body bytes, within it), so that the step's failure is the original's
/// stalled-stream text instead of the transport's own.
pub struct StallWatch {
    /// The transport.
    pub inner: SharedFetch,
    /// Set when a request or its body timed out on the idle limit.
    pub stalled: Arc<AtomicBool>,
}

impl Fetch for StallWatch {
    fn fetch(
        &self,
        request: ModelFetchRequest,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, AiError> {
        match self.inner.fetch(request, cancel) {
            Ok(mut response) => {
                response.body = Box::new(StallBody {
                    inner: response.body,
                    stalled: self.stalled.clone(),
                });
                Ok(response)
            }
            Err(error) => {
                if is_idle_timeout(&error) {
                    self.stalled.store(true, Ordering::SeqCst);
                }
                Err(error)
            }
        }
    }
}

struct StallBody {
    inner: Box<dyn ResponseBody>,
    stalled: Arc<AtomicBool>,
}

impl ResponseBody for StallBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        self.inner.read(buf, cancel).inspect_err(|error| {
            if is_idle_timeout(error) {
                self.stalled.store(true, Ordering::SeqCst);
            }
        })
    }
}

/// The client's idle limit ended the request: waiting for the headers or for the next piece of
/// the body (`zc_net`'s timeout phases, as `NetFetch` reports them).
fn is_idle_timeout(error: &AiError) -> bool {
    error
        .downcast_custom::<FetchFailed>()
        .is_some_and(|failed| {
            [Phase::Headers, Phase::Body]
                .iter()
                .any(|phase| failed.cause == NetError::Timeout(*phase).to_string())
        })
}

impl Endpoint {
    /// Normalises the base URL (no trailing slash).
    pub fn new(base_url: &str, api_key: Option<String>) -> Endpoint {
        Endpoint {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: api_key.filter(|key| !key.is_empty()),
            provider_id: PROVIDER_ID.to_string(),
            headers: Vec::new(),
            reasoning: None,
            max_output_tokens: None,
            refusal: None,
            network: EndpointNetwork::default(),
        }
    }

    /// The endpoint of a configured model (R-CFG-5): base URL, key, the provider's headers,
    /// the reasoning rule and the declared output budget.
    pub fn configured(endpoint: &ScreenEndpoint) -> Endpoint {
        Endpoint {
            provider_id: endpoint.provider_id.clone(),
            headers: endpoint.headers.clone(),
            reasoning: endpoint.reasoning.clone(),
            max_output_tokens: endpoint.max_output_tokens,
            ..Endpoint::new(&endpoint.base_url, endpoint.api_key.clone())
        }
    }

    /// No endpoint: every turn fails with `text` before any request.
    pub fn refused(text: &str) -> Endpoint {
        Endpoint {
            refusal: Some(text.to_string()),
            ..Endpoint::new("", None)
        }
    }

    /// The screen's own endpoint, which is asked for its models (`GET <base>/models`).
    pub fn lists_models(&self) -> bool {
        self.provider_id == PROVIDER_ID && self.refusal.is_none()
    }

    /// The provider's headers for the SDK provider (`None` when there are none).
    pub fn provider_headers(&self) -> Option<HeaderList> {
        (!self.headers.is_empty()).then(|| {
            self.headers
                .iter()
                .map(|(name, value)| (name.clone(), Some(value.clone())))
                .collect()
        })
    }

    /// The transport of one turn request with `max_output_tokens` as its output budget: for a
    /// configured model `fetch` wrapped so that the request body is patched by the model's
    /// option maps (the original's `createModelOptionMapFetch`: the body parsed, the maps applied
    /// with the selected level and the budget, the result serialized again), else `fetch`
    /// itself. `Err` is the text a map that does not compile fails the request with.
    pub fn option_map_fetch(
        &self,
        fetch: SharedFetch,
        max_output_tokens: u64,
    ) -> Result<SharedFetch, String> {
        let Some(rule) = &self.reasoning else {
            return Ok(fetch);
        };
        let maps = compile_model_option_maps(&ModelOptionMapSpecs {
            reasoning_level: ModelOptionMapSpec {
                map: rule.level_map.clone(),
            },
            max_output_tokens: ModelOptionMapSpec {
                map: rule.max_output_tokens_map.clone(),
            },
        })
        .map_err(|error| error.to_string())?;
        Ok(Arc::new(OptionMapFetch {
            inner: fetch,
            maps,
            values: ModelOptionValues {
                reasoning_level: rule.level.clone(),
                max_output_tokens,
            },
        }))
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

/// The original's `createModelOptionMapFetch` (adapters/src/model/model-option-map-fetch.ts):
/// a JSON object body is patched by the model's option maps before it is sent; a body that is
/// not a JSON object, or maps that fail, fail the request with the error's message.
struct OptionMapFetch {
    inner: SharedFetch,
    maps: CompiledModelOptionMaps,
    values: ModelOptionValues,
}

impl Fetch for OptionMapFetch {
    fn fetch(
        &self,
        request: ModelFetchRequest,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, AiError> {
        let Some(text) = &request.body else {
            return self.inner.fetch(request, cancel);
        };
        let failed = |message: String| AiError::custom(NamedError::new("Error", message));
        let body = match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(body)) => body,
            _ => {
                return Err(failed(
                    "Model option maps require a JSON object request body.".to_string(),
                ));
            }
        };
        let patched = self
            .maps
            .apply(&body, &self.values)
            .map_err(|error| failed(error.to_string()))?;
        let request = ModelFetchRequest {
            body: Some(Value::Object(patched).to_string()),
            ..request
        };
        self.inner.fetch(request, cancel)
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
    /// A session event of a turn that runs on the ported runtime (the `--runtime` switch,
    /// `chat_runtime`); `chat_runtime_events::RuntimeView` folds it into the conversation. The
    /// screen's own loop never sends it.
    Session {
        /// The turn the event belongs to.
        turn: u64,
        /// The event.
        event: Box<zc_contracts::events::session_events::SessionEvent>,
    },
    /// What the runtime's admission did with a prompt sent while runtime turn `turn` ran
    /// (`chat_runtime::ChatRuntime::send_input`; only while `--runtime` is on).
    RuntimeInput {
        /// The turn that ran.
        turn: u64,
        /// The prompt's text.
        text: String,
        /// The admission's answer.
        outcome: crate::chat_runtime::RuntimeInputOutcome,
    },
    /// (run 13) A session event of a turn the runtime started by itself (a completion
    /// notice), sent while no call of the screen runs (`ChatRuntime::forward_own_turns`).
    RuntimeOwnTurn {
        /// The event.
        event: Box<zc_contracts::events::session_events::SessionEvent>,
    },
    /// (run 15) Every session event of the runtime and of its children, in order
    /// (`ChatRuntime::forward_session_events`, the original's `subscribeSessionEvents`): what
    /// the subagent directory and an open subagent's transcript follow.
    RuntimeSessionEvent {
        /// The event.
        event: Box<zc_contracts::events::session_events::SessionEvent>,
    },
    /// (run 15) What a read of the subagents returned (`zc_tui::app_subagents`).
    SubagentRead(Box<zc_tui::app_subagents::SubagentReadResult>),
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
    // The request has the whole address; the texts name it without its secrets.
    let named = zc_net::url::address_for_message(&url);
    let response = fetch(
        &client,
        authorised(FetchRequest::get(&url), endpoint),
        &cancel,
    )
    .map_err(|err| format!("cannot reach {named}: {err}"))?;
    let status = response.status;
    if status != 200 {
        let text = response.text().unwrap_or_default();
        return Err(format!(
            "{named} answered HTTP {status}: {}",
            excerpt(&text, 200)
        ));
    }
    let body = response
        .json()
        .map_err(|err| format!("{named} did not answer with JSON: {err}"))?;
    let models = parse_models(&body);
    if models.is_empty() {
        return Err(format!("{named} lists no model"));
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
    fn the_debug_texts_of_endpoints_hold_no_secret() {
        let secret = "invented-secret-0123";
        let address = format!("https://u:{secret}@example.com/v1?key={secret}");
        let cut = "\"https://example.com/v1?...\"";
        let headers = vec![("KEY".to_string(), secret.to_string())];
        let network = EndpointNetwork {
            http_proxy: Some(address.clone()),
            ..EndpointNetwork::default()
        };
        let endpoint = |base_url: &str, api_key: Option<&str>| {
            Endpoint::new(base_url, api_key.map(str::to_string))
        };
        let screen = |base_url: &str, api_key: Option<&str>| {
            let screen = ScreenEndpoint {
                provider_id: "p".to_string(),
                model_id: None,
                base_url: base_url.to_string(),
                api_key: api_key.map(str::to_string),
                api_type: zc_provider::config::provider_config::ProviderApiType::AnthropicMessages,
                headers: headers.clone(),
                context_window: None,
                max_output_tokens: None,
                reasoning: None,
            };
            format!("{screen:?}")
        };
        let cases = [
            (
                "Endpoint.base_url",
                format!("{:?}", endpoint(&address, None)),
                format!("base_url: {cut}, api_key: \"absent\""),
            ),
            (
                "Endpoint.api_key",
                format!("{:?}", endpoint("u", Some(secret))),
                "base_url: \"u\", api_key: \"present\", provider_id: \"polybius\"".to_string(),
            ),
            (
                "Endpoint.headers",
                format!(
                    "{:?}",
                    Endpoint {
                        headers: headers.clone(),
                        ..endpoint("u", None)
                    }
                ),
                "headers: {\"KEY\": 20 bytes}".to_string(),
            ),
            (
                "EndpointNetwork.http_proxy",
                format!("{network:?}"),
                format!("http_proxy: Some({cut}), no_proxy: None"),
            ),
            (
                "EndpointNetwork.ca_certificates",
                format!(
                    "{:?}",
                    EndpointNetwork {
                        ca_certificates: Some(secret.as_bytes().to_vec()),
                        ..EndpointNetwork::default()
                    }
                ),
                "ca_certificates: Some(20 bytes)".to_string(),
            ),
            (
                "Endpoint, the holder of a network",
                format!(
                    "{:?}",
                    Endpoint {
                        network,
                        ..endpoint("u", None)
                    }
                ),
                format!("http_proxy: Some({cut})"),
            ),
            (
                "ScreenEndpoint.base_url",
                screen(&address, None),
                format!("base_url: {cut}, api_key: \"absent\""),
            ),
            (
                "ScreenEndpoint.api_key",
                screen("u", Some(secret)),
                "base_url: \"u\", api_key: \"present\"".to_string(),
            ),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(_, text, part)| text.contains(secret) || !text.contains(part.as_str()))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} cases failed: {failed:#?}",
            failed.len(),
            cases.len()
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

    /// Answers one request on 127.0.0.1 with `status` and `body`; gives its port. Every wait has
    /// a limit of ten seconds.
    fn answer_once(status: u16, body: &'static str) -> (u16, thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        use std::time::{Duration, Instant};
        let limit = Duration::from_secs(10);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        listener.set_nonblocking(true).expect("a listener");
        let port = listener.local_addr().expect("an address").port();
        let server = thread::spawn(move || {
            let begun = Instant::now();
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(_) if begun.elapsed() < limit => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            };
            stream.set_nonblocking(false).expect("a blocking stream");
            stream.set_read_timeout(Some(limit)).expect("a limit");
            let (mut seen, mut buffer) = (Vec::new(), [0u8; 1024]);
            while !seen.windows(4).any(|part| part == b"\r\n\r\n") {
                match stream.read(&mut buffer) {
                    Ok(count) if count > 0 => seen.extend_from_slice(&buffer[..count]),
                    _ => return,
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        });
        (port, server)
    }

    /// No refusal of the model list names a password or the content of a query of the endpoint's
    /// address. The failure says which text leaked, never the text.
    #[test]
    fn no_refusal_of_the_model_list_names_a_password_or_a_query() {
        let mut leaks = Vec::new();
        let mut check = |what: &str, base_url: String, expected: &str| {
            let refused = fetch_models(&Endpoint::new(&base_url, None)).err();
            let text = refused.unwrap_or_else(|| panic!("{what}: a refusal"));
            for (part, secret) in [
                ("the password", "hidden-word"),
                ("the query", "hidden-query"),
            ] {
                if text.contains(secret) {
                    leaks.push(format!("{what} holds {part}"));
                }
            }
            if !text.contains(expected) {
                leaks.push(format!("{what} is another text"));
            }
        };
        // A port nobody listens on: bound once and given back.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = closed.local_addr().expect("an address").port();
        drop(closed);
        check(
            "cannot reach",
            format!("http://someone:hidden-word@127.0.0.1:{port}/v1?key=hidden-query"),
            "cannot reach ",
        );
        for (what, status, body, expected) in [
            ("answered HTTP", 503, "busy", " answered HTTP 503: busy"),
            ("not JSON", 200, "busy", " did not answer with JSON: "),
            ("no model", 200, "{}", " lists no model"),
        ] {
            let (port, server) = answer_once(status, body);
            check(
                what,
                format!("http://127.0.0.1:{port}/v1?key=hidden-query"),
                expected,
            );
            server.join().expect("the server ends");
        }
        assert!(leaks.is_empty(), "{}", leaks.join("; "));
    }

    #[test]
    fn excerpts_are_flattened_and_cut() {
        assert_eq!(excerpt("a\nb", 10), "a b");
        assert_eq!(excerpt("abcdef", 3), "abc...");
    }
}
