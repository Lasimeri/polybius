//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/session-fork.ts` (1,498 lines).
//!
//! The part the original TUI's `/fork <checkpoint>` reaches (`createForkedSession`: task type
//! `fork`, title "Fork of <title>", the parent's id and trace) is built in polybius
//! `chat_store.rs` (`ScreenStore::fork_from_checkpoint`), because it writes through the session
//! store. Not ported: the conversation forks (`forkConversationFromMessage`,
//! `forkStableConversationAtMessage`, `forkConversationBeforeMessage`, the atomic fork bundle),
//! the selection side chat, and the goal and verifier copies (`copyGoalStateForFork`): the
//! screen has no goals, no side chat and no fork at a message.
