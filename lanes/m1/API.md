# zc-aisdk (lane m1): public API for the adapters lanes and the next provider lanes

`zc-aisdk` replaces the part of the Vercel AI SDK that ZCodium's model adapters call
(`apps/zcode-cli/packages/adapters/src/model/`): `ai` 6.0.193 (`streamText`, `generateText`,
`Output`, `jsonSchema`, `tool`, `APICallError`, `RetryError`, usage types), the
`LanguageModelV3` specification of `@ai-sdk/provider` 3.0.x, the HTTP helpers of
`@ai-sdk/provider-utils` and `createOpenAICompatible` of `@ai-sdk/openai-compatible` 2.0.60
(with ZCodium's video patch). Anthropic messages and OpenAI responses are the next lanes; their
slots are reserved (see "Adding a provider").

No async runtime: every call blocks; streaming runs on one worker thread per `stream_text` call
(`zc_rt::registry`), parts travel through a `zc_rt` mailbox, and every blocking read takes a
`zc_rt::CancelToken`.

Paths are `zc_aisdk::<module>::<item>` (lib.rs has no re-exports).

## 1. What ZCodium uses and where it lives

| TypeScript (callers) | Rust |
|---|---|
| `createOpenAICompatible({ name, baseURL, apiKey, fetch, headers, includeUsage, supportsStructuredOutputs })` | `compat_provider::create_openai_compatible(OpenAICompatibleProviderSettings)`, then `.chat_model(id)` |
| `provider(modelId)` -> `LanguageModel` | `compat_chat::OpenAICompatibleChatLanguageModel` (implements `types::LanguageModel`); share as `Arc<dyn LanguageModel>` |
| `fetch` wrappers (`createProviderBusinessErrorFetch`, routing, option maps, security, JSON compat) | implement `fetch::Fetch`; wrap the next `fetch::SharedFetch` |
| `streamText(options)` / `result.fullStream` | `stream_text::stream_text(StreamTextOptions) -> Result<StreamTextResult, AiError>`, `result.next(&cancel)` |
| `result.text`, `.reasoning`, `.finishReason`, `.totalUsage`, `.usage`, `.toolResults`, `.providerMetadata`, `.request`, `.response` | `result.outcome() -> Option<&StreamTextOutcome>` once the stream ended (`Settled<T>`) |
| `result.consumeStream()`, `iterator.return()` | `result.consume_stream()`; dropping the result stops the worker and its HTTP read |
| `generateText(options)` | `generate_text::generate_text(GenerateTextOptions) -> Result<GenerateTextResult, AiError>` |
| `Output.object({ schema: jsonSchema(s) })` | `output::Output::object(schema)` (generate only, like the callers) |
| `tool({ description, inputSchema: jsonSchema(s), strict?, needsApproval?, execute? })` | `tools::tool(description, schema)` then set `strict`, `needs_approval`, `execute` on the `ToolDefinition`; a `ToolSet` is `Vec<(String, ToolDefinition)>` (insertion order = wire order) |
| `ModelMessage`, `ToolResultPart` | `prompt::ModelMessage`, `types::ToolResultPart` (serde = the TypeScript JSON shape) |
| `LanguageModelUsage` | `usage::LanguageModelUsage` |
| `TextStreamPart<ToolSet>` | `stream_text::TextStreamPart` |
| `APICallError.isInstance(e)`, `e.statusCode`, `e.responseHeaders`, `e.responseBody`, `e.isRetryable`, `e.url`, `e.requestBodyValues`, `e.data`, `e.cause` | `AiError::ApiCall(Box<ApiCallError>)` with the same fields (`status_code`, `response_headers`, `response_body`, `is_retryable`, `url`, `request_body_values`, `data`, `cause`) |
| `RetryError.isInstance(e)`, `e.lastError`, `e.errors`, `e.reason` | `AiError::Retry(RetryError)`, `.last_error()`, `.errors`, `.reason` |
| `error.name`, `error.message`, `getErrorMessage` | `AiError::name()`, `AiError::message()`, `Display` |
| `ProviderBusinessError` thrown by a fetch wrapper | `AiError::Custom(Arc<dyn Error>)`, `downcast_custom::<T>()`; `error::NamedError` for a plain named error |
| `AbortSignal` | `StreamTextOptions::abort` / `GenerateTextOptions::abort` (`CancelToken`); an abort is `AiError::Cancelled(reason)` |

## 2. Public surface

### types.rs (the `LanguageModelV3` specification)

```rust
pub trait LanguageModel: Send + Sync {
    fn specification_version(&self) -> &'static str { "v3" }
    fn provider(&self) -> &str;                        // "<name>.chat", later "anthropic.messages", "openai.responses"
    fn model_id(&self) -> &str;
    fn supported_urls(&self) -> SupportedUrls { Vec::new() }
    fn do_generate(&self, options: CallOptions, cancel: &CancelToken) -> Result<GenerateResult, AiError>;
    fn do_stream(&self, options: CallOptions, cancel: &CancelToken) -> Result<StreamResult, AiError>;
}
pub trait LanguageModelStream: Send {
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<StreamPart>, AiError>;  // Err = the stream failed
}
pub struct StreamResult { pub stream: Box<dyn LanguageModelStream>, pub request: RequestInfo, pub response: StreamResponseInfo }
pub struct GenerateResult { content: Vec<Content>, finish_reason: FinishReason, usage: Usage,
    provider_metadata: Option<ProviderMetadata>, request: RequestInfo, response: GenerateResponseInfo, warnings: Vec<Warning> }
pub struct CallOptions { max_output_tokens, temperature, top_p, top_k, presence_penalty, frequency_penalty,
    stop_sequences, seed, tools: Option<Vec<Tool>>, tool_choice, response_format, prompt: Prompt,
    provider_options, headers: Option<HeaderList>, include_raw_chunks: Option<bool> }
pub type Prompt = Vec<Message>;   // Message::{System, User, Assistant, Tool} with UserPart / AssistantPart / ToolPart
pub enum StreamPart { StreamStart, ResponseMetadata, TextStart/Delta/End, ReasoningStart/Delta/End,
    ToolInputStart/Delta/End, ToolApprovalRequest, ToolCall, ToolResult, File, Source, Finish, Raw, Error }
pub struct Usage { input_tokens: InputTokens { total, no_cache, cache_read, cache_write },
    output_tokens: OutputTokens { total, text, reasoning }, raw: Option<Value> }
pub struct FinishReason { unified: UnifiedFinishReason, raw: Option<String> }
pub enum Warning { Unsupported { feature, details }, Compatibility { feature, details }, Other { message } }
pub type ProviderOptions = serde_json::Map<String, Value>;   // provider name -> options (insertion order kept)
pub type ProviderMetadata = serde_json::Map<String, Value>;
pub type HeaderList = Vec<(String, Option<String>)>;         // None = an `undefined` entry
```
Every type serializes to the TypeScript object shape (`StreamPart::to_json()`, serde for the rest).

### fetch.rs (the seam)

```rust
pub trait Fetch: Send + Sync {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError>;
}
pub type SharedFetch = Arc<dyn Fetch>;
pub struct FetchRequest { pub url: String, pub method: String, pub headers: Vec<(String, String)>, pub body: Option<String> }
pub struct FetchResponse { pub status: u16, pub status_text: String, pub headers: zc_net::headers::Headers,
                           pub body: Box<dyn ResponseBody> }      // ok(), read_all(limit, cancel), header_record()
pub trait ResponseBody: Send { fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError>; }
pub struct BytesBody;   // new(Vec<u8>), chunked(Vec<u8>, n): a replacement body for wrappers (`new Response(text)`)
pub struct NetFetch;    // NetFetch::new(zc_net::client::Client): the default (globalThis.fetch)
pub struct FetchFailed { pub cause: String }   // return it (AiError::custom) for a network failure
pub struct CannedFetch; pub enum Canned { Response {..}, Throw {..}, NetworkFailure {..} }  // test double, records requests
```
The request headers arrive as `postToApi` passes them: lowercase, sorted by name, `user-agent`
already composed. A wrapper may rewrite URL, headers and body text (the option map rewrites the
JSON body), replace the response (status, headers, `BytesBody`), wrap the body stream (the SSE
business-error transform), or fail with its own error (`AiError::custom(e)`, passed through the
SDK unchanged, downcast with `AiError::downcast_custom`). A network failure must be
`AiError::custom(FetchFailed { cause })`: `post_json_to_api` turns it into a retryable
`APICallError` (`Cannot connect to API: <cause>`), as `handleFetchError` does for
`TypeError("fetch failed")`. A cancelled read must return `AiError::Cancelled`.

### http.rs (provider-utils)

`post_json_to_api(PostJson { url, headers, body, fetch, runtime_user_agent, provider_utils_version },
failed, success, cancel)`, `json_error_response_handler(&ErrorStructure, input, cancel)`,
`json_response_handler(&Schema, input, cancel) -> JsonResponse { headers, value, raw_value }`,
`JsonEventStream::new(body, schema).next(cancel) -> Result<Option<ParseResult>, AiError>`,
`safe_parse_json(text, Option<&Schema>) -> ParseResult`, `parse_json`, `validate_types`,
`combine_headers`, `normalize_headers`, `with_user_agent_suffix`, `handle_fetch_error`.
Constants: `PROVIDER_UTILS_VERSION` (4.0.39, the copy the compat provider resolves),
`PROVIDER_UTILS_VERSION_TOP_LEVEL` (4.0.27, what `@ai-sdk/anthropic` and `@ai-sdk/openai`
resolve), `DEFAULT_RUNTIME_USER_AGENT` (`runtime/node.js/26`, production's
`navigator.userAgent`; tests against bun probes pass `runtime/bun/1.4.2`).
Schemas are `zc_schema` schemas built like the SDK's zod schemas, so `TypeValidationError`
messages are zod's text (verified byte for byte by two cases).

### retry.rs

`prepare_retries(Option<f64>) -> Result<u32, AiError>`,
`retry_with_exponential_backoff(max_retries, &dyn Clock, &CancelToken, f)`,
`retry_delay_ms(&AiError, backoff_ms, now_wall_ms)`. 2000 ms doubling; `retry-after-ms`, then
`retry-after` (seconds or HTTP date) when in `[0, 60 s)` or below the backoff; only retryable
`APICallError`s; `RetryError` reasons `maxRetriesExceeded` / `errorNotRetryable`. Waits run on the
given `Clock` (tests: `FakeClock`) and stop on cancel. ZCodium passes `maxRetries: 0`, so the first
error comes back unchanged.

### prompt.rs, tools.rs, output.rs, usage.rs

`ModelMessage` (+ `Content<T>`, `UserContentPart`, `AssistantContentPart`, `ToolContentPart`,
`DataContent`), `SystemPrompt`, `PromptInput`, `standardize_prompt`,
`convert_to_language_model_prompt`, `CallSettings` / `prepare_call_settings`,
`detect_image_media_type` (an image part's media type is replaced by the type its bytes show, as
the SDK does). `ToolSet`, `ToolDefinition`, `tool`, `prepare_tools_and_tool_choice`,
`parse_tool_call -> TypedToolCall`, `execute_tool_call -> TypedToolOutput`. `Output::{Text,
Object}`. `LanguageModelUsage`, `as_language_model_usage`, `add_language_model_usage`.

### stream_text.rs

```rust
pub fn stream_text(options: StreamTextOptions) -> Result<StreamTextResult, AiError>;  // Err only for maxRetries / settings
impl StreamTextOptions { pub fn new(model: Arc<dyn LanguageModel>, messages: Vec<ModelMessage>) -> Self }
// fields: system, prompt, messages, allow_system_in_messages, tools, tool_choice, active_tools, settings,
// max_retries, abort, headers, provider_options, include_raw_chunks, include, clock, generate_id,
// on_error, on_warnings
impl StreamTextResult {
    pub fn next(&mut self, cancel: &CancelToken) -> Result<Option<TextStreamPart>, AiError>;
    pub fn next_timeout(&mut self, timeout: Duration, cancel: &CancelToken) -> Result<NextPart, AiError>; // idle timeout
    pub fn consume_stream(&mut self);
    pub fn outcome(&self) -> Option<&StreamTextOutcome>;   // after Ok(None) or Err
}
pub enum TextStreamPart { Start, StartStep { request, warnings }, TextStart/Delta/End, ReasoningStart/Delta/End,
    ToolInputStart { id, tool_name, provider_metadata, provider_executed, dynamic, title }, ToolInputDelta, ToolInputEnd,
    ToolCall(Box<TypedToolCall>), ToolResult(Box<TypedToolOutput>), ToolError(Box<TypedToolOutput>),
    ToolApprovalRequest { approval_id, tool_call }, Source, File,
    FinishStep { finish_reason, raw_finish_reason, usage, provider_metadata, response }, Finish { finish_reason,
    raw_finish_reason, total_usage }, Abort { reason }, Error { error }, Raw { raw_value } }
pub enum Settled<T> { Resolved(T), Rejected(AiError), Pending }
pub struct StreamTextOutcome { steps, total_usage, finish_reason, raw_finish_reason }  // + text(), usage(), response(), ...
```
Semantics (pinned by the probe): `start`; errors before the provider stream exists (HTTP errors,
exhausted retries, bad prompt) are one `error` part and a normal end, aggregates rejected with
`NoOutputGeneratedError`; a provider `error` chunk is an `error` part inside the stream (finish
reason `error`); a failure of the stream itself ends `next` with `Err` and the aggregates stay
`Pending` (they never settle in TypeScript either); after the abort signal fired, the next part
is `abort { reason }` (the `CancelReason` text) and the aggregates reject with
`AiError::Cancelled`. The SDK's abort check and event processor run on the caller's side of the
mailbox, so the aggregates describe exactly the parts the caller took.

### generate_text.rs

```rust
pub fn generate_text(options: GenerateTextOptions) -> Result<GenerateTextResult, AiError>;
pub struct GenerateTextResult { pub steps: Vec<StepResult>, pub total_usage: LanguageModelUsage, pub output: Option<Value> }
// text(), finish_reason(), final_step(), output() -> Result<&Value, AiError> (NoOutputGeneratedError)
pub struct StepResult { content: Vec<StepContent>, finish_reason, raw_finish_reason, usage, warnings, request, response, provider_metadata }
// text(), reasoning(), reasoning_text(), tool_calls(), tool_results(), sources()
pub struct StepResponse { id, timestamp /* ms */, model_id, headers, body }   // to_json()
pub struct Include { request_body: Option<bool>, response_body: Option<bool> }   // experimental_include
pub fn format_warning(&Warning, provider, model) -> String;                      // logWarnings text
```
`generate_text` adds the `ai/6.0.193` user agent suffix to the call headers, as the SDK does;
`stream_text` does not (also as the SDK does).

### compat_provider.rs, compat_chat.rs, compat_prompt.rs, compat_stream.rs

`OpenAICompatibleProviderSettings { base_url, name, api_key, headers, fetch, include_usage,
supports_structured_outputs, runtime_user_agent }`; `create_openai_compatible`;
`OpenAICompatibleChatLanguageModel` (`get_args`, `provider_options_name`, `do_generate`,
`do_stream`); `convert_to_openai_compatible_chat_messages`; `CompatChatStream`;
`openai_compatible_error_data_schema`, `openai_compatible_chat_response_schema`,
`compat_chat_chunk_schema`, `map_openai_compatible_finish_reason`,
`convert_openai_compatible_chat_usage`. Provider options: keys `openai-compatible` (deprecated),
`openaiCompatible`, `<name>` and `camelCase(<name>)`; unknown keys of `<name>` / `camelCase(<name>)`
are spread into the body at their JavaScript position (`util::JsObject` keeps `undefined` slots).

### anthropic_provider.rs, anthropic_messages.rs, anthropic_prompt.rs, anthropic_stream.rs, anthropic_tools.rs (run 2)

`AnthropicProviderSettings { base_url, api_key, auth_token, headers, fetch, name, generate_id,
runtime_user_agent }`; `create_anthropic(settings) -> Result<AnthropicProvider, AiError>` (reads
`ANTHROPIC_BASE_URL` / `ANTHROPIC_API_KEY`; `Err` = apiKey and authToken together) and
`create_anthropic_with_env(settings, env)`; `AnthropicProvider::{headers, language_model, chat,
messages}` (headers per call; a missing key is `AI_LoadAPIKeyError` at call time).
`AnthropicMessagesLanguageModel` (`get_args(options, stream, user_betas) -> AnthropicArgs`,
`provider_options_name`, `do_generate`, `do_stream`; provider `anthropic.messages`, POST
`<base>/messages`, provider-utils 4.0.27 in the user agent). `do_stream` keeps the SDK's
first-chunk check (an Anthropic `error` event first = `APICallError` 529/retryable for
`overloaded_error`, else 500). Schemas: `anthropic_error_data_schema`,
`anthropic_language_model_options_schema`, `anthropic_messages_response_schema`,
`anthropic_messages_chunk_schema`. Helpers: `map_anthropic_stop_reason`,
`convert_anthropic_messages_usage`, `sanitize_json_schema`, `get_model_capabilities`,
`extract_citation_documents`, `create_citation_source`,
`has_web_tool_20260209_without_code_execution`. Prompt: `convert_to_anthropic_messages_prompt`
(ZCodium video patch included). Tools: `prepare_tools(PrepareToolsArgs)` (every provider tool id,
betas), `CacheControlValidator`, `get_cache_control`, `ToolNameMapping`,
`ANTHROPIC_PROVIDER_TOOL_NAMES`, provider tool argument schemas. Stream: `AnthropicMessagesStream`
(`unshift` puts read-ahead parts back).

### openai_provider.rs, openai_responses.rs, openai_responses_prompt.rs, openai_responses_stream.rs (run 2)

`OpenAIProviderSettings { base_url, api_key, organization, project, headers, fetch, name,
runtime_user_agent }`; `create_openai(settings) -> OpenAIProvider` (reads `OPENAI_BASE_URL` /
`OPENAI_API_KEY`) and `create_openai_with_env`; `OpenAIProvider::{headers, responses,
language_model}`. `OpenAIResponsesLanguageModel` (`get_args -> ResponsesArgs`, `do_generate`,
`do_stream`; provider `<name>.responses`, POST `<base>/responses`, `stream: true` added to the
sent body only, as the SDK does). Schemas: `openai_error_data_schema`,
`openai_responses_options_schema`, `openai_responses_response_schema`,
`openai_responses_chunk_schema` (with the SDK's `unknown_chunk` fallback). Helpers:
`get_openai_model_capabilities`, `map_openai_response_finish_reason`,
`convert_openai_responses_usage`, `prepare_responses_tools`. Input:
`convert_to_openai_responses_input(prompt, &ResponsesInputOptions)`, `SystemMessageMode`. Stream:
`OpenAIResponsesStream` (`finish` at the end of the body, the SDK's `flush`).

Additive changes to existing items in run 2: `ApiCallError::response_body_value: Option<Value>`
(the SDK puts the parsed response object into `responseBody` for a `response.error` of the
responses API; printed in place of `response_body` when set) and `JsObject::remove` (`delete`).

### error.rs

`AiError::{Cancelled, ApiCall, Retry, EmptyResponseBody, InvalidArgument, InvalidPrompt,
InvalidResponseData, JsonParse, TypeValidation, UnsupportedFunctionality, NoSuchTool,
InvalidToolInput, NoOutputGenerated, NoObjectGenerated, MissingToolResults, InvalidDataContent,
Message, Custom, Value}` with `name()` (`AI_APICallError`, ...), `message()` (SDK text),
`is_abort()`, `is_retryable_api_call()`, `downcast_custom`, `to_json()`. `ApiCallError`,
`RetryError`, `RetryReason`, `NamedError`.

## 3. Design decisions

- **Trait, not classes.** One `LanguageModel` trait per the v3 spec; `stream_text` and
  `generate_text` only see the trait, so a new provider plugs in without touching them.
- **Stream type.** Provider streams are pull iterators (`LanguageModelStream::next(cancel)`), read
  lazily from the HTTP body: no thread per provider stream. `stream_text` adds one worker thread
  that drives the provider stream and posts parts into a mailbox; the caller pulls with `next` /
  `next_timeout`. Cancellation: the worker's token is `any(abort, drop-token)`, which the body
  read honours within milliseconds (measured < 500 ms in `abort_stops_a_blocked_read_promptly`).
- **Fetch seam.** A trait object chain (`Arc<dyn Fetch>`), body as `Box<dyn ResponseBody>`, so
  every ZCodium wrapper (including the streaming SSE transform) is expressible. Errors of a
  wrapper travel as `AiError::Custom` and are never re-wrapped.
- **Provider options and metadata** are `serde_json::Map<String, Value>` keyed by provider name,
  exactly the TypeScript records; ordering is insertion order (serde_json `preserve_order`).
- **Wire format.** Bodies are built as JSON values in the SDK's key order and printed with
  `zc_json::stringify::to_string` (JavaScript number printing and key order). `JsObject` keeps
  `undefined` slots where a later spread must land in place.
- **Errors.** One enum; JSON form (`to_json`) mirrors the probe's error serialization so tests
  compare errors as values.

## 4. Deliberately not ported (no caller uses it)

- `createOpenAI(...).chat` (ZCodium's `openai` kind uses `.responses`): slots `openai_chat*.rs`
  stay empty.
- Compat provider: completion, embedding and image models; `queryParams`,
  `transformRequestBody`, `metadataExtractor`, `convertUsage`, `supportedUrls` settings.
- `ai`: multi-step loops (`stopWhen`, `prepareStep`; one step = `stepCountIs(1)`, ZCodium's
  default), `toResponseMessages` / `response.messages`, execution of approved tool calls from an
  earlier step (`collectToolApprovals`), `experimental_repairToolCall`, `toModelOutput`,
  preliminary tool results, tool hooks (`onInputStart`, ...), callbacks (`onChunk`, `onFinish`,
  `onStepFinish`, `onAbort`, `experimental_on*`), `experimental_transform`, `timeout`,
  telemetry, `Output.array/choice/json`, partial output and element streams, `textStream`,
  UI message streams, `smoothStream`, middleware, registries.
- Anthropic (run 2): content blocks and replayed results of tools ZCodium never registers (code
  execution, web fetch, tool search, advisor, MCP). The schemas do not list those blocks (such a
  block fails validation) and an assistant prompt part replaying one gets the SDK's generic
  "provider executed tool result ... is not supported" warning. `prepareTools` maps every
  provider tool id; the web search tool the adapters use is ported end to end. The tool factories
  (`anthropic.tools.*`) are values built by the adapters (`ToolKind::Provider`).
- OpenAI (run 2): every model but `.responses`, `provider.tools`, the OpenAI provider tools in
  `prepareResponsesTools` (skipped, as the SDK skips an unknown id) and their output items and
  stream events (`unknown_chunk`, ignored), and the input branches that need such a tool
  (shell, apply-patch, tool search, custom tools).
- URL downloads of file and image parts (the SDK downloads URLs a model does not support;
  ZCodium only sends base64), so URLs pass through to the provider. Console output of the SDK
  (`console.warn` for system messages, `logWarnings`, default `onError`) is not printed;
  `on_warnings` / `on_error` receive the same data.

## 5. Documented behaviour differences

- The `cause` text of `AI_JSONParseError` is serde_json's message (JavaScript engines word theirs
  differently; V8 and JavaScriptCore already disagree).
- A provider stream that throws (`InvalidResponseDataError`, a wrapper's `controller.error`)
  delivers every part produced before the error, then `Err`; the JavaScript pipeline drops parts
  still queued at that moment.
- `execute` of a tool runs inline right after its `tool-call` part; the SDK merges the result
  when its promise settles (one part later in the probe). Both keep result-after-call and
  everything-before-`finish-step`.
- Token counts are integers (a fractional count is truncated).

## 6. Adding a provider (Anthropic messages, OpenAI responses)

1. Probe first: copy `lanes/m1/probe_compat.mjs`, swap the factory (`createAnthropic` /
   `createOpenAI(...).responses`), keep the recording `fetch`, the `recordingModel` and the
   serialization; print `(name, input, expect)` rows. The runner in
   `crates/zc-aisdk/tests/stream_text.rs` shows how rows are replayed (copy it into
   `tests/anthropic.rs` / `tests/openai_responses.rs`, swapping `setup()`).
2. Provider factory (`anthropic_provider.rs` / `openai_provider.rs`): settings struct + headers
   function (`with_user_agent_suffix(headers, &["ai-sdk/anthropic/3.0.81"])` etc.) +
   `runtime_user_agent`. These packages resolve the TOP-LEVEL `@ai-sdk/provider-utils` 4.0.27
   (no nested copy): pass `provider_utils_version: PROVIDER_UTILS_VERSION_TOP_LEVEL` to
   `post_json_to_api`, and diff 4.0.27 against 4.0.39 for any helper you reuse.
3. Model (`anthropic_messages.rs` / `openai_responses.rs`): implement `types::LanguageModel`;
   build the body as a `JsObject` / `Map` in the SDK's key order; post with
   `http::post_json_to_api`, errors with `json_error_response_handler` and your
   `ErrorStructure` (zod error schema rebuilt with `zc_schema`), success with
   `json_response_handler` or `JsonEventStream`.
4. Prompt (`*_prompt.rs`): convert `types::Prompt`; port ZCodium's Anthropic patch (a `video/*`
   file part becomes `{ type: "video", source: { type: "base64", media_type, data },
   cache_control }`).
5. Stream (`*_stream.rs`): implement `types::LanguageModelStream` over `JsonEventStream`,
   emitting `StreamPart`s in the SDK's order; `includeRawChunks` (`StreamPart::Raw`) matters for
   Anthropic (ZCodium watches `message_start` / `ping` raw events for compact).
6. ZCodium-side wrappers stay in the adapters lanes: `createAnthropicCompatFetch`,
   `createOpenAIResponsesJsonCompatFetch` are `Fetch` implementations around the shared fetch.
7. `stream_text` / `generate_text` need no change. Provider tools (`anthropic.tools.*`) are
   `tools::ToolKind::Provider { id, args }`.

## 7. Verification

`ZC_LANE=m1 timeout 300 ./x test -p zc-aisdk`: 57 unit tests; 2 differential tests replaying 51
compat probe cases (39 `streamText`, 12 `generateText`); 2 replaying 32 Anthropic probe cases
(`lanes/m1/probe_anthropic.mjs`: 25 stream, 7 generate); 2 replaying 24 OpenAI responses probe
cases (`lanes/m1/probe_openai_responses.mjs`: 18 stream, 6 generate); 1 golden test
(`ref/golden/req-001.json`, 17 tools, body byte-identical after removing the 5 option-map keys);
5 socket tests (loopback `zc_net::server`, default `NetFetch`). The gates of both providers in
`zc-adapters` `create_language_model` are proven by two tests against a scripted 127.0.0.1
server (`model_execution.rs`).
