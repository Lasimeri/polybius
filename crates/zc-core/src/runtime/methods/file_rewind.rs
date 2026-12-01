//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/file-rewind.ts` (717 lines).
//!
//! The piece the coordinator's decision D9.3 takes from it, `resolveCheckpointAfterContent` and
//! the content check of `readCurrentFileState` / `hashContent`, is in
//! `runtime::methods::workspace_fork` (`checkpoint_after_state`, `matches_checkpoint`; the texts
//! are compared instead of their SHA-256 hashes, the same test). Not ported: the
//! `file_summary_rewind` preview and apply (`previewWorkspaceFileRewind`,
//! `applyWorkspaceFileRewind`, the journal) of the protocol server's file panel, which the
//! original TUI does not reach.
