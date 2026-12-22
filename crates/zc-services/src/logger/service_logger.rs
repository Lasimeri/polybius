//! Port of `packages/services/src/logger/serviceLogger.ts` (65 lines): the levelled log of the
//! services, one line per call with the shared prefix.
//!
//! Differences from the TypeScript: the arguments are texts, joined with a space as `console`
//! joins them; the default sink is the process's streams as node's `console` uses them (`log`
//! and `debug` on standard output, `warn` and `error` on standard error).

use std::sync::Arc;

use zc_shared::log_format::format_log_prefix;
use zc_shared::port_env::process_env;

use crate::runtime_tools::node_env::is_effective_development_node_env;

/// `ServiceLogSink`.
pub trait ServiceLogSink: Send + Sync {
    /// `log`.
    fn log(&self, line: &str);
    /// `warn`.
    fn warn(&self, line: &str);
    /// `error`.
    fn error(&self, line: &str);
    /// `debug`: a sink without one logs.
    fn debug(&self, line: &str) {
        self.log(line);
    }
}

/// `console`.
struct Console;

impl ServiceLogSink for Console {
    fn log(&self, line: &str) {
        println!("{line}");
    }
    fn warn(&self, line: &str) {
        eprintln!("{line}");
    }
    fn error(&self, line: &str) {
        eprintln!("{line}");
    }
}

/// The options of `createServiceLogger`.
#[derive(Clone, Default)]
pub struct ServiceLoggerOptions {
    /// `pid`: this process when absent.
    pub pid: Option<u32>,
    /// `sink`: the process's streams when absent.
    pub sink: Option<Arc<dyn ServiceLogSink>>,
    /// `isDebugEnabled`: when absent, debug lines are printed by a development runtime only;
    /// tests and installed builds are production builds, which keeps frequent lines off disk.
    pub is_debug_enabled: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

#[derive(Clone, Copy)]
enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

/// `ServiceLogger`.
#[derive(Clone)]
pub struct ServiceLogger {
    scope: String,
    pid: u32,
    sink: Arc<dyn ServiceLogSink>,
    is_debug_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// `createServiceLogger(scope, options)`.
pub fn create_service_logger(scope: &str, options: ServiceLoggerOptions) -> ServiceLogger {
    ServiceLogger {
        scope: scope.to_string(),
        pid: options.pid.unwrap_or_else(std::process::id),
        sink: options.sink.unwrap_or_else(|| Arc::new(Console)),
        is_debug_enabled: options
            .is_debug_enabled
            .unwrap_or_else(|| Arc::new(|| is_effective_development_node_env(&process_env()))),
    }
}

impl ServiceLogger {
    fn write(&self, level: Level, trace_id: Option<&str>, args: &[&str]) {
        if matches!(level, Level::Debug) && !(self.is_debug_enabled)() {
            return;
        }
        let source = match trace_id.filter(|trace_id| !trace_id.is_empty()) {
            Some(trace_id) => format!("{}][trace:{trace_id}", self.scope),
            None => self.scope.clone(),
        };
        let mut line = format_log_prefix(&source, Some(self.pid));
        for arg in args {
            line.push(' ');
            line.push_str(arg);
        }
        match level {
            Level::Debug => self.sink.debug(&line),
            Level::Info => self.sink.log(&line),
            Level::Warn => self.sink.warn(&line),
            Level::Error => self.sink.error(&line),
        }
    }

    /// `debug(traceId, ...args)`.
    pub fn debug(&self, trace_id: Option<&str>, args: &[&str]) {
        self.write(Level::Debug, trace_id, args);
    }

    /// `info(traceId, ...args)`.
    pub fn info(&self, trace_id: Option<&str>, args: &[&str]) {
        self.write(Level::Info, trace_id, args);
    }

    /// `warn(traceId, ...args)`.
    pub fn warn(&self, trace_id: Option<&str>, args: &[&str]) {
        self.write(Level::Warn, trace_id, args);
    }

    /// `error(traceId, ...args)`.
    pub fn error(&self, trace_id: Option<&str>, args: &[&str]) {
        self.write(Level::Error, trace_id, args);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Lines(Mutex<Vec<String>>);

    impl Lines {
        fn push(&self, level: &str, line: &str) {
            self.0.lock().unwrap().push(format!("{level} {line}"));
        }
    }

    impl ServiceLogSink for Lines {
        fn log(&self, line: &str) {
            self.push("log", line);
        }
        fn warn(&self, line: &str) {
            self.push("warn", line);
        }
        fn error(&self, line: &str) {
            self.push("error", line);
        }
    }

    #[test]
    fn levels_reach_their_stream_and_debug_is_gated() {
        for (debug, expected) in [(false, 3), (true, 4)] {
            let lines = Arc::new(Lines::default());
            let logger = create_service_logger(
                "scope",
                ServiceLoggerOptions {
                    pid: Some(7),
                    sink: Some(lines.clone()),
                    is_debug_enabled: Some(Arc::new(move || debug)),
                },
            );
            logger.debug(None, &["d"]);
            logger.info(Some("t1"), &["a", "b"]);
            logger.warn(None, &["w"]);
            logger.error(None, &["e"]);
            let lines = lines.0.lock().unwrap();
            assert_eq!(lines.len(), expected);
            let info = &lines[expected - 3];
            assert!(info.starts_with("log ["));
            assert!(info.ends_with("] [pid:7] [scope][trace:t1] a b"), "{info}");
            assert!(lines[expected - 2].starts_with("warn "));
            assert!(lines[expected - 1].starts_with("error "));
        }
    }
}
