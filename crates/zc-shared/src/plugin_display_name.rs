//! Port of `packages/shared/src/plugin-display-name.ts`: the user-visible name of a plugin.
//!
//! `toLocaleUpperCase(locale)` of the first UTF-16 unit is the Unicode upper case of the first
//! character, with the Turkish / Azeri dotted capital I for `tr` / `az` locales; a first
//! character outside the BMP stays as it is (JavaScript upper-cases only its high surrogate,
//! which has no upper case).

use zc_json::number::is_js_whitespace;

use crate::zcode_protocol::index::{WireRecord, ZCodePluginStoreListing};

const CANONICAL_PLUGIN_NAME_ACRONYMS: [(&str, &str); 3] =
    [("aws", "AWS"), ("mcp", "MCP"), ("zcode", "ZCode")];

/// The localized field of a listing: an exact locale match first, then the language prefix.
pub fn resolve_localized_text(
    locale: &str,
    base: Option<&str>,
    i18n: Option<&WireRecord<String>>,
) -> Option<String> {
    if let Some(i18n) = i18n {
        if let Some(exact) = i18n.get(locale).filter(|text| !text.is_empty()) {
            return Some(exact.clone());
        }
        let language = locale.split('-').next().unwrap_or("");
        if !language.is_empty()
            && let Some((_, text)) = i18n
                .iter()
                .find(|(key, _)| key.split('-').next() == Some(language))
            && !text.is_empty()
        {
            return Some(text.clone());
        }
    }
    base.map(str::to_owned)
}

fn locale_upper_first(part: &str, locale: &str) -> String {
    let mut chars = part.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let rest = chars.as_str();
    let language = locale.split('-').next().unwrap_or("").to_lowercase();
    let upper: String = if first == 'i' && (language == "tr" || language == "az") {
        "\u{130}".to_owned()
    } else if u32::from(first) > 0xFFFF {
        first.to_string()
    } else {
        first.to_uppercase().collect()
    };
    format!("{upper}{rest}")
}

/// The canonical slug as words: `-` / `_` separated parts, known acronyms upper-cased, other
/// parts capitalized.
pub fn format_canonical_plugin_name(name: &str, locale: &str) -> String {
    name.trim_matches(is_js_whitespace)
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let lower = part.to_lowercase();
            CANONICAL_PLUGIN_NAME_ACRONYMS
                .iter()
                .find(|(key, _)| *key == lower)
                .map(|(_, acronym)| (*acronym).to_owned())
                .unwrap_or_else(|| locale_upper_first(part, locale))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A plugin as [`resolve_plugin_display_name`] sees it.
#[derive(Debug, Clone, Copy)]
pub struct PluginDisplayNameInput<'a> {
    /// The plugin name (slug).
    pub name: &'a str,
    /// The store listing tied to the full plugin id.
    pub listing: Option<&'a ZCodePluginStoreListing>,
}

/// User-visible plugin names only trust the listing tied to the full plugin id; without it the
/// canonical slug is used. Official product names are never guessed from a bare manifest name,
/// so marketplace plugins of the same name cannot override each other.
pub fn resolve_plugin_display_name(plugin: PluginDisplayNameInput<'_>, locale: &str) -> String {
    resolve_localized_text(
        locale,
        plugin
            .listing
            .and_then(|listing| listing.display_name.as_deref()),
        plugin
            .listing
            .and_then(|listing| listing.display_name_i18n.as_ref()),
    )
    .unwrap_or_else(|| format_canonical_plugin_name(plugin.name, locale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(pairs: &[(&str, &str)]) -> WireRecord<String> {
        WireRecord(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn localized_text_falls_back_by_language_then_base() {
        let i18n = record(&[("zh-CN", "浏览器"), ("en-US", "Browser")]);
        assert_eq!(
            resolve_localized_text("zh-CN", Some("b"), Some(&i18n)).as_deref(),
            Some("浏览器")
        );
        assert_eq!(
            resolve_localized_text("en-GB", Some("b"), Some(&i18n)).as_deref(),
            Some("Browser")
        );
        assert_eq!(
            resolve_localized_text("fr-FR", Some("b"), Some(&i18n)).as_deref(),
            Some("b")
        );
        assert_eq!(resolve_localized_text("fr", None, None), None);
    }

    #[test]
    fn canonical_names() {
        assert_eq!(
            format_canonical_plugin_name(" aws-mcp_tools ", "en-US"),
            "AWS MCP Tools"
        );
        assert_eq!(
            format_canonical_plugin_name("zcode--guide", "en"),
            "ZCode Guide"
        );
        assert_eq!(
            format_canonical_plugin_name("image-search", "tr-TR"),
            "\u{130}mage Search"
        );
        assert_eq!(
            resolve_plugin_display_name(
                PluginDisplayNameInput {
                    name: "pdf",
                    listing: None
                },
                "en"
            ),
            "Pdf"
        );
    }
}
