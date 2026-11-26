//! Port of `apps/zcode-cli/packages/adapters/src/exec/index.ts`: what the execution adapter
//! module exports.

pub use super::bash_shell_provider::resolve_effective_bash_shell_selection;
pub use super::execution_adapter_types::NodeExecutionAdapterOptions;
pub use super::execution_command::{
    ResolvedSpawnCommand, apply_resolved_shell_command,
    apply_resolved_shell_command as apply_resolved_shell_command_for_test, build_execution_env,
    resolve_execution_command, set_resolved_shell_login_mode,
};
pub use super::node_execution_adapter::{NodeExecutionAdapter, create_node_execution_adapter};
pub use super::output_encoding::decode_execution_output_buffer;
