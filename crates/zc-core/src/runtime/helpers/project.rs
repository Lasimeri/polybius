//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/project.ts`: a session title from
//! the first input, slugs and the project id of a directory.
//!
//! The regular expressions of the original are written as loops with the same meaning: `trim`
//! and `\s` use the JavaScript whitespace set, `[^a-z0-9._-]+` becomes one `-` per run, and
//! lengths and slices count UTF-16 units.

use zc_contracts::interfaces::shared::{ProjectId, create_project_id};
use zc_json::number::is_js_whitespace;
use zc_json::utf16;

/// `titleFromInput`: the input with its whitespace collapsed, at most 60 UTF-16 units (57 and
/// `...` when longer), or `Untitled session`.
pub fn title_from_input(input: &str) -> String {
    let mut compact = String::with_capacity(input.len());
    let mut in_whitespace = false;
    for c in input.trim_matches(is_js_whitespace).chars() {
        if is_js_whitespace(c) {
            if !in_whitespace {
                compact.push(' ');
            }
            in_whitespace = true;
        } else {
            compact.push(c);
            in_whitespace = false;
        }
    }
    if compact.is_empty() {
        return "Untitled session".to_string();
    }
    if utf16::len(&compact) <= 60 {
        compact
    } else {
        format!("{}...", utf16::slice(&compact, 0, 57))
    }
}

/// `slugify`: lower case, every run outside `[a-z0-9._-]` replaced by `-`, dashes trimmed;
/// `session` when nothing is left.
pub fn slugify(value: &str) -> String {
    let lower = value.to_lowercase();
    let mut replaced = String::with_capacity(lower.len());
    let mut in_run = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-') {
            replaced.push(c);
            in_run = false;
        } else {
            if !in_run {
                replaced.push('-');
            }
            in_run = true;
        }
    }
    let slug = replaced.trim_matches('-');
    if slug.is_empty() {
        "session".to_string()
    } else {
        slug.to_string()
    }
}

/// `projectIdFromDirectory`: the project id of the directory's slug (at most 80 units).
pub fn project_id_from_directory(directory: &str) -> ProjectId {
    let slug = utf16::slice(&slugify(directory), 0, 80);
    create_project_id(Some(if slug.is_empty() { "default" } else { &slug }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn titles() {
        assert_eq!(title_from_input("  hello \t\n  world \n"), "hello world");
        assert_eq!(title_from_input(" \u{3000} "), "Untitled session");
        assert_eq!(title_from_input(&"a".repeat(60)), "a".repeat(60));
        assert_eq!(
            title_from_input(&"a".repeat(61)),
            format!("{}...", "a".repeat(57))
        );
        assert_eq!(
            title_from_input(&"\u{4f60}".repeat(70)),
            format!("{}...", "\u{4f60}".repeat(57))
        );
    }

    #[test]
    fn slugs() {
        assert_eq!(
            slugify("/home/User/My Repo/x.y_z"),
            "home-user-my-repo-x.y_z"
        );
        assert_eq!(slugify("---"), "session");
        assert_eq!(slugify("\u{c4}BC"), "bc");
        assert_eq!(slugify("A\u{3a3}B"), "a-b");
    }

    #[test]
    fn project_ids() {
        assert_eq!(
            project_id_from_directory("/home/dev/My Repo"),
            "proj_home-dev-my-repo"
        );
        let long = format!("/{}", "d".repeat(100));
        assert_eq!(
            project_id_from_directory(&long),
            format!("proj_{}", "d".repeat(80))
        );
    }
}
