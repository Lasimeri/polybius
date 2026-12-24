//! Port of `apps/zcode-cli/packages/core/src/browser-client/selection.ts` (141 lines): which
//! browser, and which tab of it, a URL is opened in.
//!
//! What differs: `BrowserInfo` of `facade.ts` is the contract's [`BrowserBackendDescriptor`], and
//! the shape `{ url?, active? }` of a tab is the trait [`SelectableTab`].

use std::collections::HashMap;

use zc_contracts::interfaces::browser_control_port::{
    BrowserBackendDescriptor, BrowserBackendType, BrowserTabSummary,
};
use zc_contracts::network::public_egress_ip::{IpAddressVersion, is_ip};
use zc_net::url::Url;

use super::result::BrowserClientError;

/// The URLs of the tabs of each browser, by the browser's id.
pub type BrowserTabsByBrowserId = HashMap<String, Vec<String>>;

/// What [`select_tab_for_url`] asks a tab.
pub trait SelectableTab {
    fn url(&self) -> Option<&str>;
    fn active(&self) -> Option<bool>;
}

impl SelectableTab for BrowserTabSummary {
    fn url(&self) -> Option<&str> {
        Some(&self.url)
    }

    fn active(&self) -> Option<bool> {
        self.active
    }
}

fn is_preferred_extension(info: &BrowserBackendDescriptor) -> bool {
    let has = |key: &str, value: &str| {
        let metadata = info.metadata.as_ref();
        metadata.and_then(|metadata| metadata.get(key)?.as_str()) == Some(value)
    };
    info.type_ == BrowserBackendType::Extension
        && (has("preferred", "true")
            || has("preferredInstance", "true")
            || has("profileIsLastUsed", "true")
            || has("profileOrdering", "0"))
}

fn backend_fallback_rank(info: &BrowserBackendDescriptor) -> u8 {
    match info.type_ {
        BrowserBackendType::Iab => 0,
        _ if is_preferred_extension(info) => 1,
        BrowserBackendType::Extension => 2,
        BrowserBackendType::Cdp => 3,
    }
}

/// The browser that is taken when nothing speaks for another one: the first of the lowest rank.
pub fn select_default_browser(
    infos: &[BrowserBackendDescriptor],
) -> Option<&BrowserBackendDescriptor> {
    infos.iter().min_by_key(|info| backend_fallback_rank(info))
}

fn parse_url(value: &str) -> Result<Url, BrowserClientError> {
    Url::parse(value)
        .map_err(|_| BrowserClientError::new(format!("Invalid browser target URL: {value}")))
}

fn is_local_target(url: &Url) -> bool {
    if url.scheme() == "file" {
        return true;
    }
    let host = url.hostname().to_lowercase();
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || host == "[::1]"
}

fn url_match_rank(target: &Url, candidate: &Url) -> Option<u8> {
    if target.without_fragment() == candidate.without_fragment() {
        return Some(0);
    }
    if target.origin() == candidate.origin() && target.pathname() == candidate.pathname() {
        return Some(1);
    }
    if target.hostname() == candidate.hostname() {
        return Some(2);
    }
    let target_host = target.hostname().to_lowercase();
    let candidate_host = candidate.hostname().to_lowercase();

    let is_parent_host = |parent: &str, child: &str| {
        parent.contains('.')
            && is_ip(parent) == IpAddressVersion::None
            && child.ends_with(&format!(".{parent}"))
    };
    if is_parent_host(&candidate_host, &target_host)
        || is_parent_host(&target_host, &candidate_host)
    {
        return Some(3);
    }
    None
}

/// The match for the tab that `open(url)` reuses: the one of the agent's own tabs that is best
/// navigated in place. The threshold is rank 2 (the same host name): parent and child domains
/// (rank 3) may be different sites, the risk of a wrong jump is high, they are not reused. At the
/// same rank an active tab comes first, else the newest one (the later in the list). Like
/// [`select_browser_for_url`] a pure function, so that contract cases can be shared.
pub fn select_tab_for_url<'a, T: SelectableTab>(
    target_value: &str,
    tabs: &'a [T],
) -> Result<Option<&'a T>, BrowserClientError> {
    let target = parse_url(target_value)?;
    let mut best: Option<(&T, u8)> = None;
    for tab in tabs {
        let Some(url) = tab.url().filter(|url| !url.is_empty()) else {
            continue;
        };
        // A single bad URL must not disable the match.
        let Ok(url) = parse_url(url) else {
            continue;
        };
        let Some(rank) = url_match_rank(&target, &url).filter(|rank| *rank <= 2) else {
            continue;
        };
        // At the same rank: an active tab first; when none is active the later (newer) one wins.
        let better = best.is_none_or(|(best_tab, best_rank)| {
            rank < best_rank
                || (rank == best_rank
                    && (tab.active() == Some(true) || best_tab.active() != Some(true)))
        });
        if better {
            best = Some((tab, rank));
        }
    }
    Ok(best.map(|(tab, _)| tab))
}

/// The browser that a URL is opened in when none was named. A pure function, so that one set of
/// contract cases can bind the built-in browser, the extension and CDP. An explicit selection of
/// a browser does not come through here, so the fallback never switches backends silently.
pub fn select_browser_for_url<'a>(
    infos: &'a [BrowserBackendDescriptor],
    target_value: &str,
    tabs_by_browser_id: &BrowserTabsByBrowserId,
) -> Result<&'a BrowserBackendDescriptor, BrowserClientError> {
    let Some(first) = infos.first() else {
        return Err(BrowserClientError::new("No browser backend is available"));
    };
    if infos.len() == 1 {
        return Ok(first);
    }

    let target = parse_url(target_value)?;
    if is_local_target(&target) {
        let iab = infos
            .iter()
            .find(|info| info.type_ == BrowserBackendType::Iab);
        if let Some(iab) = iab {
            return Ok(iab);
        }
    }

    let matches = infos.iter().filter_map(|info| {
        // A single bad URL from a backend must not disable the whole registry.
        let ranks = tabs_by_browser_id
            .get(&info.id)?
            .iter()
            .filter_map(|value| url_match_rank(&target, &parse_url(value).ok()?));
        Some((info, ranks.min()?))
    });
    let best = matches.min_by_key(|(info, rank)| (*rank, backend_fallback_rank(info)));
    Ok(best
        .map(|(info, _)| info)
        .or_else(|| select_default_browser(infos))
        .unwrap_or(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    struct Tab {
        url: Option<String>,
        active: Option<bool>,
    }

    impl SelectableTab for Tab {
        fn url(&self) -> Option<&str> {
            self.url.as_deref()
        }

        fn active(&self) -> Option<bool> {
            self.active
        }
    }

    fn tab(url: &str, active: Option<bool>) -> Tab {
        Tab {
            url: Some(url.to_string()),
            active,
        }
    }

    /// The rows of one kind of lanes/t18/browser_selection_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t18/browser_selection_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// The probe's ten browsers, `b0` to `b9`, in the given order.
    fn pick(order: &[usize]) -> Vec<BrowserBackendDescriptor> {
        let infos: Vec<BrowserBackendDescriptor> =
            serde_json::from_value(rows("infos")[0]["infos"].clone()).unwrap();
        order.iter().map(|index| infos[*index].clone()).collect()
    }

    fn urls() -> Vec<String> {
        serde_json::from_value(rows("urls")[0]["urls"].clone()).unwrap()
    }

    fn order_of(row: &Value) -> Vec<usize> {
        serde_json::from_value(row["order"].clone()).unwrap()
    }

    /// The number of a browser as the probe writes it, `-` for none.
    fn at(info: Option<&BrowserBackendDescriptor>) -> String {
        info.map_or("-".to_string(), |info| info.id[1..].to_string())
    }

    /// The place of a tab as the probe writes it, `-` for none.
    fn place(tabs: &[Tab], found: Option<&Tab>) -> String {
        found
            .and_then(|found| tabs.iter().position(|tab| std::ptr::eq(tab, found)))
            .map_or("-".to_string(), |place| place.to_string())
    }

    fn error_value(error: &BrowserClientError) -> Value {
        json!({ "name": error.name(), "message": error.message() })
    }

    #[test]
    fn the_default_browser_is_the_originals() {
        let default = rows("default");
        assert_eq!(default.len(), 6);
        for row in default {
            let infos = pick(&order_of(&row));
            assert_eq!(
                json!(at(select_default_browser(&infos))),
                row["value"],
                "{row}"
            );
        }
        let mut pairs = String::new();
        for a in 0..10 {
            for b in 0..10 {
                pairs += &at(select_default_browser(&pick(&[a, b])));
            }
        }
        assert_eq!(json!(pairs), rows("defaultPairs")[0]["value"]);
    }

    /// Every pair of 41 URLs as tabs, against every one of them as the target.
    #[test]
    fn urls_rank_as_in_the_original() {
        let urls = urls();
        let infos = pick(&[0, 1]);
        let states = [
            [None; 2],
            [Some(true), None],
            [None, Some(true)],
            [Some(true); 2],
        ];
        let (mut asked, mut wrong) = (0, Vec::new());
        for row in rows("matrix") {
            let number = row["target"].as_u64().unwrap() as usize;
            let target = &urls[number];
            let mut browsers = row["browsers"].as_str().unwrap().chars();
            let mut tabs: Vec<_> = (0..4)
                .map(|state| row["tabs"][state].as_str().unwrap().chars())
                .collect();
            for (a, first) in urls.iter().enumerate() {
                for (b, second) in urls.iter().enumerate() {
                    let by_id = HashMap::from([
                        ("b0".to_string(), vec![first.clone()]),
                        ("b1".to_string(), vec![second.clone()]),
                    ]);
                    let found = select_browser_for_url(&infos, target, &by_id).ok();
                    asked += 1;
                    if at(found) != browsers.next().unwrap().to_string() {
                        wrong.push(format!("browser, target {number}, tabs {a} and {b}"));
                    }
                    for (state, expected) in states.iter().zip(&mut tabs) {
                        let list = [tab(first, state[0]), tab(second, state[1])];
                        let found = select_tab_for_url(target, &list).unwrap_or_default();
                        asked += 1;
                        if place(&list, found) != expected.next().unwrap().to_string() {
                            wrong.push(format!("tab {state:?}, target {number}, {a} and {b}"));
                        }
                    }
                }
            }
        }
        let first = wrong[..wrong.len().min(5)].join("\n");
        assert_eq!((asked, wrong.len()), (302_580, 0), "{first}");
    }

    #[test]
    fn a_target_that_is_no_url_is_the_originals_error() {
        let urls = urls();
        let rows = rows("badTarget");
        assert_eq!(rows.len(), 5);
        for row in rows {
            let target = &urls[row["target"].as_u64().unwrap() as usize];
            let none: [Tab; 0] = [];
            let by_tab = select_tab_for_url(target, &none).err().unwrap();
            assert_eq!(error_value(&by_tab), row["tab"], "{row}");
            let infos = pick(&[0, 1]);
            let by_browser = select_browser_for_url(&infos, target, &HashMap::new())
                .err()
                .unwrap();
            assert_eq!(error_value(&by_browser), row["browser"], "{row}");
            let single = pick(&[2]);
            let found = select_browser_for_url(&single, target, &HashMap::new()).ok();
            assert_eq!(json!(at(found)), row["single"], "{row}");
        }
    }

    #[test]
    fn a_browser_is_selected_as_in_the_original() {
        let urls = urls();
        for row in rows("withIab") {
            let target = &urls[row["target"].as_u64().unwrap() as usize];
            let infos = pick(&[0, 4, 9, 8]);
            let by_id = HashMap::from([("b0".to_string(), urls.clone())]);
            let found = select_browser_for_url(&infos, target, &by_id).ok();
            assert_eq!(json!(at(found)), row["value"], "{row}");
        }
        let cases = rows("browser");
        assert_eq!(cases.len(), 12);
        for row in cases {
            let infos = pick(&order_of(&row));
            let by_id: BrowserTabsByBrowserId =
                serde_json::from_value(row["tabs"].clone()).unwrap();
            let target = row["target"].as_str().unwrap();
            match select_browser_for_url(&infos, target, &by_id) {
                Ok(found) => assert_eq!(json!(at(Some(found))), row["value"], "{row}"),
                Err(error) => assert_eq!(error_value(&error), row["error"], "{row}"),
            }
        }
    }

    #[test]
    fn tabs_without_a_url_and_inactive_tabs_are_as_in_the_original() {
        let url = &urls()[0];
        let nowhere = Tab {
            url: None,
            active: None,
        };
        let list = [nowhere, tab("", Some(true))];
        let found = select_tab_for_url(url, &list).unwrap();
        assert_eq!(json!(place(&list, found)), rows("noTabUrl")[0]["value"]);
        let list = [tab(url, Some(false)), tab(url, None)];
        let found = select_tab_for_url(url, &list).unwrap();
        assert_eq!(json!(place(&list, found)), rows("falseActive")[0]["value"]);
    }
}
