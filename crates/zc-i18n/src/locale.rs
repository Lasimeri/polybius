//! Port of `apps/zcode-cli/packages/i18n/src/locale.ts`: locale tags, normalisation and
//! detection from the environment.
//!
//! Differences from the TypeScript:
//! - `SupportedLocale` and `UiLocale` are the enums of `zc_contracts::config`, so the type
//!   guards `isSupportedLocale` and `isUiLocale` also come as `parse_supported_locale` and
//!   `parse_ui_locale`, which return the enum, and `locale_tag` / `ui_locale_tag` give the
//!   string back (the TypeScript uses the strings themselves).
//! - `env?: Record<string, string | undefined>` is a map of the variables that are set; an
//!   `undefined` entry and a missing entry are the same thing.
//! - `localeCandidates` is a generator whose consumer stops at the first usable candidate;
//!   here it fills a vector, which gives the same result because every step is pure.

use std::collections::HashMap;

use zc_contracts::config::{SupportedLocale, UiLocale};
use zc_json::number::is_js_whitespace;

/// The locale used when nothing else is supported.
pub const DEFAULT_LOCALE: SupportedLocale = SupportedLocale::EnUs;

/// Every supported locale, in catalog order.
pub const SUPPORTED_LOCALES: [SupportedLocale; 3] = [
    SupportedLocale::EnUs,
    SupportedLocale::ZhCn,
    SupportedLocale::FaIr,
];

const LOCALE_ENV_KEYS: [&str; 4] = ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"];
const LANGUAGE_LIST_SEPARATOR: char = ':';
const LOCALE_ENCODING_SEPARATOR: char = '.';
const LOCALE_MODIFIER_SEPARATOR: char = '@';
const NON_LANGUAGE_LOCALES: [&str; 2] = ["c", "posix"];

/// The hints `detect_locale` reads.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocaleDetectionInput<'a> {
    /// The environment variables that are set.
    pub env: Option<&'a HashMap<String, String>>,
    /// The locale the runtime's internationalisation API reports.
    pub intl_locale: Option<&'a str>,
}

/// The tag of a supported locale (`"en-US"`, `"zh-CN"`, `"fa-IR"`).
pub fn locale_tag(locale: SupportedLocale) -> &'static str {
    match locale {
        SupportedLocale::EnUs => "en-US",
        SupportedLocale::ZhCn => "zh-CN",
        SupportedLocale::FaIr => "fa-IR",
    }
}

/// The value of a UI locale setting (`"auto"` or a supported tag).
pub fn ui_locale_tag(locale: UiLocale) -> &'static str {
    match locale {
        UiLocale::EnUs => "en-US",
        UiLocale::ZhCn => "zh-CN",
        UiLocale::FaIr => "fa-IR",
        UiLocale::Auto => "auto",
    }
}

/// The supported locale spelled exactly `value`, if any.
pub fn parse_supported_locale(value: Option<&str>) -> Option<SupportedLocale> {
    match value {
        Some("en-US") => Some(SupportedLocale::EnUs),
        Some("zh-CN") => Some(SupportedLocale::ZhCn),
        Some("fa-IR") => Some(SupportedLocale::FaIr),
        _ => None,
    }
}

/// The UI locale setting spelled exactly `value`, if any.
pub fn parse_ui_locale(value: Option<&str>) -> Option<UiLocale> {
    match value {
        Some("auto") => Some(UiLocale::Auto),
        other => parse_supported_locale(other).map(|locale| match locale {
            SupportedLocale::EnUs => UiLocale::EnUs,
            SupportedLocale::ZhCn => UiLocale::ZhCn,
            SupportedLocale::FaIr => UiLocale::FaIr,
        }),
    }
}

/// True for a supported locale tag (`value is SupportedLocale`).
pub fn is_supported_locale(value: Option<&str>) -> bool {
    parse_supported_locale(value).is_some()
}

/// True for a UI locale setting: `"auto"` or a supported tag (`value is UiLocale`).
pub fn is_ui_locale(value: Option<&str>) -> bool {
    parse_ui_locale(value).is_some()
}

/// The locale to use for `requested` (a UI locale setting or any string): `"auto"` takes the
/// `detected` locale, anything unsupported falls back to [`DEFAULT_LOCALE`].
pub fn resolve_locale(requested: Option<&str>, detected: Option<&str>) -> SupportedLocale {
    let candidate = if requested == Some("auto") {
        detected
    } else {
        requested
    };
    normalize_locale(candidate).unwrap_or(DEFAULT_LOCALE)
}

/// The first supported locale found in the environment hints, in the order `LC_ALL`,
/// `LC_MESSAGES`, `LANG`, `LANGUAGE`, then the runtime's locale.
pub fn detect_locale(input: &LocaleDetectionInput<'_>) -> Option<SupportedLocale> {
    locale_candidates(input)
        .iter()
        .find_map(|candidate| normalize_locale(Some(candidate)))
}

fn normalize_locale(value: Option<&str>) -> Option<SupportedLocale> {
    let value = value.filter(|value| !value.is_empty())?;
    let tag = strip_locale_decorators(value.trim_matches(is_js_whitespace)).replace('_', "-");
    if tag.is_empty() || NON_LANGUAGE_LOCALES.contains(&tag.to_lowercase().as_str()) {
        return None;
    }
    if let Some(locale) = parse_supported_locale(Some(&tag)) {
        return Some(locale);
    }
    let lower = tag.to_lowercase();
    if lower == "en" || lower.starts_with("en-") {
        return Some(SupportedLocale::EnUs);
    }
    if lower == "zh" || lower.starts_with("zh-") {
        return Some(SupportedLocale::ZhCn);
    }
    if lower == "fa" || lower.starts_with("fa-") {
        return Some(SupportedLocale::FaIr);
    }
    None
}

fn locale_candidates(input: &LocaleDetectionInput<'_>) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(env) = input.env {
        for key in LOCALE_ENV_KEYS {
            let Some(value) = env.get(key).filter(|value| !value.is_empty()) else {
                continue;
            };
            candidates.extend(split_locale_env_value(key, value));
        }
    }
    if let Some(intl_locale) = input.intl_locale.filter(|value| !value.is_empty()) {
        candidates.push(intl_locale.to_owned());
    }
    candidates
}

fn split_locale_env_value(key: &str, value: &str) -> Vec<String> {
    let trimmed = value.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return Vec::new();
    }
    if key == "LANGUAGE" {
        return trimmed
            .split(LANGUAGE_LIST_SEPARATOR)
            .map(|candidate| candidate.trim_matches(is_js_whitespace))
            .filter(|candidate| !candidate.is_empty())
            .map(str::to_owned)
            .collect();
    }
    vec![trimmed.to_owned()]
}

fn strip_locale_decorators(value: &str) -> &str {
    let without_encoding = value.split(LOCALE_ENCODING_SEPARATOR).next().unwrap_or("");
    without_encoding
        .split(LOCALE_MODIFIER_SEPARATOR)
        .next()
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn detect(pairs: &[(&str, &str)], intl_locale: Option<&str>) -> Option<SupportedLocale> {
        let map = env(pairs);
        detect_locale(&LocaleDetectionInput {
            env: Some(&map),
            intl_locale,
        })
    }

    // From tests/i18n.test.ts: "resolves supported, auto, and unknown locale values
    // deterministically".
    #[test]
    fn resolves_supported_auto_and_unknown_locale_values() {
        assert_eq!(DEFAULT_LOCALE, SupportedLocale::EnUs);
        assert_eq!(resolve_locale(Some("zh-CN"), None), SupportedLocale::ZhCn);
        assert_eq!(
            resolve_locale(Some("auto"), Some("zh_Hans_CN")),
            SupportedLocale::ZhCn
        );
        assert_eq!(
            resolve_locale(Some("auto"), Some("en-GB")),
            SupportedLocale::EnUs
        );
        assert_eq!(resolve_locale(Some("fr-FR"), None), SupportedLocale::EnUs);
        assert_eq!(resolve_locale(None, None), SupportedLocale::EnUs);
        assert_eq!(resolve_locale(Some("auto"), None), SupportedLocale::EnUs);
    }

    // From tests/i18n.test.ts: "detects supported locales from adapter-provided OS hints".
    #[test]
    fn detects_supported_locales_from_os_hints() {
        assert_eq!(
            detect(&[("LC_ALL", "zh_CN.UTF-8")], None),
            Some(SupportedLocale::ZhCn)
        );
        assert_eq!(
            detect(
                &[("LC_ALL", "C.UTF-8"), ("LC_MESSAGES", "en_GB.UTF-8")],
                None
            ),
            Some(SupportedLocale::EnUs)
        );
        assert_eq!(
            detect(&[("LANG", "fr_FR.UTF-8")], Some("zh-Hans-CN")),
            Some(SupportedLocale::ZhCn)
        );
        assert_eq!(
            detect(&[("LANGUAGE", "fr:zh_CN:en_US")], None),
            Some(SupportedLocale::ZhCn)
        );
        assert_eq!(detect(&[("LANG", "POSIX")], Some("fr-FR")), None);
    }

    // From tests/i18n.test.ts: "validates UI locale config strings".
    #[test]
    fn validates_ui_locale_strings() {
        assert!(is_ui_locale(Some("auto")));
        assert!(is_ui_locale(Some("en-US")));
        assert!(is_ui_locale(Some("zh-CN")));
        assert!(!is_ui_locale(Some("fr-FR")));
        assert!(!is_ui_locale(None));
        assert!(is_supported_locale(Some("fa-IR")));
        assert!(!is_supported_locale(Some("auto")));
        assert!(!is_supported_locale(Some("en_US")));
    }

    #[test]
    fn tags_round_trip() {
        for locale in SUPPORTED_LOCALES {
            assert_eq!(
                parse_supported_locale(Some(locale_tag(locale))),
                Some(locale)
            );
        }
        for tag in ["auto", "en-US", "zh-CN", "fa-IR"] {
            let parsed = parse_ui_locale(Some(tag)).expect("a valid UI locale");
            assert_eq!(ui_locale_tag(parsed), tag);
        }
        let json = serde_json::to_string(&SupportedLocale::FaIr).expect("serializes");
        assert_eq!(json, format!("\"{}\"", locale_tag(SupportedLocale::FaIr)));
    }

    // Values printed by the original (lanes/s03/pin_locale.ts under `./x js`).
    #[test]
    fn normalisation_edge_cases_match_the_original() {
        let cases = [
            (" en_US.UTF-8@euro ", Some(SupportedLocale::EnUs)),
            ("ZH", Some(SupportedLocale::ZhCn)),
            ("zh_Hans_CN", Some(SupportedLocale::ZhCn)),
            ("Fa_ir", Some(SupportedLocale::FaIr)),
            ("fa-IR", Some(SupportedLocale::FaIr)),
            ("english", None),
            ("enx", None),
            (".UTF-8", None),
            ("@euro", None),
            ("c", None),
            ("C.UTF-8", None),
            ("posix", None),
            ("\u{a0}zh\u{feff}", Some(SupportedLocale::ZhCn)),
        ];
        for (value, expected) in cases {
            assert_eq!(normalize_locale(Some(value)), expected, "{value:?}");
        }
        assert_eq!(normalize_locale(Some("")), None);
        assert_eq!(normalize_locale(None), None);
    }

    #[test]
    fn language_list_skips_blank_entries_and_stops_at_the_first_supported() {
        assert_eq!(
            detect(&[("LANGUAGE", " : fr : ::fa_IR: en")], None),
            Some(SupportedLocale::FaIr)
        );
        assert_eq!(detect(&[("LANGUAGE", "  ")], None), None);
        assert_eq!(
            detect(&[("LANG", "")], Some("en")),
            Some(SupportedLocale::EnUs)
        );
        assert_eq!(
            detect(&[("LANG", "fr"), ("LC_ALL", "fa")], None),
            Some(SupportedLocale::FaIr)
        );
        assert_eq!(detect_locale(&LocaleDetectionInput::default()), None);
    }
}
