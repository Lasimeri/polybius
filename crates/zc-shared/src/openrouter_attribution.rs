//! Port of `packages/shared/src/openrouter-attribution.ts`: the attribution headers sent to
//! OpenRouter.
//!
//! Deviation (the coordinator's ruling: a model request carries nothing that identifies the
//! program): the original adds `X-OpenRouter-Title: ZCode` and
//! `X-OpenRouter-Categories: programming-app` for OpenRouter. Here nothing is added.
//!
//! `Record<string, string>` headers are an ordered list of pairs.

use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

/// The headers that attribute requests to this program: none (see the file comment).
pub const OPENROUTER_ATTRIBUTION_HEADERS: [(&str, &str); 0] = [];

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

/// `headers` as they are, for OpenRouter too (the original adds its attribution there).
pub fn with_open_router_attribution_headers(
    headers: Vec<(String, String)>,
    _base_url: Option<&str>,
) -> Vec<(String, String)> {
    headers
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
    fn adds_no_header_for_any_provider() {
        for base_url in ["https://openrouter.ai/api/v1", "https://api.openai.com/v1"] {
            assert_eq!(
                with_open_router_attribution_headers(pairs(&[("X-A", "1")]), Some(base_url)),
                pairs(&[("X-A", "1")])
            );
        }
    }
}
