# Lane o5: decisions other lanes see in `zc-contracts`

- Branded ids (`interfaces/shared.rs`): `pub type SessionId = String;` and so on, as lane o4 states.
  The factories are `create_session_id(id: Option<&str>) -> SessionId` etc.; random parts come from
  `zc_shared::uuid::create_uuid()`, the sortable segment reads the system clock.
- Crate error of the non-port throwing functions (`errors/index.rs`): `ContractsError { Schema(
  zc_schema::zod3::SchemaError), Failed(String) }` (Display = `ZodError.message` or the plain
  message). `errors::index::parse_as::<T>(&schema, &value) -> Result<T, ContractsError>` is the
  `schema.parse(input) as T` of every `parseFoo(input)` function (zod 3 parse, then serde).
  Ports return lane o4's `interfaces::session_port::PortError`, except ports whose TypeScript
  error class carries a code the callers branch on: `PdfDocumentPortError` (pdf_document_port),
  `HttpClientPortError` (http_client_port; both codes include `cancelled`) and
  `ImageProcessorFailure { Cancelled, Port(ImageProcessorPortError) }` (image_processor_port).
- `CoreError` (`errors/index.rs`) implements `std::error::Error`; `type_`, `code`, `message`,
  `cause: Option<Arc<dyn Error + Send + Sync>>`, `context: Option<Map>`, `timestamp: i64`.
- Tracing (`tracing/tracer.rs`): `TraceContext` (serde, camelCase), `ExecutionContext { trace,
  logger: Arc<dyn Logger>, cancel: CancelToken }`, `Span` is a struct, `Tracer::with_span(name,
  |span| -> Result<T, E>, parent)`, the AsyncLocalStorage is a thread-local stack
  (`run_with_context(ctx, f)`, `get_current_trace_context()`).
- `signal` inside an options object becomes the `cancel: &CancelToken` parameter; the options
  struct keeps its other fields (`context: Option<ExecutionContext>`), and disappears when
  `signal` was its only field.
- Records of strings that cross JSON (`scripts`, `headers`, model bindings) are
  `serde_json::Map<String, Value>` (insertion order); a record of typed objects whose order is
  visible is a newtype over `Vec<(String, T)>` that reads and writes as a JSON object
  (`tools::saved_workflow::SavedWorkflowArgsDeclaration`).
- Numeric literal fields (`version: 1`, `schemaVersion: 1`) are one-variant enums that
  (de)serialize as the number; string literal fields are one-variant enums with a serde rename.
