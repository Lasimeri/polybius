//! Port of `packages/services/src/commands/commandFileParser.ts` (165 lines): a user's command file,
//! read into its parts and written from a command's configuration.
//!
//! NO DEBUG: [`ParsedCommandFile`] holds the content of a user's file.
//!
//! Differences:
//! - The class has static methods only; here they are the functions [`parse_command_file`] and
//!   [`generate_command_file_content`].
//! - `parseCommandFile` answers null at its lines 106 and 153. Four rows try both: an empty path, a
//!   path that is an extension alone and a broken head answer an object; a content that is no text
//!   answers null (line 153). [`parse_command_file`] answers an `Option` as the original's type
//!   does, but takes a text, and for a text no row is null.
//!
//! Proven by the 35 `parse` and 42 `generate` rows of lanes/t26/group_c_probe.out and the 4 rows of
//! lanes/t26/command_file_null_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use zc_shared::command_types::CommandConfig;

/// The format of a command file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandFileFormat {
    /// Markdown with an optional head between two lines of `---`.
    #[default]
    Markdown,
}

/// The parts of a command file.
#[derive(Clone, PartialEq, Eq)]
pub struct ParsedCommandFile {
    /// The command's name: a slash and the file's name without `.md`.
    pub name: String,
    /// The text below the head, trimmed.
    pub prompt: String,
    /// The text below the head as it stands.
    pub content: String,
    /// The path that was handed in.
    pub file_path: String,
    /// The head's `description`.
    pub description: Option<String>,
    /// The head's `argument-hint`.
    pub argument_hint: Option<String>,
}

/// The keys of the head that a command's configuration replaces.
const REPLACED_KEYS: [&str; 2] = ["description", "argument-hint"];

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn is_indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

/// The last part of a path with either separator; empty when the path ends with one.
fn cross_platform_basename(file_path: &str) -> &str {
    file_path.rsplit(['\\', '/']).next().unwrap_or_default()
}

/// The file's name without `.md`, in any case of its letters.
fn without_extension(file_name: &str) -> &str {
    let split = file_name
        .len()
        .checked_sub(3)
        .and_then(|at| file_name.split_at_checked(at));
    match split {
        Some((stem, extension)) if extension.eq_ignore_ascii_case(".md") => stem,
        _ => file_name,
    }
}

/// The lines of the head and the lines below it; without two lines of `---` there is no head.
fn split_markdown_command_content(content: &str) -> (Vec<&str>, Vec<&str>) {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut marks = (0..lines.len()).filter(|&index| js_trim(lines[index]) == "---");
    match (marks.next(), marks.next()) {
        (Some(start), Some(end)) => (lines[start + 1..end].to_vec(), lines[end + 1..].to_vec()),
        _ => (Vec::new(), lines),
    }
}

/// The key that a line of the head begins with, in lower case; an indented line has none.
fn read_frontmatter_key(line: &str) -> Option<String> {
    if is_indented(line) {
        return None;
    }
    let line = js_trim(line);
    let end = line
        .find(|unit: char| !(unit.is_ascii_alphanumeric() || unit == '_' || unit == '-'))
        .filter(|&end| end > 0)?;
    let (key, rest) = line.split_at(end);
    rest.trim_start_matches(zc_json::number::is_js_whitespace)
        .starts_with(':')
        .then(|| key.to_ascii_lowercase())
}

/// The value of a key and of the indented lines below it, joined by spaces; none when blank.
fn read_frontmatter_multiline_value(lines: &[&str], target_key: &str) -> Option<String> {
    let mut collected: Vec<&str> = Vec::new();
    let mut collecting = false;
    for line in lines {
        if let Some(key) = read_frontmatter_key(line) {
            if collecting {
                break;
            }
            if key == target_key {
                collecting = true;
                let value = line.split_once(':').map_or("", |(_, value)| js_trim(value));
                if !value.is_empty() {
                    collected.push(value);
                }
            }
        } else if collecting && is_indented(line) {
            collected.push(js_trim(line));
        }
    }
    let value = collected.join(" ");
    Some(js_trim(&value))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The lines of the existing head but those of the replaced keys and the lines below them.
fn preserve_frontmatter_lines(existing_content: &str) -> Vec<String> {
    let mut preserved = Vec::new();
    let mut skip_until_next_key = false;
    for line in split_markdown_command_content(existing_content).0 {
        if let Some(key) = read_frontmatter_key(line) {
            skip_until_next_key = REPLACED_KEYS.contains(&key.as_str());
        }
        if !skip_until_next_key {
            preserved.push(line.to_owned());
        }
    }
    preserved
}

/// Reads a command file.
pub fn parse_command_file(
    content: &str,
    file_path: &str,
    _format: CommandFileFormat,
) -> Option<ParsedCommandFile> {
    let (frontmatter_lines, content_lines) = split_markdown_command_content(content);
    let content = content_lines.join("\n");
    Some(ParsedCommandFile {
        name: format!("/{}", without_extension(cross_platform_basename(file_path))),
        prompt: js_trim(&content).to_owned(),
        content,
        file_path: file_path.to_owned(),
        description: read_frontmatter_multiline_value(&frontmatter_lines, "description"),
        argument_hint: read_frontmatter_multiline_value(&frontmatter_lines, "argument-hint"),
    })
}

/// The content of the file for a command; the head's other lines are kept from the existing file.
pub fn generate_command_file_content(
    config: &CommandConfig,
    _format: CommandFileFormat,
    existing_content: Option<&str>,
) -> String {
    let mut frontmatter_lines = preserve_frontmatter_lines(existing_content.unwrap_or_default());
    for (key, value) in REPLACED_KEYS
        .iter()
        .zip([&config.description, &config.argument_hint])
    {
        let value = value.as_deref().map_or("", js_trim);
        if !value.is_empty() {
            frontmatter_lines.push(format!("{key}: {value}"));
        }
    }
    if frontmatter_lines.is_empty() {
        return config.prompt.clone();
    }
    format!(
        "---\n{}\n---\n\n{}",
        frontmatter_lines.join("\n"),
        config.prompt
    )
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_c_probe.out");
    const NULL_RECORD: &str = include_str!("../../../../lanes/t26/command_file_null_probe.out");

    /// The rows of one kind; `count` is how many the two records hold.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .chain(NULL_RECORD.lines())
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    /// The assertions name the row and the member, never a text of the file. The fourth `null` row
    /// has a content that is no text: it stands in no `&str`.
    #[test]
    fn a_file_is_read_as_by_the_original() {
        let null_rows = rows("null", 4);
        assert!(null_rows[3]["content"].is_null() && null_rows[3]["answer"].is_null());
        for (index, row) in rows("parse", 35).iter().chain(&null_rows[..3]).enumerate() {
            let parsed = parse_command_file(
                row["content"].as_str().expect("a content"),
                row["path"].as_str().expect("a path"),
                CommandFileFormat::Markdown,
            );
            let answer = &row["answer"];
            let Some(parsed) = parsed else {
                panic!("parse row {index}: the original answers an object");
            };
            for (member, value) in [
                ("name", Some(&parsed.name)),
                ("prompt", Some(&parsed.prompt)),
                ("content", Some(&parsed.content)),
                ("filePath", Some(&parsed.file_path)),
                ("description", parsed.description.as_ref()),
                ("argumentHint", parsed.argument_hint.as_ref()),
            ] {
                assert!(
                    value.map(String::as_str) == answer[member].as_str(),
                    "parse row {index}: {member} differs"
                );
            }
        }
    }

    #[test]
    fn a_file_is_written_as_by_the_original() {
        for (index, row) in rows("generate", 42).iter().enumerate() {
            let config: CommandConfig =
                serde_json::from_value(row["config"].clone()).expect("a configuration");
            let written = generate_command_file_content(
                &config,
                CommandFileFormat::Markdown,
                row["existing"].as_str(),
            );
            assert!(
                row["answer"].as_str() == Some(written.as_str()),
                "generate row {index} differs"
            );
        }
    }
}
