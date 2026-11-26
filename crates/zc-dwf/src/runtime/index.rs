//! Port of `apps/zcode-cli/packages/dynamic-workflow-runtime/src/index.ts` (42 lines): the
//! barrel of `@zcode/dynamic-workflow-runtime`, the sandbox harness.
//!
//! Not ported, by docs/PORTING.md section 7: the barrel re-exports the harness entry
//! (`runWorkflowScript`), the child process entry (`childMain`, `renderChildEntry`), the entry
//! file writer (`writeChildEntryFile`, `workflowRunsDir`) and the parent/child wire protocol
//! types (`ChildMessage`, `ParentMessage`, ...). Both ends of that protocol are JavaScript under
//! bun; the Rust host starts the harness as a child process and needs none of these items. The
//! journal and run types the host does need live in `crate::index`.
