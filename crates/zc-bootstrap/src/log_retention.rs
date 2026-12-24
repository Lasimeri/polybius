//! Port of `apps/zcode-cli/packages/bootstrap/src/log-retention.ts` (27 lines): the cleanup of old
//! log files that the start of the app schedules.
//!
//! DEVIATION in form (ruling R-T23-25): the original asks at run time whether the factory object
//! has a function `scheduleLogRetentionCleanup`. A trait object cannot be asked that, so the trait
//! `LoggerFactory` has a defaulted member of that name which answers `None`, and the factory of
//! zc-adapters answers its scheduler. A member of that name that is no function (row `value`) is
//! the same `None`. A scheduler that throws (row `throws`: the error reaches the caller) has no
//! counterpart: the function of the trait cannot fail.
//!
//! Rows: lanes/t23/startup_leaves_probe.out, kind `retention`.

use zc_contracts::logging::logger::{LogContext, Logger, LoggerFactory};

/// `scheduleStartupLogRetentionCleanup`: nothing, not even a child logger, when the factory has no
/// scheduler.
pub fn schedule_startup_log_retention_cleanup(
    logger_factory: &dyn LoggerFactory,
    logger: &dyn Logger,
) {
    let Some(schedule) = logger_factory.schedule_log_retention_cleanup() else {
        return;
    };
    schedule(Some(logger.child(&LogContext {
        module: Some("adapters.logging".to_string()),
        ..LogContext::default()
    })));
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_adapters::logging::index::{NodeLoggerFactoryOptions, create_node_logger_factory};
    use zc_contracts::logging::logger::LogLevel;
    use zc_libs::tz::Tz;
    use zc_rt::FakeClock;

    use super::*;

    type Events = Arc<Mutex<Vec<Value>>>;

    struct Recorder {
        label: String,
        events: Events,
    }

    impl Recorder {
        fn add(&self, event: Value) {
            self.events.lock().expect("the events").push(event);
        }
    }

    impl Logger for Recorder {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["debug", self.label, message, context]));
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["info", self.label, message, context]));
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["warn", self.label, message, context]));
        }
        fn error(
            &self,
            message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
            self.add(json!(["error", self.label, message]));
        }
        fn child(&self, context: &LogContext) -> Arc<dyn Logger> {
            self.add(json!(["child", self.label, context]));
            Arc::new(Recorder {
                label: format!("{}.child", self.label),
                events: self.events.clone(),
            })
        }
    }

    /// The probe's factory: `scheduler` says whether it has the member.
    struct Factory {
        scheduler: bool,
        events: Events,
    }

    impl LoggerFactory for Factory {
        fn create_logger(&self, _category: &str) -> Arc<dyn Logger> {
            unreachable!("no logger is made")
        }
        fn with_context(&self, _context: &LogContext) -> Arc<dyn Logger> {
            unreachable!("no logger is made")
        }
        fn set_level(&self, _level: LogLevel) {}
        fn schedule_log_retention_cleanup(
            &self,
        ) -> Option<Box<dyn Fn(Option<Arc<dyn Logger>>) + '_>> {
            self.scheduler.then(|| {
                Box::new(|logger: Option<Arc<dyn Logger>>| {
                    // The label of the logger that arrives is told by a child made of it.
                    logger.expect("a logger").child(&LogContext::default());
                    let mut events = self.events.lock().expect("the events");
                    let label = events.pop().expect("the child")[1].clone();
                    events.push(json!(["schedule", ["logger"], label]));
                }) as Box<dyn Fn(Option<Arc<dyn Logger>>) + '_>
            })
        }
    }

    /// A factory that implements only what the interface asks for.
    struct Plain;

    impl LoggerFactory for Plain {
        fn create_logger(&self, _category: &str) -> Arc<dyn Logger> {
            unreachable!("no logger is made")
        }
        fn with_context(&self, _context: &LogContext) -> Arc<dyn Logger> {
            unreachable!("no logger is made")
        }
        fn set_level(&self, _level: LogLevel) {}
    }

    #[test]
    fn a_factory_with_the_scheduler_gets_a_child_logger_as_in_the_original() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/startup_leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row["kind"] != "retention" || row["factory"] == "throws" {
                continue;
            }
            rows += 1;
            let events = Events::default();
            let clock = Arc::new(FakeClock::new(0));
            let factory: Box<dyn LoggerFactory> = match row["factory"].as_str() {
                Some("without") => Box::new(Plain),
                Some("node") => Box::new(create_node_logger_factory(NodeLoggerFactoryOptions {
                    log_dir: Some("/logs".to_string()),
                    clock: Some(clock.clone()),
                    tz: Some(Tz::utc()),
                    ..NodeLoggerFactoryOptions::default()
                })),
                kind => Box::new(Factory {
                    scheduler: kind == Some("with"),
                    events: events.clone(),
                }),
            };
            let logger = Recorder {
                label: "app".to_string(),
                events: events.clone(),
            };
            for _ in 0..row["calls"].as_u64().expect("calls") {
                let timers = clock.pending_tasks();
                schedule_startup_log_retention_cleanup(factory.as_ref(), &logger);
                if clock.pending_tasks() > timers {
                    // The delay stands in the record of the plan; the timer waits, detached.
                    logger.add(json!(["timer", 60_000]));
                    logger.add(json!(["unref"]));
                }
                logger.add(json!(["answer", "undefined"]));
            }
            let events = events.lock().expect("the events");
            assert_eq!(json!(*events), row["events"], "{}", row["name"]);
        }
        assert_eq!(rows, 6);
    }
}
