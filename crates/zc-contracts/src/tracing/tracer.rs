//! Port of `apps/zcode-cli/packages/contracts/src/tracing/tracer.ts`: trace context propagation.
//!
//! Differences from the TypeScript:
//! - `Span` (an interface with the one implementation `SpanImpl`) is the struct [`Span`]; it is
//!   owned by the code that started it, so the mutating methods take `&mut self`. `error` keeps
//!   the message of the error the span ended with (`String(error)` of an `Error` is its
//!   message for the callers that read it).
//! - `Tracer` (an object literal with a generic method) is the struct [`Tracer`]. `withSpan`
//!   takes a closure returning `Result`; an `Err` ends the span with that error and is returned,
//!   where the TypeScript catches, ends and rethrows. `withSpanAsync` is the same function once
//!   promises are blocking calls: [`Tracer::with_span_async`] calls [`Tracer::with_span`].
//! - The `AsyncLocalStorage` of trace contexts is a thread-local stack (the convention lane o4
//!   uses for the model invocation context): [`run_with_context`] makes a context current while
//!   its closure runs on this thread.
//! - Attribute values (`string | number | boolean`) are JSON values in a `Map`.
//! - `startTime` and `endTime` are epoch milliseconds read from the system clock, as
//!   `new Date()` reads it in the TypeScript.

use std::cell::RefCell;
use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use crate::interfaces::shared::{QueryId, SessionId, TraceId, TurnId, create_trace_id};
use crate::logging::logger::{LogContext, Logger};

/// `Record<string, string | number | boolean>`.
pub type TraceAttributes = Map<String, Value>;

// -----------------------------------------------
// Trace Context
// -----------------------------------------------

/// The identity of the unit of work a piece of code runs in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceContext {
    pub trace_id: TraceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<TraceAttributes>,
}

impl TraceContext {
    /// A context with only a trace id.
    pub fn new(trace_id: impl Into<TraceId>) -> TraceContext {
        TraceContext {
            trace_id: trace_id.into(),
            query_id: None,
            span_id: None,
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: None,
            attributes: None,
        }
    }
}

/// What a unit of work runs with: its trace, its logger and its cancellation.
#[derive(Clone)]
pub struct ExecutionContext {
    pub trace: TraceContext,
    pub logger: Arc<dyn Logger>,
    /// `abortSignal?`: a token that never fires stands for an absent signal.
    pub cancel: CancelToken,
}

// -----------------------------------------------
// Span (single unit of work within a trace)
// -----------------------------------------------

/// `"running" | "completed" | "error"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpanStatus {
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"error"`
    #[serde(rename = "error")]
    Error,
}

/// The callback a span calls once when it ends.
pub type SpanEndCallback = Arc<dyn Fn(&Span) + Send + Sync>;

/// A single unit of work within a trace.
#[derive(Clone)]
pub struct Span {
    trace_id: TraceId,
    span_id: String,
    parent_id: Option<String>,
    name: String,
    start_time: i64,
    /// Epoch milliseconds of the end; `None` while running.
    pub end_time: Option<i64>,
    pub attributes: TraceAttributes,
    pub status: SpanStatus,
    /// The message of the error the span ended with.
    pub error: Option<String>,
    on_end: Option<SpanEndCallback>,
}

impl fmt::Debug for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Span")
            .field("trace_id", &self.trace_id)
            .field("span_id", &self.span_id)
            .field("parent_id", &self.parent_id)
            .field("name", &self.name)
            .field("start_time", &self.start_time)
            .field("end_time", &self.end_time)
            .field("attributes", &self.attributes)
            .field("status", &self.status)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl Span {
    /// `new SpanImpl(name, traceId, parentId?, onEnd?)`: a running span with a fresh id.
    fn new(
        name: &str,
        trace_id: TraceId,
        parent_id: Option<String>,
        on_end: Option<SpanEndCallback>,
    ) -> Span {
        Span {
            trace_id,
            span_id: generate_span_id(),
            parent_id,
            name: name.to_string(),
            start_time: now_ms(),
            end_time: None,
            attributes: TraceAttributes::new(),
            status: SpanStatus::Running,
            error: None,
            on_end,
        }
    }

    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    pub fn span_id(&self) -> &str {
        &self.span_id
    }

    pub fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Epoch milliseconds of the start.
    pub fn start_time(&self) -> i64 {
        self.start_time
    }

    /// `setAttribute(key, value)`.
    pub fn set_attribute(&mut self, key: &str, value: impl Into<Value>) {
        self.attributes.insert(key.to_string(), value.into());
    }

    /// `setAttributes(attributes)`: `Object.assign` onto the attributes.
    pub fn set_attributes(&mut self, attributes: &TraceAttributes) {
        for (key, value) in attributes {
            self.attributes.insert(key.clone(), value.clone());
        }
    }

    /// `end(error?)`: ends a running span once (later calls do nothing) and calls the end
    /// callback.
    pub fn end(&mut self, error: Option<&dyn Error>) {
        if self.status != SpanStatus::Running {
            return;
        }
        self.end_time = Some(now_ms());
        match error {
            Some(error) => {
                self.status = SpanStatus::Error;
                self.error = Some(error.to_string());
            }
            None => self.status = SpanStatus::Completed,
        }
        if let Some(on_end) = self.on_end.clone() {
            on_end(self);
        }
    }

    /// `addEvent(name, attributes?)`: could emit events for external tracing systems.
    pub fn add_event(&mut self, _name: &str, _attributes: Option<&TraceAttributes>) {}
}

fn generate_span_id() -> String {
    zc_json::utf16::slice(&create_trace_id(), 0, 16)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

// -----------------------------------------------
// Tracer
// -----------------------------------------------

/// Starts spans and runs work inside them.
#[derive(Clone)]
pub struct Tracer {
    name: String,
    on_span_end: Option<SpanEndCallback>,
}

impl fmt::Debug for Tracer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tracer")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Tracer {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// `startSpan(name, parentContext?)`: a span in the parent's trace (or a new trace), child
    /// of the parent's span.
    pub fn start_span(&self, name: &str, parent_context: Option<&TraceContext>) -> Span {
        let trace_id = parent_context
            .map(|context| context.trace_id.clone())
            .unwrap_or_else(create_trace_id);
        let parent_id = parent_context.and_then(|context| {
            context
                .span_id
                .clone()
                .or_else(|| context.parent_span_id.clone())
        });
        Span::new(name, trace_id, parent_id, self.on_span_end.clone())
    }

    /// `withSpan(name, fn, parentContext?)`: runs `f` in a new span and ends it, with the error
    /// when `f` fails.
    pub fn with_span<T, E: Error>(
        &self,
        name: &str,
        f: impl FnOnce(&mut Span) -> Result<T, E>,
        parent_context: Option<&TraceContext>,
    ) -> Result<T, E> {
        let mut span = self.start_span(name, parent_context);
        match f(&mut span) {
            Ok(result) => {
                span.end(None);
                Ok(result)
            }
            Err(error) => {
                span.end(Some(&error));
                Err(error)
            }
        }
    }

    /// `withSpanAsync(name, fn, parentContext?)`: the same as [`Tracer::with_span`].
    pub fn with_span_async<T, E: Error>(
        &self,
        name: &str,
        f: impl FnOnce(&mut Span) -> Result<T, E>,
        parent_context: Option<&TraceContext>,
    ) -> Result<T, E> {
        self.with_span(name, f, parent_context)
    }
}

/// `createTracer(name, onSpanEnd?)`.
pub fn create_tracer(name: &str, on_span_end: Option<SpanEndCallback>) -> Tracer {
    Tracer {
        name: name.to_string(),
        on_span_end,
    }
}

// -----------------------------------------------
// Thread-local storage for context propagation
// -----------------------------------------------

thread_local! {
    static STORAGE: RefCell<Vec<TraceContext>> = const { RefCell::new(Vec::new()) };
}

/// `getCurrentTraceContext()`.
pub fn get_current_trace_context() -> Option<TraceContext> {
    STORAGE.with(|stack| stack.borrow().last().cloned())
}

/// Pops the context pushed by [`run_with_context`], also when its closure panics.
struct ContextGuard;

impl Drop for ContextGuard {
    fn drop(&mut self) {
        STORAGE.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

/// `runWithContext(context, fn)`: `context` is current on this thread while `f` runs.
pub fn run_with_context<T>(context: TraceContext, f: impl FnOnce() -> T) -> T {
    STORAGE.with(|stack| stack.borrow_mut().push(context));
    let _guard = ContextGuard;
    f()
}

/// `runWithContextAsync(context, fn)`: the same as [`run_with_context`].
pub fn run_with_context_async<T>(context: TraceContext, f: impl FnOnce() -> T) -> T {
    run_with_context(context, f)
}

// -----------------------------------------------
// Convenience: create span from current context
// -----------------------------------------------

/// `createSpan(name)`: a span in the current context's trace (or a new trace), without an end
/// callback.
pub fn create_span(name: &str) -> Span {
    let current = get_current_trace_context();
    let trace_id = current
        .as_ref()
        .map(|context| context.trace_id.clone())
        .unwrap_or_else(create_trace_id);
    let parent_id = current.and_then(|context| context.span_id.or(context.parent_span_id));
    Span::new(name, trace_id, parent_id, None)
}

/// The `options` of [`create_root_trace_context`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CreateRootTraceContextOptions {
    pub trace_id: Option<TraceId>,
    pub query_id: Option<QueryId>,
    pub session_id: Option<SessionId>,
    pub turn_id: Option<TurnId>,
    pub attributes: Option<TraceAttributes>,
}

/// `createRootTraceContext(options)`: a new trace with a fresh span id.
pub fn create_root_trace_context(options: CreateRootTraceContextOptions) -> TraceContext {
    TraceContext {
        trace_id: options.trace_id.unwrap_or_else(create_trace_id),
        query_id: options.query_id,
        span_id: Some(generate_span_id()),
        parent_span_id: None,
        parent_id: None,
        session_id: options.session_id,
        turn_id: options.turn_id,
        attributes: options.attributes,
    }
}

/// The `options` of [`create_child_trace_context`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CreateChildTraceContextOptions {
    pub query_id: Option<QueryId>,
    pub session_id: Option<SessionId>,
    pub turn_id: Option<TurnId>,
    pub attributes: Option<TraceAttributes>,
}

/// `createChildTraceContext(parent, options)`: the parent's trace with a fresh span id whose
/// parent is the parent's span; ids default to the parent's, attributes are merged (the
/// options win).
pub fn create_child_trace_context(
    parent: &TraceContext,
    options: CreateChildTraceContextOptions,
) -> TraceContext {
    let mut attributes = parent.attributes.clone().unwrap_or_default();
    for (key, value) in options.attributes.unwrap_or_default() {
        attributes.insert(key, value);
    }
    TraceContext {
        trace_id: parent.trace_id.clone(),
        query_id: options.query_id.or_else(|| parent.query_id.clone()),
        span_id: Some(generate_span_id()),
        parent_span_id: parent.span_id.clone(),
        parent_id: parent.span_id.clone(),
        session_id: options.session_id.or_else(|| parent.session_id.clone()),
        turn_id: options.turn_id.or_else(|| parent.turn_id.clone()),
        attributes: Some(attributes),
    }
}

/// `traceContextToLogContext(context)`: the ids of the context followed by its attributes (an
/// attribute with the name of an id replaces it, as the object spread does).
pub fn trace_context_to_log_context(context: &TraceContext) -> LogContext {
    let mut map = Map::new();
    let ids = [
        ("traceId", Some(&context.trace_id)),
        ("queryId", context.query_id.as_ref()),
        ("spanId", context.span_id.as_ref()),
        ("parentSpanId", context.parent_span_id.as_ref()),
        ("sessionId", context.session_id.as_ref()),
        ("turnId", context.turn_id.as_ref()),
    ];
    for (key, value) in ids {
        if let Some(value) = value {
            map.insert(key.to_string(), Value::String(value.clone()));
        }
    }
    for (key, value) in context.attributes.iter().flatten() {
        map.insert(key.clone(), value.clone());
    }
    match serde_json::from_value(Value::Object(map.clone())) {
        Ok(log_context) => log_context,
        // An attribute named like a typed field but holding another type: keep the ids typed
        // and every attribute as an extra key.
        Err(_) => {
            let mut extra = Map::new();
            if let Some(query_id) = &context.query_id {
                extra.insert("queryId".to_string(), Value::String(query_id.clone()));
            }
            for (key, value) in context.attributes.iter().flatten() {
                extra.insert(key.clone(), value.clone());
            }
            LogContext {
                trace_id: Some(context.trace_id.clone()),
                span_id: context.span_id.clone(),
                parent_span_id: context.parent_span_id.clone(),
                session_id: context.session_id.clone(),
                turn_id: context.turn_id.clone(),
                extra,
                ..LogContext::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;

    #[derive(Debug)]
    struct Boom;

    impl fmt::Display for Boom {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("boom")
        }
    }

    impl Error for Boom {}

    #[test]
    fn spans_end_once_and_report_to_the_tracer_callback() {
        let ended: Arc<Mutex<Vec<(String, SpanStatus, Option<String>)>>> = Arc::default();
        let sink = Arc::clone(&ended);
        let tracer = create_tracer(
            "test",
            Some(Arc::new(move |span: &Span| {
                sink.lock().unwrap_or_else(|p| p.into_inner()).push((
                    span.name().to_string(),
                    span.status,
                    span.error.clone(),
                ));
            })),
        );
        let parent = TraceContext {
            span_id: Some("parentspan".to_string()),
            ..TraceContext::new("trace_1")
        };
        let ok: Result<i32, Boom> = tracer.with_span(
            "ok",
            |span| {
                assert_eq!(span.trace_id(), "trace_1");
                assert_eq!(span.parent_id(), Some("parentspan"));
                assert_eq!(span.span_id().len(), 16);
                span.set_attribute("n", 1);
                Ok(7)
            },
            Some(&parent),
        );
        assert_eq!(ok.expect("ok"), 7);
        let failed: Result<(), Boom> = tracer.with_span("bad", |_| Err(Boom), None);
        assert!(failed.is_err());
        let mut span = tracer.start_span("manual", None);
        span.end(None);
        span.end(Some(&Boom));
        assert_eq!(span.status, SpanStatus::Completed);
        let seen = ended.lock().unwrap_or_else(|p| p.into_inner()).clone();
        assert_eq!(
            seen,
            [
                ("ok".to_string(), SpanStatus::Completed, None),
                (
                    "bad".to_string(),
                    SpanStatus::Error,
                    Some("boom".to_string())
                ),
                ("manual".to_string(), SpanStatus::Completed, None),
            ]
        );
    }

    #[test]
    fn the_current_context_is_scoped_to_the_closure() {
        assert_eq!(get_current_trace_context(), None);
        let outer = TraceContext {
            parent_span_id: Some("p".to_string()),
            ..TraceContext::new("t")
        };
        run_with_context(outer.clone(), || {
            assert_eq!(get_current_trace_context(), Some(outer.clone()));
            let span = create_span("inner");
            assert_eq!(span.trace_id(), "t");
            assert_eq!(span.parent_id(), Some("p"));
            run_with_context(TraceContext::new("u"), || {
                assert_eq!(
                    get_current_trace_context().map(|c| c.trace_id),
                    Some("u".into())
                );
            });
            assert_eq!(get_current_trace_context(), Some(outer.clone()));
        });
        assert_eq!(get_current_trace_context(), None);
        assert_eq!(create_span("free").trace_id().len(), 36);
    }

    #[test]
    fn child_contexts_inherit_and_merge() {
        let root = create_root_trace_context(CreateRootTraceContextOptions {
            trace_id: Some("t".to_string()),
            session_id: Some("s".to_string()),
            attributes: json!({ "a": 1, "b": "x" }).as_object().cloned(),
            ..CreateRootTraceContextOptions::default()
        });
        assert_eq!(root.span_id.as_ref().map(String::len), Some(16));
        let child = create_child_trace_context(
            &root,
            CreateChildTraceContextOptions {
                turn_id: Some("turn".to_string()),
                attributes: json!({ "b": true }).as_object().cloned(),
                ..CreateChildTraceContextOptions::default()
            },
        );
        assert_eq!(child.trace_id, "t");
        assert_eq!(child.parent_span_id, root.span_id);
        assert_eq!(child.parent_id, root.span_id);
        assert_eq!(child.session_id.as_deref(), Some("s"));
        assert_eq!(child.turn_id.as_deref(), Some("turn"));
        assert_eq!(
            child.attributes,
            json!({ "a": 1, "b": true }).as_object().cloned()
        );
    }

    #[test]
    fn log_contexts_carry_ids_then_attributes() {
        let context = TraceContext {
            query_id: Some("q".to_string()),
            span_id: Some("s1".to_string()),
            attributes: json!({ "tool": "Read", "turnId": "override" })
                .as_object()
                .cloned(),
            ..TraceContext::new("t")
        };
        let log = trace_context_to_log_context(&context);
        assert_eq!(log.trace_id.as_deref(), Some("t"));
        assert_eq!(log.span_id.as_deref(), Some("s1"));
        assert_eq!(log.turn_id.as_deref(), Some("override"));
        assert_eq!(
            log.extra,
            json!({ "queryId": "q", "tool": "Read" })
                .as_object()
                .cloned()
                .expect("map")
        );
        let odd = TraceContext {
            attributes: json!({ "sessionId": 5 }).as_object().cloned(),
            ..TraceContext::new("t")
        };
        let log = trace_context_to_log_context(&odd);
        assert_eq!(log.session_id, None);
        assert_eq!(log.extra.get("sessionId"), Some(&json!(5)));
    }
}
