//! Port of `apps/zcode-cli/packages/core/src/memory/directory.ts` (26 lines): create a memory
//! root before the model writes into it.
//!
//! Differences from the original: the port's `create_directory` takes a `CancelToken`, which the
//! original call has no counterpart of; the creation runs with a fresh, never-cancelled token.

use serde_json::Value;
use zc_contracts::interfaces::file_system_port::{
    FileSystemCreateDirectoryRequest, FileSystemOperationOptions, FileSystemPort,
};
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_rt::CancelToken;

/// `ensureMemoryDirectoryExists(fileSystemPort, rootDir, traceContext?, logger?)`: a failed
/// pre-creation does not stop the caller; a later Write/Edit still reports the real file error.
pub fn ensure_memory_directory_exists(
    file_system_port: &dyn FileSystemPort,
    root_dir: &str,
    trace_context: Option<&TraceContext>,
    logger: Option<&dyn Logger>,
) {
    let request = FileSystemCreateDirectoryRequest {
        path: root_dir.to_string(),
        trace: trace_context.cloned(),
    };
    let result = file_system_port.create_directory(
        &request,
        &FileSystemOperationOptions::default(),
        &CancelToken::new(),
    );
    if let (Err(error), Some(logger)) = (result, logger) {
        let mut log: LogContext = trace_context
            .map(trace_context_to_log_context)
            .unwrap_or_default();
        log.extra
            .insert("error".to_string(), Value::String(error.message.clone()));
        log.event = Some("memory.directory.create_failed".to_string());
        log.module = Some("core.memory".to_string());
        log.status = Some(LogStatus::Failed);
        logger.debug("Memory directory creation failed", Some(&log));
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;
    use crate::memory::recall::manifest::tests::MemoryTestFileSystem;

    #[derive(Default)]
    struct Recorder {
        debugs: Mutex<Vec<(String, LogContext)>>,
    }

    impl Logger for Recorder {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.debugs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((message.to_string(), context.cloned().unwrap_or_default()));
        }
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, _message: &str, _context: Option<&LogContext>) {}
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Recorder::default())
        }
    }

    // Pinned by `lanes/t8/step10_probe.ts` (lines `fail`, `fail_trace`, `fail_nologger`). The
    // test file system refuses every `create_directory` with the message "unused".
    #[test]
    fn a_failed_creation_is_logged_at_debug_and_swallowed() {
        let file_system = MemoryTestFileSystem::default();
        let recorder = Recorder::default();
        ensure_memory_directory_exists(&file_system, "/r/mem", None, Some(&recorder));
        let trace: TraceContext =
            serde_json::from_value(json!({"traceId": "t1", "spanId": "s1"})).expect("trace");
        ensure_memory_directory_exists(&file_system, "/r/mem", Some(&trace), Some(&recorder));
        ensure_memory_directory_exists(&file_system, "/r/mem", None, None);
        let debugs = recorder
            .debugs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(debugs.len(), 2);
        for (message, context) in &debugs {
            assert_eq!(message, "Memory directory creation failed");
            assert_eq!(context.extra.get("error"), Some(&json!("unused")));
            assert_eq!(
                context.event.as_deref(),
                Some("memory.directory.create_failed")
            );
            assert_eq!(context.module.as_deref(), Some("core.memory"));
            assert_eq!(context.status, Some(LogStatus::Failed));
        }
        assert_eq!(debugs[0].1.trace_id, None);
        assert_eq!(
            serde_json::to_value(&debugs[1].1.trace_id).expect("trace id"),
            json!("t1")
        );
        assert_eq!(debugs[1].1.span_id.as_deref(), Some("s1"));
    }
}
