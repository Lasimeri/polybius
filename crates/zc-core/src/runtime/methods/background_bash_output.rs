//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/background-bash-output.ts` (12 lines).
//!
//! The execution record checks ownership by the session id it was started under: an ancestor
//! runtime cannot read the work id of another session either.

use zc_contracts::interfaces::execution_port::ExecutionOptionalMethod;
use zc_contracts::interfaces::shared::SessionId;
use zc_shared::background_bash_output::{
    BackgroundBashOutputResult, BackgroundBashOutputUnavailable,
    BackgroundBashOutputUnavailableKind,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::types::RuntimeError;

/// `readBackgroundBashOutput(workId, sessionId = this.sessionId)`.
pub fn read_background_bash_output(
    runtime: &AgentRuntime,
    work_id: &str,
    session_id: Option<&SessionId>,
) -> Result<BackgroundBashOutputResult, RuntimeError> {
    let (execution_port, session_id) = {
        let guard = runtime.lock();
        (
            guard.execution_port.clone(),
            session_id
                .cloned()
                .unwrap_or_else(|| guard.session_id.clone()),
        )
    };
    match execution_port {
        Some(port) if port.implements(ExecutionOptionalMethod::ReadBackgroundBashOutput) => {
            Ok(port.read_background_bash_output(work_id, &session_id)?)
        }
        _ => Ok(BackgroundBashOutputResult::Unavailable(
            BackgroundBashOutputUnavailable {
                kind: BackgroundBashOutputUnavailableKind::Unsupported,
                work_id: work_id.to_string(),
                code: None,
            },
        )),
    }
}

/// Pinned by `lanes/t5/background_bash_output_probe.ts` (run 2026-12-21): no port gives
/// `{"kind":"unsupported","workId":"w1"}`; a port is called with the runtime's own session id by
/// default and with the given one otherwise (`[["w2","s-own"],["w3","s-other"]]`).
#[cfg(test)]
mod runtime_tests {
    use std::sync::{Arc, Mutex};

    use zc_contracts::interfaces::execution_port::{
        ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
    };
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::CancelToken;

    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_deps, test_runtime, test_runtime_with};
    use crate::runtime::types::AgentRuntimeConfig;

    struct RecordingPort {
        calls: Mutex<Vec<(String, String)>>,
    }

    impl ExecutionPort for RecordingPort {
        fn implements(&self, method: ExecutionOptionalMethod) -> bool {
            method == ExecutionOptionalMethod::ReadBackgroundBashOutput
        }

        fn run(
            &self,
            _request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            Err(PortError::Unsupported { method: "run" })
        }

        fn read_background_bash_output(
            &self,
            task_id: &str,
            session_id: &str,
        ) -> Result<BackgroundBashOutputResult, PortError> {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((task_id.to_string(), session_id.to_string()));
            Ok(BackgroundBashOutputResult::Unavailable(
                BackgroundBashOutputUnavailable {
                    kind: BackgroundBashOutputUnavailableKind::Unavailable,
                    work_id: task_id.to_string(),
                    code: None,
                },
            ))
        }
    }

    #[test]
    fn without_a_port_the_read_is_unsupported() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let result = read_background_bash_output(&runtime, "w1", None).expect("read");
        assert_eq!(
            serde_json::to_string(&result).expect("json"),
            r#"{"kind":"unsupported","workId":"w1"}"#
        );
    }

    #[test]
    fn the_port_gets_the_own_session_by_default_and_the_given_one_otherwise() {
        let port = Arc::new(RecordingPort {
            calls: Mutex::new(Vec::new()),
        });
        let mut deps = test_deps();
        deps.execution_port = Some(port.clone());
        let runtime = test_runtime_with(AgentRuntimeConfig::default(), deps);
        let own = runtime.lock().session_id.clone();
        let first = read_background_bash_output(&runtime, "w2", None).expect("read");
        let second = read_background_bash_output(&runtime, "w3", Some(&"s-other".to_string()))
            .expect("read");
        assert_eq!(
            serde_json::to_string(&first).expect("json"),
            r#"{"kind":"unavailable","workId":"w2"}"#
        );
        assert_eq!(
            serde_json::to_string(&second).expect("json"),
            r#"{"kind":"unavailable","workId":"w3"}"#
        );
        assert_eq!(
            *port.calls.lock().expect("calls"),
            vec![
                ("w2".to_string(), own),
                ("w3".to_string(), "s-other".to_string())
            ]
        );
    }
}
