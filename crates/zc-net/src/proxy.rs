//! Proxy configuration, `NO_PROXY` matching and the proxy handshakes.
//!
//! Ports the proxy half of `adapters/src/network/http-config.ts` (which proxy applies to a
//! request, and when `NO_PROXY` bypasses it) and replaces the `proxy-agent` family
//! (`http-proxy-agent`, `https-proxy-agent`, `socks-proxy-agent`) that ZCodium hands the
//! resolved proxy URL to.
//!
//! Differences from the TypeScript code:
//! - `NO_PROXY` also understands CIDR blocks (`10.0.0.0/8`, `fd00::/8`) and splits tokens on
//!   whitespace as well as commas (the services copy of the matcher already did).
//! - A domain token never suffix-matches an IP-literal host (`3.4` does not cover `1.2.3.4`).
//! - A port written in a bracketed IPv6 token (`[::1]:8080`) is honoured; the TypeScript code
//!   dropped it. A port written in a URL token is taken as written, even when it is the
//!   scheme's default port.
//! - A proxy that answers `CONNECT` with anything but `200` is an error here; `https-proxy-agent`
//!   handed that response to the HTTP machinery as if it were the origin's.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr};

use zc_rt::CancelToken;

use crate::error::{NetError, NetResult};
use crate::url::{Url, decode_uri_component};

// ---------------------------------------------------------------------------------------------
// base64 (used for Basic credentials here and for the WebSocket handshake in `ws.rs`)
// ---------------------------------------------------------------------------------------------

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding (RFC 4648 section 4).
pub(crate) fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = u32::from(chunk[0]) << 16 | u32::from(b1) << 8 | u32::from(b2);
        out.push(char::from(BASE64_ALPHABET[(n >> 18 & 63) as usize]));
        out.push(char::from(BASE64_ALPHABET[(n >> 12 & 63) as usize]));
        if chunk.len() > 1 {
            out.push(char::from(BASE64_ALPHABET[(n >> 6 & 63) as usize]));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(BASE64_ALPHABET[(n & 63) as usize]));
        } else {
            out.push('=');
        }
    }
    out
}

/// The value of a `Proxy-Authorization` / `Authorization` header for Basic credentials.
pub fn basic_auth_value(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        base64_encode(format!("{username}:{password}").as_bytes())
    )
}

// ---------------------------------------------------------------------------------------------
// NO_PROXY
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pattern {
    /// `*`: every host.
    Any,
    /// A domain: the host itself or any subdomain of it. Stored lower-case without a leading
    /// `*.` or `.` and without a trailing dot.
    Domain(String),
    /// One IP literal.
    Addr(IpAddr),
    /// A CIDR block.
    Cidr { net: IpAddr, prefix: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    pattern: Pattern,
    port: Option<u16>,
}

/// A parsed `NO_PROXY` list: the hosts a request may reach without the proxy.
///
/// Tokens are separated by commas or whitespace, compared case-insensitively:
/// `*` (everything), `example.com`, `.example.com` and `*.example.com` (the domain and its
/// subdomains), `host:port` (that port only), `http://host:port`, `[::1]` and `[::1]:8080`,
/// an IP literal, and a CIDR block such as `10.0.0.0/8`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoProxy {
    rules: Vec<Rule>,
}

/// Lower-cases a host and strips IPv6 brackets and one trailing dot (`normalizeNoProxyHost`).
pub(crate) fn normalize_host(raw: &str) -> String {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix('[').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix(']').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('.').unwrap_or(trimmed);
    trimmed.to_lowercase()
}

/// Splits `host[:port]` as `parseNoProxyToken` does: brackets win, a single colon separates a
/// port, several colons are an IPv6 literal without a port.
fn split_host_port(token: &str) -> Option<(String, Option<u16>)> {
    if let Some(inner) = token.strip_prefix('[') {
        let close = inner.find(']')?;
        let host = &inner[..close];
        let rest = &inner[close + 1..];
        let port = match rest.strip_prefix(':') {
            Some(text) if !text.is_empty() => Some(text.parse::<u16>().ok()?),
            _ => None,
        };
        return Some((normalize_host(host), port));
    }
    match token.rfind(':') {
        Some(at) if at > 0 && token.find(':') == Some(at) => {
            let text = &token[at + 1..];
            let port = if text.is_empty() {
                None
            } else {
                Some(text.parse::<u16>().ok()?)
            };
            Some((normalize_host(&token[..at]), port))
        }
        _ => Some((normalize_host(token), None)),
    }
}

fn parse_cidr(text: &str) -> Option<(IpAddr, u8)> {
    let (addr, prefix) = text.split_once('/')?;
    let net: IpAddr = addr.parse().ok()?;
    let prefix: u8 = prefix.parse().ok()?;
    let limit = if net.is_ipv4() { 32 } else { 128 };
    if prefix > limit {
        return None;
    }
    Some((net.to_canonical(), prefix))
}

fn parse_rule(raw: &str) -> Option<Rule> {
    let token = raw.trim().to_lowercase();
    if token.is_empty() {
        return None;
    }
    if token == "*" {
        return Some(Rule {
            pattern: Pattern::Any,
            port: None,
        });
    }
    let authority = match token.split_once("://") {
        Some((_, rest)) => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let authority = &rest[..end];
            authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host)
        }
        None => token.as_str(),
    };
    let (host, port) = split_host_port(authority)?;
    if host.is_empty() {
        return None;
    }
    if host == "*" {
        return Some(Rule {
            pattern: Pattern::Any,
            port: None,
        });
    }
    if host.contains('/') {
        let (net, prefix) = parse_cidr(&host)?;
        return Some(Rule {
            pattern: Pattern::Cidr { net, prefix },
            port,
        });
    }
    if let Ok(addr) = host.parse::<IpAddr>() {
        return Some(Rule {
            pattern: Pattern::Addr(addr.to_canonical()),
            port,
        });
    }
    let domain = host
        .strip_prefix("*.")
        .or_else(|| host.strip_prefix('.'))
        .unwrap_or(&host)
        .to_string();
    if domain.is_empty() {
        return None;
    }
    Some(Rule {
        pattern: Pattern::Domain(domain),
        port,
    })
}

fn cidr_contains(net: IpAddr, prefix: u8, addr: IpAddr) -> bool {
    match (net, addr) {
        (IpAddr::V4(net), IpAddr::V4(addr)) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
            u32::from(net) & mask == u32::from(addr) & mask
        }
        (IpAddr::V6(net), IpAddr::V6(addr)) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
            u128::from(net) & mask == u128::from(addr) & mask
        }
        _ => false,
    }
}

fn domain_covers(domain: &str, host: &str) -> bool {
    if host == domain {
        return true;
    }
    host.len() > domain.len()
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

impl NoProxy {
    /// Parses a `NO_PROXY` value. Tokens that cannot be understood are skipped, as the
    /// TypeScript matcher does.
    pub fn parse(list: &str) -> NoProxy {
        let rules = list
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(parse_rule)
            .collect();
        NoProxy { rules }
    }

    /// True when the list has no usable rule.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// True when a request to `host:port` must bypass the proxy. `port` is the effective port
    /// (the URL's own, else 80 for `http` and 443 for `https`).
    pub fn matches(&self, host: &str, port: u16) -> bool {
        let host = normalize_host(host);
        if host.is_empty() {
            return false;
        }
        let addr = host.parse::<IpAddr>().ok().map(|addr| addr.to_canonical());
        self.rules.iter().any(|rule| {
            if rule.port.is_some_and(|wanted| wanted != port) {
                return false;
            }
            match &rule.pattern {
                Pattern::Any => true,
                Pattern::Domain(domain) => addr.is_none() && domain_covers(domain, &host),
                Pattern::Addr(wanted) => addr == Some(*wanted),
                Pattern::Cidr { net, prefix } => {
                    addr.is_some_and(|addr| cidr_contains(*net, *prefix, addr))
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Proxy endpoints
// ---------------------------------------------------------------------------------------------

/// The kind of proxy a proxy URL names: the schemes `proxy-agent` accepts, without PAC scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyScheme {
    /// `http://`: plain HTTP to the proxy; `CONNECT` for `https` targets.
    Http,
    /// `https://`: TLS to the proxy first, then as `Http`.
    Https,
    /// `socks4://`: SOCKS4, the client resolves the target host.
    Socks4,
    /// `socks4a://`: SOCKS4a, the proxy resolves the target host.
    Socks4a,
    /// `socks5://`: SOCKS5, the client resolves the target host.
    Socks5,
    /// `socks5h://` and `socks://`: SOCKS5, the proxy resolves the target host.
    Socks5h,
}

impl ProxyScheme {
    fn from_name(name: &str) -> Option<ProxyScheme> {
        match name {
            "http" => Some(ProxyScheme::Http),
            "https" => Some(ProxyScheme::Https),
            "socks4" => Some(ProxyScheme::Socks4),
            "socks4a" => Some(ProxyScheme::Socks4a),
            "socks5" => Some(ProxyScheme::Socks5),
            "socks5h" | "socks" => Some(ProxyScheme::Socks5h),
            _ => None,
        }
    }

    /// The scheme as written in a proxy URL.
    pub fn name(self) -> &'static str {
        match self {
            ProxyScheme::Http => "http",
            ProxyScheme::Https => "https",
            ProxyScheme::Socks4 => "socks4",
            ProxyScheme::Socks4a => "socks4a",
            ProxyScheme::Socks5 => "socks5",
            ProxyScheme::Socks5h => "socks5h",
        }
    }

    /// The port used when the proxy URL has none.
    pub fn default_port(self) -> u16 {
        match self {
            ProxyScheme::Http => 80,
            ProxyScheme::Https => 443,
            _ => 1080,
        }
    }
}

/// One proxy server: where it listens, how to speak to it and the credentials for it.
#[derive(Clone, PartialEq, Eq)]
pub struct ProxyEndpoint {
    /// The protocol spoken to the proxy.
    pub scheme: ProxyScheme,
    /// The proxy's host name or IP literal (no brackets).
    pub host: String,
    /// The proxy's port.
    pub port: u16,
    /// The user name, percent-decoded.
    pub username: Option<String>,
    /// The password, percent-decoded.
    pub password: Option<String>,
}

impl fmt::Debug for ProxyEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyEndpoint")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username.as_ref().map(|_| "***"))
            .field("password", &self.password.as_ref().map(|_| "***"))
            .finish()
    }
}

impl fmt::Display for ProxyEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let host = format_host(&self.host);
        write!(f, "{}://", self.scheme.name())?;
        if self.username.is_some() || self.password.is_some() {
            f.write_str("***@")?;
        }
        write!(f, "{host}:{}", self.port)
    }
}

/// `host` as it appears in an authority: IPv6 literals in brackets.
fn format_host(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// `host:port` for a `CONNECT` request line or an error message.
fn format_authority(host: &str, port: u16) -> String {
    format!("{}:{port}", format_host(host.trim_matches(['[', ']'])))
}

/// The proxy URL without its credentials and without the content of its query, for error messages.
fn redact_userinfo(text: &str) -> String {
    crate::url::address_for_message(text)
}

/// True when `text` starts with `scheme://` (`/^[a-z][a-z0-9+.-]*:\/\//i`).
fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once("://") else {
        return false;
    };
    let mut chars = scheme.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

impl ProxyEndpoint {
    /// Parses a proxy URL the way `normalizeProxyUrl` and `ProxyAgent` treat it: a missing
    /// scheme means `http://`; the scheme picks the protocol; credentials are percent-decoded;
    /// the port defaults per scheme (80, 443, 1080).
    ///
    /// `NetError::InvalidUrl` when the text is not a URL (callers skip such a value, as the
    /// TypeScript code does); `NetError::Unsupported` when it is a URL that cannot be used
    /// (an unknown scheme, a malformed credential escape), which must fail the request.
    pub fn parse(text: &str) -> NetResult<ProxyEndpoint> {
        let trimmed = text.trim();
        let invalid = || NetError::InvalidUrl(redact_userinfo(trimmed));
        if trimmed.is_empty() {
            return Err(invalid());
        }
        let candidate = if has_scheme(trimmed) {
            trimmed.to_string()
        } else {
            format!("http://{trimmed}")
        };
        let url = Url::parse(&candidate).map_err(|_| invalid())?;
        let host = url
            .host_bare()
            .filter(|host| !host.is_empty())
            .ok_or_else(invalid)?;
        let Some(scheme) = ProxyScheme::from_name(url.scheme()) else {
            return Err(NetError::Unsupported(format!(
                "Unsupported protocol for proxy URL: {}",
                redact_userinfo(trimmed)
            )));
        };
        let rejected = || {
            NetError::Unsupported(format!(
                "Malformed credentials in proxy URL: {}",
                redact_userinfo(trimmed)
            ))
        };
        let decode = |part: &str| -> NetResult<Option<String>> {
            if part.is_empty() {
                return Ok(None);
            }
            decode_uri_component(part).map(Some).ok_or_else(rejected)
        };
        let username = decode(url.username())?;
        let password = decode(url.password())?;
        Ok(ProxyEndpoint {
            scheme,
            host: host.to_ascii_lowercase(),
            port: url.port().unwrap_or_else(|| scheme.default_port()),
            username,
            password,
        })
    }

    /// The credentials when either part is non-empty (`proxy.username || proxy.password`).
    pub fn credentials(&self) -> Option<(&str, &str)> {
        let user = self.username.as_deref().unwrap_or("");
        let pass = self.password.as_deref().unwrap_or("");
        if user.is_empty() && pass.is_empty() {
            None
        } else {
            Some((user, pass))
        }
    }

    /// The `Proxy-Authorization` header value (Basic) when there are credentials. Used for
    /// plain-HTTP proxying and for `CONNECT`.
    pub fn authorization(&self) -> Option<String> {
        self.credentials()
            .map(|(user, pass)| basic_auth_value(user, pass))
    }

    /// True when the connection to the proxy itself must be wrapped in TLS first.
    pub fn is_tls(&self) -> bool {
        self.scheme == ProxyScheme::Https
    }

    /// True when the client must resolve the target host itself and hand the proxy an IP
    /// address (`socks4`, `socks5`); false when the proxy resolves it.
    pub fn resolves_locally(&self) -> bool {
        matches!(self.scheme, ProxyScheme::Socks4 | ProxyScheme::Socks5)
    }

    /// True when a request needs a tunnel to its origin: always for SOCKS, for an HTTP proxy
    /// only when the target is TLS (`https`, `wss`). A plain-`http` target through an HTTP
    /// proxy is sent to the proxy as an absolute-form request with
    /// [`ProxyEndpoint::authorization`].
    pub fn needs_tunnel(&self, target_is_tls: bool) -> bool {
        match self.scheme {
            ProxyScheme::Http | ProxyScheme::Https => target_is_tls,
            _ => true,
        }
    }

    /// Runs the proxy protocol on `stream`, which is already connected to the proxy (and, for an
    /// `https://` proxy, already wrapped in TLS): `CONNECT host:port` for HTTP proxies, the
    /// SOCKS handshake otherwise. On `Ok` the stream is a transparent pipe to `host:port`.
    ///
    /// When [`ProxyEndpoint::resolves_locally`] is true, pass the resolved IP literal as `host`.
    pub fn tunnel<S: Read + Write>(
        &self,
        stream: &mut S,
        host: &str,
        port: u16,
        cancel: &CancelToken,
    ) -> NetResult<()> {
        cancel.check()?;
        match self.scheme {
            ProxyScheme::Http | ProxyScheme::Https => {
                http_connect(stream, host, port, self.authorization().as_deref(), cancel)
            }
            ProxyScheme::Socks5 | ProxyScheme::Socks5h => {
                socks5_connect(stream, host, port, self.credentials(), cancel)
            }
            ProxyScheme::Socks4 | ProxyScheme::Socks4a => {
                let user = self.username.as_deref().unwrap_or("");
                socks4_connect(stream, host, port, user, cancel)
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Which proxy applies to a request
// ---------------------------------------------------------------------------------------------

/// The settings key and environment names the TypeScript code reads.
const ENV_HTTP_PROXY: &str = "ZCODE_HTTP_PROXY";
const ENV_NO_PROXY: &str = "ZCODE_NO_PROXY";
const ENV_PASSTHROUGH: &str = "ZCODE_TOOL_ENV_PASSTHROUGH_JSON";
/// The user proxy variables a tool environment captured, in the order the web fetch tries them.
const CAPTURED_PROXY_KEYS: [&str; 6] = [
    "https_proxy",
    "HTTPS_PROXY",
    "http_proxy",
    "HTTP_PROXY",
    "all_proxy",
    "ALL_PROXY",
];

/// A proxy that was configured, with the place it came from. An endpoint that cannot be used is
/// kept with its message so that a request fails instead of silently going direct.
#[derive(Debug, Clone)]
struct Layer {
    source: String,
    endpoint: Result<ProxyEndpoint, String>,
}

impl Layer {
    /// `None` when `value` is empty or not a URL at all (the value is skipped).
    fn from_value(source: &str, value: Option<&str>) -> Option<Layer> {
        let value = value?.trim();
        if value.is_empty() {
            return None;
        }
        match ProxyEndpoint::parse(value) {
            Ok(endpoint) => Some(Layer {
                source: source.to_string(),
                endpoint: Ok(endpoint),
            }),
            Err(NetError::InvalidUrl(_)) => None,
            Err(other) => Some(Layer {
                source: source.to_string(),
                endpoint: Err(other.to_string()),
            }),
        }
    }

    fn decision(&self) -> NetResult<ProxyDecision<'_>> {
        match &self.endpoint {
            Ok(endpoint) => Ok(ProxyDecision::Proxy {
                endpoint,
                source: &self.source,
            }),
            Err(message) => Err(NetError::Unsupported(message.clone())),
        }
    }
}

/// What to do with one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyDecision<'a> {
    /// Connect to the origin directly; `no_proxy_matched` is true when `NO_PROXY` caused that.
    Direct {
        /// A `NO_PROXY` rule matched the request.
        no_proxy_matched: bool,
    },
    /// Go through this proxy.
    Proxy {
        /// The proxy to use.
        endpoint: &'a ProxyEndpoint,
        /// Where the setting came from (`network.httpProxy`, `env:ZCODE_HTTP_PROXY`, ...).
        source: &'a str,
    },
}

/// The proxy policy of a client: the explicit proxy and `NO_PROXY`, and optionally the proxy a
/// tool environment captured from the user's shell (the fallback of the web fetch tool).
///
/// Port of `resolveProxyForRequest` and `resolveWebFetchProxyForRequest`: an explicit
/// `NO_PROXY` match wins, then the explicit proxy, then (fallback only) the captured
/// `no_proxy` and the first captured proxy variable.
#[derive(Debug, Clone, Default)]
pub struct ProxyConfig {
    explicit: Option<Layer>,
    no_proxy: NoProxy,
    captured: Option<Layer>,
    captured_no_proxy: NoProxy,
    fallback: bool,
}

impl ProxyConfig {
    /// No proxy at all: every request goes direct.
    pub fn none() -> ProxyConfig {
        ProxyConfig::default()
    }

    /// The `network.httpProxy` and `network.noProxy` settings.
    pub fn from_settings(http_proxy: Option<&str>, no_proxy: Option<&str>) -> ProxyConfig {
        ProxyConfig::resolve(
            http_proxy,
            no_proxy,
            std::iter::empty::<(&str, &str)>(),
            false,
        )
    }

    /// The `ZCODE_HTTP_PROXY` and `ZCODE_NO_PROXY` variables of `env` (any iterator of name and
    /// value pairs: `std::env::vars()`, a map, a slice of tuples).
    pub fn from_env<I, K, V>(env: I) -> ProxyConfig
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        ProxyConfig::resolve(None, None, env, false)
    }

    /// Like [`ProxyConfig::from_env`] with the web fetch fallback to the proxy variables that a
    /// tool environment captured in `ZCODE_TOOL_ENV_PASSTHROUGH_JSON`.
    pub fn from_env_with_captured_user_proxy<I, K, V>(env: I) -> ProxyConfig
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        ProxyConfig::resolve(None, None, env, true)
    }

    /// The general form: settings win over the environment; `captured_user_proxy_fallback`
    /// switches on the web fetch fallback.
    pub fn resolve<I, K, V>(
        http_proxy: Option<&str>,
        no_proxy: Option<&str>,
        env: I,
        captured_user_proxy_fallback: bool,
    ) -> ProxyConfig
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let (mut env_proxy, mut env_no_proxy, mut passthrough) = (None, None, None);
        for (name, value) in env {
            match name.as_ref() {
                ENV_HTTP_PROXY => env_proxy = Some(value.as_ref().to_string()),
                ENV_NO_PROXY => env_no_proxy = Some(value.as_ref().to_string()),
                ENV_PASSTHROUGH => passthrough = Some(value.as_ref().to_string()),
                _ => {}
            }
        }
        let non_empty = |text: Option<&str>| {
            text.map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let explicit_no_proxy = non_empty(no_proxy).or_else(|| non_empty(env_no_proxy.as_deref()));
        let explicit = Layer::from_value("network.httpProxy", http_proxy)
            .or_else(|| Layer::from_value(&format!("env:{ENV_HTTP_PROXY}"), env_proxy.as_deref()));
        let mut config = ProxyConfig {
            explicit,
            no_proxy: NoProxy::parse(explicit_no_proxy.as_deref().unwrap_or("")),
            fallback: captured_user_proxy_fallback,
            ..ProxyConfig::default()
        };
        if captured_user_proxy_fallback {
            let captured = read_passthrough(passthrough.as_deref());
            let lookup = |key: &str| {
                captured
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.as_str())
            };
            let no_proxy = non_empty(lookup("no_proxy")).or_else(|| non_empty(lookup("NO_PROXY")));
            config.captured_no_proxy = NoProxy::parse(no_proxy.as_deref().unwrap_or(""));
            config.captured = CAPTURED_PROXY_KEYS.iter().find_map(|key| {
                let source = format!("env:{ENV_PASSTHROUGH}.{key}");
                Layer::from_value(&source, lookup(key))
            });
        }
        config
    }

    /// True when some proxy could apply to a request.
    pub fn is_configured(&self) -> bool {
        self.explicit.is_some() || (self.fallback && self.captured.is_some())
    }

    /// [`ProxyConfig::decide`] for a parsed URL.
    pub fn for_url(&self, url: &Url) -> NetResult<ProxyDecision<'_>> {
        self.decide(url.scheme(), url.host_bare().unwrap_or(""), url.port())
    }

    /// Chooses the route of a request to `scheme://host:port`. `port` is the URL's own port, if
    /// it has one. `ws` and `wss` count as `http` and `https`; any other scheme goes direct.
    ///
    /// `Err(Unsupported)` when the proxy that applies cannot be used (an unknown scheme such as
    /// `ftp://`): the request must fail, never fall back to a direct connection.
    pub fn decide(
        &self,
        scheme: &str,
        host: &str,
        port: Option<u16>,
    ) -> NetResult<ProxyDecision<'_>> {
        let default_port = match scheme.to_ascii_lowercase().as_str() {
            "http" | "ws" => 80,
            "https" | "wss" => 443,
            _ => {
                return Ok(ProxyDecision::Direct {
                    no_proxy_matched: false,
                });
            }
        };
        let port = port.unwrap_or(default_port);
        if self.no_proxy.matches(host, port) {
            return Ok(ProxyDecision::Direct {
                no_proxy_matched: true,
            });
        }
        if let Some(layer) = &self.explicit {
            return layer.decision();
        }
        if self.fallback {
            if self.captured_no_proxy.matches(host, port) {
                return Ok(ProxyDecision::Direct {
                    no_proxy_matched: true,
                });
            }
            if let Some(layer) = &self.captured {
                return layer.decision();
            }
        }
        Ok(ProxyDecision::Direct {
            no_proxy_matched: false,
        })
    }
}

/// The string entries of the `ZCODE_TOOL_ENV_PASSTHROUGH_JSON` object
/// (`readZCodeToolEnvPassthroughEnv`).
/// Anything that is not a JSON object yields nothing.
fn read_passthrough(raw: Option<&str>) -> Vec<(String, String)> {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    map.into_iter()
        .filter_map(|(key, value)| match value {
            serde_json::Value::String(text) => Some((key, text)),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Handshakes
// ---------------------------------------------------------------------------------------------

/// The largest `CONNECT` response head that is accepted.
const MAX_CONNECT_HEAD: usize = 16 * 1024;

fn eof_error(cancel: &CancelToken) -> NetError {
    NetError::from_io_checked(
        io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the proxy closed the connection during the handshake",
        ),
        cancel,
    )
}

fn send<S: Write>(stream: &mut S, bytes: &[u8], cancel: &CancelToken) -> NetResult<()> {
    stream
        .write_all(bytes)
        .and_then(|()| stream.flush())
        .map_err(|err| NetError::from_io_checked(err, cancel))
}

fn receive_exact<S: Read>(stream: &mut S, buf: &mut [u8], cancel: &CancelToken) -> NetResult<()> {
    let mut filled = 0;
    while filled < buf.len() {
        match stream.read(&mut buf[filled..]) {
            Ok(0) => return Err(eof_error(cancel)),
            Ok(count) => filled += count,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(NetError::from_io_checked(err, cancel)),
        }
    }
    cancel.check()?;
    Ok(())
}

/// Reads one byte at a time up to the blank line, so that no byte of the tunnelled stream is
/// consumed.
fn receive_head<S: Read>(stream: &mut S, cancel: &CancelToken) -> NetResult<Vec<u8>> {
    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => return Err(eof_error(cancel)),
            Ok(_) => head.push(byte[0]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(NetError::from_io_checked(err, cancel)),
        }
        if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") {
            return Ok(head);
        }
        if head.len() > MAX_CONNECT_HEAD {
            return Err(NetError::Protocol(format!(
                "the proxy's CONNECT response head exceeds {MAX_CONNECT_HEAD} bytes"
            )));
        }
    }
}

fn parse_status_line(head: &[u8]) -> NetResult<(u16, String)> {
    let line_end = head.iter().position(|&b| b == b'\n').unwrap_or(head.len());
    let line = String::from_utf8_lossy(&head[..line_end]);
    let line = line.trim_end_matches('\r');
    let bad = || NetError::Protocol(format!("the proxy sent a malformed status line: {line:?}"));
    let rest = line.strip_prefix("HTTP/1.").ok_or_else(bad)?;
    let rest = rest.get(1..).ok_or_else(bad)?;
    let rest = rest.strip_prefix(' ').ok_or_else(bad)?;
    let (code, reason) = rest.split_once(' ').unwrap_or((rest, ""));
    let status = match code.len() == 3 {
        true => code.parse::<u16>().map_err(|_| bad())?,
        false => return Err(bad()),
    };
    Ok((status, reason.trim().to_string()))
}

fn check_authority_text(host: &str) -> NetResult<()> {
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(NetError::InvalidUrl(format!(
            "invalid proxy target host: {host:?}"
        )));
    }
    Ok(())
}

/// Opens a tunnel with an HTTP `CONNECT` (as `https-proxy-agent` does): `authorization` is the
/// full `Proxy-Authorization` value. Any `2xx` answer opens the tunnel; any other status is
/// `NetError::Status` with the proxy's reason phrase.
pub fn http_connect<S: Read + Write>(
    stream: &mut S,
    host: &str,
    port: u16,
    authorization: Option<&str>,
    cancel: &CancelToken,
) -> NetResult<()> {
    check_authority_text(host)?;
    let authority = format_authority(host, port);
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(value) = authorization {
        if value.chars().any(char::is_control) {
            return Err(NetError::Protocol(
                "invalid Proxy-Authorization value".to_string(),
            ));
        }
        request.push_str(&format!("Proxy-Authorization: {value}\r\n"));
    }
    request.push_str("Proxy-Connection: Keep-Alive\r\n\r\n");
    send(stream, request.as_bytes(), cancel)?;
    let head = receive_head(stream, cancel)?;
    let (status, reason) = parse_status_line(&head)?;
    if (200..300).contains(&status) {
        return Ok(());
    }
    Err(NetError::Status {
        status,
        status_text: reason,
    })
}

fn socks_refusal(version: &str, code: u8, target: &str) -> NetError {
    let connect = |errno: i32| NetError::Connect {
        target: target.to_string(),
        source: io::Error::from_raw_os_error(errno),
    };
    match code {
        3 => connect(libc::ENETUNREACH),
        4 => connect(libc::EHOSTUNREACH),
        5 => connect(libc::ECONNREFUSED),
        6 => connect(libc::ETIMEDOUT),
        1 => NetError::Protocol(format!("{version} proxy reported a general failure")),
        2 => NetError::Protocol(format!(
            "{version} proxy: connection not allowed by ruleset"
        )),
        7 => NetError::Unsupported(format!("{version} proxy does not support CONNECT")),
        8 => NetError::Unsupported(format!("{version} proxy does not support the address type")),
        other => NetError::Protocol(format!("{version} proxy replied with status {other:#x}")),
    }
}

/// SOCKS5 (RFC 1928) with no authentication or user name and password (RFC 1929). An IP
/// literal `host` is sent as an address, anything else as a domain name for the proxy to resolve.
pub fn socks5_connect<S: Read + Write>(
    stream: &mut S,
    host: &str,
    port: u16,
    credentials: Option<(&str, &str)>,
    cancel: &CancelToken,
) -> NetResult<()> {
    let target = format_authority(host, port);
    let bare = host.trim_matches(['[', ']']);
    let address: Option<IpAddr> = bare.parse().ok();
    if address.is_none() && (bare.is_empty() || bare.len() > 255) {
        return Err(NetError::InvalidUrl(format!(
            "invalid SOCKS5 target host: {host:?}"
        )));
    }
    let hello: &[u8] = if credentials.is_some() {
        &[5, 2, 0x00, 0x02]
    } else {
        &[5, 1, 0x00]
    };
    send(stream, hello, cancel)?;
    let mut choice = [0u8; 2];
    receive_exact(stream, &mut choice, cancel)?;
    if choice[0] != 5 {
        return Err(NetError::Protocol(format!(
            "the SOCKS5 proxy answered with protocol version {}",
            choice[0]
        )));
    }
    match choice[1] {
        0x00 => {}
        0x02 => {
            let Some((user, pass)) = credentials else {
                return Err(NetError::Protocol(
                    "the SOCKS5 proxy requires a user name and password".to_string(),
                ));
            };
            if user.len() > 255 || pass.len() > 255 {
                return Err(NetError::Protocol(
                    "SOCKS5 user name or password is longer than 255 bytes".to_string(),
                ));
            }
            let mut auth = vec![1, user.len() as u8];
            auth.extend_from_slice(user.as_bytes());
            auth.push(pass.len() as u8);
            auth.extend_from_slice(pass.as_bytes());
            send(stream, &auth, cancel)?;
            let mut verdict = [0u8; 2];
            receive_exact(stream, &mut verdict, cancel)?;
            if verdict[1] != 0 {
                return Err(NetError::Protocol(
                    "SOCKS5 authentication failed: wrong user name or password".to_string(),
                ));
            }
        }
        0xFF => {
            return Err(NetError::Protocol(
                "the SOCKS5 proxy accepts none of the offered authentication methods".to_string(),
            ));
        }
        other => {
            return Err(NetError::Protocol(format!(
                "the SOCKS5 proxy chose the unsupported authentication method {other:#x}"
            )));
        }
    }
    let mut request = vec![5, 1, 0];
    match address {
        Some(IpAddr::V4(v4)) => {
            request.push(1);
            request.extend_from_slice(&v4.octets());
        }
        Some(IpAddr::V6(v6)) => {
            request.push(4);
            request.extend_from_slice(&v6.octets());
        }
        None => {
            request.push(3);
            request.push(bare.len() as u8);
            request.extend_from_slice(bare.as_bytes());
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    send(stream, &request, cancel)?;
    let mut reply = [0u8; 4];
    receive_exact(stream, &mut reply, cancel)?;
    if reply[0] != 5 {
        return Err(NetError::Protocol(format!(
            "the SOCKS5 proxy answered with protocol version {}",
            reply[0]
        )));
    }
    if reply[1] != 0 {
        return Err(socks_refusal("SOCKS5", reply[1], &target));
    }
    let bound = match reply[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut len = [0u8; 1];
            receive_exact(stream, &mut len, cancel)?;
            usize::from(len[0])
        }
        other => {
            return Err(NetError::Protocol(format!(
                "the SOCKS5 proxy replied with the unknown address type {other}"
            )));
        }
    };
    let mut skipped = vec![0u8; bound + 2];
    receive_exact(stream, &mut skipped, cancel)
}

/// SOCKS4 and SOCKS4a. An IPv4 `host` is sent as an address; any other host is sent as a name
/// for the proxy to resolve (SOCKS4a), which plain SOCKS4 proxies cannot do.
pub fn socks4_connect<S: Read + Write>(
    stream: &mut S,
    host: &str,
    port: u16,
    user_id: &str,
    cancel: &CancelToken,
) -> NetResult<()> {
    let target = format_authority(host, port);
    let bare = host.trim_matches(['[', ']']);
    if user_id.as_bytes().contains(&0) || bare.as_bytes().contains(&0) || bare.is_empty() {
        return Err(NetError::InvalidUrl(format!(
            "invalid SOCKS4 request for {target}"
        )));
    }
    let mut request = vec![4, 1];
    request.extend_from_slice(&port.to_be_bytes());
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            request.extend_from_slice(&v4.octets());
            request.extend_from_slice(user_id.as_bytes());
            request.push(0);
        }
        Ok(IpAddr::V6(_)) => {
            return Err(NetError::Unsupported(
                "SOCKS4 cannot reach an IPv6 address".to_string(),
            ));
        }
        Err(_) => {
            request.extend_from_slice(&Ipv4Addr::new(0, 0, 0, 1).octets());
            request.extend_from_slice(user_id.as_bytes());
            request.push(0);
            request.extend_from_slice(bare.as_bytes());
            request.push(0);
        }
    }
    send(stream, &request, cancel)?;
    let mut reply = [0u8; 8];
    receive_exact(stream, &mut reply, cancel)?;
    match reply[1] {
        0x5A => Ok(()),
        0x5B => Err(NetError::Protocol(
            "the SOCKS4 request was rejected or failed".to_string(),
        )),
        0x5C => Err(NetError::Protocol(
            "the SOCKS4 proxy could not reach the identd of this client".to_string(),
        )),
        0x5D => Err(NetError::Protocol(
            "the SOCKS4 proxy's identd check did not match the user id".to_string(),
        )),
        other => Err(NetError::Protocol(format!(
            "the SOCKS4 proxy replied with status {other:#x}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_rfc_4648_vectors() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), coded);
        }
        assert_eq!(base64_encode(&[0xfb, 0xff, 0xfe]), "+//+");
        assert_eq!(
            basic_auth_value("Aladdin", "open sesame"),
            "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
    }

    fn bypass(list: &str, host: &str, port: u16) -> bool {
        NoProxy::parse(list).matches(host, port)
    }

    #[test]
    fn star_matches_everything_and_empty_matches_nothing() {
        assert!(bypass("*", "example.com", 443));
        assert!(bypass("a.test, *", "10.0.0.1", 80));
        assert!(!bypass("", "example.com", 80));
        assert!(!bypass(" , ,, ", "example.com", 80));
        assert!(NoProxy::parse("").is_empty());
        assert!(!bypass("*", "", 80));
    }

    #[test]
    fn plain_domains_cover_themselves_and_subdomains_only() {
        let list = "example.com";
        assert!(bypass(list, "example.com", 80));
        assert!(bypass(list, "www.example.com", 443));
        assert!(bypass(list, "a.b.example.com", 443));
        assert!(!bypass(list, "notexample.com", 80));
        assert!(!bypass(list, "example.com.evil.test", 80));
        assert!(!bypass(list, "com", 80));
    }

    #[test]
    fn leading_dot_and_star_dot_are_the_same_as_the_plain_domain() {
        for list in [".example.com", "*.example.com"] {
            assert!(bypass(list, "example.com", 80), "{list}");
            assert!(bypass(list, "www.example.com", 80), "{list}");
            assert!(!bypass(list, "badexample.com", 80), "{list}");
        }
    }

    #[test]
    fn matching_ignores_case_and_a_trailing_dot() {
        assert!(bypass("EXAMPLE.Com", "WWW.example.COM", 80));
        assert!(bypass("example.com", "example.com.", 80));
        assert!(bypass("example.com.", "example.com", 80));
        assert!(bypass("LocalHost", "localhost", 80));
    }

    #[test]
    fn ports_restrict_a_rule_and_default_ports_are_the_callers_business() {
        let list = "example.com:8080";
        assert!(bypass(list, "example.com", 8080));
        assert!(bypass(list, "api.example.com", 8080));
        assert!(!bypass(list, "example.com", 80));
        assert!(!bypass(list, "example.com", 443));
        assert!(bypass("example.com:443", "example.com", 443));
        assert!(bypass("example.com:", "example.com", 1234));
        assert!(!bypass("example.com:notaport", "example.com", 80));
        assert!(!bypass("example.com:99999", "example.com", 80));
    }

    #[test]
    fn url_shaped_tokens_use_their_host_and_port() {
        assert!(bypass("https://example.com", "example.com", 443));
        assert!(bypass("https://example.com/", "www.example.com", 1));
        assert!(bypass(
            "http://example.com:8080/path?x=1",
            "example.com",
            8080
        ));
        assert!(!bypass("http://example.com:8080", "example.com", 80));
        assert!(bypass("http://user:pw@example.com", "example.com", 80));
        assert!(!bypass("http://", "example.com", 80));
    }

    #[test]
    fn ip_literals_match_exactly_and_never_by_suffix() {
        assert!(bypass("127.0.0.1", "127.0.0.1", 80));
        assert!(!bypass("127.0.0.1", "127.0.0.2", 80));
        assert!(!bypass("3.4", "1.2.3.4", 80));
        assert!(!bypass(".0.1", "127.0.0.1", 80));
        assert!(bypass("::1", "::1", 80));
        assert!(bypass("[::1]", "::1", 80));
        assert!(bypass("[::1]", "[::1]", 80));
        assert!(bypass("[::1]:8080", "::1", 8080));
        assert!(!bypass("[::1]:8080", "::1", 80));
        assert!(bypass("FD00::1", "fd00:0:0:0:0:0:0:1", 80));
        assert!(bypass("10.0.0.1", "::ffff:10.0.0.1", 80));
        assert!(!bypass("localhost", "127.0.0.1", 80));
    }

    #[test]
    fn cidr_blocks_cover_their_addresses() {
        let list = "10.0.0.0/8,192.168.1.0/24, 172.16.0.0/12 fd00::/8";
        assert!(bypass(list, "10.200.3.4", 80));
        assert!(bypass(list, "192.168.1.77", 443));
        assert!(!bypass(list, "192.168.2.1", 443));
        assert!(bypass(list, "172.31.255.255", 80));
        assert!(!bypass(list, "172.32.0.1", 80));
        assert!(bypass(list, "fd12:3456::1", 80));
        assert!(!bypass(list, "fe80::1", 80));
        assert!(!bypass(list, "example.com", 80));
        assert!(bypass("0.0.0.0/0", "8.8.8.8", 80));
        assert!(!bypass("0.0.0.0/0", "2001:db8::1", 80));
        assert!(bypass("::/0", "2001:db8::1", 80));
        assert!(bypass("1.2.3.4/32", "1.2.3.4", 80));
        assert!(!bypass("1.2.3.4/32", "1.2.3.5", 80));
        assert!(bypass("10.0.0.0/8:8080", "10.1.1.1", 8080));
        assert!(!bypass("10.0.0.0/8:8080", "10.1.1.1", 80));
        assert!(bypass("10.0.0.0/8", "::ffff:10.1.1.1", 80));
    }

    #[test]
    fn malformed_tokens_are_skipped_without_hiding_good_ones() {
        assert!(!bypass("10.0.0.0/33", "10.0.0.1", 80));
        assert!(!bypass("10.0.0.0/x", "10.0.0.1", 80));
        assert!(!bypass("/8", "10.0.0.1", 80));
        assert!(!bypass("[::1", "::1", 80));
        assert!(bypass("10.0.0.0/33,example.com", "example.com", 80));
        assert!(!bypass(".", "example.com", 80));
        assert!(!bypass("*.*", "example.com", 80));
    }

    #[test]
    fn separators_may_be_commas_spaces_tabs_or_newlines() {
        let list = "a.test,b.test c.test\td.test\ne.test";
        for host in ["a.test", "b.test", "c.test", "d.test", "e.test"] {
            assert!(bypass(list, host, 80), "{host}");
        }
        assert!(!bypass(list, "f.test", 80));
    }

    // ---- proxy URLs ----

    fn endpoint(text: &str) -> ProxyEndpoint {
        ProxyEndpoint::parse(text).expect("a usable proxy URL")
    }

    #[test]
    fn proxy_urls_default_to_http_and_per_scheme_ports() {
        let bare = endpoint("proxy.example:8080");
        assert_eq!(
            (bare.scheme, bare.host.as_str(), bare.port),
            (ProxyScheme::Http, "proxy.example", 8080)
        );
        assert_eq!(endpoint("http://p").port, 80);
        assert_eq!(endpoint("https://p").port, 443);
        assert_eq!(endpoint("socks5://p").port, 1080);
        assert_eq!(
            endpoint("  HTTP://Proxy.Example/path?x#y ").host,
            "proxy.example"
        );
        assert_eq!(endpoint("socks://p").scheme, ProxyScheme::Socks5h);
        assert_eq!(endpoint("socks5h://p").scheme, ProxyScheme::Socks5h);
        assert_eq!(endpoint("socks4a://p").scheme, ProxyScheme::Socks4a);
        assert_eq!(endpoint("socks4://p").scheme, ProxyScheme::Socks4);
        let v6 = endpoint("http://[::1]:3128");
        assert_eq!((v6.host.as_str(), v6.port), ("::1", 3128));
        assert_eq!(endpoint("http://[::1]").port, 80);
        assert_eq!(endpoint("http://p:").port, 80);
    }

    #[test]
    fn proxy_url_credentials_are_percent_decoded_and_never_printed() {
        let with = endpoint("http://us%40er:p%3Ass%20w@proxy:3128");
        assert_eq!(with.credentials(), Some(("us@er", "p:ss w")));
        assert_eq!(
            with.authorization().as_deref(),
            Some("Basic dXNAZXI6cDpzcyB3")
        );
        assert!(!format!("{with:?}").contains("p:ss w"));
        assert!(!format!("{with}").contains("us@er"));
        assert_eq!(format!("{with}"), "http://***@proxy:3128");
        assert_eq!(endpoint("http://u@p").credentials(), Some(("u", "")));
        assert_eq!(endpoint("http://:pw@p").credentials(), Some(("", "pw")));
        assert_eq!(endpoint("http://@p").credentials(), None);
        assert_eq!(endpoint("http://p").authorization(), None);
    }

    #[test]
    fn the_refusal_of_a_proxy_url_holds_no_secret() {
        let mut leaks = Vec::new();
        for (address, case) in [
            (
                "ftp://invented-user:invented-password@proxy:21/?key=invented-query",
                "an unknown scheme",
            ),
            (
                "ftp://invented-user:12/invented-password@proxy/?key=invented-query",
                "a slash in the password",
            ),
            (
                "http://invented-user:%zzinvented-password@proxy/?key=invented-query",
                "a malformed escape",
            ),
            (
                "http://invented-user:x/invented-password@proxy/?key=invented-query",
                "not a URL",
            ),
        ] {
            let text = ProxyEndpoint::parse(address)
                .expect_err("refused")
                .to_string();
            for (secret, what) in [
                ("invented-user", "the user name"),
                ("invented-password", "the password"),
                ("invented-query", "the content of the query"),
            ] {
                if text.contains(secret) {
                    leaks.push(format!("{case}: the text holds {what}"));
                }
            }
        }
        assert!(leaks.is_empty(), "{leaks:#?}");
    }

    #[test]
    fn the_debug_text_of_an_endpoint_masks_the_user_name_and_the_password() {
        let with = endpoint("http://invented-user:invented-password@proxy:3128");
        let text = format!("{with:?}");
        assert!(
            !text.contains("invented-user"),
            "the text holds the user name"
        );
        assert!(
            !text.contains("invented-password"),
            "the text holds the password"
        );
        assert!(
            text.contains(r#"username: Some("***"), password: Some("***")"#),
            "the text does not say that both are present"
        );
        assert!(format!("{:?}", endpoint("http://p")).contains("username: None, password: None"));
    }

    #[test]
    fn proxy_urls_that_are_not_urls_are_invalid_and_odd_schemes_unsupported() {
        for text in [
            "",
            "   ",
            "http://",
            "http://:80",
            "://x",
            "http://host:abc",
            "http://host:99999",
            "http://[::1",
            "http://[nope]:80",
            "http://a b",
            "http://::1",
            "http://h\u{7}x",
        ] {
            assert!(
                matches!(ProxyEndpoint::parse(text), Err(NetError::InvalidUrl(_))),
                "{text:?}"
            );
        }
        for text in ["ftp://proxy:21", "pac+http://x/proxy.pac", "http://u:%zz@p"] {
            assert!(
                matches!(ProxyEndpoint::parse(text), Err(NetError::Unsupported(_))),
                "{text:?}"
            );
        }
        let err = ProxyEndpoint::parse("ftp://user:secret@proxy").expect_err("unsupported");
        assert!(!err.to_string().contains("secret"), "{err}");
        let err = ProxyEndpoint::parse("http://user:secret@").expect_err("invalid");
        assert!(!err.to_string().contains("secret"), "{err}");
    }

    #[test]
    fn tunnel_rules_follow_the_scheme() {
        assert!(!endpoint("http://p").needs_tunnel(false));
        assert!(endpoint("http://p").needs_tunnel(true));
        assert!(endpoint("https://p").needs_tunnel(true));
        assert!(endpoint("https://p").is_tls());
        assert!(!endpoint("http://p").is_tls());
        assert!(endpoint("socks5://p").needs_tunnel(false));
        assert!(endpoint("socks5://p").resolves_locally());
        assert!(endpoint("socks4://p").resolves_locally());
        assert!(!endpoint("socks5h://p").resolves_locally());
        assert!(!endpoint("socks4a://p").resolves_locally());
    }

    // ---- which proxy applies ----

    fn route<'a>(config: &'a ProxyConfig, url: (&str, &str, Option<u16>)) -> ProxyDecision<'a> {
        config.decide(url.0, url.1, url.2).expect("a decision")
    }

    fn proxied(decision: &ProxyDecision<'_>) -> Option<(String, u16, String)> {
        match decision {
            ProxyDecision::Proxy { endpoint, source } => {
                Some((endpoint.host.clone(), endpoint.port, (*source).to_string()))
            }
            ProxyDecision::Direct { .. } => None,
        }
    }

    #[test]
    fn settings_proxy_applies_unless_no_proxy_matches() {
        let config = ProxyConfig::from_settings(
            Some("proxy:3128"),
            Some("localhost, .corp.test,10.0.0.0/8"),
        );
        assert!(config.is_configured());
        let chosen = route(&config, ("https", "api.example.com", None));
        assert_eq!(
            proxied(&chosen),
            Some(("proxy".into(), 3128, "network.httpProxy".into()))
        );
        for host in ["localhost", "svc.corp.test", "10.1.2.3"] {
            assert_eq!(
                route(&config, ("http", host, None)),
                ProxyDecision::Direct {
                    no_proxy_matched: true
                },
                "{host}"
            );
        }
        assert_eq!(
            route(&config, ("ftp", "api.example.com", None)),
            ProxyDecision::Direct {
                no_proxy_matched: false
            }
        );
        assert_eq!(
            route(&config, ("file", "", None)),
            ProxyDecision::Direct {
                no_proxy_matched: false
            }
        );
    }

    #[test]
    fn default_ports_come_from_the_scheme_and_websockets_count_as_http() {
        let config = ProxyConfig::from_settings(Some("proxy"), Some("example.com:443"));
        assert!(matches!(
            route(&config, ("https", "example.com", None)),
            ProxyDecision::Direct { .. }
        ));
        assert!(matches!(
            route(&config, ("wss", "example.com", None)),
            ProxyDecision::Direct { .. }
        ));
        assert!(matches!(
            route(&config, ("http", "example.com", None)),
            ProxyDecision::Proxy { .. }
        ));
        assert!(matches!(
            route(&config, ("ws", "example.com", None)),
            ProxyDecision::Proxy { .. }
        ));
        assert!(matches!(
            route(&config, ("http", "example.com", Some(443))),
            ProxyDecision::Direct { .. }
        ));
        assert!(matches!(
            route(&config, ("HTTPS", "EXAMPLE.com", Some(443))),
            ProxyDecision::Direct { .. }
        ));
    }

    #[test]
    fn environment_names_are_the_zcode_ones_and_settings_win() {
        let env = [
            ("ZCODE_HTTP_PROXY", "env-proxy:1"),
            ("ZCODE_NO_PROXY", "skip.test"),
            ("HTTP_PROXY", "ignored:2"),
            ("NO_PROXY", "*"),
        ];
        let config = ProxyConfig::from_env(env);
        let chosen = route(&config, ("http", "a.test", None));
        assert_eq!(
            proxied(&chosen),
            Some(("env-proxy".into(), 1, "env:ZCODE_HTTP_PROXY".into()))
        );
        assert!(matches!(
            route(&config, ("http", "skip.test", None)),
            ProxyDecision::Direct {
                no_proxy_matched: true
            }
        ));
        let config = ProxyConfig::resolve(Some("set:3"), Some("other.test"), env, false);
        let chosen = route(&config, ("http", "skip.test", None));
        assert_eq!(
            proxied(&chosen),
            Some(("set".into(), 3, "network.httpProxy".into()))
        );
        let config = ProxyConfig::resolve(Some("http://"), None, env, false);
        let chosen = route(&config, ("http", "a.test", None));
        assert_eq!(
            proxied(&chosen).map(|found| found.0),
            Some("env-proxy".into()),
            "invalid setting is skipped"
        );
        assert!(!ProxyConfig::from_env([("HTTP_PROXY", "x:1")]).is_configured());
        assert!(!ProxyConfig::none().is_configured());
        assert!(!ProxyConfig::from_env([("ZCODE_HTTP_PROXY", "   ")]).is_configured());
    }

    #[test]
    fn the_captured_user_proxy_is_a_fallback_only_for_the_web_fetch_form() {
        let passthrough = concat!(
            r#"{"HTTP_PROXY":"http-up:1","https_proxy":"https-low:2","ALL_PROXY":"all:3","#,
            r#""no_proxy":"intra.test","NO_PROXY":"upper.test","OTHER":5}"#
        );
        let env = [("ZCODE_TOOL_ENV_PASSTHROUGH_JSON", passthrough)];
        let plain = ProxyConfig::from_env(env);
        assert!(!plain.is_configured());
        assert!(matches!(
            route(&plain, ("http", "a.test", None)),
            ProxyDecision::Direct {
                no_proxy_matched: false
            }
        ));
        let web = ProxyConfig::from_env_with_captured_user_proxy(env);
        let chosen = route(&web, ("https", "a.test", None));
        assert_eq!(
            proxied(&chosen),
            Some((
                "https-low".into(),
                2,
                "env:ZCODE_TOOL_ENV_PASSTHROUGH_JSON.https_proxy".into()
            ))
        );
        assert!(matches!(
            route(&web, ("https", "x.intra.test", None)),
            ProxyDecision::Direct {
                no_proxy_matched: true
            }
        ));
        assert!(matches!(
            route(&web, ("https", "upper.test", None)),
            ProxyDecision::Proxy { .. }
        ));
        let both = [
            ("ZCODE_HTTP_PROXY", "explicit:9"),
            ("ZCODE_TOOL_ENV_PASSTHROUGH_JSON", passthrough),
        ];
        let web = ProxyConfig::from_env_with_captured_user_proxy(both);
        assert_eq!(
            proxied(&route(&web, ("https", "a.test", None))).map(|found| found.0),
            Some("explicit".into())
        );
        let only_upper = r#"{"NO_PROXY":"upper.test","HTTP_PROXY":"http-up:1"}"#;
        let web = ProxyConfig::from_env_with_captured_user_proxy([(
            "ZCODE_TOOL_ENV_PASSTHROUGH_JSON",
            only_upper,
        )]);
        assert!(matches!(
            route(&web, ("http", "upper.test", None)),
            ProxyDecision::Direct {
                no_proxy_matched: true
            }
        ));
        assert_eq!(
            proxied(&route(&web, ("http", "a.test", None))).map(|found| found.0),
            Some("http-up".into())
        );
        for broken in ["", "not json", "[1,2]", "null", r#"{"HTTP_PROXY":7}"#] {
            let web = ProxyConfig::from_env_with_captured_user_proxy([(
                "ZCODE_TOOL_ENV_PASSTHROUGH_JSON",
                broken,
            )]);
            assert!(!web.is_configured(), "{broken:?}");
        }
    }

    #[test]
    fn an_unusable_proxy_fails_the_request_instead_of_going_direct() {
        let config = ProxyConfig::from_settings(Some("ftp://proxy"), Some("local.test"));
        assert!(config.is_configured());
        let err = config
            .decide("https", "a.test", None)
            .expect_err("must fail closed");
        assert!(matches!(err, NetError::Unsupported(_)), "{err}");
        assert!(
            err.to_string()
                .contains("Unsupported protocol for proxy URL")
        );
        assert!(matches!(
            config.decide("https", "local.test", None),
            Ok(ProxyDecision::Direct {
                no_proxy_matched: true
            })
        ));
    }

    // ---- handshakes over a scripted stream ----

    struct Script {
        input: io::Cursor<Vec<u8>>,
        written: Vec<u8>,
    }

    impl Script {
        fn new(reply: &[u8]) -> Script {
            Script {
                input: io::Cursor::new(reply.to_vec()),
                written: Vec::new(),
            }
        }

        fn unread(&mut self) -> Vec<u8> {
            let mut rest = Vec::new();
            self.input.read_to_end(&mut rest).expect("in-memory read");
            rest
        }
    }

    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Script {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn token() -> CancelToken {
        CancelToken::new()
    }

    #[test]
    fn connect_sends_the_request_and_leaves_tunnel_bytes_unread() {
        let mut script =
            Script::new(b"HTTP/1.1 200 Connection established\r\nVia: 1.1 p\r\n\r\nSERVER-FIRST");
        http_connect(&mut script, "api.example.com", 443, None, &token()).expect("tunnel");
        assert_eq!(
            String::from_utf8_lossy(&script.written),
            "CONNECT api.example.com:443 HTTP/1.1\r\nHost: api.example.com:443\r\n\
             Proxy-Connection: Keep-Alive\r\n\r\n"
        );
        assert_eq!(script.unread(), b"SERVER-FIRST");
    }

    #[test]
    fn connect_carries_basic_credentials_and_brackets_ipv6() {
        let proxy = endpoint("http://Aladdin:open%20sesame@proxy:3128");
        let mut script = Script::new(b"HTTP/1.0 200 OK\r\n\r\n");
        proxy
            .tunnel(&mut script, "::1", 8443, &token())
            .expect("tunnel");
        let sent = String::from_utf8_lossy(&script.written).into_owned();
        assert!(
            sent.starts_with("CONNECT [::1]:8443 HTTP/1.1\r\nHost: [::1]:8443\r\n"),
            "{sent}"
        );
        assert!(
            sent.contains("Proxy-Authorization: Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==\r\n"),
            "{sent}"
        );
    }

    #[test]
    fn connect_refusals_surface_the_status_and_reason() {
        let mut script = Script::new(
            b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic\r\n\r\n",
        );
        let err = http_connect(&mut script, "a.test", 443, None, &token()).expect_err("407");
        let reason = "Proxy Authentication Required";
        assert!(
            matches!(&err, NetError::Status { status: 407, status_text } if status_text == reason),
            "{err}"
        );
        let mut script = Script::new(b"HTTP/1.1 502\r\n\r\n");
        let err = http_connect(&mut script, "a.test", 443, None, &token()).expect_err("502");
        assert!(matches!(err, NetError::Status { status: 502, .. }));
        for bad in [
            &b"garbage\r\n\r\n"[..],
            b"HTTP/2 200 OK\r\n\r\n",
            b"HTTP/1.1 20 OK\r\n\r\n",
            b"\r\n\r\n",
        ] {
            let mut script = Script::new(bad);
            let err =
                http_connect(&mut script, "a.test", 443, None, &token()).expect_err("malformed");
            assert!(matches!(err, NetError::Protocol(_)), "{bad:?}: {err}");
        }
    }

    #[test]
    fn connect_rejects_truncated_oversized_and_hostile_input() {
        let mut script = Script::new(b"HTTP/1.1 200 OK\r\nPartial: yes");
        let err = http_connect(&mut script, "a.test", 443, None, &token()).expect_err("eof");
        assert!(
            matches!(err, NetError::Io(ref io) if io.kind() == io::ErrorKind::UnexpectedEof),
            "{err}"
        );
        let mut huge = b"HTTP/1.1 200 OK\r\n".to_vec();
        huge.extend(std::iter::repeat_n(b'x', MAX_CONNECT_HEAD + 10));
        let mut script = Script::new(&huge);
        let err = http_connect(&mut script, "a.test", 443, None, &token()).expect_err("too large");
        assert!(matches!(err, NetError::Protocol(_)), "{err}");
        let mut script = Script::new(b"HTTP/1.1 200 OK\r\n\r\n");
        let err = http_connect(&mut script, "a.test\r\nX: y", 443, None, &token())
            .expect_err("injection");
        assert!(matches!(err, NetError::InvalidUrl(_)));
        assert!(script.written.is_empty());
        let mut script = Script::new(b"HTTP/1.1 200 OK\r\n\r\n");
        let err = http_connect(
            &mut script,
            "a.test",
            443,
            Some("Basic x\r\nEvil: 1"),
            &token(),
        )
        .expect_err("injection");
        assert!(matches!(err, NetError::Protocol(_)));
        assert!(script.written.is_empty());
    }

    #[test]
    fn a_cancelled_token_stops_the_handshake_before_it_writes() {
        let cancel = CancelToken::new();
        cancel.cancel(zc_rt::CancelReason::User);
        let mut script = Script::new(b"HTTP/1.1 200 OK\r\n\r\n");
        let err = endpoint("http://p")
            .tunnel(&mut script, "a.test", 443, &cancel)
            .expect_err("cancelled");
        assert!(err.is_cancelled());
        assert!(script.written.is_empty());
        let mut script = Script::new(b"HTTP/1.1 200");
        let err =
            http_connect(&mut script, "a.test", 443, None, &cancel).expect_err("cancelled at eof");
        assert!(
            err.is_cancelled(),
            "an EOF after cancellation is a cancellation: {err}"
        );
    }

    #[test]
    fn socks5_without_authentication_sends_a_domain_name() {
        let mut reply = vec![5, 0, 5, 0, 0, 1, 10, 0, 0, 1, 0x1f, 0x90];
        reply.extend_from_slice(b"TUNNEL");
        let mut script = Script::new(&reply);
        socks5_connect(&mut script, "example.com", 443, None, &token()).expect("tunnel");
        let mut expected = vec![5, 1, 0, 5, 1, 0, 3, 11];
        expected.extend_from_slice(b"example.com");
        expected.extend_from_slice(&[0x01, 0xbb]);
        assert_eq!(script.written, expected);
        assert_eq!(script.unread(), b"TUNNEL");
    }

    #[test]
    fn socks5_sends_ip_literals_as_addresses() {
        let mut script = Script::new(&[5, 0, 5, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        socks5_connect(&mut script, "93.184.216.34", 80, None, &token()).expect("v4");
        assert_eq!(&script.written[3..], &[5, 1, 0, 1, 93, 184, 216, 34, 0, 80]);
        let mut script = Script::new(&[5, 0, 5, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        socks5_connect(&mut script, "[2001:db8::1]", 80, None, &token()).expect("v6");
        assert_eq!(&script.written[3..7], &[5, 1, 0, 4]);
        assert_eq!(
            script.written[7..23],
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).octets()
        );
        assert_eq!(&script.written[23..], &[0, 80]);
    }

    #[test]
    fn socks5_authenticates_with_user_name_and_password() {
        let mut reply = vec![5, 2, 1, 0];
        reply.extend_from_slice(&[5, 0, 0, 3, 3, b'a', b'b', b'c', 0, 1]);
        let mut script = Script::new(&reply);
        socks5_connect(&mut script, "h.test", 80, Some(("me", "pw")), &token()).expect("tunnel");
        assert_eq!(&script.written[..4], &[5, 2, 0, 2]);
        assert_eq!(&script.written[4..11], &[1, 2, b'm', b'e', 2, b'p', b'w']);
        assert_eq!(script.unread(), b"");
        let mut script = Script::new(&[5, 0, 5, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        socks5_connect(&mut script, "h.test", 80, Some(("me", "pw")), &token())
            .expect("server skips auth");
    }

    #[test]
    fn socks5_authentication_failures_are_reported() {
        let mut script = Script::new(&[5, 2]);
        let err =
            socks5_connect(&mut script, "h", 80, None, &token()).expect_err("needs credentials");
        assert!(
            err.to_string()
                .contains("requires a user name and password"),
            "{err}"
        );
        let mut script = Script::new(&[5, 0xff]);
        let err = socks5_connect(&mut script, "h", 80, Some(("a", "b")), &token())
            .expect_err("no method");
        assert!(err.to_string().contains("none of the offered"), "{err}");
        let mut script = Script::new(&[5, 2, 1, 1]);
        let err =
            socks5_connect(&mut script, "h", 80, Some(("a", "b")), &token()).expect_err("denied");
        assert!(
            err.to_string().contains("wrong user name or password"),
            "{err}"
        );
        let mut script = Script::new(&[4, 0]);
        let err = socks5_connect(&mut script, "h", 80, None, &token()).expect_err("version");
        assert!(matches!(err, NetError::Protocol(_)));
        let long = "x".repeat(256);
        let mut script = Script::new(&[5, 2, 1, 0]);
        let err = socks5_connect(&mut script, "h", 80, Some((&long, "b")), &token())
            .expect_err("too long");
        assert!(matches!(err, NetError::Protocol(_)));
    }

    #[test]
    fn socks5_refusals_map_to_connect_errors() {
        for (code, errno) in [
            (3u8, "ENETUNREACH"),
            (4, "EHOSTUNREACH"),
            (5, "ECONNREFUSED"),
            (6, "ETIMEDOUT"),
        ] {
            let mut script = Script::new(&[5, 0, 5, code, 0, 1, 0, 0, 0, 0, 0, 0]);
            let err =
                socks5_connect(&mut script, "h.test", 80, None, &token()).expect_err("refused");
            assert!(matches!(err, NetError::Connect { .. }), "{err}");
            assert_eq!(err.code(), errno);
        }
        for (code, text) in [
            (1u8, "general failure"),
            (2, "not allowed"),
            (7, "CONNECT"),
            (8, "address type"),
            (9, "0x9"),
        ] {
            let mut script = Script::new(&[5, 0, 5, code, 0, 1, 0, 0, 0, 0, 0, 0]);
            let err =
                socks5_connect(&mut script, "h.test", 80, None, &token()).expect_err("refused");
            assert!(err.to_string().contains(text), "{code}: {err}");
        }
        let mut script = Script::new(&[5, 0, 5, 0, 0, 9, 0, 0]);
        assert!(socks5_connect(&mut script, "h", 80, None, &token()).is_err());
        let mut script = Script::new(&[5, 0, 5, 0, 0, 1, 0, 0]);
        assert!(matches!(
            socks5_connect(&mut script, "h", 80, None, &token()),
            Err(NetError::Io(_))
        ));
        let mut script = Script::new(&[]);
        let long = "h".repeat(256);
        assert!(matches!(
            socks5_connect(&mut script, &long, 80, None, &token()),
            Err(NetError::InvalidUrl(_))
        ));
    }

    #[test]
    fn socks4_and_socks4a_requests() {
        let mut script = Script::new(&[0, 0x5a, 0, 80, 1, 2, 3, 4]);
        socks4_connect(&mut script, "1.2.3.4", 80, "bob", &token()).expect("socks4");
        assert_eq!(
            script.written,
            [4, 1, 0, 80, 1, 2, 3, 4, b'b', b'o', b'b', 0]
        );
        let mut script = Script::new(&[0, 0x5a, 0, 80, 0, 0, 0, 0]);
        socks4_connect(&mut script, "example.com", 8080, "", &token()).expect("socks4a");
        let mut expected = vec![4, 1, 0x1f, 0x90, 0, 0, 0, 1, 0];
        expected.extend_from_slice(b"example.com");
        expected.push(0);
        assert_eq!(script.written, expected);
        for (status, text) in [
            (0x5bu8, "rejected"),
            (0x5c, "identd"),
            (0x5d, "identd"),
            (0x01, "0x1"),
        ] {
            let mut script = Script::new(&[0, status, 0, 0, 0, 0, 0, 0]);
            let err =
                socks4_connect(&mut script, "1.2.3.4", 80, "", &token()).expect_err("refused");
            assert!(err.to_string().contains(text), "{status:#x}: {err}");
        }
        let mut script = Script::new(&[]);
        assert!(matches!(
            socks4_connect(&mut script, "::1", 80, "", &token()),
            Err(NetError::Unsupported(_))
        ));
        assert!(script.written.is_empty());
    }

    #[test]
    fn endpoint_tunnel_picks_the_protocol_from_the_scheme() {
        let mut script = Script::new(&[5, 0, 5, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        endpoint("socks5h://p")
            .tunnel(&mut script, "h.test", 80, &token())
            .expect("socks5");
        assert_eq!(&script.written[..3], &[5, 1, 0]);
        let mut script = Script::new(&[5, 2, 1, 0, 5, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        endpoint("socks5://u:p@p")
            .tunnel(&mut script, "1.2.3.4", 80, &token())
            .expect("socks5 auth");
        assert_eq!(&script.written[..4], &[5, 2, 0, 2]);
        let mut script = Script::new(&[0, 0x5a, 0, 0, 0, 0, 0, 0]);
        endpoint("socks4a://who@p")
            .tunnel(&mut script, "h.test", 80, &token())
            .expect("socks4a");
        assert_eq!(&script.written[..2], &[4, 1]);
        assert_eq!(&script.written[8..12], b"who\0");
    }

    // ---- handshakes against loopback fake proxies ----

    use std::net::{Ipv6Addr, Shutdown, TcpListener, TcpStream};
    use std::thread;
    use std::time::{Duration, Instant};

    fn read_until_blank_line(stream: &mut TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).expect("request byte");
            head.push(byte[0]);
        }
        String::from_utf8_lossy(&head).into_owned()
    }

    fn loopback<F>(serve: F) -> (u16, thread::JoinHandle<()>)
    where
        F: FnOnce(TcpStream) + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let worker = thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            serve(stream);
        });
        (port, worker)
    }

    fn dial(port: u16) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        stream
    }

    #[test]
    fn connect_through_a_loopback_proxy_that_demands_credentials() {
        let (port, worker) = loopback(|mut stream| {
            let first = read_until_blank_line(&mut stream);
            assert!(!first.contains("Proxy-Authorization"));
            stream
                .write_all(
                    b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
                )
                .expect("reply");
            stream.shutdown(Shutdown::Both).ok();
        });
        let mut client = dial(port);
        let err = endpoint(&format!("http://127.0.0.1:{port}"))
            .tunnel(&mut client, "api.example.com", 443, &token())
            .expect_err("407");
        assert!(matches!(err, NetError::Status { status: 407, .. }), "{err}");
        worker.join().expect("proxy thread");

        let (port, worker) = loopback(|mut stream| {
            let request = read_until_blank_line(&mut stream);
            assert!(
                request.starts_with("CONNECT api.example.com:443 HTTP/1.1\r\n"),
                "{request}"
            );
            assert!(
                request.contains("Proxy-Authorization: Basic dXNlcjpwdw==\r\n"),
                "{request}"
            );
            stream
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .expect("reply");
            let mut greeting = [0u8; 5];
            stream.read_exact(&mut greeting).expect("tunnel bytes");
            stream
                .write_all(&greeting.map(|b| b.to_ascii_uppercase()))
                .expect("echo");
        });
        let mut client = dial(port);
        endpoint(&format!("http://user:pw@127.0.0.1:{port}"))
            .tunnel(&mut client, "api.example.com", 443, &token())
            .expect("tunnel");
        client.write_all(b"hello").expect("write");
        let mut echoed = [0u8; 5];
        client.read_exact(&mut echoed).expect("read");
        assert_eq!(&echoed, b"HELLO");
        worker.join().expect("proxy thread");
    }

    #[test]
    fn socks5_through_a_loopback_proxy_with_authentication() {
        let (port, worker) = loopback(|mut stream| {
            let mut hello = [0u8; 4];
            stream.read_exact(&mut hello).expect("greeting");
            assert_eq!(hello, [5, 2, 0, 2]);
            stream.write_all(&[5, 2]).expect("method");
            let mut auth = [0u8; 9];
            stream.read_exact(&mut auth).expect("auth");
            assert_eq!(&auth, &[1, 2, b'u', b's', 4, b'p', b'a', b's', b's']);
            stream.write_all(&[1, 0]).expect("auth ok");
            let mut request = [0u8; 4 + 1 + 8 + 2];
            stream.read_exact(&mut request).expect("request");
            assert_eq!(&request[..5], &[5, 1, 0, 3, 8]);
            assert_eq!(&request[5..13], b"db.local");
            assert_eq!(&request[13..], &[0x15, 0x38]);
            stream
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
                .expect("granted");
            stream.write_all(b"ready").expect("first bytes");
        });
        let mut client = dial(port);
        endpoint(&format!("socks5h://us:pass@127.0.0.1:{port}"))
            .tunnel(&mut client, "db.local", 5432, &token())
            .expect("socks5 tunnel");
        let mut first = [0u8; 5];
        client.read_exact(&mut first).expect("tunnel bytes");
        assert_eq!(&first, b"ready");
        worker.join().expect("proxy thread");
    }

    #[test]
    fn socks5_refusal_through_a_loopback_proxy() {
        let (port, worker) = loopback(|mut stream| {
            let mut hello = [0u8; 3];
            stream.read_exact(&mut hello).expect("greeting");
            stream.write_all(&[5, 0]).expect("method");
            let mut request = [0u8; 4 + 1 + 6 + 2];
            stream.read_exact(&mut request).expect("request");
            stream
                .write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0])
                .expect("refused");
        });
        let mut client = dial(port);
        let err = endpoint(&format!("socks5://127.0.0.1:{port}"))
            .tunnel(&mut client, "closed.test", 9, &token())
            .expect_err("refused");
        assert_eq!(err.code(), "ECONNREFUSED");
        worker.join().expect("proxy thread");
    }

    #[test]
    fn a_silent_proxy_is_cancelled_within_200_ms() {
        let (port, worker) = loopback(|mut stream| {
            let mut sink = [0u8; 256];
            while matches!(stream.read(&mut sink), Ok(count) if count > 0) {}
        });
        let mut client = dial(port);
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let cancel = CancelToken::new();
        let socket = client.try_clone().expect("clone");
        let _guard = cancel.on_cancel(move |_| {
            socket.shutdown(Shutdown::Both).ok();
        });
        let remote = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            remote.cancel(zc_rt::CancelReason::User);
        });
        let started = Instant::now();
        let err = endpoint(&format!("http://127.0.0.1:{port}"))
            .tunnel(&mut client, "a.test", 443, &cancel)
            .expect_err("cancelled");
        assert!(err.is_cancelled(), "{err}");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
        canceller.join().expect("canceller");
        drop(client);
        worker.join().expect("proxy thread");
    }

    // ---- through the client ----

    use crate::client::{Client, ClientOptions, Request};
    use crate::server::testing::Origin;
    use crate::server::{IncomingRequest, ResponseWriter};
    use serde_json::json;
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn client_with(config: ProxyConfig) -> Client {
        Client::new(ClientOptions {
            proxy: Some(config),
            ..ClientOptions::default()
        })
    }

    fn get_text(client: &Client, url: &str) -> NetResult<(u16, String)> {
        let response = client.send(Request::get(Url::parse(url).expect("url")), &token())?;
        let status = response.status;
        Ok((status, response.text(1 << 20)?))
    }

    #[test]
    fn plain_http_goes_to_an_http_proxy_in_absolute_form_with_basic_credentials() {
        let proxy = Origin::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send_json(&json!({
                    "target": request.target,
                    "auth": request.header("proxy-authorization"),
                    "host": request.header("host"),
                }))
            },
        );
        let config =
            ProxyConfig::from_settings(Some(&format!("http://user:pw@{}", proxy.addr)), None);
        let client = client_with(config);
        let (status, body) =
            get_text(&client, "http://example.invalid/path?x=1").expect("via the proxy");
        assert_eq!(status, 200);
        let seen: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(seen["target"], "http://example.invalid/path?x=1");
        assert_eq!(seen["auth"], "Basic dXNlcjpwdw==");
        assert_eq!(seen["host"], "example.invalid");
    }

    #[test]
    fn no_proxy_hosts_are_reached_directly() {
        let hits = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&hits);
        let proxy = Origin::start(
            move |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                counted.fetch_add(1, Ordering::SeqCst);
                response.send_text("from the proxy")
            },
        );
        let origin = Origin::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send_text("from the origin")
            },
        );
        let config = ProxyConfig::from_settings(
            Some(&format!("http://{}", proxy.addr)),
            Some("127.0.0.1, .corp.invalid"),
        );
        let client = client_with(config);
        let (_, direct) = get_text(&client, &origin.url("/")).expect("direct");
        assert_eq!(direct, "from the origin");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            0,
            "the proxy must not see a bypassed request"
        );
        let (_, proxied) = get_text(&client, "http://example.invalid/").expect("proxied");
        assert_eq!(proxied, "from the proxy");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_unusable_proxy_fails_the_request_and_never_goes_direct() {
        let reached = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reached);
        let origin = Origin::start(
            move |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                counted.fetch_add(1, Ordering::SeqCst);
                response.send_text("hit")
            },
        );
        let client = client_with(ProxyConfig::from_settings(
            Some("ftp://proxy.invalid:21"),
            None,
        ));
        let err = get_text(&client, &origin.url("/")).expect_err("must fail closed");
        assert!(matches!(err, NetError::Unsupported(_)), "{err}");
        assert_eq!(reached.load(Ordering::SeqCst), 0);
    }

    /// A SOCKS5 proxy on loopback that serves one connection: it checks the handshake, records
    /// the target it was asked for and, unless told to refuse, relays to `origin`.
    struct FakeSocks {
        port: u16,
        seen: Arc<Mutex<Vec<String>>>,
        worker: thread::JoinHandle<()>,
    }

    fn read_n(stream: &mut TcpStream, count: usize) -> Vec<u8> {
        let mut data = vec![0u8; count];
        stream.read_exact(&mut data).expect("proxy read");
        data
    }

    fn relay(client: TcpStream, upstream: TcpStream) {
        for stream in [&client, &upstream] {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
        }
        let (mut from_client, mut to_upstream) = (
            client.try_clone().expect("clone"),
            upstream.try_clone().expect("clone"),
        );
        let forward = thread::spawn(move || {
            let _ = io::copy(&mut from_client, &mut to_upstream);
            let _ = to_upstream.shutdown(Shutdown::Write);
        });
        let (mut from_upstream, mut to_client) = (upstream, client);
        let _ = io::copy(&mut from_upstream, &mut to_client);
        let _ = to_client.shutdown(Shutdown::Write);
        forward.join().expect("forward thread");
    }

    fn fake_socks5(
        origin: SocketAddr,
        credentials: Option<(&'static str, &'static str)>,
        refuse_with: Option<u8>,
    ) -> FakeSocks {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let worker = thread::spawn(move || {
            let (mut client, _) = listener.accept().expect("accept");
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            let head = read_n(&mut client, 2);
            assert_eq!(head[0], 5);
            let methods = read_n(&mut client, usize::from(head[1]));
            match credentials {
                Some((user, pass)) => {
                    assert!(methods.contains(&2), "credentials must be offered");
                    client.write_all(&[5, 2]).expect("method");
                    let version_and_length = read_n(&mut client, 2);
                    let got_user = read_n(&mut client, usize::from(version_and_length[1]));
                    let pass_length = read_n(&mut client, 1);
                    let got_pass = read_n(&mut client, usize::from(pass_length[0]));
                    assert_eq!(
                        (got_user.as_slice(), got_pass.as_slice()),
                        (user.as_bytes(), pass.as_bytes())
                    );
                    client.write_all(&[1, 0]).expect("auth ok");
                }
                None => client.write_all(&[5, 0]).expect("method"),
            }
            let request = read_n(&mut client, 4);
            assert_eq!(&request[..3], &[5, 1, 0]);
            let host = match request[3] {
                1 => Ipv4Addr::from(<[u8; 4]>::try_from(read_n(&mut client, 4)).expect("4 bytes"))
                    .to_string(),
                4 => {
                    Ipv6Addr::from(<[u8; 16]>::try_from(read_n(&mut client, 16)).expect("16 bytes"))
                        .to_string()
                }
                _ => {
                    let length = read_n(&mut client, 1);
                    String::from_utf8(read_n(&mut client, usize::from(length[0]))).expect("name")
                }
            };
            let port = read_n(&mut client, 2);
            log.lock()
                .expect("log")
                .push(format!("{host}:{}", u16::from_be_bytes([port[0], port[1]])));
            if let Some(code) = refuse_with {
                client
                    .write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0])
                    .expect("refusal");
                return;
            }
            let upstream = TcpStream::connect(origin).expect("the origin");
            client
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
                .expect("granted");
            relay(client, upstream);
        });
        FakeSocks { port, seen, worker }
    }

    fn echo_origin() -> Origin {
        Origin::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send_text(&format!("origin saw {}", request.target))
            },
        )
    }

    #[test]
    fn socks5h_hands_the_proxy_the_host_name_and_the_credentials() {
        let origin = echo_origin();
        let fake = fake_socks5(origin.addr, Some(("us", "pass")), None);
        let client = client_with(ProxyConfig::from_settings(
            Some(&format!("socks5h://us:pass@127.0.0.1:{}", fake.port)),
            None,
        ));
        let url = format!("http://db.invalid:{}/hello", origin.addr.port());
        let (status, body) = get_text(&client, &url).expect("through SOCKS");
        assert_eq!((status, body.as_str()), (200, "origin saw /hello"));
        drop(client);
        fake.worker.join().expect("socks thread");
        let seen = fake.seen.lock().expect("log").clone();
        assert_eq!(seen, [format!("db.invalid:{}", origin.addr.port())]);
    }

    #[test]
    fn socks5_resolves_the_host_before_asking_the_proxy() {
        let origin = echo_origin();
        let fake = fake_socks5(origin.addr, None, None);
        let client = client_with(ProxyConfig::from_settings(
            Some(&format!("socks5://127.0.0.1:{}", fake.port)),
            None,
        ));
        let url = format!("http://localhost:{}/local", origin.addr.port());
        let (status, body) = get_text(&client, &url).expect("through SOCKS");
        assert_eq!((status, body.as_str()), (200, "origin saw /local"));
        drop(client);
        fake.worker.join().expect("socks thread");
        let seen = fake.seen.lock().expect("log").clone();
        assert_eq!(seen.len(), 1);
        let host = seen[0].rsplit_once(':').expect("host:port").0;
        assert!(
            host.parse::<std::net::IpAddr>().is_ok(),
            "{host:?} must be an IP literal"
        );
    }

    #[test]
    fn a_socks_refusal_reaches_the_caller_as_a_connect_error() {
        let origin = echo_origin();
        let fake = fake_socks5(origin.addr, None, Some(5));
        let client = client_with(ProxyConfig::from_settings(
            Some(&format!("socks5h://127.0.0.1:{}", fake.port)),
            None,
        ));
        let err = get_text(&client, "http://closed.invalid/").expect_err("refused");
        assert_eq!(err.code(), "ECONNREFUSED", "{err}");
        fake.worker.join().expect("socks thread");
    }
}
