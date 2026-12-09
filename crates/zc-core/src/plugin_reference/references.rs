//! Port of `apps/zcode-cli/packages/core/src/plugin-reference/references.ts` (96 lines).
//!
//! Strict canonical parsing of plugin references in a conversation. Contract:
//! - only a Markdown link destination of the form `plugin://stable-id` is accepted; the scheme
//!   is case sensitive (lower case only);
//! - the stable id is `name@marketplace`, both segments match `[A-Za-z0-9][A-Za-z0-9._-]*`, the
//!   whole at most 256 long;
//! - query, fragment, credentials, white space, control characters and `%` are rejected (no
//!   implicit percent decoding);
//! - the identity comes from the destination only; the label never takes part.
//!
//! Lengths are UTF-16 code unit counts, as the original's `string.length`.

use std::collections::HashSet;
use std::sync::OnceLock;

use zc_regex::JsRegex;

const PLUGIN_REFERENCE_SCHEME: &str = "plugin://";

/// Same link syntax as mentionMarkdown: the label allows `\` escapes, the destination is either
/// `<...>` or bare. The original's `g` flag is the iteration of `captures_iter`.
fn markdown_link_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(
            r"\[(?:\\.|[^\\\]])*\]\((?:<((?:\\.|[^>])*?)>|((?:\\.|[^)\s])*))\)",
            "g",
        )
        .expect("MARKDOWN_LINK_PATTERN compiles")
    })
}

fn plugin_id_segment_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$", "")
            .expect("PLUGIN_ID_SEGMENT_PATTERN compiles")
    })
}

fn plugin_scheme_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| JsRegex::new(r"^plugin:\/\/", "i").expect("plugin scheme compiles"))
}

pub const MAX_PLUGIN_REFERENCES_PER_TURN: usize = 8;
const MAX_PLUGIN_STABLE_ID_LENGTH: usize = 256;

/// `isValidPluginStableId(candidate)`: whether a candidate is a strictly valid plugin stable id
/// (`name@marketplace`). Used by the parser and, fail closed, by the reminder output side.
pub fn is_valid_plugin_stable_id(candidate: &str) -> bool {
    let length = candidate.encode_utf16().count();
    if length == 0 || length > MAX_PLUGIN_STABLE_ID_LENGTH {
        return false;
    }
    let (Some(separator_index), Some(last_index)) = (candidate.find('@'), candidate.rfind('@'))
    else {
        return false;
    };
    if separator_index == 0 || separator_index != last_index {
        return false;
    }
    let name = &candidate[..separator_index];
    let marketplace = &candidate[separator_index + 1..];
    // The segment character set is the whole safety boundary: query, fragment, credentials,
    // white space, control characters and `%` are all outside [A-Za-z0-9._-].
    plugin_id_segment_pattern().is_match(name) && plugin_id_segment_pattern().is_match(marketplace)
}

/// `parsePluginDestination(destination)`: the scheme is case sensitive (`Plugin://` and
/// `PLUGIN://` are refused).
fn parse_plugin_destination(destination: &str) -> Option<String> {
    let stable_id = destination.strip_prefix(PLUGIN_REFERENCE_SCHEME)?;
    if !is_valid_plugin_stable_id(stable_id) {
        return None;
    }
    Some(stable_id.to_string())
}

/// `isPluginSchemeDestination(destination)`: only a destination meant as the plugin scheme
/// counts toward the invalid statistic; case variants count as meant but fail to parse.
fn is_plugin_scheme_destination(destination: &str) -> bool {
    plugin_scheme_pattern().is_match(destination)
}

/// `ExtractPluginReferencesResult`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtractPluginReferencesResult {
    /// The references in order of first occurrence, deduplicated by stable id.
    pub references: Vec<String>,
    /// How many references beyond the per-turn limit were dropped (fail closed).
    pub truncated_count: usize,
    /// How many destinations meant the plugin scheme but failed to parse.
    pub invalid_count: usize,
}

/// `extractPluginReferences(input)`: the plugin references (stable ids) of canonical user
/// text. The identity comes from the link destination only; the Markdown label never counts.
pub fn extract_plugin_references(input: &str) -> ExtractPluginReferencesResult {
    let mut references: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut truncated_count = 0;
    let mut invalid_count = 0;

    for captures in markdown_link_pattern().captures_iter(input) {
        let destination = captures
            .get(1)
            .or_else(|| captures.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
        if !is_plugin_scheme_destination(destination) {
            continue;
        }
        let Some(stable_id) = parse_plugin_destination(destination) else {
            invalid_count += 1;
            continue;
        };
        if seen.contains(&stable_id) {
            continue;
        }
        if references.len() >= MAX_PLUGIN_REFERENCES_PER_TURN {
            truncated_count += 1;
            continue;
        }
        seen.insert(stable_id.clone());
        references.push(stable_id);
    }

    ExtractPluginReferencesResult {
        references,
        truncated_count,
        invalid_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values: lanes/t6/run7_plugin_reference_probe.ts (rows `valid`, `extract`).
    #[test]
    fn validates_stable_ids_like_the_original() {
        let rows: [(&str, bool); 9] = [
            ("a@b", true),
            ("@b", false),
            ("a@", false),
            ("a@b@c", false),
            ("a b@c", false),
            ("-a@b", false),
            ("a.b_c-d@m.k", true),
            ("a%20@b", false),
            ("", false),
        ];
        for (id, expected) in rows {
            assert_eq!(is_valid_plugin_stable_id(id), expected, "{id:?}");
        }
        let long = format!("{}@{}", "a".repeat(200), "b".repeat(56));
        assert!(!is_valid_plugin_stable_id(&long));
    }

    #[test]
    fn extracts_references_like_the_original() {
        let mixed = extract_plugin_references(
            "see [x](plugin://a@m) and [y](<plugin://b@m>) [dup](plugin://a@m) [bad](Plugin://c@m) \
             [bad2](plugin://c@m?x=1) [web](https://e.com) [esc \\] lbl](plugin://d@m) plugin://e@m",
        );
        assert_eq!(mixed.references, ["a@m", "b@m", "d@m"]);
        assert_eq!((mixed.truncated_count, mixed.invalid_count), (0, 2));

        let text = (0..11)
            .map(|i| format!("[p](plugin://p{i}@m)"))
            .collect::<Vec<_>>()
            .join(" ");
        let over = extract_plugin_references(&text);
        let expected: Vec<String> = (0..8).map(|i| format!("p{i}@m")).collect();
        assert_eq!(over.references, expected);
        assert_eq!((over.truncated_count, over.invalid_count), (3, 0));
    }
}
