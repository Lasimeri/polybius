//! Port of `apps/zcode-cli/packages/core/src/context/sections/skills.ts`: the skill listing as a
//! meta user section.
//!
//! Difference: `localeCompare` is the ICU root order of printable ASCII as the original's runtime
//! printed it (lanes/t3/skill_order_probe.ts: space, `_`, `-`, the other punctuation and symbols
//! in ICU's order, digits, letters without case first, lower case before upper case on a tie),
//! the same table as zc-adapters' `skills::index`; a character outside ASCII sorts after every
//! ASCII one by code point (ICU would place `e` with an accent beside `e`). Lengths are
//! JavaScript lengths.

use std::cmp::Ordering;

use zc_contracts::skills::index::{SkillLoadOutcome, SkillMetadata};
use zc_json::utf16;

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource,
};

const DEFAULT_SKILL_METADATA_BUDGET: usize = 20_000;
const MAX_DESCRIPTION_CHARS: usize = 250;

/// The inputs of the listing.
#[derive(Debug, Clone, Copy)]
pub struct SkillsSectionOptions<'a> {
    /// The discovered skills.
    pub outcome: &'a SkillLoadOutcome,
    /// Characters the listing may take.
    pub metadata_budget: Option<usize>,
}

/// The skills section; `None` without skills.
pub fn build_skills_section(options: SkillsSectionOptions<'_>) -> Option<ContextSection> {
    if options.outcome.skills.is_empty() {
        return None;
    }
    let content = build_skills_content(
        &options.outcome.skills,
        options
            .metadata_budget
            .unwrap_or(DEFAULT_SKILL_METADATA_BUDGET),
    );
    Some(ContextSection::new(
        "Skills",
        ContextSource::Skills,
        ContextInjectionTarget::MetaUser,
        ContextCacheHint::Dynamic,
        content,
    ))
}

fn build_skills_content(skills: &[SkillMetadata], budget: usize) -> String {
    let lines = [
        "The following skills are available for use with the Skill tool:".to_string(),
        String::new(),
    ];
    let mut sorted: Vec<&SkillMetadata> = skills.iter().collect();
    sorted.sort_by(|a, b| locale_compare(skill_display_name(a), skill_display_name(b)));
    let skill_lines: Vec<String> = sorted
        .iter()
        .map(|skill| format_skill_line(skill, MAX_DESCRIPTION_CHARS))
        .collect();
    let full = lines
        .iter()
        .chain(skill_lines.iter())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    if utf16::len(&full) <= budget {
        return full;
    }
    let names_only = sorted.iter().map(|skill| {
        format!(
            "- {}{} (file: {})",
            skill_display_name(skill),
            bare_alias_suffix(skill),
            skill.path
        )
    });
    lines
        .iter()
        .cloned()
        .chain(names_only)
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_skill_line(skill: &SkillMetadata, max_description_chars: usize) -> String {
    let description = match skill.when_to_use.as_deref().filter(|w| !w.is_empty()) {
        Some(when) => format!("{} - {when}", skill.description),
        None => skill.description.clone(),
    };
    let trimmed = if utf16::len(&description) > max_description_chars {
        format!(
            "{}...",
            utf16::slice(&description, 0, max_description_chars as i64 - 1)
        )
    } else {
        description
    };
    format!(
        "- {}: {trimmed}{} (file: {})",
        skill_display_name(skill),
        bare_alias_suffix(skill),
        skill.path
    )
}

fn skill_display_name(skill: &SkillMetadata) -> &str {
    skill.qualified_name.as_deref().unwrap_or(&skill.name)
}

fn bare_alias_suffix(skill: &SkillMetadata) -> String {
    match skill.qualified_name.as_deref() {
        Some(qualified) if !qualified.is_empty() && qualified != skill.name => {
            format!(" (also loadable as {})", skill.name)
        }
        _ => String::new(),
    }
}

/// Printable ASCII in the order `localeCompare` gives it (ICU root collation, punctuation not
/// ignorable), as lanes/t3/skill_order_probe.ts printed it (`ascii` line). An upper-case letter
/// follows its lower-case letter and shares its first-level weight (`groups` line).
const ICU_ASCII_ORDER: &[u8; 95] =
    b" _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789aAbBcCdDeEfFgGhHiIjJkKlLmMnNoOpPqQrRsStTuUvVwWxXyYzZ";

/// The first-level weight of every ASCII byte, built from [`ICU_ASCII_ORDER`] by the compiler
/// (control characters, outside the probe, weigh 0).
const ICU_ASCII_PRIMARY: [u8; 128] = {
    let mut table = [0_u8; 128];
    let mut seen = [false; 128];
    let mut weight = 0_u8;
    let mut index = 0;
    while index < ICU_ASCII_ORDER.len() {
        let byte = ICU_ASCII_ORDER[index];
        // The order names each printable character exactly once.
        assert!(byte >= 0x20 && byte < 0x7f && !seen[byte as usize]);
        seen[byte as usize] = true;
        if byte.is_ascii_uppercase() {
            table[byte as usize] = table[byte.to_ascii_lowercase() as usize];
        } else {
            weight += 1;
            table[byte as usize] = weight;
        }
        index += 1;
    }
    table
};

/// A character's first-level weight: ASCII from the table, anything else after all of ASCII
/// by code point.
fn primary_weight(character: char) -> u32 {
    if character.is_ascii() {
        u32::from(ICU_ASCII_PRIMARY[character as usize])
    } else {
        0x100 + u32::from(character)
    }
}

/// `left.localeCompare(right)` for display names: the first-level weights over the whole
/// names, then case from the left (lower case first). The agent listing sorts profile names
/// with it too (`subagent::listing`).
pub(crate) fn locale_compare(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(primary_weight)
        .cmp(right.chars().map(primary_weight))
        .then_with(|| {
            left.chars()
                .map(|character| character.is_ascii_uppercase())
                .cmp(
                    right
                        .chars()
                        .map(|character| character.is_ascii_uppercase()),
                )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_order_ignores_case_first() {
        assert_eq!(locale_compare("b", "A"), Ordering::Greater);
        assert_eq!(locale_compare("a", "A"), Ordering::Less);
        assert_eq!(
            locale_compare("zcode-guide:x", "plugin-creator:y"),
            Ordering::Greater
        );
        assert_eq!(locale_compare("a-b", "a1"), Ordering::Less);
    }

    /// The names of lanes/t3/skill_order_probe.ts (`names` line) without its two accented
    /// names, sorted as the original's `localeCompare` sorted them: `_` before `-`, `:` before
    /// `.`, `$` last of the symbols.
    #[test]
    fn names_sort_as_locale_compare_sorts_them() {
        let pinned = [
            "a",
            "A",
            "a b",
            "a_",
            "a_b",
            "a-",
            "a--b",
            "a-b",
            "a-B",
            "a,b",
            "a;b",
            "a:b",
            "a!b",
            "a?b",
            "a.b",
            "a'b",
            "a\"b",
            "a(b",
            "a[b",
            "a{b",
            "a@b",
            "a*b",
            "a\\b",
            "a&b",
            "a#b",
            "a%b",
            "a`b",
            "a^b",
            "a+b",
            "a<b",
            "a=b",
            "a>b",
            "a|b",
            "a$b",
            "a0",
            "a1",
            "a10",
            "a2",
            "a9",
            "ab",
            "aB",
            "Ab",
            "AB",
            "b",
            "b-a",
            "B-a",
            "e",
            "eb",
            "f",
            "plugin-creator:y",
            "x/y",
            "x~y",
            "zcode-guide:x",
        ];
        let mut names = pinned;
        names.reverse();
        names.sort_by(|left, right| locale_compare(left, right));
        assert_eq!(names, pinned);
    }
}
