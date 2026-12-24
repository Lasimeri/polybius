//! Port of `apps/zcode-cli/packages/bootstrap/src/startup-logging.ts` (81 lines): the timer that
//! logs how long each part of a start took.
//!
//! Differences from the TypeScript:
//! - The clock is a parameter of the timer; the original always reads `performance.now()`, which
//!   is [`startup_now`] here. It answers fractions of a millisecond, and the rounding of the
//!   durations depends on them, so it is not the `Clock` of zc-rt (whole milliseconds).
//! - `fail` takes a Rust error. The original turns a thrown value that is no `Error` into one with
//!   its text; whoever has such a text here makes the error. A Rust error has no `name`.
//! - A key that is present with the value `undefined` would hide the key of the base context in
//!   the original; `LogContext` has no such value. READ, NOT PROBED.
//! - The order of the keys: `LogContext` writes its named members first and the others in the
//!   order they were added, which is the original's order among those others.
//!
//! Rows: lanes/t23/startup_marks_probe.out, kind `timer`.

use std::error::Error;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use serde_json::Value;
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};

/// Milliseconds with their fraction since any fixed moment.
pub type StartupClock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// `StartupTimerLogOptions`.
#[derive(Debug, Clone, Default)]
pub struct StartupTimerLogOptions<'a> {
    pub context: Option<LogContext>,
    pub event: &'a str,
    pub stage: &'a str,
}

/// `StartupTimer`.
pub struct StartupTimer {
    logger: Arc<dyn Logger>,
    base_context: LogContext,
    clock: StartupClock,
    started_at: f64,
    last_mark_at: Mutex<f64>,
}

impl StartupTimer {
    /// The timer that started at `started_at`, or now.
    pub fn new(
        logger: Arc<dyn Logger>,
        base_context: LogContext,
        clock: StartupClock,
        started_at: Option<f64>,
    ) -> StartupTimer {
        let started_at = started_at.unwrap_or_else(|| clock());
        StartupTimer {
            logger,
            base_context,
            clock,
            started_at,
            last_mark_at: Mutex::new(started_at),
        }
    }

    /// Logs that something begins; the next mark still counts from the one before.
    pub fn start(&self, message: &str, options: StartupTimerLogOptions<'_>) {
        let now = (self.clock)();
        let context = self.create_context(options, now, 0, LogStatus::Started);
        self.logger.info(message, Some(&context));
    }

    /// Logs the end of a stage with the time since the last mark.
    pub fn mark(&self, message: &str, options: StartupTimerLogOptions<'_>) {
        let now = (self.clock)();
        let duration_ms = {
            let mut last = self
                .last_mark_at
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            elapsed_ms(std::mem::replace(&mut *last, now), now)
        };
        let context = self.create_context(options, now, duration_ms, LogStatus::Completed);
        self.logger.info(message, Some(&context));
    }

    /// Logs the end of the start with the time since its beginning.
    pub fn complete(&self, message: &str, options: StartupTimerLogOptions<'_>) {
        let now = (self.clock)();
        let duration_ms = elapsed_ms(self.started_at, now);
        let context = self.create_context(options, now, duration_ms, LogStatus::Completed);
        self.logger.info(message, Some(&context));
    }

    /// Logs the failure of the start with the time since its beginning.
    pub fn fail(
        &self,
        message: &str,
        error: &(dyn Error + 'static),
        options: StartupTimerLogOptions<'_>,
    ) {
        let now = (self.clock)();
        let duration_ms = elapsed_ms(self.started_at, now);
        let context = self.create_context(options, now, duration_ms, LogStatus::Failed);
        self.logger.error(message, Some(error), Some(&context));
    }

    /// The base context, the call's context over it, the timer's own members over both.
    fn create_context(
        &self,
        options: StartupTimerLogOptions<'_>,
        now: f64,
        duration_ms: i64,
        status: LogStatus,
    ) -> LogContext {
        let base = self.base_context.clone();
        let own = options.context.unwrap_or_default();
        let mut extra = base.extra;
        extra.extend(own.extra);
        extra.insert("stage".to_string(), Value::from(options.stage));
        let total = elapsed_ms(self.started_at, now);
        extra.insert("totalDurationMs".to_string(), Value::from(total));
        LogContext {
            trace_id: own.trace_id.or(base.trace_id),
            session_id: own.session_id.or(base.session_id),
            turn_id: own.turn_id.or(base.turn_id),
            span_id: own.span_id.or(base.span_id),
            parent_span_id: own.parent_span_id.or(base.parent_span_id),
            tool_call_id: own.tool_call_id.or(base.tool_call_id),
            module: own.module.or(base.module),
            event: Some(options.event.to_string()),
            duration_ms: Some(duration_ms),
            status: Some(status),
            extra,
        }
    }
}

/// `startupNow`: the port of `performance.now()`, counted from the first call.
pub fn startup_now() -> f64 {
    static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
    ORIGIN.elapsed().as_secs_f64() * 1000.0
}

/// Whole milliseconds, never below zero; halves round up as `Math.round` rounds them.
fn elapsed_ms(started_at: f64, ended_at: f64) -> i64 {
    let elapsed = ended_at - started_at;
    let floor = elapsed.floor();
    let rounded = if elapsed - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    rounded.max(0.0) as i64
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;

    use serde_json::json;

    use super::*;

    /// The rows of `kind` in the probe's record.
    pub(crate) fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../lanes/t23/startup_marks_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    /// Keeps every call as the probe writes it, an error with its message only.
    #[derive(Default)]
    pub(crate) struct Recorder(pub(crate) Mutex<Vec<Value>>);

    impl Recorder {
        fn add(&self, event: Value) {
            self.0.lock().expect("the events").push(event);
        }
    }

    impl Logger for Recorder {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["debug", message, context]));
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["info", message, context]));
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["warn", message, context]));
        }
        fn error(
            &self,
            message: &str,
            error: Option<&(dyn Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            let error = error.map(ToString::to_string);
            self.add(json!(["error", message, context, { "message": error }]));
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            unreachable!("no child is made")
        }
    }

    /// A clock that answers `times` in turn.
    pub(crate) fn stepped(times: Vec<f64>) -> StartupClock {
        let times = Mutex::new(VecDeque::from(times));
        Arc::new(move || {
            let next = times.lock().expect("the times").pop_front();
            next.expect("the clock has another time")
        })
    }

    /// The timer of the probe's marks: started at 0, the clock says 5.
    pub(crate) fn marks_timer(logger: Arc<dyn Logger>) -> StartupTimer {
        let base = json!({ "traceId": "t", "sessionId": "s", "module": "bootstrap", "startupKind": "zcode_app" });
        let base = serde_json::from_value(base).expect("a context");
        StartupTimer::new(logger, base, stepped(vec![5.0]), Some(0.0))
    }

    /// The keys of `context` that are no named members of `LogContext`, in their order.
    fn other_keys(context: &Value) -> Vec<&String> {
        let named = [
            "traceId",
            "sessionId",
            "turnId",
            "spanId",
            "parentSpanId",
            "toolCallId",
            "event",
            "module",
            "durationMs",
            "status",
        ];
        let keys = context.as_object().expect("a context").keys();
        keys.filter(|key| !named.contains(&key.as_str())).collect()
    }

    /// Compares what was logged with the row: the values, and the order of the other keys.
    pub(crate) fn assert_events(own: &[Value], row: &Value) {
        let mut recorded = row["events"].as_array().expect("events").clone();
        for event in &mut recorded {
            if let Some(error) = event.get_mut(3).and_then(Value::as_object_mut) {
                error.shift_remove("name");
            }
        }
        assert_eq!(own, recorded, "{}", row["case"]);
        for (own, recorded) in own.iter().zip(&recorded) {
            let order = other_keys(&recorded[2]);
            assert_eq!(other_keys(&own[2]), order, "{}", row["case"]);
        }
    }

    /// What JavaScript's `String` makes of the values the probe throws.
    fn thrown_text(error: &Value) -> String {
        match error.get("thrown") {
            None => error["message"].as_str().expect("a message").to_string(),
            Some(Value::String(text)) => text.clone(),
            Some(Value::Null) => "null".to_string(),
            Some(_) => "[object Object]".to_string(),
        }
    }

    #[test]
    fn the_timer_logs_what_the_original_logs() {
        for row in rows("timer", 18) {
            let recorder = Arc::new(Recorder::default());
            let base = serde_json::from_value(row["base"].clone()).expect("a context");
            let times = serde_json::from_value(row["clock"].clone()).expect("times");
            let timer = StartupTimer::new(
                recorder.clone(),
                base,
                stepped(times),
                row.get("startedAt").and_then(Value::as_f64),
            );
            for step in row["steps"].as_array().expect("steps") {
                let message = step[1].as_str().expect("a message");
                let given = &step[2];
                let options = StartupTimerLogOptions {
                    context: given
                        .get("context")
                        .map(|it| serde_json::from_value(it.clone()).expect("a context")),
                    event: given["event"].as_str().expect("an event"),
                    stage: given["stage"].as_str().expect("a stage"),
                };
                match step[0].as_str() {
                    Some("start") => timer.start(message, options),
                    Some("mark") => timer.mark(message, options),
                    Some("complete") => timer.complete(message, options),
                    Some("fail") => {
                        let error = std::io::Error::other(thrown_text(&step[3]));
                        timer.fail(message, &error, options);
                    }
                    other => panic!("{other:?}"),
                }
            }
            assert_events(&recorder.0.lock().expect("the events"), &row);
        }
    }

    #[test]
    fn the_clock_of_the_process_goes_forward() {
        let first = startup_now();
        assert!(first >= 0.0 && startup_now() >= first);
    }
}
