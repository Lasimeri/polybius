//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/rewind-message.ts` (740 lines).
//!
//! Not ported: the conversation rewind to a message (`rewindToMessage`,
//! `rewindCascadeToMessage`, `rewindWorkspaceToMessage`, `rewindConversationToMessage` and their
//! plans). The original TUI's commands do not reach it (its protocol server's edit-and-retry
//! does), and the screen has no command for it. The workspace restore it shares is
//! `runtime::methods::workspace_fork::restore_workspace_checkpoint_files`.
