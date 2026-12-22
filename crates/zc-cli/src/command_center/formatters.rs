//! Port of `apps/zcode-cli/packages/cli/src/command-center/formatters.ts` (16 lines).

use crate::command_center::types::CommandCenterResumeResult;

/// `formatResumeResult(sessionId, result)`.
pub fn format_resume_result(session_id: &str, result: &CommandCenterResumeResult) -> String {
    format!(
        "Resumed session {session_id}.\nDirectory: {}\nMessages: {}/{}; parts: {}; interrupted tools: {}",
        result.directory,
        result.applied_message_count,
        result.message_count,
        result.part_count,
        result.interrupted_tool_count
    )
}

/// `formatNewSessionResult(sessionId)`.
pub fn format_new_session_result(session_id: &str) -> String {
    format!("Started new session {session_id}.")
}
