//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter.ts`: the execution
//! adapter as an `ExecutionPort`.
//!
//! The TypeScript class extends the class chain ending in `NodeExecutionAdapterLifecycle`; here
//! the chain is one struct (see `node_execution_adapter_base`) and this file implements the
//! port for it. NOT YET PORTED (lane t2, stage 2): the background methods of the lifecycle
//! (`start`, `getBackgroundTask`, `readBackgroundBashOutput`, `cancelBackgroundTask`,
//! `runBashWithBackgroundLifecycle`); the port answers `unsupported` for them, which callers
//! read as a foreground-only port.

use std::sync::Arc;

use zc_contracts::interfaces::execution_port::{
    ExecutionOptionalMethod, ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_rt::CancelToken;

use super::execution_adapter_types::NodeExecutionAdapterOptions;
use super::node_execution_adapter_base::NodeExecutionAdapterBase;

/// The execution adapter.
pub type NodeExecutionAdapter = NodeExecutionAdapterBase;

impl ExecutionPort for NodeExecutionAdapterBase {
    fn implements(&self, method: ExecutionOptionalMethod) -> bool {
        method == ExecutionOptionalMethod::Close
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

    fn close(&self) -> Result<(), PortError> {
        NodeExecutionAdapterBase::close(self);
        Ok(())
    }
}

/// A new execution adapter as a shared port.
pub fn create_node_execution_adapter(
    options: NodeExecutionAdapterOptions,
) -> Arc<dyn ExecutionPort> {
    Arc::new(NodeExecutionAdapter::new(options))
}
