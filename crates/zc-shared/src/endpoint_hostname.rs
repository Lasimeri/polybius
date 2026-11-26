//! Port of `packages/shared/src/endpointHostname.ts`: the safe, displayable hostname of an
//! endpoint URL.
//!
//! `new URL(...)` is `zc_net::url::Url` (the WHATWG parser pinned against bun).

use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

/// Extracts a safely displayable http(s) hostname from a URL; an empty string for anything
/// that is not http(s) or does not parse.
pub fn resolve_safe_endpoint_hostname(value: Option<&str>) -> String {
    let Some(normalized) = value
        .map(|text| text.trim_matches(is_js_whitespace))
        .filter(|text| !text.is_empty())
    else {
        return String::new();
    };
    match Url::parse(normalized) {
        Ok(url) if url.scheme() == "https" || url.scheme() == "http" => {
            url.hostname().to_lowercase()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_safe_hostname_is_the_lowercase_http_host() {
        let cases = [
            (Some("https://API.Example.com/v1"), "api.example.com"),
            (Some("  http://localhost:3000  "), "localhost"),
            (Some("http://[::1]:8080/x"), "[::1]"),
            (Some("ftp://example.com/"), ""),
            (Some("mailto:a@b.c"), ""),
            (Some("not a url"), ""),
            (Some("   "), ""),
            (Some(""), ""),
            (None, ""),
        ];
        for (value, expected) in cases {
            assert_eq!(resolve_safe_endpoint_hostname(value), expected, "{value:?}");
        }
    }
}
