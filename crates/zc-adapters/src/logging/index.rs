//! Port of `apps/zcode-cli/packages/adapters/src/logging/index.ts` (249 lines): the logger that
//! appends JSON lines to `<logDir>/zcode-YYYY-MM-DD.jsonl` (and optionally a console line to a
//! stream), and its factory.
//!
//! Differences: `new Date()` is the option `clock` (`None`: the system clock) and the local date
//! of the file name uses the option `tz` (`None`: [`Tz::local`]); a JavaScript `Date` carries
//! both implicitly. `console: { stream }` is [`NodeLoggerConsole::Stream`], any `Write`;
//! `console: true` or `ZCODE_LOG_CONSOLE=1` writes to the standard error stream. `setTimeout`
//! of the retention schedule is the clock (see `retention.rs`). `Logger.error` takes a Rust
//! error, serialized by `serialize_std_error` (`name` `"Error"`, the `source()` chain as
//! `cause`). The process entry point that `isDevelopmentMode` reads (`process.argv[1]`) is
//! `std::env::args().nth(1)`.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use zc_contracts::logging::logger::{
    LogContext, LogEntry, LogLevel, LogRedactor, Logger, LoggerFactory,
};
use zc_libs::tz::Tz;
use zc_rt::{Clock, SystemClock};
use zc_shared::runtime_env::{
    EnvRecord, ZCODE_RUNTIME_ENV_KEY, ZCodeRuntimeEnv, normalize_zcode_runtime_env,
};

use super::retention::schedule_log_retention_cleanup as schedule_retention_cleanup;
use super::serialize::{
    format_console_line, serialize_std_error, strip_reserved_context, to_serializable_entry,
};
use crate::storage::fs_fault_injection::{
    StorageFsFaultInput, StorageFsFaultOperation, maybe_throw_storage_fs_fault,
};

pub use super::retention::{
    LOG_CLEANUP_STARTUP_DELAY_MS, LOG_RETENTION_DAYS, LogRetentionCleanupOptions,
    LogRetentionCleanupResult, LogRetentionScheduleOptions, LogRetentionTimer,
    cleanup_log_retention, format_local_log_date, schedule_log_retention_cleanup,
};
pub use super::serialize::{DefaultLogRedactor, SerializableLogEntry, SerializedLogError};

/// A shared console stream.
pub type ConsoleStream = Arc<Mutex<dyn Write + Send>>;

/// `console?: boolean | { stream }`.
#[derive(Clone)]
pub enum NodeLoggerConsole {
    /// `true` writes to the standard error stream, `false` writes nothing.
    Flag(bool),
    /// `{ stream }`.
    Stream(ConsoleStream),
}

/// `NodeLoggerFactoryOptions`.
#[derive(Clone, Default)]
pub struct NodeLoggerFactoryOptions {
    pub env: Option<EnvRecord>,
    pub log_dir: Option<String>,
    pub min_level: Option<LogLevel>,
    pub console: Option<NodeLoggerConsole>,
    pub include_error_stack: Option<bool>,
    pub redactor: Option<Arc<dyn LogRedactor>>,
    /// `new Date()`; `None` is the system clock.
    pub clock: Option<Arc<dyn Clock>>,
    /// The zone of the file name's date; `None` is [`Tz::local`].
    pub tz: Option<Tz>,
}

/// `NodeLogRetentionScheduleOptions`.
#[derive(Clone, Default)]
pub struct NodeLogRetentionScheduleOptions {
    pub delay_ms: Option<u64>,
    pub logger: Option<Arc<dyn Logger>>,
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    pub retention_days: Option<f64>,
    /// `setTimeout`: the clock that runs the timer; `None` is the factory's clock.
    pub clock: Option<Arc<dyn Clock>>,
}

/// What every logger of one factory shares.
struct Shared {
    min_level: Mutex<LogLevel>,
    log_dir: String,
    console_stream: Option<ConsoleStream>,
    include_error_stack: bool,
    redactor: Arc<dyn LogRedactor>,
    clock: Arc<dyn Clock>,
    tz: Tz,
}

/// `NodeFileLogger`.
pub struct NodeFileLogger {
    category: String,
    default_context: LogContext,
    shared: Arc<Shared>,
}

impl NodeFileLogger {
    fn log(
        &self,
        level: LogLevel,
        message: &str,
        error: Option<&(dyn std::error::Error + 'static)>,
        context: Option<&LogContext>,
    ) {
        let min_level = *self
            .shared
            .min_level
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if level < min_level {
            return;
        }

        let merged_context = merge_context(&self.default_context, context);
        let entry = self.create_entry(level, message, &merged_context, error);
        let serialized = to_serializable_entry(&entry, self.shared.redactor.as_ref());
        let line = zc_json::stringify::to_string(&Value::Object(serialized));

        // Logging must never break the agent execution path.
        let _ = self.append(&line);

        if let Some(stream) = &self.shared.console_stream {
            let mut stream = stream.lock().unwrap_or_else(|p| p.into_inner());
            let _ = writeln!(stream, "{}", format_console_line(&entry));
        }
    }

    fn append(&self, line: &str) -> Result<(), Box<dyn std::error::Error>> {
        ensure_log_dir(&self.shared.log_dir)?;
        let log_path = Path::new(&self.shared.log_dir).join(get_log_file_name(
            self.shared.clock.wall_ms(),
            &self.shared.tz,
        ));
        let log_path_text = log_path.display().to_string();
        maybe_throw_storage_fs_fault(&StorageFsFaultInput {
            operation: StorageFsFaultOperation::AppendFile,
            path: &log_path_text,
        })?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        file.write_all(format!("{line}\n").as_bytes())?;
        Ok(())
    }

    /// `createEntry`.
    fn create_entry(
        &self,
        level: LogLevel,
        message: &str,
        context: &LogContext,
        error: Option<&(dyn std::error::Error + 'static)>,
    ) -> LogEntry {
        LogEntry {
            timestamp: self.shared.clock.wall_ms(),
            level,
            level_name: level.name().to_string(),
            event: context.event.clone(),
            module: Some(
                context
                    .module
                    .clone()
                    .unwrap_or_else(|| self.category.clone()),
            ),
            message: message.to_string(),
            trace_id: context.trace_id.clone(),
            session_id: context.session_id.clone(),
            turn_id: context.turn_id.clone(),
            span_id: context.span_id.clone(),
            parent_span_id: context.parent_span_id.clone(),
            tool_call_id: context.tool_call_id.clone(),
            duration_ms: context.duration_ms,
            status: context.status,
            context: strip_reserved_context(context),
            error: error.map(|error| serialize_std_error(error, self.shared.include_error_stack)),
        }
    }
}

impl Logger for NodeFileLogger {
    fn debug(&self, message: &str, context: Option<&LogContext>) {
        self.log(LogLevel::Debug, message, None, context);
    }

    fn info(&self, message: &str, context: Option<&LogContext>) {
        self.log(LogLevel::Info, message, None, context);
    }

    fn warn(&self, message: &str, context: Option<&LogContext>) {
        self.log(LogLevel::Warn, message, None, context);
    }

    fn error(
        &self,
        message: &str,
        error: Option<&(dyn std::error::Error + 'static)>,
        context: Option<&LogContext>,
    ) {
        self.log(LogLevel::Error, message, error, context);
    }

    fn child(&self, context: &LogContext) -> Arc<dyn Logger> {
        Arc::new(NodeFileLogger {
            category: self.category.clone(),
            default_context: merge_context(&self.default_context, Some(context)),
            shared: self.shared.clone(),
        })
    }
}

/// `{ ...base, ...context }`: a key of `context` replaces the same key of `base` in place.
fn merge_context(base: &LogContext, context: Option<&LogContext>) -> LogContext {
    let Some(context) = context else {
        return base.clone();
    };
    let mut extra = base.extra.clone();
    for (key, value) in &context.extra {
        extra.insert(key.clone(), value.clone());
    }
    LogContext {
        trace_id: context.trace_id.clone().or_else(|| base.trace_id.clone()),
        session_id: context
            .session_id
            .clone()
            .or_else(|| base.session_id.clone()),
        turn_id: context.turn_id.clone().or_else(|| base.turn_id.clone()),
        span_id: context.span_id.clone().or_else(|| base.span_id.clone()),
        parent_span_id: context
            .parent_span_id
            .clone()
            .or_else(|| base.parent_span_id.clone()),
        tool_call_id: context
            .tool_call_id
            .clone()
            .or_else(|| base.tool_call_id.clone()),
        event: context.event.clone().or_else(|| base.event.clone()),
        module: context.module.clone().or_else(|| base.module.clone()),
        duration_ms: context.duration_ms.or(base.duration_ms),
        status: context.status.or(base.status),
        extra,
    }
}

/// `NodeLoggerFactory`.
pub struct NodeLoggerFactory {
    shared: Arc<Shared>,
    retention_cleanup_scheduled: AtomicBool,
}

impl NodeLoggerFactory {
    fn create(&self, category: &str, default_context: LogContext) -> Arc<NodeFileLogger> {
        Arc::new(NodeFileLogger {
            category: category.to_string(),
            default_context,
            shared: self.shared.clone(),
        })
    }

    /// `getLogDir`.
    pub fn get_log_dir(&self) -> String {
        self.shared.log_dir.clone()
    }

    /// `scheduleLogRetentionCleanup`: once per factory; `None` on later calls.
    pub fn schedule_log_retention_cleanup(
        &self,
        schedule_options: NodeLogRetentionScheduleOptions,
    ) -> Option<LogRetentionTimer> {
        if self
            .retention_cleanup_scheduled
            .swap(true, Ordering::SeqCst)
        {
            return None;
        }
        let logger = schedule_options.logger.unwrap_or_else(|| {
            self.create(
                "zcode",
                LogContext {
                    module: Some("adapters.logging".to_string()),
                    ..LogContext::default()
                },
            )
        });
        Some(schedule_retention_cleanup(LogRetentionScheduleOptions {
            log_dir: self.shared.log_dir.clone(),
            logger: Some(logger),
            retention_days: schedule_options.retention_days,
            delay_ms: schedule_options.delay_ms,
            now: schedule_options.now,
            clock: schedule_options
                .clock
                .unwrap_or_else(|| self.shared.clock.clone()),
            tz: Some(self.shared.tz.clone()),
        }))
    }
}

impl LoggerFactory for NodeLoggerFactory {
    fn create_logger(&self, category: &str) -> Arc<dyn Logger> {
        self.create(category, LogContext::default())
    }

    fn with_context(&self, context: &LogContext) -> Arc<dyn Logger> {
        self.create("root", context.clone())
    }

    fn set_level(&self, level: LogLevel) {
        *self
            .shared
            .min_level
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = level;
    }

    fn schedule_log_retention_cleanup(&self) -> Option<Box<dyn Fn(Option<Arc<dyn Logger>>) + '_>> {
        Some(Box::new(|logger| {
            let options = NodeLogRetentionScheduleOptions {
                logger,
                ..NodeLogRetentionScheduleOptions::default()
            };
            // The timer of the original runs without anybody holding it.
            if let Some(timer) = NodeLoggerFactory::schedule_log_retention_cleanup(self, options) {
                timer.detach();
            }
        }))
    }
}

/// `createNodeLoggerFactory`.
pub fn create_node_logger_factory(options: NodeLoggerFactoryOptions) -> NodeLoggerFactory {
    let current_level = options
        .min_level
        .unwrap_or_else(|| get_default_min_level(options.env.as_ref()));
    let log_dir = options
        .log_dir
        .clone()
        .or_else(|| options.env.as_ref()?.get("ZCODE_LOG_DIR").cloned())
        .unwrap_or_else(get_default_log_dir);
    let console_stream: Option<ConsoleStream> = match options.console {
        Some(NodeLoggerConsole::Stream(stream)) => Some(stream),
        flag => {
            let enabled = matches!(flag, Some(NodeLoggerConsole::Flag(true)))
                || options
                    .env
                    .as_ref()
                    .and_then(|env| env.get("ZCODE_LOG_CONSOLE"))
                    .is_some_and(|value| value == "1");
            enabled.then(|| Arc::new(Mutex::new(std::io::stderr())) as ConsoleStream)
        }
    };
    let redactor = options
        .redactor
        .unwrap_or_else(|| Arc::new(DefaultLogRedactor::new()));
    NodeLoggerFactory {
        shared: Arc::new(Shared {
            min_level: Mutex::new(current_level),
            log_dir,
            console_stream,
            include_error_stack: options.include_error_stack.unwrap_or(false),
            redactor,
            clock: options
                .clock
                .unwrap_or_else(|| Arc::new(SystemClock::new())),
            tz: options.tz.unwrap_or_else(Tz::local),
        }),
        retention_cleanup_scheduled: AtomicBool::new(false),
    }
}

/// `getDefaultLogDir`: `<home>/.polybius/cli/log`.
pub fn get_default_log_dir() -> String {
    zc_libs::fsx::home_dir()
        .unwrap_or_default()
        .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
        .join("cli")
        .join("log")
        .display()
        .to_string()
}

/// `getDefaultMinLevel`: debug in development mode, else info.
fn get_default_min_level(env: Option<&EnvRecord>) -> LogLevel {
    let process_env;
    let env = match env {
        Some(env) => env,
        None => {
            process_env = zc_shared::port_env::process_env::<EnvRecord>();
            &process_env
        }
    };
    let entrypoint = std::env::args().nth(1).unwrap_or_default();
    if is_development_mode(env, &entrypoint) {
        LogLevel::Debug
    } else {
        LogLevel::Info
    }
}

/// `isDevelopmentMode`: `ZCODE_RUNTIME_ENV` decides; without it, an entry point that is a `.ts`
/// file under `packages/cli/src` (the local dev script) is development.
pub fn is_development_mode(env: &EnvRecord, entrypoint: &str) -> bool {
    match normalize_zcode_runtime_env(env.get(ZCODE_RUNTIME_ENV_KEY).map(String::as_str)) {
        Some(ZCodeRuntimeEnv::Development) => return true,
        Some(ZCodeRuntimeEnv::Production | ZCodeRuntimeEnv::Test) => return false,
        None => {}
    }
    let marker = Path::new("packages")
        .join("cli")
        .join("src")
        .display()
        .to_string();
    entrypoint.ends_with(".ts") && entrypoint.contains(&marker)
}

/// `ensureLogDir`.
fn ensure_log_dir(log_dir: &str) -> Result<(), Box<dyn std::error::Error>> {
    if !Path::new(log_dir).exists() {
        maybe_throw_storage_fs_fault(&StorageFsFaultInput {
            operation: StorageFsFaultOperation::Mkdir,
            path: log_dir,
        })?;
        std::fs::create_dir_all(log_dir)?;
    }
    Ok(())
}

/// `getLogFileName`.
fn get_log_file_name(now: i64, tz: &Tz) -> String {
    format!("zcode-{}.jsonl", format_local_log_date(now, tz))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PROBE: &str = include_str!("../../../../lanes/t20/logging_probe.out");

    fn scratch() -> std::path::PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("logging-{}", std::process::id()))
    }

    #[derive(Debug)]
    struct TestError {
        message: &'static str,
        source: Option<Box<TestError>>,
    }

    impl std::fmt::Display for TestError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.message)
        }
    }

    impl std::error::Error for TestError {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            self.source
                .as_deref()
                .map(|e| e as &(dyn std::error::Error + 'static))
        }
    }

    fn context(value: Value) -> LogContext {
        serde_json::from_value(value).expect("a context")
    }

    /// The probe's script, call for call.
    #[test]
    fn files_and_console_equal_the_original() {
        let root = scratch();
        let log_dir = root.join("logs");
        let clock = Arc::new(zc_rt::FakeClock::new(
            zc_json::date::parse_iso("2026-03-10T05:30:00.250Z").unwrap(),
        ));
        let console: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let mut env = EnvRecord::new();
        env.insert("ZCODE_RUNTIME_ENV".into(), "test".into());
        let factory = create_node_logger_factory(NodeLoggerFactoryOptions {
            env: Some(env),
            log_dir: Some(log_dir.display().to_string()),
            console: Some(NodeLoggerConsole::Stream(console.clone())),
            clock: Some(clock.clone()),
            tz: Some(Tz::named("Europe/Berlin").expect("the zone exists")),
            ..NodeLoggerFactoryOptions::default()
        });
        let logger = factory.create_logger("core");
        logger.debug("dropped", None);
        logger.info(
            "hello",
            Some(&context(
                json!({ "event": "e.one", "attempt": 2, "apiKey": "k" }),
            )),
        );
        let child = logger.child(&context(json!({
            "traceId": "0123456789abcdef", "sessionId": "sess_1", "module": "child.mod", "a": 1
        })));
        child.warn(
            "careful",
            Some(&context(
                json!({ "a": 2, "b": 3, "status": "waiting", "durationMs": 5 }),
            )),
        );
        let inner = TestError {
            message: "inner",
            source: None,
        };
        let outer = TestError {
            message: "outer",
            source: Some(Box::new(inner)),
        };
        child.error("failed", Some(&outer), None);
        factory.set_level(LogLevel::Debug);
        clock.advance(std::time::Duration::from_millis(3_600_000));
        factory
            .with_context(&context(json!({ "turnId": "turn_1", "x": [1] })))
            .debug("late", None);

        let mut lines = Vec::new();
        let mut names: Vec<String> = std::fs::read_dir(&log_dir)
            .expect("the log directory")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in names {
            let text = std::fs::read_to_string(log_dir.join(&name)).unwrap();
            for line in text.lines() {
                lines.push(format!("file\t{name}\t{line}"));
            }
        }
        let console = String::from_utf8(console.lock().unwrap().clone()).unwrap();
        for line in console.lines() {
            lines.push(format!("console\t{line}"));
        }
        lines.push(format!(
            "logDir\t{}",
            factory.get_log_dir() == log_dir.display().to_string()
        ));
        let rows: Vec<&str> = PROBE.lines().collect();
        assert_eq!(lines, rows);
    }

    #[test]
    fn development_mode_and_default_dir() {
        let env = |value: &str| {
            let mut env = EnvRecord::new();
            env.insert(ZCODE_RUNTIME_ENV_KEY.into(), value.into());
            env
        };
        assert!(is_development_mode(&env(" Development "), ""));
        assert!(!is_development_mode(
            &env("test"),
            "/r/packages/cli/src/main.ts"
        ));
        assert!(is_development_mode(
            &EnvRecord::new(),
            "/r/packages/cli/src/main.ts"
        ));
        assert!(!is_development_mode(
            &EnvRecord::new(),
            "/r/packages/cli/dist/main.js"
        ));
        let home = zc_libs::fsx::home_dir().expect("./x test sets HOME");
        let dir = get_default_log_dir();
        assert!(dir.starts_with(&home.display().to_string()));
        assert!(dir.ends_with(&format!(
            "{}/cli/log",
            zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME
        )));
    }

    #[test]
    fn retention_is_scheduled_once() {
        let clock = Arc::new(zc_rt::FakeClock::new(0));
        let factory = create_node_logger_factory(NodeLoggerFactoryOptions {
            log_dir: Some(scratch().join("once").display().to_string()),
            min_level: Some(LogLevel::Error),
            clock: Some(clock.clone()),
            tz: Some(Tz::utc()),
            ..NodeLoggerFactoryOptions::default()
        });
        let first =
            factory.schedule_log_retention_cleanup(NodeLogRetentionScheduleOptions::default());
        assert!(first.is_some());
        assert!(
            factory
                .schedule_log_retention_cleanup(NodeLogRetentionScheduleOptions::default())
                .is_none()
        );
        assert_eq!(clock.pending_tasks(), 1);
    }
}
