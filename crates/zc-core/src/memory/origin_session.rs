//! Port of `apps/zcode-cli/packages/core/src/memory/origin-session.ts` (51 lines): a memory
//! file written by the model gets `metadata.originSessionId` (and `metadata.node_type:
//! memory` first) in its front matter, unless it already names an origin.
//!
//! `MEMORY_FRONTMATTER_PATTERN` ends in a lookahead, which `zc_regex` does not support
//! (`docs/FOUNDATIONS.md`, f03), so [`match_memory_front_matter`] matches it by hand: the
//! lazy body stops at the first `\r\n---` or `\n---` that is followed by a line break or the
//! end of the text (`$` without the `m` flag). The YAML document is `zc_libs::yaml`, the
//! port of the `yaml` package this function uses.

use serde_json::Value;
use zc_libs::yaml::parse_document;

use super::memory_file_path::memory_file_relative_path;

/// The input of `stampMemoryOriginSessionId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StampMemoryOriginSessionIdInput<'a> {
    /// `content`.
    pub content: &'a str,
    /// `filePath`.
    pub file_path: &'a str,
    /// `memoryRoot`.
    pub memory_root: Option<&'a str>,
    /// `sessionId`.
    pub session_id: &'a str,
}

/// The three groups and the length of a `MEMORY_FRONTMATTER_PATTERN` match.
struct FrontMatterMatch<'a> {
    opening: &'a str,
    front_matter: &'a str,
    closing: &'a str,
    length: usize,
}

/// `MEMORY_FRONTMATTER_PATTERN.exec(content)` (`<BOM>` is the pattern's escape of U+FEFF):
/// `^(<BOM>?---(?:\r\n|\n))([\s\S]*?)((?:\r\n|\n)---)(?=(?:\r\n|\n)|$)`.
fn match_memory_front_matter(content: &str) -> Option<FrontMatterMatch<'_>> {
    let after_bom = content.strip_prefix('\u{feff}').unwrap_or(content);
    let bom = content.len() - after_bom.len();
    let rest = after_bom.strip_prefix("---")?;
    let break_length = if rest.starts_with("\r\n") {
        2
    } else if rest.starts_with('\n') {
        1
    } else {
        return None;
    };
    let body_start = bom + 3 + break_length;
    let bytes = content.as_bytes();
    let followed_by_break_or_end =
        |at: usize| at == content.len() || content[at..].starts_with("\r\n") || bytes[at] == b'\n';
    // The alternatives of the closing group in order (`\r\n` before `\n`), at each position
    // from the shortest body up.
    for at in body_start..content.len() {
        for closing in ["\r\n---", "\n---"] {
            if content[at..].starts_with(closing) && followed_by_break_or_end(at + closing.len()) {
                return Some(FrontMatterMatch {
                    opening: &content[..body_start],
                    front_matter: &content[body_start..at],
                    closing: &content[at..at + closing.len()],
                    length: at + closing.len(),
                });
            }
        }
    }
    None
}

/// `stampMemoryOriginSessionId`.
pub fn stamp_memory_origin_session_id(input: StampMemoryOriginSessionIdInput<'_>) -> String {
    let unchanged = || input.content.to_string();
    let Some(memory_root) = input.memory_root.filter(|root| !root.is_empty()) else {
        return unchanged();
    };
    if !input.file_path.ends_with(".md")
        || memory_file_relative_path(memory_root, input.file_path).is_none()
    {
        return unchanged();
    }

    let Some(found) = match_memory_front_matter(input.content) else {
        return unchanged();
    };
    let mut document = parse_document(found.front_matter);
    if !document.errors.is_empty() {
        return unchanged();
    }

    // `document.set("metadata", {})` stores a plain object, which `isMap` rejects: a front
    // matter without a `metadata` map stays as it is.
    let Some(metadata) = document
        .contents
        .as_mut()
        .and_then(|root| root.map_get_mut("metadata"))
    else {
        return unchanged();
    };
    if !metadata.is_map() {
        return unchanged();
    }
    if metadata
        .map_get("originSessionId")
        .and_then(|origin| origin.as_str())
        .is_some_and(|origin| !origin.is_empty())
    {
        return unchanged();
    }
    // The baseline serializes the front matter only when the origin is missing, and adds
    // `node_type` in the same write.
    metadata.map_delete("node_type");
    metadata.map_insert_front("node_type", &Value::String("memory".to_string()));
    metadata.map_set(
        "originSessionId",
        &Value::String(input.session_id.to_string()),
    );

    let line_ending = if found.opening.ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let text = document.to_yaml_string();
    let stamped = text
        .strip_suffix('\n')
        .unwrap_or(&text)
        .replace('\n', line_ending);
    format!(
        "{}{stamped}{}{}",
        found.opening,
        found.closing,
        &input.content[found.length..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(content: &str, file_path: &str, memory_root: Option<&str>) -> String {
        stamp_memory_origin_session_id(StampMemoryOriginSessionIdInput {
            content,
            file_path,
            memory_root,
            session_id: "sess-1",
        })
    }

    // Every expected value is the output of lanes/t8/step20_probe.ts.
    #[test]
    fn stamping_matches_the_original() {
        let root = Some("/m");
        let cases: [(&str, &str, Option<&str>, &str); 14] = [
            (
                "---\nname: foo\nmetadata:\n  type: user\n---\nbody\n",
                "/m/a.md",
                root,
                "---\nname: foo\nmetadata:\n  node_type: memory\n  type: user\n  originSessionId: sess-1\n---\nbody\n",
            ),
            (
                "\u{feff}---\r\nname: foo\r\nmetadata:\r\n  type: user\r\n---\r\nbody\r\n",
                "/m/a.md",
                root,
                "\u{feff}---\r\nname: foo\r\nmetadata:\r\n  node_type: memory\r\n  type: user\r\n  originSessionId: sess-1\r\n---\r\nbody\r\n",
            ),
            (
                "---\nmetadata: {}\n---",
                "/m/a.md",
                root,
                "---\nmetadata: { node_type: memory, originSessionId: sess-1 }\n---",
            ),
            (
                "---\nmetadata:\n  type: user\nnote: a\n---x\n---\nrest",
                "/m/a.md",
                root,
                "---\nmetadata:\n  type: user\nnote: a\n---x\n---\nrest",
            ),
            (
                "---\nname: foo\n---\nbody",
                "/m/a.md",
                root,
                "---\nname: foo\n---\nbody",
            ),
            (
                "---\nmetadata:\n  originSessionId: abc\n---\n",
                "/m/a.md",
                root,
                "---\nmetadata:\n  originSessionId: abc\n---\n",
            ),
            (
                "---\nmetadata:\n  originSessionId: \"\"\n  node_type: old\n---\n",
                "/m/a.md",
                root,
                "---\nmetadata:\n  node_type: memory\n  originSessionId: \"sess-1\"\n---\n",
            ),
            (
                "---\nmetadata: {}\n---\n",
                "/m/a.txt",
                root,
                "---\nmetadata: {}\n---\n",
            ),
            (
                "---\nmetadata: {}\n---\n",
                "/n/a.md",
                root,
                "---\nmetadata: {}\n---\n",
            ),
            (
                "---\nmetadata: {}\n---\n",
                "/m/a.md",
                None,
                "---\nmetadata: {}\n---\n",
            ),
            (
                "---\nmetadata: {}\n---\n",
                "/m/a.md",
                Some(""),
                "---\nmetadata: {}\n---\n",
            ),
            ("name: x\n", "/m/a.md", root, "name: x\n"),
            (
                "---\nname: [x\n---\n",
                "/m/a.md",
                root,
                "---\nname: [x\n---\n",
            ),
            (
                "---\nmetadata: {}\n",
                "/m/a.md",
                root,
                "---\nmetadata: {}\n",
            ),
        ];
        for (content, file_path, memory_root, expected) in cases {
            assert_eq!(
                stamp(content, file_path, memory_root),
                expected,
                "{content:?}"
            );
        }
    }
}
