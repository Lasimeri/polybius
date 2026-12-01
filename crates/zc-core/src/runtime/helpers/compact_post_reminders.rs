//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/compact-post-reminders.ts`: after a
//! compaction, the files the model read recently come back as reminders (newest first, at most
//! 5, each at most 5,000 approximate tokens and 50,000 together; a file over a limit becomes a
//! note that it was read).
//!
//! Differences: the runtime's attachment entry (`systemReminderAttachmentEntry`) is a
//! [`PostCompactReminder`] (its source and content); the preserved entries are given as their
//! provider messages (only the assistants' Read calls are read).

use serde_json::{Map, Value};
use zc_shared::usage_stats::ESTIMATED_TOKEN_CHAR_DIVISOR;

use crate::compact::manual::CompactModelMessage;
use crate::tool::types::{ReadFileStateEntry, ReadFileStateMap, ReadFileStateTool};

/// The source of the read-file reminders (`resume_referenced_session_context`).
pub const POST_COMPACT_READ_STATE_SOURCE: &str = "resume_referenced_session_context";

/// One system reminder attachment: its source and its body (without the tags).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostCompactReminder {
    /// The reminder source.
    pub source: String,
    /// The body.
    pub content: String,
}

/// The input of [`build_post_compact_read_state_reminder_entries`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PostCompactReadStateInput<'a> {
    /// Default 5,000.
    pub max_file_approx_tokens: Option<usize>,
    /// Default 5.
    pub max_files: Option<usize>,
    /// Default 50,000.
    pub max_total_approx_tokens: Option<usize>,
    /// The messages kept verbatim: a file one of their Read calls covers is not repeated.
    pub preserved_messages: &'a [CompactModelMessage],
    /// The read-file state before the compaction.
    pub read_file_state: Option<&'a ReadFileStateMap>,
}

/// `buildPostCompactReadStateReminderEntries`.
pub fn build_post_compact_read_state_reminder_entries(
    input: PostCompactReadStateInput<'_>,
) -> Vec<PostCompactReminder> {
    let Some(read_file_state) = input.read_file_state.filter(|state| !state.is_empty()) else {
        return Vec::new();
    };

    let max_files = input.max_files.unwrap_or(5);
    let max_file_approx_tokens = input.max_file_approx_tokens.unwrap_or(5_000);
    let max_total_approx_tokens = input.max_total_approx_tokens.unwrap_or(50_000);
    let mut selected = Vec::new();
    let mut total_approx_tokens = 0;
    let preserved_read_file_paths = collect_preserved_read_file_paths(input.preserved_messages);

    let mut candidates: Vec<&ReadFileStateEntry> = read_file_state
        .values()
        .filter(|entry| is_post_compact_read_reminder_candidate(entry))
        .filter(|entry| !should_skip_post_compact_read_state_path(&entry.path))
        .filter(|entry| {
            !preserved_read_file_paths
                .contains(&normalize_post_compact_read_state_path(&entry.path))
        })
        .collect();
    // A stable sort, newest first, as `Array.prototype.sort`.
    candidates.sort_by_key(|entry| std::cmp::Reverse(entry.read_at));

    for entry in candidates {
        if selected.len() >= max_files {
            break;
        }

        let approx_tokens =
            zc_json::utf16::len(&entry.content).div_ceil(ESTIMATED_TOKEN_CHAR_DIVISOR as usize);
        if approx_tokens > max_file_approx_tokens
            || total_approx_tokens + approx_tokens > max_total_approx_tokens
        {
            selected.push(build_post_compact_read_state_entry(
                format_compact_file_reference(entry),
            ));
            continue;
        }

        total_approx_tokens += approx_tokens;
        selected.push(build_post_compact_read_state_entry(
            format_read_state_projection(entry),
        ));
    }

    selected
}

fn build_post_compact_read_state_entry(content: String) -> PostCompactReminder {
    PostCompactReminder {
        source: POST_COMPACT_READ_STATE_SOURCE.to_string(),
        content,
    }
}

fn format_compact_file_reference(entry: &ReadFileStateEntry) -> String {
    format!(
        "Note: {} was read before the last conversation was summarized, but the contents are too \
         large to include. Use Read tool if you need to access it.",
        entry.path
    )
}

fn format_read_state_projection(entry: &ReadFileStateEntry) -> String {
    let content = add_read_line_numbers(&entry.content, read_state_start_line(entry.offset));
    [
        format!(
            "Called the Read tool with the following input: {}",
            format_file_state_input(entry)
        ),
        "Result of calling the Read tool:".to_string(),
        content,
    ]
    .join("\n")
}

fn is_post_compact_read_reminder_candidate(entry: &ReadFileStateEntry) -> bool {
    matches!(entry.source_tool, None | Some(ReadFileStateTool::Read))
}

fn collect_preserved_read_file_paths(messages: &[CompactModelMessage]) -> Vec<String> {
    messages
        .iter()
        .filter(|message| message.role == "assistant")
        .flat_map(|message| message.tool_calls.iter().flatten())
        .filter(|call| call.name == "Read")
        .filter_map(|call| call.input.get("file_path").and_then(Value::as_str))
        .filter(|path| !path.is_empty())
        .map(normalize_post_compact_read_state_path)
        .collect()
}

fn format_file_state_input(entry: &ReadFileStateEntry) -> String {
    let mut input = Map::new();
    input.insert("file_path".to_string(), Value::from(entry.path.clone()));
    if let Some(offset) = entry.offset {
        input.insert("offset".to_string(), Value::from(offset));
    }
    if let Some(limit) = entry.limit {
        input.insert("limit".to_string(), Value::from(limit));
    }
    zc_json::stringify::to_string(&Value::Object(input))
}

fn read_state_start_line(offset: Option<i64>) -> i64 {
    match offset {
        Some(0) => 0,
        Some(offset) if offset > 1 => offset,
        _ => 1,
    }
}

/// Every line (split at `\r?\n`) prefixed by its number and a tab.
fn add_read_line_numbers(content: &str, start_line: i64) -> String {
    content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .enumerate()
        .map(|(index, line)| format!("{}\t{line}", index as i64 + start_line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn should_skip_post_compact_read_state_path(file_path: &str) -> bool {
    let normalized = normalize_post_compact_read_state_path(file_path);
    normalized.contains("/.codex/memories/")
        || normalized.contains("/docs/superpowers/plans/")
        || normalized.contains("/.git/")
}

fn normalize_post_compact_read_state_path(file_path: &str) -> String {
    file_path.replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compact::manual::CompactToolCall;
    use zc_contracts::model::index::ModelMessageContent;

    fn put(
        state: &mut ReadFileStateMap,
        path: &str,
        content: String,
        read_at: i64,
    ) -> ReadFileStateEntry {
        let entry = ReadFileStateEntry {
            path: path.to_string(),
            content,
            offset: None,
            limit: None,
            is_partial_view: false,
            read_at,
            source_tool: None,
            revision_id: None,
            mtime_ms: None,
            size_bytes: None,
        };
        state.set(path.to_string(), entry.clone());
        entry
    }

    /// The read state of lanes/t2/compact_pure_probe.ts.
    fn probe_state() -> ReadFileStateMap {
        let mut state = ReadFileStateMap::new();
        put(
            &mut state,
            "/w/a.txt",
            "alpha line one\nalpha line two\n".to_string(),
            1000,
        );
        put(&mut state, "/w/big.txt", "b".repeat(15_001), 2000);
        let mut range = put(&mut state, "/w/range.txt", "five\r\nsix".to_string(), 3000);
        range.offset = Some(5);
        range.limit = Some(2);
        state.set(range.path.clone(), range);
        let mut zero = put(&mut state, "/w/zero.txt", "z".to_string(), 3500);
        zero.offset = Some(0);
        state.set(zero.path.clone(), zero);
        let mut written = put(&mut state, "/w/written.txt", "w".to_string(), 4000);
        written.source_tool = Some(ReadFileStateTool::Write);
        state.set(written.path.clone(), written);
        put(&mut state, "/w/.git/HEAD", "ref".to_string(), 5000);
        put(&mut state, "C:\\w\\kept.txt", "kept".to_string(), 6000);
        for (index, read_at) in [7000, 7100, 7200, 7300].into_iter().enumerate() {
            put(
                &mut state,
                &format!("/w/c{}.txt", index + 1),
                "c".repeat(14_000),
                read_at,
            );
        }
        state
    }

    fn preserved() -> Vec<CompactModelMessage> {
        vec![CompactModelMessage {
            role: "assistant".to_string(),
            content: ModelMessageContent::Text(String::new()),
            tool_calls: Some(vec![CompactToolCall {
                name: "Read".to_string(),
                input: serde_json::json!({ "file_path": "C:/w/kept.txt" }),
            }]),
        }]
    }

    fn head(text: &str) -> String {
        text.chars().take(80).collect()
    }

    /// `reminders.*` of the probe (default limits, and every candidate with 20 files).
    #[test]
    fn reminders_equal_the_probe() {
        let state = probe_state();
        let preserved = preserved();
        let input = PostCompactReadStateInput {
            preserved_messages: &preserved,
            read_file_state: Some(&state),
            ..PostCompactReadStateInput::default()
        };
        let built = build_post_compact_read_state_reminder_entries(input);
        assert_eq!(built.len(), 5);
        assert!(
            built
                .iter()
                .all(|r| r.source == POST_COMPACT_READ_STATE_SOURCE)
        );
        let lengths: Vec<usize> = built
            .iter()
            .map(|r| zc_json::utf16::len(&r.content))
            .collect();
        assert_eq!(lengths, [14_108, 14_108, 14_108, 14_108, 122]);

        let all = build_post_compact_read_state_reminder_entries(PostCompactReadStateInput {
            max_files: Some(20),
            ..input
        });
        let lengths: Vec<usize> = all
            .iter()
            .map(|r| zc_json::utf16::len(&r.content))
            .collect();
        assert_eq!(
            lengths,
            [14_108, 14_108, 14_108, 14_108, 122, 142, 153, 141]
        );
        assert_eq!(
            head(&all[0].content),
            "Called the Read tool with the following input: {\"file_path\":\"/w/c4.txt\"}\nResult "
        );
        assert!(all[4].content.ends_with(
            "{\"file_path\":\"/w/zero.txt\",\"offset\":0}\nResult of calling the Read tool:\n0\tz"
        ));
        assert_eq!(
            all[5].content,
            "Called the Read tool with the following input: {\"file_path\":\"/w/range.txt\",\"offset\":5,\"limit\":2}\nResult of calling the Read tool:\n5\tfive\n6\tsix"
        );
        assert_eq!(
            all[6].content,
            "Note: /w/big.txt was read before the last conversation was summarized, but the contents are too large to include. Use Read tool if you need to access it."
        );
        assert_eq!(
            all[7].content,
            "Called the Read tool with the following input: {\"file_path\":\"/w/a.txt\"}\nResult of calling the Read tool:\n1\talpha line one\n2\talpha line two\n3\t"
        );
        let two = build_post_compact_read_state_reminder_entries(PostCompactReadStateInput {
            max_files: Some(2),
            preserved_messages: &[],
            ..input
        });
        assert_eq!(two.len(), 2);
        assert!(
            build_post_compact_read_state_reminder_entries(PostCompactReadStateInput::default())
                .is_empty()
        );
    }
}
