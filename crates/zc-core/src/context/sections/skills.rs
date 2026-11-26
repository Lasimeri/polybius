//! Port of `apps/zcode-cli/packages/core/src/context/sections/skills.ts`: the skill listing as a
//! meta user section.
//!
//! Difference: `localeCompare` is the ICU root order of ASCII (punctuation before digits before
//! letters, letters compared without case first, then lower case first), the approximation the
//! other lanes pinned; locale tailoring is not applied. Lengths are JavaScript lengths.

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

fn primary_rank(c: char) -> (u8, char) {
    if c.is_ascii_digit() {
        (1, c)
    } else if c.is_ascii_alphabetic() {
        (2, c.to_ascii_lowercase())
    } else if c.is_ascii() {
        (0, c)
    } else {
        (3, c)
    }
}

fn locale_compare(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(primary_rank)
        .cmp(right.chars().map(primary_rank))
        .then_with(|| {
            left.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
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
}
