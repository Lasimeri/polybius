//! Port of `packages/shared/src/pluginStoreOrdering.ts`: the display order of plugin store
//! entries.
//!
//! `displayName.localeCompare(other, locale)` is [`zc_libs::locale_compare`], whose header holds the
//! RECORDED DEVIATION: the locale that is handed in changes nothing.

use std::cmp::Ordering;
use std::collections::HashMap;

use zc_libs::locale_compare::{CompareOptions, locale_compare};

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

/// Display-only order: configured order first, the remaining categories in the product's
/// default order, document plugins first inside a category, then the localized name and the
/// original position as stable fallbacks.
pub fn sort_plugin_store_entries<T: Clone>(
    items: &[T],
    project: impl Fn(&T) -> PluginStoreSortEntry,
    locale: &str,
    order: Option<&PluginStoreModeOrder>,
) -> Vec<T> {
    let options = CompareOptions {
        locale: Some(locale),
        ..CompareOptions::default()
    };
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
                .then_with(|| locale_compare(&left.display_name, &right.display_name, options))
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

/// The pairs of texts of lanes/t23/locale_compare_probe.out, each with the signs that real node's
/// `localeCompare` gives: the judge of every place of this crate that orders names.
#[cfg(test)]
pub(crate) mod node_rows {
    use std::cmp::Ordering;

    use serde_json::Value;

    /// The sign of `left.localeCompare(right)`.
    pub(crate) const DEFAULT: usize = 3;
    /// The sign with `{ numeric: true, sensitivity: "base" }`.
    pub(crate) const NUMERIC_BASE: usize = 4;

    /// Asks `compare` about each pair whose texts `reach` both lets through, in both directions.
    /// Fails with the number of pairs it answers otherwise than node and the first five of them;
    /// gives the number of pairs asked.
    pub(crate) fn judge(
        sign: usize,
        reach: impl Fn(&str) -> bool,
        compare: impl Fn(&str, &str) -> Ordering,
    ) -> usize {
        let mut asked = 0;
        let mut wrong = Vec::new();
        let record = include_str!("../../../lanes/t23/locale_compare_probe.out");
        for (number, line) in record.lines().enumerate() {
            let row: Value = serde_json::from_str(line).expect("a row of the record");
            if row["kind"] != "pair" {
                continue;
            }
            let text = |key: &str| row[key].as_str().expect("a text");
            let (left, right) = (text("left"), text("right"));
            if !reach(left) || !reach(right) {
                continue;
            }
            asked += 1;
            let node = row["signs"][sign].as_i64().expect("a sign").cmp(&0);
            let (there, back) = (compare(left, right), compare(right, left));
            if there != node || back != node.reverse() {
                let set = &row["set"];
                wrong.push(format!("line {} {set}: {there:?}, {back:?}", number + 1));
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(
            wrong.is_empty(),
            "{} of {asked} pairs differ from node: {first:?}",
            wrong.len()
        );
        asked
    }

    /// The order that a sort gives two texts. `swaps` sorts a list of the two and says whether the
    /// second one came out first.
    pub(crate) fn by_sort(swaps: impl Fn(&str, &str) -> bool, left: &str, right: &str) -> Ordering {
        match (swaps(left, right), swaps(right, left)) {
            (true, _) => Ordering::Greater,
            (_, true) => Ordering::Less,
            _ => Ordering::Equal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A display name comes from a plugin's manifest and can hold every character.
    #[test]
    fn display_names_stand_in_the_order_of_node() {
        let swaps = |left: &str, right: &str| {
            let items = [(0, left), (1, right)];
            let project = |item: &(usize, &str)| entry("same@m", None, item.1);
            sort_plugin_store_entries(&items, project, "en", None)[0].0 == 1
        };
        let asked = node_rows::judge(
            node_rows::DEFAULT,
            |_| true,
            |left, right| node_rows::by_sort(swaps, left, right),
        );
        assert_eq!(asked, 2103);
    }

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
