//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter.ts`: the execution
//! adapter as an `ExecutionPort`.
//!
//! The TypeScript class extends the class chain ending in `NodeExecutionAdapterLifecycle`; here
//! the chain is one struct (see `node_execution_adapter_base`) and this file implements the
//! port for it. The background methods (`start`, `getBackgroundTask`,
//! `readBackgroundBashOutput`, `cancelBackgroundTask`) are provided by a shared adapter
//! (`NodeExecutionAdapterBase::new_shared`); an adapter that is not shared answers
//! `unsupported` for them, which callers read as a foreground-only port.

use std::sync::Arc;

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionSnapshot, BackgroundExecutionStartResult, ExecutionOptionalMethod,
    ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_rt::CancelToken;
use zc_shared::background_bash_output::BackgroundBashOutputResult;

use super::execution_adapter_types::NodeExecutionAdapterOptions;
use super::node_execution_adapter_base::NodeExecutionAdapterBase;

/// The execution adapter.
pub type NodeExecutionAdapter = NodeExecutionAdapterBase;

impl NodeExecutionAdapterBase {
    fn is_shared(&self) -> bool {
        self.self_ref.strong_count() > 0
    }
}

impl ExecutionPort for NodeExecutionAdapterBase {
    fn implements(&self, method: ExecutionOptionalMethod) -> bool {
        method == ExecutionOptionalMethod::Close || self.is_shared()
    }

    fn run(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<ExecutionResult, PortError> {
        Ok(NodeExecutionAdapterBase::run(
            self, request, options, cancel,
        ))
    }

    fn start(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<BackgroundExecutionStartResult, PortError> {
        if !self.is_shared() {
            return Err(PortError::Unsupported { method: "start" });
        }
        NodeExecutionAdapterBase::start(self, request, options, cancel).map_err(PortError::failed)
    }

    fn get_background_task(
        &self,
        task_id: &str,
    ) -> Result<Option<BackgroundExecutionSnapshot>, PortError> {
        if !self.is_shared() {
            return Err(PortError::Unsupported {
                method: "getBackgroundTask",
            });
        }
        Ok(NodeExecutionAdapterBase::get_background_task(self, task_id))
    }

    fn read_background_bash_output(
        &self,
        task_id: &str,
        session_id: &str,
    ) -> Result<BackgroundBashOutputResult, PortError> {
        if !self.is_shared() {
            return Err(PortError::Unsupported {
                method: "readBackgroundBashOutput",
            });
        }
        Ok(NodeExecutionAdapterBase::read_background_bash_output(
            self, task_id, session_id,
        ))
    }

    fn cancel_background_task(
        &self,
        task_id: &str,
    ) -> Result<Option<BackgroundExecutionSnapshot>, PortError> {
        if !self.is_shared() {
            return Err(PortError::Unsupported {
                method: "cancelBackgroundTask",
            });
        }
        Ok(NodeExecutionAdapterBase::cancel_background_task(
            self, task_id,
        ))
    }

    fn close(&self) -> Result<(), PortError> {
        NodeExecutionAdapterBase::close(self);
        Ok(())
    }
}

/// A new execution adapter as a shared port (it can run executions in the background).
pub fn create_node_execution_adapter(
    options: NodeExecutionAdapterOptions,
) -> Arc<dyn ExecutionPort> {
    NodeExecutionAdapter::new_shared(options)
}
