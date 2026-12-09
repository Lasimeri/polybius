//! Port of `apps/zcode-cli/packages/core/src/memory/recall/content.ts` (99 lines): reading the
//! selected memory files (at most 200 lines and 4096 bytes of whole lines each, with a staleness
//! header) and the attachment text that carries them to the model.
//!
//! Differences from the original:
//! - The input object is [`ReadRecalledMemoriesInput`]; `signal?: AbortSignal` is its `cancel`.
//! - `Promise.allSettled` is `zc_rt::par::par_map` over all entries at once; a failed read is
//!   left out, as a rejected promise is.
//! - `Buffer.byteLength(line, "utf8")` is the `str` length (a Rust string is UTF-8).
//!
//! Every expected value in the tests is pinned by `lanes/t8/step6_probe.ts`.

use zc_contracts::interfaces::file_system_port::{
    FileSystemOperationOptions, FileSystemPort, FileSystemPortError, FileSystemReadTextRangeRequest,
};
use zc_json::number::to_js_string;
use zc_rt::CancelToken;
use zc_rt::par::par_map;

use super::types::{MemoryManifestEntry, RecalledMemory};

const MEMORY_CONTENT_LINE_LIMIT: usize = 200;
const MEMORY_CONTENT_BYTE_LIMIT: usize = 4096;
const STALE_DAY_MS: f64 = 86_400_000.0;

/// The input of [`read_recalled_memories`].
#[derive(Clone, Copy)]
pub struct ReadRecalledMemoriesInput<'a> {
    /// `entries`
    pub entries: &'a [MemoryManifestEntry],
    /// `fileSystem`
    pub file_system: &'a dyn FileSystemPort,
    /// `nowMs`
    pub now_ms: i64,
    /// `signal`
    pub cancel: &'a CancelToken,
}

/// `readRecalledMemories`: the readable entries' contents, in the entries' order.
pub fn read_recalled_memories(input: ReadRecalledMemoriesInput<'_>) -> Vec<RecalledMemory> {
    let settled = par_map(
        input.entries.iter().collect::<Vec<_>>(),
        input.entries.len().max(1),
        |entry| read_recalled_memory(input.file_system, entry, input.now_ms, input.cancel),
    );
    settled.into_iter().filter_map(Result::ok).collect()
}

/// `formatRelevantMemoryAttachment`.
pub fn format_relevant_memory_attachment(memories: &[RecalledMemory]) -> String {
    memories
        .iter()
        .enumerate()
        .map(|(index, memory)| {
            format!(
                "{}{}\n\n{}",
                if index == 0 {
                    "Retrieved for possible relevance \u{2014} use only if it actually applies to \
                     what the user asked.\n\n"
                } else {
                    ""
                },
                memory.header,
                memory.content
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn read_recalled_memory(
    file_system: &dyn FileSystemPort,
    entry: &MemoryManifestEntry,
    now_ms: i64,
    cancel: &CancelToken,
) -> Result<RecalledMemory, FileSystemPortError> {
    let result = file_system.read_text_file_range(
        &FileSystemReadTextRangeRequest {
            path: entry.file_path.clone(),
            encoding: None,
            offset_line: Some(0),
            limit_lines: Some(MEMORY_CONTENT_LINE_LIMIT as i64),
            max_bytes: None,
            trace: None,
        },
        &FileSystemOperationOptions::default(),
        cancel,
    )?;
    let normalized = result
        .content
        .strip_prefix('\u{feff}')
        .unwrap_or(&result.content)
        .replace("\r\n", "\n");
    let byte_limited = limit_complete_lines_by_bytes(&normalized);
    let line_truncated = result.total_lines > MEMORY_CONTENT_LINE_LIMIT as i64;
    let truncated = byte_limited.truncated || line_truncated;
    let content = if truncated {
        format!(
            "{}\n\n> This memory file was truncated ({}). Use the Read tool to view the complete \
             file at: {}",
            byte_limited.content,
            if byte_limited.truncated {
                format!("{MEMORY_CONTENT_BYTE_LIMIT} byte limit")
            } else {
                format!("first {MEMORY_CONTENT_LINE_LIMIT} lines")
            },
            entry.file_path
        )
    } else {
        byte_limited.content
    };

    Ok(RecalledMemory {
        content,
        file_path: entry.file_path.clone(),
        header: memory_header(&entry.file_path, entry.mtime_ms, now_ms),
        limit: truncated.then_some(byte_limited.line_count),
        mtime_ms: entry.mtime_ms,
        revision_id: result.revision.map(|revision| revision.id),
        size_bytes: result.size_bytes,
    })
}

/// What `limitCompleteLinesByBytes` returns.
struct LimitedLines {
    content: String,
    line_count: usize,
    truncated: bool,
}

fn limit_complete_lines_by_bytes(content: &str) -> LimitedLines {
    let lines: Vec<&str> = if content.is_empty() {
        vec![""]
    } else {
        content.split('\n').collect()
    };
    let mut selected: Vec<&str> = Vec::new();
    let mut selected_bytes = 0;

    for line in lines {
        let separator_bytes = usize::from(!selected.is_empty());
        let next_bytes = selected_bytes + separator_bytes + line.len();
        if next_bytes > MEMORY_CONTENT_BYTE_LIMIT {
            return LimitedLines {
                content: selected.join("\n"),
                line_count: selected.len(),
                truncated: true,
            };
        }
        selected.push(line);
        selected_bytes = next_bytes;
    }

    LimitedLines {
        content: selected.join("\n"),
        line_count: selected.len(),
        truncated: false,
    }
}

fn memory_header(file_path: &str, mtime_ms: f64, now_ms: i64) -> String {
    let days_old = ((now_ms as f64 - mtime_ms) / STALE_DAY_MS).floor().max(0.0);
    if days_old <= 1.0 {
        return format!("Memory: {file_path}:");
    }
    format!(
        "This memory is {} days old. Memories are point-in-time observations, not live state \
         \u{2014} claims about code behavior or file:line citations may be outdated. Verify \
         against current code before asserting as fact.\n\nMemory: {file_path}:",
        to_js_string(days_old)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::recall::manifest::tests::{MemoryTestFileSystem, TestNode};

    const DAY: f64 = 86_400_000.0;
    const NOW: i64 = 1_700_000_000_000;

    fn entry(file_path: &str, mtime_ms: f64) -> MemoryManifestEntry {
        MemoryManifestEntry {
            description: None,
            file_path: file_path.to_string(),
            filename: file_path.trim_start_matches("/m/").to_string(),
            mtime_ms,
            type_: None,
        }
    }

    fn stale_header(days: u32, file_path: &str) -> String {
        format!(
            "This memory is {days} days old. Memories are point-in-time observations, not live \
             state \u{2014} claims about code behavior or file:line citations may be outdated. \
             Verify against current code before asserting as fact.\n\nMemory: {file_path}:"
        )
    }

    // The probe's `recalled_summary` and `attachment`: six entries, the failing one left out.
    #[test]
    fn recalled_memories_equal_the_original() {
        let now = NOW as f64;
        let big: Vec<String> = (0..60)
            .map(|index| format!("line {index} {}", "x".repeat(80)))
            .collect();
        let many: Vec<String> = (0..205).map(|index| format!("l{index}")).collect();
        let fs = MemoryTestFileSystem::default()
            .with(
                "/m/a.md",
                TestNode::File {
                    text: "\u{feff}first\r\nsecond".to_string(),
                    mtime_ms: None,
                    revision: Some("rev-a".to_string()),
                    fail_read: false,
                    fail_stat: false,
                },
            )
            .with("/m/big.md", TestNode::file(&big.join("\n"), None))
            .with("/m/many.md", TestNode::file(&many.join("\n"), None))
            .with("/m/empty.md", TestNode::file("", None))
            .with(
                "/m/fail.md",
                TestNode::File {
                    text: "x".to_string(),
                    mtime_ms: None,
                    revision: None,
                    fail_read: true,
                    fail_stat: false,
                },
            )
            .with(
                "/m/wide.md",
                TestNode::file(&format!("{}\nnext", "\u{4e2d}".repeat(1365)), None),
            );
        let entries = [
            entry("/m/a.md", now - DAY * 1.5),
            entry("/m/big.md", now - DAY * 3.0),
            entry("/m/fail.md", now),
            entry("/m/many.md", now + DAY * 5.0),
            entry("/m/empty.md", now - DAY * 2.0),
            entry("/m/wide.md", now - DAY * 2.0 - 1.0),
        ];
        let cancel = CancelToken::new();
        let recalled = read_recalled_memories(ReadRecalledMemoriesInput {
            entries: &entries,
            file_system: &fs,
            now_ms: NOW,
            cancel: &cancel,
        });

        let paths: Vec<&str> = recalled
            .iter()
            .map(|memory| memory.file_path.as_str())
            .collect();
        assert_eq!(
            paths,
            [
                "/m/a.md",
                "/m/big.md",
                "/m/many.md",
                "/m/empty.md",
                "/m/wide.md"
            ]
        );
        let note = |reason: &str, path: &str| {
            format!(
                "\n\n> This memory file was truncated ({reason}). Use the Read tool to view the \
                 complete file at: {path}"
            )
        };
        // (header, limit, revision id, size bytes, UTF-16 units, bytes, content end)
        let expected = [
            (
                "Memory: /m/a.md:".to_string(),
                None,
                Some("rev-a"),
                16,
                12,
                12,
                "first\nsecond".to_string(),
            ),
            (
                stale_header(3, "/m/big.md"),
                Some(46),
                None,
                5329,
                4194,
                4194,
                format!("{}{}", "x".repeat(39), note("4096 byte limit", "/m/big.md")),
            ),
            (
                "Memory: /m/many.md:".to_string(),
                Some(200),
                None,
                914,
                1001,
                1001,
                format!("l198\nl199{}", note("first 200 lines", "/m/many.md")),
            ),
            (
                stale_header(2, "/m/empty.md"),
                None,
                None,
                0,
                0,
                0,
                String::new(),
            ),
            (
                stale_header(2, "/m/wide.md"),
                Some(1),
                None,
                4100,
                1477,
                4207,
                format!(
                    "{}{}",
                    "\u{4e2d}".repeat(38),
                    note("4096 byte limit", "/m/wide.md")
                ),
            ),
        ];
        for (memory, (header, limit, revision_id, size_bytes, units, bytes, end)) in
            recalled.iter().zip(expected)
        {
            let path = &memory.file_path;
            assert_eq!(memory.header, header, "{path}");
            assert_eq!(memory.limit, limit, "{path}");
            assert_eq!(memory.revision_id.as_deref(), revision_id, "{path}");
            assert_eq!(memory.size_bytes, size_bytes, "{path}");
            assert_eq!(zc_json::utf16::len(&memory.content), units, "{path}");
            assert_eq!(memory.content.len(), bytes, "{path}");
            assert!(memory.content.ends_with(&end), "{path}: {}", memory.content);
        }

        let attachment = format_relevant_memory_attachment(&recalled[..2]);
        assert!(attachment.starts_with(
            "Retrieved for possible relevance \u{2014} use only if it actually applies to what \
             the user asked.\n\nMemory: /m/a.md:\n\nfirst\nsecond\n\nThis memory is 3 days old."
        ));
        assert!(attachment.contains(&format!(
            "\n\nMemory: /m/big.md:\n\nline 0 {}",
            "x".repeat(80)
        )));
        assert_eq!(format_relevant_memory_attachment(&[]), "");
    }
}
