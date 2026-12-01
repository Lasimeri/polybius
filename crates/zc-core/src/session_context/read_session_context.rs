//! Port of `apps/zcode-cli/packages/core/src/session-context/read-session-context.ts`: what
//! ReadSessionContext returns when a session is not found, the model content of its outputs, and
//! its budgets; the re-exports of the reference helpers.
//!
//! Not ported yet: `buildSessionContextMaterial` (the cleaned transcript of a saved session:
//! message snippets, query scoring, transcript chunks, the local and lite selections). It needs
//! the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts
//! with `compactActiveSessionMessages` of agent/compact-session.ts, not ported) and the part
//! formatting of session-context/parts.ts (not ported). No store of the port saves sessions yet,
//! so ReadSessionContext never reaches it (see `tool::handlers::read_session_context`).

use zc_contracts::tools::read_session_context::{
    ReadSessionContextOutput, ReadSessionContextSource, ReadSessionContextStatus,
    ReadSessionContextStrategy,
};

pub use super::references::{
    build_referenced_session_context_reminder_body, extract_session_references,
};

const DEFAULT_OUTPUT_CHAR_BUDGET: i64 = 24_000;
const MAX_OUTPUT_CHAR_BUDGET: i64 = 48_000;
const MAX_LITE_INPUT_CHARS: usize = 80_000;
const MAX_LITE_CHUNKS: usize = 5;

/// What the model reads of an output: the not-found sentence, the failure with its error and
/// content, or the source line with the title, the truncation and paging notes, then the
/// content (empty lines dropped, as `filter(Boolean)` drops them).
pub fn format_read_session_context_model_content(output: &ReadSessionContextOutput) -> String {
    match output.status {
        ReadSessionContextStatus::NotFound => {
            format!("Session {} was not found.", output.session_id)
        }
        ReadSessionContextStatus::Failed => [
            Some(format!(
                "ReadSessionContext failed for {}.",
                output.session_id
            )),
            output
                .error
                .as_ref()
                .filter(|error| !error.is_empty())
                .map(|error| format!("Error: {error}")),
            Some(output.content.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"),
        ReadSessionContextStatus::Success => [
            Some(format!(
                "ReadSessionContext returned {} context for {}.",
                source_name(output.source),
                output.session_id
            )),
            output
                .title
                .as_ref()
                .filter(|title| !title.is_empty())
                .map(|title| format!("Title: {title}")),
            output
                .truncated
                .then(|| "The returned context is truncated.".to_string()),
            output
                .next_cursor
                .map(|cursor| format!("More matches: call again with cursor={cursor}.")),
            Some(output.content.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"),
    }
}

fn source_name(source: ReadSessionContextSource) -> &'static str {
    match source {
        ReadSessionContextSource::Lite => "lite",
        ReadSessionContextSource::Local => "local",
        ReadSessionContextSource::Fallback => "fallback",
        ReadSessionContextSource::None => "none",
    }
}

/// The output for a session that is not saved.
pub fn format_local_session_not_found(
    query: &str,
    session_id: &str,
    strategy: ReadSessionContextStrategy,
) -> ReadSessionContextOutput {
    ReadSessionContextOutput {
        status: ReadSessionContextStatus::NotFound,
        session_id: session_id.to_string(),
        title: None,
        directory: None,
        path: None,
        strategy,
        query: query.to_string(),
        source: ReadSessionContextSource::None,
        content: format!("No persisted session was found for {session_id}."),
        message_count: 0,
        selected_message_count: Some(0),
        truncated: false,
        error: None,
        next_cursor: None,
        references: None,
    }
}

/// The character budget of an answer of `max_tokens` (four characters a token), clamped to
/// 4000..48000; 24000 without a limit.
pub fn output_char_budget_from_max_tokens(max_tokens: Option<i64>) -> i64 {
    match max_tokens {
        None => DEFAULT_OUTPUT_CHAR_BUDGET,
        Some(tokens) => clamp_output_char_budget(tokens.saturating_mul(4)),
    }
}

/// The most characters the lite model gets.
pub fn lite_input_char_budget() -> usize {
    MAX_LITE_INPUT_CHARS
}

/// The most transcript chunks the lite model reads.
pub fn max_lite_chunks() -> usize {
    MAX_LITE_CHUNKS
}

fn clamp_output_char_budget(value: i64) -> i64 {
    value.clamp(4000, MAX_OUTPUT_CHAR_BUDGET)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(status: ReadSessionContextStatus) -> ReadSessionContextOutput {
        ReadSessionContextOutput {
            status,
            session_id: "sess_a".to_string(),
            title: None,
            directory: None,
            path: None,
            strategy: ReadSessionContextStrategy::Relevant,
            query: "q".to_string(),
            source: ReadSessionContextSource::Lite,
            content: "BODY".to_string(),
            message_count: 3,
            selected_message_count: Some(2),
            truncated: false,
            error: None,
            next_cursor: None,
            references: None,
        }
    }

    /// lanes/t3/read_session_context_probe.ts, `content` and `budgets` lines.
    #[test]
    fn model_content_and_budgets_are_the_originals() {
        let mut success = output(ReadSessionContextStatus::Success);
        success.title = Some("Fix the build".to_string());
        success.source = ReadSessionContextSource::Local;
        success.truncated = true;
        success.next_cursor = Some(20);
        assert_eq!(
            format_read_session_context_model_content(&success),
            "ReadSessionContext returned local context for sess_a.\nTitle: Fix the build\nThe returned context is truncated.\nMore matches: call again with cursor=20.\nBODY"
        );
        assert_eq!(
            format_read_session_context_model_content(&output(ReadSessionContextStatus::Success)),
            "ReadSessionContext returned lite context for sess_a.\nBODY"
        );
        let mut failed = output(ReadSessionContextStatus::Failed);
        failed.content = "Failed.".to_string();
        assert_eq!(
            format_read_session_context_model_content(&failed),
            "ReadSessionContext failed for sess_a.\nFailed."
        );
        assert_eq!(
            format_read_session_context_model_content(&format_local_session_not_found(
                "q",
                "sess_abc",
                ReadSessionContextStrategy::Relevant
            )),
            "Session sess_abc was not found."
        );
        assert_eq!(
            [
                output_char_budget_from_max_tokens(None),
                output_char_budget_from_max_tokens(Some(500)),
                output_char_budget_from_max_tokens(Some(3000)),
                output_char_budget_from_max_tokens(Some(20000)),
            ],
            [24000, 4000, 12000, 48000]
        );
        assert_eq!((lite_input_char_budget(), max_lite_chunks()), (80_000, 5));
    }
}
