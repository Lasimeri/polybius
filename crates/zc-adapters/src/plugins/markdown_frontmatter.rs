//! Port of `apps/zcode-cli/packages/adapters/src/plugins/markdown-frontmatter.ts`: `name` and
//! `description` out of the frontmatter of a Markdown file, with YAML block scalars (`>` folded,
//! `|` literal, each with `+` or `-`).
//!
//! The details of a marketplace plugin once read the two keys with a one-line pattern and showed
//! the indicator `>` as the description. The rules here are those of the skill adapter: the
//! indented lines that follow are folded or joined. A file without frontmatter or without a key
//! gives nothing for it. This is no complete YAML reader.

use zc_json::number::is_js_whitespace;
use zc_json::utf16;

use super::helpers::read_text;

/// The two keys of a frontmatter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownFrontmatter {
    /// `name`.
    pub name: Option<String>,
    /// `description`.
    pub description: Option<String>,
}

/// The frontmatter of a file; empty when the file cannot be read.
pub fn read_markdown_frontmatter(file_path: &str) -> MarkdownFrontmatter {
    match read_text(file_path) {
        Ok(content) => parse_markdown_frontmatter(&content),
        Err(_) => MarkdownFrontmatter::default(),
    }
}

/// The frontmatter of a Markdown text.
pub fn parse_markdown_frontmatter(content: &str) -> MarkdownFrontmatter {
    let Some(frontmatter) = extract_frontmatter(content) else {
        return MarkdownFrontmatter::default();
    };
    let values = parse_flat_yaml_scalars(&frontmatter);
    let scalar = |key: &str| {
        values
            .iter()
            .find(|(name, _)| name == key)
            .and_then(|(_, value)| parse_scalar(value))
            .filter(|value| !value.is_empty())
    };
    MarkdownFrontmatter {
        name: scalar("name"),
        description: scalar("description"),
    }
}

/// `text.split(/\r?\n/)`: a `\r` at the very end of the text is not a line break.
pub(super) fn lines_of(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    for line in &mut lines[..last] {
        *line = line.strip_suffix('\r').unwrap_or(line);
    }
    lines
}

/// `text.trim()`.
pub(super) fn trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn extract_frontmatter(content: &str) -> Option<String> {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    if !normalized.starts_with("---") {
        return None;
    }
    let lines = lines_of(normalized);
    if trim(lines[0]) != "---" {
        return None;
    }
    let end = lines.iter().skip(1).position(|line| trim(line) == "---")? + 1;
    Some(lines[1..end].join("\n"))
}

/// The top-level `key: value` pairs; a block scalar takes the indented lines behind it into its
/// key. The first of two equal keys counts.
fn parse_flat_yaml_scalars(frontmatter: &str) -> Vec<(String, String)> {
    let mut values: Vec<(String, String)> = Vec::new();
    let lines = lines_of(frontmatter);
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        index += 1;
        // An indented line belongs to a block scalar; the scan of the top level skips it.
        if trim(line).is_empty()
            || trim(line).starts_with('#')
            || line.starts_with(is_js_whitespace)
        {
            continue;
        }
        let Some(separator) = line.find(':').filter(|separator| *separator > 0) else {
            continue;
        };
        let key = trim(&line[..separator]);
        let value = trim(&line[separator + 1..]);
        if values.iter().any(|(name, _)| name == key) {
            continue;
        }
        let value = match parse_block_scalar_style(value) {
            Some(style) => {
                let (block, next_index) = read_block_scalar(&lines, index, style);
                index = next_index;
                block
            }
            None => value.to_string(),
        };
        values.push((key.to_string(), value));
    }
    values
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockScalarStyle {
    Folded,
    Literal,
}

fn parse_block_scalar_style(value: &str) -> Option<BlockScalarStyle> {
    match value {
        ">" | ">+" | ">-" => Some(BlockScalarStyle::Folded),
        "|" | "|+" | "|-" => Some(BlockScalarStyle::Literal),
        _ => None,
    }
}

fn read_block_scalar(
    lines: &[&str],
    start_index: usize,
    style: BlockScalarStyle,
) -> (String, usize) {
    // A line with text and no indentation ends the block (it is a top-level key again).
    let length = lines[start_index..]
        .iter()
        .take_while(|line| trim(line).is_empty() || line.starts_with(is_js_whitespace))
        .count();
    let raw_lines = &lines[start_index..start_index + length];
    let indent = raw_lines
        .iter()
        .filter(|line| !trim(line).is_empty())
        .map(|line| leading_whitespace_length(line))
        .min()
        .unwrap_or(0);
    let content_lines: Vec<String> = raw_lines
        .iter()
        .map(|line| {
            if trim(line).is_empty() {
                String::new()
            } else {
                utf16::slice_from(line, i64::try_from(indent).unwrap_or(i64::MAX))
            }
        })
        .collect();
    let value = match style {
        BlockScalarStyle::Folded => fold_block_scalar_lines(&content_lines),
        BlockScalarStyle::Literal => trim(&content_lines.join("\n")).to_string(),
    };
    (value, start_index + length)
}

/// In UTF-16 units; every JavaScript white space is one unit.
fn leading_whitespace_length(value: &str) -> usize {
    value
        .chars()
        .take_while(|character| is_js_whitespace(*character))
        .count()
}

/// The folded style (`>`): a line break inside a paragraph becomes a space, an empty line ends
/// the paragraph.
fn fold_block_scalar_lines(lines: &[String]) -> String {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in lines {
        let trimmed = trim(line);
        if trimmed.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
            continue;
        }
        current.push(trimmed);
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    trim(&paragraphs.join("\n")).to_string()
}

fn parse_scalar(value: &str) -> Option<String> {
    let trimmed = trim(value);
    if trimmed.is_empty() {
        return None;
    }
    for quote in ['"', '\''] {
        if trimmed.starts_with(quote) && trimmed.ends_with(quote) {
            // A text that is one quotation mark is its own start and end: nothing is left.
            let inner = trimmed.get(1..trimmed.len() - 1).unwrap_or_default();
            return Some(trim(inner).to_string());
        }
    }
    Some(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::plugins::helpers::probe::rows;

    #[test]
    fn frontmatter_is_read_as_the_original_reads_it() {
        for (input, expected) in rows("parseMarkdownFrontmatter", 27) {
            let found = parse_markdown_frontmatter(input.as_str().expect("a text"));
            let mut result = Map::new();
            if let Some(name) = found.name {
                result.insert("name".to_string(), json!(name));
            }
            if let Some(description) = found.description {
                result.insert("description".to_string(), json!(description));
            }
            assert_eq!(Value::Object(result), expected, "{input}");
        }
    }
}
