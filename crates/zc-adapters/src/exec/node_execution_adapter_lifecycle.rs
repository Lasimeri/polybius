//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-lifecycle.ts`
//! (389 lines): background executions (`start`, `getBackgroundTask`, `waitForBackgroundTask`,
//! `cancelBackgroundTask`, `readBackgroundBashOutput`) and the Bash background lifecycle
//! (`runBashWithBackgroundLifecycle`: explicit background runs and the move to the background
//! when a command overruns its time).
//!
//! NOT YET PORTED: this is lane t2's stage 2 (background commands, TaskOutput, TaskStop). Until
//! then the adapter is a foreground-only port (`node_execution_adapter`), which the Bash tool
//! supports: `run_in_background` reports `ExecutionPort does not support the Bash background
//! lifecycle`, and a command that overruns its time is stopped instead of moved.
