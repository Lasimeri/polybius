//! Port of `apps/zcode-cli/packages/cli/src/locale.ts` (25 lines): the interface language of the
//! CLI.
//!
//! Difference from the TypeScript: the runtime's own locale
//! (`Intl.DateTimeFormat().resolvedOptions().locale`) has no counterpart in this program; it is
//! the constant `en-US`, the value the original reports when no language variable is set.

use std::collections::HashMap;

use zc_i18n::locale::{LocaleDetectionInput, detect_locale, resolve_locale};
use zc_i18n::types::SupportedLocale;
use zc_shared_types::index::{GlobalDetectedLocale, GlobalLocale};

use crate::env::CliEnv;

/// `Intl.DateTimeFormat().resolvedOptions().locale` (see the module text).
pub const INTL_LOCALE: &str = "en-US";

fn detected(locale: SupportedLocale) -> GlobalDetectedLocale {
    match locale {
        SupportedLocale::EnUs => GlobalDetectedLocale::EnUs,
        SupportedLocale::ZhCn => GlobalDetectedLocale::ZhCn,
        SupportedLocale::FaIr => GlobalDetectedLocale::FaIr,
    }
}

/// `detectCliLocale(env)`.
pub fn detect_cli_locale(env: &CliEnv) -> Option<GlobalDetectedLocale> {
    let env: HashMap<String, String> = env
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    detect_locale(&LocaleDetectionInput {
        env: Some(&env),
        intl_locale: Some(INTL_LOCALE),
    })
    .map(detected)
}

/// `resolveDisplayLocale(locale, detectedLocale)`.
pub fn resolve_display_locale(
    locale: Option<GlobalLocale>,
    detected_locale: Option<GlobalDetectedLocale>,
) -> Option<GlobalDetectedLocale> {
    let locale = locale?;
    Some(detected(resolve_locale(
        Some(locale.as_str()),
        detected_locale.map(GlobalDetectedLocale::as_str),
    )))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Every `locale` and `display-locale` row of lanes/t23/leaves_probe.out.
    #[test]
    fn locales_resolve_as_recorded() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let answer = match row[0].as_str() {
                Some("locale") => {
                    let env: CliEnv = serde_json::from_value(row[1].clone()).expect("env");
                    json!(detect_cli_locale(&env))
                }
                Some("display-locale") => json!(resolve_display_locale(
                    serde_json::from_value(row[1][0].clone()).expect("a locale"),
                    serde_json::from_value(row[1][1].clone()).expect("a detected locale"),
                )),
                _ => continue,
            };
            rows += 1;
            assert_eq!(answer, row[2], "row {line}");
        }
        assert_eq!(rows, 10);
    }
}
