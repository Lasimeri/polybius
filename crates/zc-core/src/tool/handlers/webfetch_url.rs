//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-url.ts`: the URL a WebFetch
//! call may fetch (http or https, no credentials, a public host name or an IP literal, HTTP
//! upgraded to HTTPS) and the redirects it may follow (same scheme, port and host up to `www.`).
//!
//! URLs are WHATWG URLs of `zc_net::url` (`new URL(...)` in the TypeScript). Setting
//! `url.protocol = "https:"` is a re-parse of the URL with the new scheme, which drops a port
//! that is the new scheme's default, as the WHATWG setter does.

use serde_json::Value;
use zc_contracts::network::public_egress_ip::{
    IpAddressVersion, get_ip_address_version, get_public_egress_ip_block_reason,
    normalize_ip_address_literal,
};
use zc_net::url::Url;

use crate::tool::handlers::webfetch_constants::MAX_WEBFETCH_URL_CHARS;
use crate::tool::handlers::webfetch_egress_guard::is_web_fetch_ip_literal;
use crate::tool::handlers::webfetch_errors::{WebFetchErrorCode, fields, web_fetch_error};
use crate::tool::types::ToolError;

/// The URL to request for `value`, or the refusal the model reads.
pub fn normalize_web_fetch_url(value: &str) -> Result<Url, ToolError> {
    let length = value.encode_utf16().count();
    if length > MAX_WEBFETCH_URL_CHARS {
        return Err(web_fetch_error(
            WebFetchErrorCode::InvalidUrl,
            "URL is too long",
            fields(&[
                ("maxLength", Value::from(MAX_WEBFETCH_URL_CHARS)),
                ("urlLength", Value::from(length)),
            ]),
            None,
        ));
    }
    let mut url =
        Url::parse(value.trim_matches(zc_json::number::is_js_whitespace)).map_err(|_| {
            web_fetch_error(
                WebFetchErrorCode::InvalidUrl,
                &format!("Invalid URL: {value}"),
                fields(&[("url", Value::from(value))]),
                None,
            )
        })?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(web_fetch_error(
            WebFetchErrorCode::UnsupportedProtocol,
            "WebFetch only supports http and https URLs",
            fields(&[
                ("protocol", Value::from(format!("{}:", url.scheme()))),
                ("url", Value::from(value)),
            ]),
            None,
        ));
    }
    if !url.username().is_empty() || !url.password().is_empty() {
        return Err(web_fetch_error(
            WebFetchErrorCode::CredentialsInUrl,
            "WebFetch URLs must not include credentials",
            fields(&[("url", Value::from(redact_url_credentials(&url)))]),
            None,
        ));
    }
    // The provider-visible contract upgrades an HTTP URL to HTTPS before the request.
    if url.scheme() == "http" {
        let href = url.href();
        url = Url::parse(&format!("https{}", &href["http".len()..])).map_err(|_| {
            web_fetch_error(
                WebFetchErrorCode::InvalidUrl,
                &format!("Invalid URL: {value}"),
                fields(&[("url", Value::from(value))]),
                None,
            )
        })?;
    }
    assert_public_host(&url)?;
    Ok(url)
}

/// `new URL(location, currentUrl)`, or the unsafe-redirect refusal.
pub fn resolve_redirect_url(location: &str, current_url: &Url) -> Result<Url, ToolError> {
    Url::parse_with_base(location, Some(current_url)).map_err(|_| {
        web_fetch_error(
            WebFetchErrorCode::UnsafeRedirect,
            &format!("Redirect Location is not a valid URL: {location}"),
            fields(&[
                ("location", Value::from(location)),
                ("url", Value::from(current_url.href())),
            ]),
            None,
        )
    })
}

/// Whether a redirect from `from` to `to` is followed: no credentials, a public host, the same
/// scheme and port, the same host up to a leading `www.`.
pub fn is_permitted_redirect(from: &Url, to: &Url) -> bool {
    if !to.username().is_empty() || !to.password().is_empty() {
        return false;
    }
    if !is_public_host(to) {
        return false;
    }
    if from.scheme() != to.scheme() || effective_port(from) != effective_port(to) {
        return false;
    }
    strip_www(from.hostname()) == strip_www(to.hostname())
}

/// The URL without its user name and password.
pub fn redact_url_credentials(url: &Url) -> String {
    let mut clone = url.clone();
    clone.set_credentials("", "");
    clone.href()
}

fn assert_public_host(url: &Url) -> Result<(), ToolError> {
    let Some((hostname, message)) = get_blocked_host_reason(url) else {
        return Ok(());
    };
    Err(web_fetch_error(
        WebFetchErrorCode::InvalidUrl,
        message,
        fields(&[
            ("hostname", Value::from(hostname)),
            ("url", Value::from(url.href())),
        ]),
        None,
    ))
}

fn is_public_host(url: &Url) -> bool {
    get_blocked_host_reason(url).is_none()
}

/// Why the host is not fetched: no host, a local name, a non-public IP host (forms the literal
/// guard does not see), a single-label name. IP literals are left to the egress guard.
fn get_blocked_host_reason(url: &Url) -> Option<(String, &'static str)> {
    let hostname = normalize_ip_address_literal(url.hostname());
    if hostname.is_empty() {
        return Some((hostname, "URL must include a hostname"));
    }
    if is_web_fetch_ip_literal(&hostname) {
        return None;
    }
    if hostname == "localhost" || hostname.ends_with(".localhost") || hostname.ends_with(".local") {
        return Some((hostname, "WebFetch requires a public hostname"));
    }
    let version = get_ip_address_version(&hostname);
    let blocked =
        version != IpAddressVersion::None && get_public_egress_ip_block_reason(&hostname).is_some();
    if blocked && version == IpAddressVersion::V4 {
        return Some((hostname, "WebFetch blocks non-public IPv4 hosts"));
    }
    if blocked && version == IpAddressVersion::V6 {
        return Some((hostname, "WebFetch blocks non-public IPv6 hosts"));
    }
    if version == IpAddressVersion::None && hostname.split('.').count() < 2 {
        return Some((hostname, "Invalid URL"));
    }
    None
}

fn effective_port(url: &Url) -> String {
    match url.port() {
        Some(port) => port.to_string(),
        None if url.scheme() == "https" => "443".to_string(),
        None => "80".to_string(),
    }
}

fn strip_www(hostname: &str) -> String {
    let lower = hostname.to_lowercase();
    lower
        .strip_prefix("www.")
        .map_or(lower.clone(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::webfetch_errors::web_fetch_error_code;

    /// The href of a normalized URL, or the refusal's message and code.
    type Expected<'a> = Result<&'a str, (&'a str, &'a str)>;

    /// The URLs the original normalized or refused (lanes/t3/webfetch_probe.ts, `url` lines).
    #[test]
    fn urls_are_normalized_and_refused_as_the_original() {
        let invalid = "webfetch_invalid_url";
        let long = format!("https://{}.com/", "a".repeat(1990));
        let cases: Vec<(&str, Expected<'_>)> = vec![
            ("https://Example.COM", Ok("https://example.com/")),
            (
                "http://example.com/a b?q=1#f",
                Ok("https://example.com/a%20b?q=1#f"),
            ),
            ("http://example.com:443/x", Ok("https://example.com/x")),
            ("http://example.com:80/x", Ok("https://example.com/x")),
            (" https://docs.rs/serde ", Ok("https://docs.rs/serde")),
            (
                "ftp://example.com/",
                Err((
                    "WebFetch only supports http and https URLs",
                    "webfetch_unsupported_protocol",
                )),
            ),
            (
                "https://user:pw@example.com/",
                Err((
                    "WebFetch URLs must not include credentials",
                    "webfetch_credentials_in_url",
                )),
            ),
            (
                "https://localhost/x",
                Err(("WebFetch requires a public hostname", invalid)),
            ),
            (
                "https://a.localhost/",
                Err(("WebFetch requires a public hostname", invalid)),
            ),
            (
                "https://printer.local/",
                Err(("WebFetch requires a public hostname", invalid)),
            ),
            ("https://intranet/", Err(("Invalid URL", invalid))),
            ("https://127.0.0.1/", Ok("https://127.0.0.1/")),
            ("https://10.0.0.1/", Ok("https://10.0.0.1/")),
            ("https://[::1]/", Ok("https://[::1]/")),
            ("https://8.8.8.8/", Ok("https://8.8.8.8/")),
            ("not a url", Err(("Invalid URL: not a url", invalid))),
            (long.as_str(), Err(("URL is too long", invalid))),
            ("https://example.com./", Ok("https://example.com./")),
        ];
        for (input, expected) in cases {
            let answer = normalize_web_fetch_url(input);
            match (&answer, expected) {
                (Ok(url), Ok(href)) => assert_eq!(url.href(), href, "{input}"),
                (Err(error), Err((message, code))) => {
                    assert_eq!(error.message, message, "{input}");
                    assert_eq!(web_fetch_error_code(error), Some(code), "{input}");
                }
                _ => panic!("{input}: {answer:?}"),
            }
        }
    }

    /// Redirect rules, resolution and redaction (`redirect` and `redact` lines).
    #[test]
    fn redirects_follow_the_original_rules() {
        let url = |text: &str| Url::parse(text).unwrap();
        let cases = [
            ("https://example.com/a", "https://www.example.com/b", true),
            ("https://www.example.com/a", "https://example.com/b", true),
            ("https://example.com/a", "https://other.com/b", false),
            ("https://example.com/a", "http://example.com/b", false),
            ("https://example.com/a", "https://example.com:8443/b", false),
            ("https://example.com/a", "https://u:p@example.com/b", false),
            ("https://example.com/a", "https://127.0.0.1/b", false),
            ("https://example.com:443/a", "https://example.com/b", true),
        ];
        for (from, to, expected) in cases {
            assert_eq!(
                is_permitted_redirect(&url(from), &url(to)),
                expected,
                "{from} {to}"
            );
        }
        let base = url("https://example.com/a/b");
        assert_eq!(
            resolve_redirect_url("/next?x=1", &base).unwrap().href(),
            "https://example.com/next?x=1"
        );
        assert_eq!(
            resolve_redirect_url("../c", &base).unwrap().href(),
            "https://example.com/c"
        );
        assert_eq!(
            resolve_redirect_url("http://[bad", &url("https://example.com/"))
                .unwrap_err()
                .message,
            "Redirect Location is not a valid URL: http://[bad"
        );
        assert_eq!(
            redact_url_credentials(&url("https://u:p@example.com/x")),
            "https://example.com/x"
        );
    }
}
