//! Port of `apps/zcode-cli/packages/cli/src/command-center/effort-options.ts` (27 lines): the
//! entries of the reasoning effort list.
//!
//! `getZCodeCopy(undefined)` takes the default locale: the runtime's own locale is the constant
//! en-US here (locale.rs).

use zc_contracts::config::index::SupportedLocale;
use zc_i18n::index::get_zcode_copy;
use zc_i18n::locale::locale_tag;
use zc_tui::types::TuiEffortOption;

use crate::command_center::types::CommandCenterApp;

/// `listAppEffortOptions(app)`: `None` when the application lists no levels.
pub fn list_app_effort_options(
    app: &CommandCenterApp,
) -> Result<Option<Vec<TuiEffortOption>>, String> {
    let Some(list) = &app.list_thought_levels else {
        return Ok(None);
    };
    let levels = list()?;
    Ok(Some(thought_levels_to_effort_options(
        &levels,
        app.locale(),
    )))
}

/// `thoughtLevelsToEffortOptions(levels, locale)`.
pub fn thought_levels_to_effort_options(
    levels: &[String],
    locale: Option<SupportedLocale>,
) -> Vec<TuiEffortOption> {
    let copy = &get_zcode_copy(locale.map(locale_tag), None).tui.effort;
    levels
        .iter()
        .map(|level| TuiEffortOption {
            description: None,
            id: level.clone(),
            label: match level.as_str() {
                "enabled" => copy.enabled.to_string(),
                "disabled" => copy.disabled.to_string(),
                _ => level.clone(),
            },
        })
        .collect()
}
