//! Port of `packages/shared/src/pluginStoreOrdering.ts`: the display order of plugin store
//! entries.
//!
//! `displayName.localeCompare(other, locale)` is the ICU root order of ASCII (punctuation before
//! digits before letters, letters first without case, then lower case first); the locale's
//! tailoring is not applied.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::plugin_marketplaces::ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID;
use crate::plugin_store_order::PluginStoreModeOrder;

/// The category of entries without a known category.
pub const FALLBACK_PLUGIN_STORE_CATEGORY: &str = "other";
/// The default category order.
pub const PLUGIN_STORE_CATEGORY_ORDER: [&str; 6] = [
    "productivity",
    "developer-tools",
    "utilities",
    "finance",
    "legal",
    "template",
];

// Full ids keep same-named plugins of personal marketplaces from being pinned; every display
// entry reuses this default order.
fn document_plugin_ranks() -> HashMap<String, usize> {
    ["pdf", "presentations", "spreadsheets", "documents"]
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                format!("{name}@{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID}"),
                index,
            )
        })
        .collect()
}

/// Document plugins of the official marketplace come first, in a fixed order.
pub fn compare_document_plugin_priority(left_id: &str, right_id: &str) -> Ordering {
    compare_ranks(Some(&document_plugin_ranks()), left_id, right_id)
}

/// Category merging only affects display; the marketplace and the reference picker must use the
/// same sort key.
pub fn resolve_plugin_store_category(category: Option<&str>) -> Option<String> {
    let normalized = category
        .map(|category| category.trim_matches(zc_json::number::is_js_whitespace))
        .unwrap_or("");
    if normalized == "guides" {
        Some("utilities".to_owned())
    } else if normalized.is_empty() {
        None
    } else {
        Some(normalized.to_owned())
    }
}

/// What [`sort_plugin_store_entries`] sorts by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginStoreSortEntry {
    /// The full plugin id.
    pub id: String,
    /// The category.
    pub category: Option<String>,
    /// The localized display name.
    pub display_name: String,
}

fn primary_rank(c: char) -> (u32, u32) {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(index) = PUNCTUATION.find(c) {
        return (0, index as u32);
    }
    if c.is_ascii_digit() {
        return (1, c as u32);
    }
    if c.is_ascii_alphabetic() {
        return (2, c.to_ascii_lowercase() as u32);
    }
    (3, c as u32)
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

/// Display-only order: configured order first, the remaining categories in the product's
/// default order, document plugins first inside a category, then the localized name and the
/// original position as stable fallbacks. `locale` selects the collation in TypeScript; here
/// the root collation is used for every locale.
pub fn sort_plugin_store_entries<T: Clone>(
    items: &[T],
    project: impl Fn(&T) -> PluginStoreSortEntry,
    locale: &str,
    order: Option<&PluginStoreModeOrder>,
) -> Vec<T> {
    let _ = locale;
    let category_ranks = ranks(order.and_then(|order| order.category_order.as_deref()));
    let plugin_ranks: HashMap<String, HashMap<String, usize>> = order
        .and_then(|order| order.plugin_order.as_ref())
        .map(|plugin_order| {
            plugin_order
                .iter()
                .map(|(category, ids)| (category.clone(), ranks(Some(ids))))
                .collect()
        })
        .unwrap_or_default();
    let mut entries: Vec<(usize, PluginStoreSortEntry, String)> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let entry = project(item);
            let category = resolve_plugin_store_category(entry.category.as_deref())
                .unwrap_or_else(|| FALLBACK_PLUGIN_STORE_CATEGORY.to_owned());
            (index, entry, category)
        })
        .collect();
    entries.sort_by(
        |(left_index, left, left_category), (right_index, right, right_category)| {
            compare_ranks(Some(&category_ranks), left_category, right_category)
                .then_with(|| compare_categories(left_category, right_category))
                .then_with(|| compare_ranks(plugin_ranks.get(left_category), &left.id, &right.id))
                .then_with(|| compare_document_plugin_priority(&left.id, &right.id))
                .then_with(|| locale_compare(&left.display_name, &right.display_name))
                .then_with(|| left_index.cmp(right_index))
        },
    );
    entries
        .into_iter()
        .map(|(index, _, _)| items[index].clone())
        .collect()
}

fn ranks(order: Option<&[String]>) -> HashMap<String, usize> {
    let mut result = HashMap::new();
    for key in order.unwrap_or(&[]) {
        if !result.contains_key(key) {
            let rank = result.len();
            result.insert(key.clone(), rank);
        }
    }
    result
}

fn compare_ranks(order: Option<&HashMap<String, usize>>, left: &str, right: &str) -> Ordering {
    let Some(order) = order else {
        return Ordering::Equal;
    };
    let size = order.len();
    order
        .get(left)
        .copied()
        .unwrap_or(size)
        .cmp(&order.get(right).copied().unwrap_or(size))
}

fn compare_categories(left: &str, right: &str) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    if left == FALLBACK_PLUGIN_STORE_CATEGORY {
        return Ordering::Greater;
    }
    if right == FALLBACK_PLUGIN_STORE_CATEGORY {
        return Ordering::Less;
    }
    let a = PLUGIN_STORE_CATEGORY_ORDER.iter().position(|c| *c == left);
    let b = PLUGIN_STORE_CATEGORY_ORDER.iter().position(|c| *c == right);
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => {
            if left.encode_utf16().lt(right.encode_utf16()) {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, category: Option<&str>, name: &str) -> PluginStoreSortEntry {
        PluginStoreSortEntry {
            id: id.to_owned(),
            category: category.map(str::to_owned),
            display_name: name.to_owned(),
        }
    }

    #[test]
    fn sorts_by_category_document_priority_and_name() {
        let items = vec![
            entry("x@m", None, "X"),
            entry("b@m", Some("utilities"), "beta"),
            entry("guide@m", Some("guides"), "Alpha"),
            entry(
                "spreadsheets@zcode-plugins-official",
                Some("productivity"),
                "Sheets",
            ),
            entry("pdf@zcode-plugins-official", Some("productivity"), "PDF"),
            entry("z@m", Some("zeta"), "Z"),
        ];
        let sorted = sort_plugin_store_entries(&items, Clone::clone, "en", None);
        let ids: Vec<&str> = sorted.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "pdf@zcode-plugins-official",
                "spreadsheets@zcode-plugins-official",
                "guide@m",
                "b@m",
                "z@m",
                "x@m"
            ]
        );
        let order = PluginStoreModeOrder {
            category_order: Some(vec!["zeta".to_owned()]),
            plugin_order: None,
        };
        let sorted = sort_plugin_store_entries(&items, Clone::clone, "en", Some(&order));
        assert_eq!(sorted[0].id, "z@m");
        assert_eq!(resolve_plugin_store_category(Some(" ")), None);
    }
}
