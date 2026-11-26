//! Port of `apps/zcode-cli/packages/core/src/context/sections/current-date.ts`: today's date as a
//! meta user section.

use crate::context::types::{
    ContextCacheHint, ContextInjectionTarget, ContextSection, ContextSource,
};

/// The current date section; `None` without a date (an empty string counts as none).
pub fn build_current_date_section(current_date: Option<&str>) -> Option<ContextSection> {
    let current_date = current_date.filter(|date| !date.is_empty())?;
    Some(ContextSection::new(
        "Current Date",
        ContextSource::CurrentDate,
        ContextInjectionTarget::MetaUser,
        ContextCacheHint::Dynamic,
        format!("# currentDate\nToday's date is {current_date}."),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_becomes_one_dynamic_meta_user_section() {
        assert_eq!(build_current_date_section(None), None);
        assert_eq!(build_current_date_section(Some("")), None);
        let section = build_current_date_section(Some("2026-11-25")).unwrap();
        assert_eq!(
            section.content,
            "# currentDate\nToday's date is 2026-11-25."
        );
        assert_eq!(section.injection_target, ContextInjectionTarget::MetaUser);
    }
}
