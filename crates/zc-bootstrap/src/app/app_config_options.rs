//! Port of `apps/zcode-cli/packages/bootstrap/src/app/app-config-options.ts` (87 lines): what the
//! options of the application change in its configuration.
//!
//! Differences from the TypeScript:
//! - `resolveIntlLocale()` asks the runtime's `Intl` for the locale of the machine. Here that
//!   locale is the parameter `intl_locale`; `None` is an `Intl` that answers nothing or fails.
//! - `options.env` is required (see types.rs), so there is no fallback to the environment of the
//!   process.
//! - `config_json` of [`ConfigResult`] is the view of its port, not a member of the original. The
//!   original resolves the locale in `config` alone, and its `configPort` keeps the answer `auto`
//!   (row `auto-with-theme`): so `config_json` keeps it too.
//!
//! Rows: lanes/t23/app_config_probe.out, kinds `message`, `overrides`, `locale` and `result`.

use std::collections::HashMap;
use std::sync::Arc;

use zc_adapters::config::config_factory::ConfigResult;
use zc_contracts::config::{
    PermissionRuntimeConfigPatch, RuntimeConfigPatch, SupportedLocale, UiLocale,
    UiRuntimeConfigPatch,
};
use zc_i18n::locale::{LocaleDetectionInput, detect_locale, locale_tag, resolve_locale};
use zc_shared::runtime_env::EnvRecord;

use super::types::ZCodeAppOptions;

/// `isMessageEnabled(env)`.
pub fn is_message_enabled(env: &EnvRecord) -> bool {
    env.get("ZCODE_MESSAGE_ENABLED")
        .is_some_and(|value| value == "1" || value == "true")
}

/// `createConfigCliOverrides(options)`: the last layer of the configuration, or none.
pub fn create_config_cli_overrides(options: &ZCodeAppOptions) -> Option<RuntimeConfigPatch> {
    let runtime = options.runtime_config.as_ref();
    let permission = PermissionRuntimeConfigPatch {
        mode: runtime.and_then(|config| config.mode),
        // An empty list is a list: it overrides.
        allowed_tools: runtime.and_then(|config| config.tool_allowlist.clone()),
        // The denylist of the headless CLI goes into the permission configuration too, so that the
        // permission path of the execution and the tools the provider sees share one list.
        disallowed_tools: runtime.and_then(|config| config.tool_disallowlist.clone()),
        ..PermissionRuntimeConfigPatch::default()
    };
    let overrides = RuntimeConfigPatch {
        permission: (permission != PermissionRuntimeConfigPatch::default()).then_some(permission),
        ui: options.ui_locale.map(|locale| UiRuntimeConfigPatch {
            locale: Some(locale),
            ..UiRuntimeConfigPatch::default()
        }),
        ..RuntimeConfigPatch::default()
    };
    (overrides != RuntimeConfigPatch::default()).then_some(overrides)
}

/// `resolveEffectiveConfigResult(configResult, options)`: the configuration with a locale instead
/// of `auto`; the very same one when there is nothing to resolve.
pub fn resolve_effective_config_result(
    config_result: &Arc<ConfigResult>,
    options: &ZCodeAppOptions,
    intl_locale: Option<&str>,
) -> Arc<ConfigResult> {
    let requested_locale = config_result.config.ui.locale;
    let effective_locale = ui_locale(resolve_effective_locale(
        requested_locale,
        options,
        intl_locale,
    ));
    if effective_locale == requested_locale {
        return config_result.clone();
    }
    let mut config = config_result.config.clone();
    config.ui.locale = effective_locale;
    Arc::new(ConfigResult {
        config_port: config_result.config_port.clone(),
        config,
        config_json: config_result.config_json.clone(),
        sources: config_result.sources.clone(),
    })
}

/// `resolveEffectiveLocale(requestedLocale, options)`.
pub fn resolve_effective_locale(
    requested_locale: UiLocale,
    options: &ZCodeAppOptions,
    intl_locale: Option<&str>,
) -> SupportedLocale {
    let requested = match requested_locale {
        UiLocale::EnUs => "en-US",
        UiLocale::ZhCn => "zh-CN",
        UiLocale::FaIr => "fa-IR",
        UiLocale::Auto => {
            let detected = detect_app_locale(options, intl_locale);
            return resolve_locale(Some("auto"), detected.map(locale_tag));
        }
    };
    resolve_locale(Some(requested), None)
}

/// A locale the host detected is the only hint, even when it is `null`; without one the
/// environment and the locale of the machine are.
fn detect_app_locale(
    options: &ZCodeAppOptions,
    intl_locale: Option<&str>,
) -> Option<SupportedLocale> {
    if let Some(detected) = &options.ui_detected_locale {
        return detect_locale(&LocaleDetectionInput {
            env: None,
            intl_locale: detected.as_deref(),
        });
    }
    let env: HashMap<String, String> = options
        .env
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    detect_locale(&LocaleDetectionInput {
        env: Some(&env),
        intl_locale,
    })
}

fn ui_locale(locale: SupportedLocale) -> UiLocale {
    match locale {
        SupportedLocale::EnUs => UiLocale::EnUs,
        SupportedLocale::ZhCn => UiLocale::ZhCn,
        SupportedLocale::FaIr => UiLocale::FaIr,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};
    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_contracts::config::index::ConfigPort;

    use super::*;
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::app::types::ZCodeAppRuntimeConfigInput;

    /// The rows of `kind` in the probe's record.
    pub(crate) fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../../lanes/t23/app_config_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
        (!value.is_null()).then(|| serde_json::from_value(value.clone()).expect("the type"))
    }

    /// The options of a row: a detected locale of `null` is not an absent one.
    fn options_of(given: &Value) -> ZCodeAppOptions {
        let config = given.get("runtimeConfig");
        ZCodeAppOptions {
            runtime_config: config.map(|config| ZCodeAppRuntimeConfigInput {
                mode: read(&config["mode"]),
                tool_allowlist: read(&config["toolAllowlist"]),
                tool_disallowlist: read(&config["toolDisallowlist"]),
                ..ZCodeAppRuntimeConfigInput::default()
            }),
            ui_locale: read(&given["uiLocale"]),
            ui_detected_locale: given.get("uiDetectedLocale").map(read),
            env: read(&given["env"]).unwrap_or_default(),
            ..options(false)
        }
    }

    #[test]
    fn the_message_switch_equals_the_original() {
        for row in rows("message", 10) {
            let env = read(&row["env"]).expect("an environment");
            assert_eq!(row["answer"], is_message_enabled(&env), "{}", row["env"]);
        }
    }

    #[test]
    fn the_overrides_equal_the_original() {
        for row in rows("overrides", 11) {
            let answer = create_config_cli_overrides(&options_of(&row["options"]));
            let answer = answer.map(|it| serde_json::to_string(&it).expect("JSON"));
            let recorded = row.get("answer").map(ToString::to_string);
            assert_eq!(answer, recorded, "{}", row["case"]);
        }
    }

    #[test]
    fn the_locale_equals_the_original() {
        for row in rows("locale", 18) {
            let mut given = json!({ "env": row["env"] });
            if let Some(detected) = row.get("detected") {
                given["uiDetectedLocale"] = detected.clone();
            }
            let requested = read(&row["requested"]).expect("a locale");
            let own =
                resolve_effective_locale(requested, &options_of(&given), row["intl"].as_str());
            assert_eq!(row["answer"], locale_tag(own), "{row}");
        }
    }

    #[test]
    fn the_resolved_configuration_equals_the_original() {
        for row in rows("result", 4) {
            let case = row["case"].as_str().expect("a case");
            let place = scratch(&format!("app-config-{case}"));
            for (path, text) in row["files"].as_object().expect("files") {
                let path = format!("{place}/{path}");
                std::fs::create_dir_all(format!("{place}/user")).expect("the directory");
                std::fs::write(path, text.as_str().expect("a text")).expect("the file");
            }
            let given = Arc::new(create_config(&ConfigFactoryOptions {
                user_config_path: Some(format!("{place}/user/config.json")),
                working_directory: Some(place.clone()),
                home: place.clone(),
                ..ConfigFactoryOptions::default()
            }));
            let options = options_of(&json!({ "uiDetectedLocale": row["detected"] }));
            let answer = resolve_effective_config_result(&given, &options, None);
            assert_eq!(row["same"], Arc::ptr_eq(&answer, &given), "{case}");
            let ui = serde_json::to_string(&answer.config.ui).expect("JSON");
            assert_eq!(ui, row["ui"].to_string(), "{case}");
            assert_eq!(row["port"], json!(answer.config_port.get_all().ui.locale));
            assert_eq!(row["port"], answer.config_json["ui"]["locale"], "{case}");
            let mut rest = answer.config.clone();
            rest.ui.locale = given.config.ui.locale;
            let rest = rest == given.config
                && answer.sources == given.sources
                && Arc::ptr_eq(&answer.config_port, &given.config_port);
            assert_eq!(row["rest"], rest, "{case}");
        }
    }
}
