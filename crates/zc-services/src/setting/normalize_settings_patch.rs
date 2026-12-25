//! Port of `packages/services/src/setting/normalizeSettingsPatch.ts` (102 lines): a change of the
//! settings, as the settings page sends it, becomes one that can also delete.
//!
//! The original's `Partial<AppSettings>` is a [`SettingsPatch`], a list of entries: a key that is
//! there and undefined means DELETE THIS SETTING, and neither `AppSettings` nor a JSON map can hold
//! it. A list can name one key twice where an object cannot: the later value holds, at the place of
//! the first, as an object would have it.
//!
//! A shell whose id, label or path is no text is the original's own TypeError; its text names the
//! member, never the value.
//!
//! No Debug: [`SettingsPatch`], for the address of a proxy can hold a password.
//!
//! Proven by the 181 `patch` rows of lanes/t26/group_k_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_shared::errors::SharedError;

/// The settings that change. `None` is a key that is there and undefined: the setting is deleted.
#[derive(Clone, Default, PartialEq)]
pub struct SettingsPatch {
    pub entries: Vec<(String, Option<Value>)>,
}

impl SettingsPatch {
    /// Writes a key as an object does: a key that is there keeps its place.
    fn set(&mut self, key: &str, value: Option<Value>) {
        match self.entries.iter_mut().find(|(name, _)| name == key) {
            Some((_, held)) => *held = value,
            None => self.entries.push((key.to_owned(), value)),
        }
    }
}

fn trimmed(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// A shell chosen by hand has the ends of its three texts cut; the automatic choice deletes the
/// setting, so that the shell is looked for again on this platform.
fn normalize_shell(mut selection: Value) -> Result<Option<Value>, SharedError> {
    match selection.get("mode").and_then(Value::as_str) {
        Some("auto") => return Ok(None),
        Some("shell") => {}
        _ => return Ok(Some(selection)),
    }
    for member in ["id", "label", "path"] {
        let text = match selection.get(member) {
            Some(Value::String(text)) => trimmed(text).to_owned(),
            other => {
                let message = match other {
                    None => "Cannot read properties of undefined (reading 'trim')".to_owned(),
                    Some(Value::Null) => {
                        "Cannot read properties of null (reading 'trim')".to_owned()
                    }
                    Some(_) => format!("selection.{member}.trim is not a function"),
                };
                return Err(SharedError::Error {
                    name: "TypeError".to_owned(),
                    message,
                });
            }
        };
        selection[member] = Value::String(text);
    }
    Ok(Some(selection))
}

/// An emptied field deletes its setting: an undefined value does not survive every way a patch
/// takes, so the settings page sends an empty text. A `locale` alone is a choice of that language,
/// or the next start would go back to that of the system.
pub fn normalize_settings_patch(patch: &SettingsPatch) -> Result<SettingsPatch, SharedError> {
    let mut normalized = SettingsPatch::default();
    for (key, value) in &patch.entries {
        normalized.set(key, value.clone());
    }
    let preference = normalized
        .entries
        .iter()
        .any(|(key, _)| key == "localePreference");
    let mut locale = None;
    for (key, held) in &mut normalized.entries {
        let Some(value) = held.take() else { continue };
        *held = match (key.as_str(), value) {
            ("locale", Value::String(text)) => {
                locale = Some(Value::String(text.clone()));
                Some(Value::String(text))
            }
            (
                "terminalFontFamily"
                | "httpProxy"
                | "httpProxyNoProxy"
                | "httpProxyCaCertPath"
                | "zcodeEndpointOrigin",
                Value::String(text),
            ) => Some(trimmed(&text))
                .filter(|it| !it.is_empty())
                .map(Value::from),
            // Only asked whether it is empty: what is kept keeps its ends.
            ("providerFamilyDomain", Value::String(text)) => Some(text)
                .filter(|it| !trimmed(it).is_empty())
                .map(Value::from),
            ("dynamicWorkflowMode", Value::String(text)) => {
                Some(text).filter(|it| !it.is_empty()).map(Value::from)
            }
            ("integratedTerminalShell", selection) => normalize_shell(selection)?,
            (_, value) => Some(value),
        };
    }
    if let Some(locale) = locale.filter(|_| !preference) {
        normalized.set("localePreference", Some(locale));
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_k_probe.out");

    /// An entry of a row is `[key, value]`, or `[key]` for a key that is undefined.
    fn patch(entries: &Value) -> SettingsPatch {
        let entries = entries.as_array().expect("a list of entries").iter();
        SettingsPatch {
            entries: entries
                .map(|it| {
                    let key = it[0].as_str().expect("a key");
                    (key.to_owned(), it.get(1).cloned())
                })
                .collect(),
        }
    }

    #[test]
    fn every_patch_becomes_that_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "patch")
            .collect();
        assert_eq!(rows.len(), 181);
        for (at, row) in rows.iter().enumerate() {
            match normalize_settings_patch(&patch(&row["patch"])) {
                Ok(answer) => {
                    assert!(row.get("error").is_none(), "patch row {at}: no error");
                    let same = answer == patch(&row["answer"]);
                    assert!(same, "patch row {at}: another patch");
                }
                Err(SharedError::Error { name, message }) => {
                    let same = row["error"]["name"] == name && row["error"]["message"] == message;
                    assert!(same, "patch row {at}: another error");
                }
                Err(_) => panic!("patch row {at}: another kind of error"),
            }
        }
    }

    #[test]
    fn the_later_of_two_values_holds_at_the_place_of_the_first() {
        let entry = |key: &str, value: Option<&str>| (key.to_owned(), value.map(Value::from));
        let given = SettingsPatch {
            entries: vec![
                entry("httpProxy", Some("first")),
                entry("locale", None),
                entry("httpProxy", Some(" second ")),
                entry("locale", Some("en-US")),
                entry("terminalFontFamily", Some("F")),
                entry("terminalFontFamily", None),
            ],
        };
        let expected = [
            entry("httpProxy", Some("second")),
            entry("locale", Some("en-US")),
            entry("terminalFontFamily", None),
            entry("localePreference", Some("en-US")),
        ];
        let answer = normalize_settings_patch(&given);
        assert!(answer.is_ok_and(|it| it.entries == expected));
    }
}
