//! Port of `apps/zcode-cli/packages/core/src/agent/index.ts` (18 lines): the exports of the
//! agent module.
//!
//! WAITS ON: agent/message_history.rs and agent/session_history_hydrator.rs (lane t5), which
//! wait on `SystemReminderSource`, `SYSTEM_REMINDER_SOURCES`, `getSystemReminderDescriptor`,
//! `wrapSystemReminderForSource` (system_reminder/source.rs, lane t3) and
//! `build_prompt_attachment_reminder_bodies`, `PromptAttachmentReminderInput`
//! (system_reminder/prompt_attachment.rs, lane t3). Written, not compiled.

#[cfg(any())]
mod unverified {
    pub use super::turn_machine::*;
    pub use super::turn_state::*;

    pub use super::message_history::{MessageHistoryImpl, create_message_history};
    pub use super::session_history_hydrator::{
        active_session_messages, hydrate_message_history_from_session,
    };

    pub use super::message_history::{
        CacheStats, MessageHistory, ModelInputMessage, ToolCallInput,
    };
    pub use super::session_history_hydrator::SessionHistoryHydrationResult;
}
