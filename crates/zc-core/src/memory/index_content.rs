//! Port of `apps/zcode-cli/packages/core/src/memory/index-content.ts`: the `MEMORY.md` index as it
//! enters the context (front matter and top-level HTML comments removed, size limits applied).
//!
//! Difference: the TypeScript finds top-level HTML comment tokens with the `marked` lexer
//! (`gfm: false`); here `pulldown-cmark` (CommonMark, no extensions) finds the top-level HTML
//! blocks. Both follow CommonMark's HTML block rules; comments inside lists, quotes, paragraphs
//! and code stay, as in the TypeScript. Lengths are JavaScript lengths (UTF-16 units).

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use zc_json::utf16;
use zc_regex::JsRegex;

const MEMORY_INDEX_LINE_LIMIT: usize = 200;
const MEMORY_INDEX_CHARACTER_LIMIT: usize = 25_000;

/// The index text for the context: front matter and top-level HTML comments removed, then
/// [`format_memory_index_content`].
pub fn format_project_memory_index_content(content: &str) -> String {
    let frontmatter = JsRegex::new(r"^---\s*\n[\s\S]*?---\s*\n?", "u")
        .expect("the front matter pattern is a valid regular expression");
    let without_frontmatter = frontmatter.replace(content, "");
    format_memory_index_content(&strip_top_level_markdown_html_comments(
        &without_frontmatter,
    ))
}

/// Trims the index and, when it is longer than 200 lines or 25,000 characters, cuts it and adds
/// the warning line.
pub fn format_memory_index_content(content: &str) -> String {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = trimmed.split('\n').collect();
    let line_count = lines.len();
    let character_count = utf16::len(trimmed);
    let line_truncated = line_count > MEMORY_INDEX_LINE_LIMIT;
    let character_truncated = character_count > MEMORY_INDEX_CHARACTER_LIMIT;
    if !line_truncated && !character_truncated {
        return trimmed.to_string();
    }
    let mut truncated = if line_truncated {
        lines[..MEMORY_INDEX_LINE_LIMIT].join("\n")
    } else {
        trimmed.to_string()
    };
    if utf16::len(&truncated) > MEMORY_INDEX_CHARACTER_LIMIT {
        let limit_byte = utf16::utf16_to_byte_index(&truncated, MEMORY_INDEX_CHARACTER_LIMIT);
        // `lastIndexOf("\n", limit)` may find a newline that starts at the limit itself.
        let search_end = (limit_byte + 1).min(truncated.len());
        let final_newline = truncated[..search_end].rfind('\n');
        let cut = match final_newline {
            Some(index) if index > 0 => index,
            _ => limit_byte,
        };
        truncated.truncate(cut);
    }
    let size_description = if character_truncated && !line_truncated {
        format!(
            "{} (limit: {}) \u{2014} index entries are too long",
            format_bytes(character_count),
            format_bytes(MEMORY_INDEX_CHARACTER_LIMIT)
        )
    } else if line_truncated && !character_truncated {
        format!("{line_count} lines (limit: {MEMORY_INDEX_LINE_LIMIT})")
    } else {
        format!("{line_count} lines and {}", format_bytes(character_count))
    };
    format!(
        "{truncated}\n\n> WARNING: MEMORY.md is {size_description}. Only part of it was loaded. Keep index entries to one line under ~200 chars; move detail into topic files."
    )
}

fn format_bytes(value: usize) -> String {
    let trim = |text: String| text.strip_suffix(".0").map_or(text.clone(), str::to_string);
    let kilobytes = value as f64 / 1024.0;
    if kilobytes < 1.0 {
        return format!("{value} bytes");
    }
    if kilobytes < 1024.0 {
        return format!("{}KB", trim(zc_json::number::to_fixed(kilobytes, 1)));
    }
    let megabytes = kilobytes / 1024.0;
    if megabytes < 1024.0 {
        return format!("{}MB", trim(zc_json::number::to_fixed(megabytes, 1)));
    }
    format!(
        "{}GB",
        trim(zc_json::number::to_fixed(megabytes / 1024.0, 1))
    )
}

fn strip_top_level_markdown_html_comments(content: &str) -> String {
    if !content.contains("<!--") {
        return content.to_string();
    }
    let comment = JsRegex::new(r"<!--[\s\S]*?-->", "gu")
        .expect("the comment pattern is a valid regular expression");
    let mut removed: Vec<(usize, usize, String)> = Vec::new();
    let mut depth = 0usize;
    for (event, range) in Parser::new_ext(content, Options::empty()).into_offset_iter() {
        match event {
            Event::Start(Tag::HtmlBlock) if depth == 0 => {
                let raw = &content[range.clone()];
                let trimmed = raw.trim_start();
                if trimmed.starts_with("<!--") && trimmed.contains("-->") {
                    let without = comment.replace_all(raw, "");
                    let kept = if without.trim().is_empty() {
                        String::new()
                    } else {
                        without
                    };
                    removed.push((range.start, range.end, kept));
                }
                depth += 1;
            }
            Event::Start(_) => depth += 1,
            Event::End(TagEnd::HtmlBlock) | Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let mut result = String::with_capacity(content.len());
    let mut at = 0;
    for (start, end, kept) in removed {
        result.push_str(&content[at..start]);
        result.push_str(&kept);
        at = end;
    }
    result.push_str(&content[at..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_and_top_level_comments_are_removed() {
        assert_eq!(
            format_project_memory_index_content("---\nname: x\n---\n- [A](a.md) hook\n"),
            "- [A](a.md) hook"
        );
        assert_eq!(
            format_project_memory_index_content("<!-- note -->\n\n- [A](a.md)\n"),
            "- [A](a.md)"
        );
        // A comment inside a paragraph stays visible.
        assert_eq!(
            format_project_memory_index_content("text <!-- inline --> more\n"),
            "text <!-- inline --> more"
        );
        assert_eq!(format_memory_index_content("  \n "), "");
    }

    #[test]
    fn long_indexes_are_cut_with_a_warning() {
        let many: Vec<String> = (0..205).map(|i| format!("- line {i}")).collect();
        let text = format_memory_index_content(&many.join("\n"));
        assert!(text.contains("- line 199\n\n> WARNING: MEMORY.md is 205 lines (limit: 200)."));
        assert!(!text.contains("- line 200"));
        let wide = "x".repeat(26_000);
        let cut = format_memory_index_content(&wide);
        assert!(cut.starts_with(&"x".repeat(25_000)));
        assert!(
            cut.contains(
                "MEMORY.md is 25.4KB (limit: 24.4KB) \u{2014} index entries are too long."
            )
        );
    }
}
