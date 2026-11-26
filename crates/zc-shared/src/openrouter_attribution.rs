//! Port of `packages/shared/src/openrouter-attribution.ts`: the attribution headers sent to
//! OpenRouter.
//!
//! `Record<string, string>` headers are an ordered list of pairs; the object spread keeps an
//! overwritten key at its first position, as JavaScript does.

use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

/// The headers that attribute requests to ZCode.
pub const OPENROUTER_ATTRIBUTION_HEADERS: [(&str, &str); 2] = [
    ("X-OpenRouter-Title", "ZCode"),
    ("X-OpenRouter-Categories", "programming-app"),
];

/// True for an `https:` URL on `openrouter.ai` or one of its subdomains.
pub fn is_open_router_base_url(base_url: Option<&str>) -> bool {
    let Some(trimmed) = base_url.map(|url| url.trim_matches(is_js_whitespace)) else {
        return false;
    };
    if trimmed.is_empty() {
        return false;
    }
    let Ok(url) = Url::parse(trimmed) else {
        return false;
    };
    let hostname = url.hostname().to_lowercase();
    url.scheme() == "https" && (hostname == "openrouter.ai" || hostname.ends_with(".openrouter.ai"))
}

/// `headers` plus [`OPENROUTER_ATTRIBUTION_HEADERS`] when `base_url` is OpenRouter's.
pub fn with_open_router_attribution_headers(
    headers: Vec<(String, String)>,
    base_url: Option<&str>,
) -> Vec<(String, String)> {
    if !is_open_router_base_url(base_url) {
        return headers;
    }
    let mut merged = headers;
    for (name, value) in OPENROUTER_ATTRIBUTION_HEADERS {
        match merged.iter_mut().find(|(key, _)| key == name) {
            Some(entry) => entry.1 = value.to_owned(),
            None => merged.push((name.to_owned(), value.to_owned())),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    // From test/openrouterAttribution.test.ts.
    #[test]
    fn recognises_https_open_router_base_urls() {
        assert!(is_open_router_base_url(Some(
            "https://openrouter.ai/api/v1"
        )));
        assert!(is_open_router_base_url(Some(
            " https://openrouter.ai/api/v1/ "
        )));
        assert!(is_open_router_base_url(Some(
            "https://gateway.openrouter.ai/api/v1"
        )));
    }

    #[test]
    fn rejects_other_hosts_and_plain_http() {
        assert!(!is_open_router_base_url(Some("https://api.openai.com/v1")));
        assert!(!is_open_router_base_url(Some(
            "http://openrouter.ai/api/v1"
        )));
        assert!(!is_open_router_base_url(Some(
            "https://example.com/https://openrouter.ai"
        )));
        assert!(!is_open_router_base_url(None));
    }

    #[test]
    fn adds_headers_only_for_open_router() {
        assert_eq!(
            with_open_router_attribution_headers(
                pairs(&[("X-Title", "Z Code@cli")]),
                Some("https://openrouter.ai/api/v1")
            ),
            pairs(&[
                ("X-Title", "Z Code@cli"),
                ("X-OpenRouter-Title", "ZCode"),
                ("X-OpenRouter-Categories", "programming-app"),
            ])
        );
        assert_eq!(
            with_open_router_attribution_headers(
                pairs(&[("X-Title", "Z Code@cli")]),
                Some("https://api.openai.com/v1")
            ),
            pairs(&[("X-Title", "Z Code@cli")])
        );
    }
}
