//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/stable-fork-boundary.ts` (155 lines).
//!
//! Not ported: `persistStableForkCompletionBoundary` records goal and verifier state at a turn's
//! end for the protocol server's stable forks. The original TUI's `/fork <checkpoint>` does not
//! use it, and the screen has no goals or verifiers.
