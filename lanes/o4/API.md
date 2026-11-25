# Lane o4: the central cycle of `zc-contracts` (public decisions every later lane lives with)

Files: `events/session_events.rs`, `events/stream_recovery_events.rs`, `hooks/index.rs`,
`interfaces/{permission_port,session_port,session_store_port}.rs`,
`model/{index,invocation_context,model}.rs`, `telemetry/{agent_execution,index}.rs`,
`tools/{contract,create_workflow,get_workflow_run,json_schema,list_workflow_runs,target,todo,
tool_result_metadata,tool_search,workflow_observation_display}.rs`.

## 1. Branded ids

`SessionId`, `TurnId`, `EventId`, `TraceId`, `QueryId`, `ToolCallId`, `MessageId`, `PartId`,
`ProjectId`, `WorkspaceId` (lane o5, `interfaces/shared.rs`) and `ModelProviderId`, `ModelId`
(o4, `model/index.rs`) are `pub type X = String;`. A brand is a compile-time tag only; the JSON is a
plain string, and TS writes `SessionId | string` freely. `create_model_provider_id` and
`create_model_id` keep the trimming and the `ModelProtocolError`.

## 2. Ports (`interface XPort` with async methods)

- `pub trait XPort: Send + Sync`, methods take `&self`, block, and return
  `Result<T, PortError>`.
- `PortError` lives in `interfaces/session_port.rs` and is the error of every port of the crate:
  `Cancelled(zc_rt::CancelReason)` (never logged as a failure), `Unsupported { method }` (an
  optional method the implementation does not provide), `Failed { name, message }` (any thrown
  error, `name` is the JS error class name, `message` its text). `From<zc_rt::RtError>` and
  `From<zc_schema::SchemaError>` exist.
- `signal?: AbortSignal` is `cancel: &zc_rt::CancelToken` (always present).
- Optional methods (`foo?(...)`) have a default body returning
  `Err(PortError::Unsupported { method: "foo" })`; a caller that must know beforehand asks
  `implements(XOptionalMethod::Foo)` (default `false`; an implementation overrides it to list
  what it provides). Optional synchronous getters (`getStats?()`) return `Option<T>` (default
  `None`).
- `T | Promise<T>` return types are plain blocking `Result<T, PortError>`.
- `void | Promise<void>` sinks (`SessionEventSink`, `ModelStatusSink`) return `()`: the TS callers
  never observe their failure.
- `AsyncIterable<ModelEvent>` (`Model::stream_text`) is `Box<dyn ModelEventStream>` with
  `next(&mut self, cancel) -> Result<Option<ModelEvent>, ModelProtocolError>`.

## 3. Time and numbers in JSON

- A TS `Date` field is `i64` epoch milliseconds in Rust and an ISO 8601 string in JSON (what
  `JSON.stringify(date)` writes): `#[serde(with = "crate::events::session_events::iso_date")]`,
  optional ones `iso_date_opt` (with `default, skip_serializing_if = "Option::is_none"`).
- Epoch-ms numbers (`time.created`, `startedAt: number`) stay `i64` numbers.
- Counts, sizes, token numbers, sequence numbers, durations from `Date.now()` differences: `i64`.
- Fractional numbers (`cost`, rates, `executionStartedAt` = `performance.timeOrigin +
  performance.now()`, MCP `progress`/`total`, sampling settings): `f64` with
  `#[serde(with = "crate::events::session_events::js_number")]` (or `js_number_opt`), which writes
  integer-valued numbers without `.0` exactly as `JSON.stringify` does (`NaN`/`Infinity` as
  `null`).

## 4. Unions

- `type: "..."`-style string unions are enums with one `#[serde(rename)]` per variant.
- Discriminated unions are `#[serde(tag = "<real key>")]` enums when the discriminator is the
  first key the producer writes (stream events, display payloads, hook outputs, network status
  events).
- The stored shapes `MessageInfo` (`role`) and `MessagePart` / `TimelinePart` (`type`,
  `timelineType`) are `#[serde(untagged)]` enums whose variant structs carry the discriminator
  as a one-value enum field (`UserRole`, `TextPartType`, ...) at its declared position, so the
  key order of `message.data` / `part.data` is the TS declaration order (`id`, `sessionID`,
  `role`, ...), not "tag first". Every message and part struct ends with
  `#[serde(flatten)] extra: Map<String, Value>`: keys the TS program wrote that the type does not
  name survive a read-modify-write, as they do in TS (`{...JSON.parse(row.data)}`).
- `SessionEvent.payload` is `serde_json::Value` (TS `unknown`). `SessionEventPayload` is the typed
  view: `SessionEventPayload::decode(event_type, &payload)` picks the payload struct by event type;
  `SessionEvent::typed_payload()` calls it; event types without a payload interface decode to
  `SessionEventPayload::Other(Value)`.

## 5. Ambient context

`getCurrentModelInvocationContext` / `runWithModelInvocationContext` (AsyncLocalStorage) are a
thread-local stack: `run_with_model_invocation_context(ctx, f)` makes `ctx` current while `f`
runs on this thread; `ModelInvocationContextStream` re-enters it around every `next` of a wrapped
stream. Prefer passing `&ModelInvocationContext` explicitly in new code.

## 6. Shared helpers other files use

- `crate::tools::contract::True`: the literal `true` (`x?: true` fields are `Option<True>`).
- `crate::events::session_events::{iso_date, iso_date_opt, js_number, js_number_opt,
  random_uuid}`.
- `crate::interfaces::session_store_port`: `MessageInfo` / `MessagePart` accessors `id()`,
  `session_id()`, `created()`, `role()`, `type_str()`, `ids()`.
- Display payload structs (`tool_result_metadata.rs`, `workflow_observation_display.rs`) do not
  hold `kind`; `ToolResultDisplayPayload` (tagged `kind`) does. Read persisted displays only
  through `parse_tool_result_display_payload` / `parse_completed_tool_part_metadata` (they scrub).
- Key order follows what the TS producer writes where that differs from the interface:
  `ModelUsageSummary` puts `webFetchRequests` before `webSearchRequests` (pinned by
  lanes/o4/probe.ts).

## 7. Schemas

`fooSchema` is `fn foo_schema() -> zc_schema::Schema` built with the same combinators; parsing is
`zc_schema::zod3::parse` (returns `Result<Value, zod3::SchemaError>`) / `zod3::safe_parse`
(returns `zod3::SafeParse`; `.success`, `.into_result()`), zod 3.25.76 semantics, lane o6.
`PortError` has `From<zod3::SchemaError>` and `From<zc_schema::SchemaError>`. `FooJsonSchema` constants
are `fn foo_json_schema() -> JsonSchema` (`zc_schema::json_schema::to_tool_json_schema`).
