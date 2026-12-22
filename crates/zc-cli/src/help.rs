//! Port of `apps/zcode-cli/packages/cli/src/help.ts` (9 lines): the `--help` text.

use zc_i18n::index::get_zcode_copy;
use zc_shared_types::index::{GlobalDetectedLocale, GlobalLocale};

/// `formatCliHelp(version, locale, detectedLocale)`.
pub fn format_cli_help(
    version: &str,
    locale: Option<GlobalLocale>,
    detected_locale: Option<GlobalDetectedLocale>,
) -> String {
    let copy = get_zcode_copy(
        locale.map(GlobalLocale::as_str),
        detected_locale.map(GlobalDetectedLocale::as_str),
    );
    (copy.cli.help)(version)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Every `cli-help` row of lanes/t23/leaves_probe.out.
    #[test]
    fn the_help_text_is_the_recorded_one() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            if row[0] != "cli-help" {
                continue;
            }
            rows += 1;
            let help = format_cli_help(
                "1.2.3",
                serde_json::from_value(row[1][0].clone()).expect("a locale"),
                serde_json::from_value(row[1][1].clone()).expect("a detected locale"),
            );
            assert_eq!(Some(help.as_str()), row[2].as_str(), "locales {}", row[1]);
        }
        assert_eq!(rows, 6);
    }
}
