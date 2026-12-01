//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/workspace-checkpoints.ts` (357 lines).
//!
//! `listWorkspaceCheckpoints`, `copySessionMessagesForFork` and `forkWorkspaceFromCheckpoint`
//! are built in polybius `chat_store.rs` (`ScreenStore::list_checkpoints`,
//! `ScreenStore::fork_from_checkpoint`), because they read and write the session store;
//! `restoreWorkspaceCheckpointArtifact` is `runtime::methods::workspace_fork::
//! restore_workspace_checkpoint_files`. Not ported: `loadCheckpointMessagePreviews` (the
//! protocol server's batch preview; the list carries each preview) and the timeline part's
//! remapping of a copied fork-of-a-fork's `anchorMessageId`.
