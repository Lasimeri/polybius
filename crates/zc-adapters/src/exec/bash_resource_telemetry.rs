//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-resource-telemetry.ts` (98 lines):
//! CPU and memory samples of a Bash command's process group for the `onToolExecResource`
//! telemetry callback.
//!
//! NOT PORTED, by design: the port has no telemetry (docs/PORTING.md section 7), and the
//! adapter option that would receive the samples (`onToolExecResource`) is not part of
//! `NodeExecutionAdapterOptions`.
