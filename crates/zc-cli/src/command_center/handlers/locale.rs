//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/locale.ts` (84 lines):
//! `/locale`.

use zc_contracts::config::index::{SupportedLocale, UiLocale};
use zc_i18n::locale::{SUPPORTED_LOCALES, locale_tag, parse_ui_locale};
use zc_json::number::is_js_whitespace;
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::types::{CommandCenterDeps, CommandCenterLocaleResult};

/// `CONFIGURABLE_LOCALES.join(", ")`.
fn configurable_locales() -> String {
    let mut names = vec!["auto"];
    names.extend(SUPPORTED_LOCALES.map(locale_tag));
    names.join(", ")
}

fn ui_locale_tag(locale: UiLocale) -> &'static str {
    match locale {
        UiLocale::EnUs => locale_tag(SupportedLocale::EnUs),
        UiLocale::ZhCn => locale_tag(SupportedLocale::ZhCn),
        UiLocale::FaIr => locale_tag(SupportedLocale::FaIr),
        UiLocale::Auto => "auto",
    }
}

/// `handleLocaleCommand(args, deps)`.
pub fn handle_locale_command(
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<TuiSubmitPromptResult, String> {
    let current = read_current_locale(deps)?.unwrap_or(SupportedLocale::EnUs);
    let answer = |locale: SupportedLocale, response: String| TuiSubmitPromptResult {
        locale: Some(locale),
        ..deps.respond(response)
    };
    if matches!(args, "" | "status" | "list") {
        return Ok(answer(
            current,
            format!(
                "Current locale: {}.\nAvailable locales: {}.\nUse /locale <locale> to switch and persist the UI locale.",
                locale_tag(current),
                configurable_locales()
            ),
        ));
    }
    let Some(requested) = parse_ui_locale(Some(args.trim_matches(is_js_whitespace))) else {
        return Ok(answer(
            current,
            format!(
                "Unsupported locale: {args}. Available locales: {}.",
                configurable_locales()
            ),
        ));
    };
    let set_locale = match &deps.set_locale {
        Some(set_locale) => Some(set_locale.clone()),
        None => (deps.get_app)()?.set_locale.clone(),
    };
    let Some(set_locale) = set_locale else {
        return Ok(answer(
            current,
            "Locale switching is not available in this client.".to_string(),
        ));
    };
    Ok(match set_locale(requested) {
        Ok(result) => answer(result.locale, format_locale_switch_result(&result)),
        Err(message) => answer(current, format!("Unable to switch locale: {message}")),
    })
}

fn read_current_locale(deps: &CommandCenterDeps) -> Result<Option<SupportedLocale>, String> {
    match deps.locale() {
        Some(locale) => Ok(Some(locale)),
        None => Ok((deps.get_app)()?.locale()),
    }
}

fn format_locale_switch_result(result: &CommandCenterLocaleResult) -> String {
    let requested = ui_locale_tag(result.requested_locale);
    let locale = locale_tag(result.locale);
    let effective = if requested == locale {
        format!("Locale switched to {locale}.")
    } else {
        format!("Locale set to {requested}; effective locale is {locale}.")
    };
    match result.config_path.as_deref() {
        Some(path) if !path.is_empty() => format!("{effective}\nConfig: {path}"),
        _ => effective,
    }
}
