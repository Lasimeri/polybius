//! Port of `packages/shared/src/endpointHostname.ts`: the safe, displayable hostname of an
//! endpoint URL.
//!
//! Differences from the TypeScript:
//! - The TypeScript calls the platform `new URL(...)`. `zc-shared` does not depend on `zc-net`
//!   (which holds the full WHATWG parser), so this file carries the subset of the WHATWG URL
//!   parser that this function and `feedback_privacy.rs` need ([`ParsedUrl`]): absolute URLs
//!   with an authority (`scheme://...`; for the special schemes `http`, `https`, `ftp`, `ws`,
//!   `wss`, `file` also the `http:host` and `http:\\host` forms). URLs without an authority
//!   (`mailto:x`, `foo:/bar`) are not parsed (`None`): none of the callers can use them.
//! - Host parsing is the WHATWG algorithm (percent-decoding, IPv4 numbers, IPv6 compression,
//!   opaque hosts of the other schemes) except the Unicode mapping of IDNA: a domain with
//!   non-ASCII characters is lowercased and encoded with punycode, without the UTS 46
//!   compatibility mapping, normalisation or validation of `xn--` labels. The Windows drive
//!   letter rules of `file:` URLs are not implemented (`file://C:/x` is rejected).

use std::net::Ipv6Addr;
use std::str::FromStr;

use zc_json::number::is_js_whitespace;

/// The hostname of an http(s) URL; an empty string for anything else or when parsing fails.
pub fn resolve_safe_endpoint_hostname(value: Option<&str>) -> String {
    let Some(normalized) = value
        .map(|text| text.trim_matches(is_js_whitespace))
        .filter(|text| !text.is_empty())
    else {
        return String::new();
    };
    match ParsedUrl::parse(normalized) {
        Some(url) if url.scheme == "https" || url.scheme == "http" => url.host.to_lowercase(),
        _ => String::new(),
    }
}

/// An absolute URL with an authority, as `new URL(text)` reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedUrl {
    /// The lowercase scheme without the colon.
    pub(crate) scheme: String,
    /// The percent-encoded user name (empty when absent).
    pub(crate) username: String,
    /// The percent-encoded password (empty when absent).
    pub(crate) password: String,
    /// The serialized host: lowercase ASCII for special schemes, IPv6 in brackets, empty for
    /// an empty host (`file:///x`, `foo:///x`).
    pub(crate) host: String,
    /// The explicit non-default port.
    pub(crate) port: Option<u16>,
    /// The serialized path (starts with `/`; empty for a non-special URL without a path).
    pub(crate) path: String,
    /// The serialized query without the `?`; `Some("")` for a bare `?`.
    pub(crate) query: Option<String>,
    /// The serialized fragment without the `#`.
    pub(crate) fragment: Option<String>,
}

impl ParsedUrl {
    /// `new URL(input)`, `None` where it throws or where the URL has no authority.
    pub(crate) fn parse(input: &str) -> Option<ParsedUrl> {
        let trimmed = input.trim_matches(|ch: char| ch <= ' ');
        let cleaned: String = trimmed
            .chars()
            .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
            .collect();
        let (scheme, rest) = split_scheme(&cleaned)?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme == "file" {
            return parse_file(rest);
        }
        let after = if is_special_scheme(&scheme) {
            rest.trim_start_matches(['/', '\\'])
        } else {
            rest.strip_prefix("//")?
        };
        parse_with_authority(scheme, after)
    }

    /// `url.pathname = value`.
    pub(crate) fn set_pathname(&mut self, value: &str) {
        self.path = parse_path(value, is_special_scheme(&self.scheme));
    }

    /// `url.username = ""; url.password = ""; url.search = ""; url.hash = "";`
    pub(crate) fn clear_credentials_query_and_fragment(&mut self) {
        self.username.clear();
        self.password.clear();
        self.query = None;
        self.fragment = None;
    }

    /// The names of `url.searchParams`, decoded as `application/x-www-form-urlencoded`.
    pub(crate) fn search_param_names(&self) -> Vec<String> {
        let Some(query) = self.query.as_deref() else {
            return Vec::new();
        };
        query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let name = pair.split_once('=').map_or(pair, |(name, _)| name);
                percent_decode_lossy(&name.replace('+', " "))
            })
            .collect()
    }

    /// `url.href` (`url.toString()`).
    pub(crate) fn href(&self) -> String {
        let mut out = String::with_capacity(48 + self.path.len());
        out.push_str(&self.scheme);
        out.push_str("://");
        if !self.username.is_empty() || !self.password.is_empty() {
            out.push_str(&self.username);
            if !self.password.is_empty() {
                out.push(':');
                out.push_str(&self.password);
            }
            out.push('@');
        }
        out.push_str(&self.host);
        if let Some(port) = self.port {
            out.push(':');
            out.push_str(&port.to_string());
        }
        out.push_str(&self.path);
        if let Some(query) = &self.query {
            out.push('?');
            out.push_str(query);
        }
        if let Some(fragment) = &self.fragment {
            out.push('#');
            out.push_str(fragment);
        }
        out
    }
}

// ---- percent-encoding sets ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum Set {
    /// The C0 control percent-encode set (opaque hosts).
    C0,
    /// The fragment percent-encode set.
    Fragment,
    /// The query percent-encode set.
    Query,
    /// The special-query percent-encode set.
    SpecialQuery,
    /// The path percent-encode set.
    Path,
    /// The userinfo percent-encode set.
    Userinfo,
}

fn needs_encoding(set: Set, byte: u8) -> bool {
    if byte <= 0x1f || byte >= 0x7f {
        return true;
    }
    let query = matches!(byte, b' ' | b'"' | b'#' | b'<' | b'>');
    let path = query || matches!(byte, b'?' | b'^' | b'`' | b'{' | b'}');
    match set {
        Set::C0 => false,
        Set::Fragment => matches!(byte, b' ' | b'"' | b'<' | b'>' | b'`'),
        Set::Query => query,
        Set::SpecialQuery => query || byte == b'\'',
        Set::Path => path,
        Set::Userinfo => {
            path || matches!(
                byte,
                b'/' | b':' | b';' | b'=' | b'@' | b'[' | b'\\' | b']' | b'|'
            )
        }
    }
}

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

fn encode(input: &str, set: Set) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if needs_encoding(set, byte) {
            out.push('%');
            out.push(char::from(HEX_UPPER[usize::from(byte >> 4)]));
            out.push(char::from(HEX_UPPER[usize::from(byte & 15)]));
        } else {
            out.push(char::from(byte));
        }
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The "percent-decode" algorithm of the URL standard followed by a lossy UTF-8 decode: a `%`
/// that is not followed by two hexadecimal digits stays as it is.
fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push(high << 4 | low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- schemes ----

fn is_special_scheme(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss" | "ftp" | "file")
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

fn is_slash(ch: char, special: bool) -> bool {
    ch == '/' || (special && ch == '\\')
}

/// Splits `scheme:rest` (the scheme is an ASCII letter followed by letters, digits, `+`, `-`,
/// `.`).
fn split_scheme(text: &str) -> Option<(&str, &str)> {
    let mut chars = text.char_indices();
    match chars.next() {
        Some((_, first)) if first.is_ascii_alphabetic() => {}
        _ => return None,
    }
    for (index, ch) in chars {
        if ch == ':' {
            return Some((&text[..index], &text[index + 1..]));
        }
        if !(ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
            return None;
        }
    }
    None
}

// ---- hosts ----

fn is_forbidden_host_char(ch: char) -> bool {
    matches!(
        ch,
        '\0' | '\t'
            | '\n'
            | '\r'
            | ' '
            | '#'
            | '/'
            | ':'
            | '<'
            | '>'
            | '?'
            | '@'
            | '['
            | '\\'
            | ']'
            | '^'
            | '|'
    )
}

fn is_forbidden_domain_char(ch: char) -> bool {
    is_forbidden_host_char(ch) || ch <= '\u{1f}' || ch == '%' || ch == '\u{7f}'
}

/// The IPv6 serializer: lowercase hexadecimal, the first longest run of two or more zero
/// segments compressed to `::`.
fn serialize_ipv6(segments: [u16; 8]) -> String {
    let mut best_start = usize::MAX;
    let mut best_len = 0;
    let mut index = 0;
    while index < 8 {
        if segments[index] == 0 {
            let start = index;
            while index < 8 && segments[index] == 0 {
                index += 1;
            }
            if index - start > best_len {
                best_len = index - start;
                best_start = start;
            }
        } else {
            index += 1;
        }
    }
    if best_len < 2 {
        best_start = usize::MAX;
    }
    let mut out = String::new();
    let mut skipping = false;
    for (index, segment) in segments.iter().enumerate() {
        if skipping && *segment == 0 {
            continue;
        }
        skipping = false;
        if best_start == index {
            out.push_str(if index == 0 { "::" } else { ":" });
            skipping = true;
            continue;
        }
        out.push_str(&format!("{segment:x}"));
        if index != 7 {
            out.push(':');
        }
    }
    out
}

/// The IPv4 number parser: `0x` hexadecimal, leading `0` octal, otherwise decimal.
fn parse_ipv4_number(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let (digits, radix) =
        if let Some(rest) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            (rest, 16)
        } else if text.len() >= 2 && text.starts_with('0') {
            (&text[1..], 8)
        } else {
            (text, 10)
        };
    if digits.is_empty() {
        return Some(0);
    }
    let mut value: u64 = 0;
    for ch in digits.chars() {
        let digit = u64::from(ch.to_digit(radix)?);
        value = value.saturating_mul(u64::from(radix)).saturating_add(digit);
    }
    Some(value)
}

/// The "ends in a number" checker: whether the host must be read as an IPv4 address.
fn ends_in_a_number(host: &str) -> bool {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") {
        if parts.len() == 1 {
            return false;
        }
        parts.pop();
    }
    let Some(last) = parts.last() else {
        return false;
    };
    if !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }
    last.strip_prefix("0x")
        .or_else(|| last.strip_prefix("0X"))
        .is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The IPv4 parser; the result is the dotted decimal serialization.
fn parse_ipv4(host: &str) -> Option<String> {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return None;
    }
    let mut numbers = Vec::with_capacity(parts.len());
    for part in &parts {
        numbers.push(parse_ipv4_number(part)?);
    }
    let last = numbers.pop()?;
    if numbers.iter().any(|&number| number > 255) {
        return None;
    }
    if last >= 256u64.pow(5 - u32::try_from(parts.len()).ok()?) {
        return None;
    }
    let mut address = last;
    for (index, number) in numbers.iter().enumerate() {
        address += number * 256u64.pow(3 - u32::try_from(index).ok()?);
    }
    Some(format!(
        "{}.{}.{}.{}",
        (address >> 24) & 255,
        (address >> 16) & 255,
        (address >> 8) & 255,
        address & 255
    ))
}

const PUNY_BASE: u32 = 36;
const PUNY_TMIN: u32 = 1;
const PUNY_TMAX: u32 = 26;
const PUNY_SKEW: u32 = 38;
const PUNY_DAMP: u32 = 700;

fn puny_digit(value: u32) -> char {
    // 0..=25 map to 'a'..='z', 26..=35 map to '0'..='9'.
    match u8::try_from(value) {
        Ok(small) if small < 26 => char::from(b'a' + small),
        Ok(small) => char::from(b'0' + (small - 26)),
        Err(_) => '?',
    }
}

fn puny_adapt(delta: u32, points: u32, first: bool) -> u32 {
    let mut delta = if first { delta / PUNY_DAMP } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > ((PUNY_BASE - PUNY_TMIN) * PUNY_TMAX) / 2 {
        delta /= PUNY_BASE - PUNY_TMIN;
        k += PUNY_BASE;
    }
    k + (PUNY_BASE - PUNY_TMIN + 1) * delta / (delta + PUNY_SKEW)
}

/// RFC 3492 encoding of one label.
fn punycode_encode(label: &str) -> Option<String> {
    let input: Vec<u32> = label.chars().map(u32::from).collect();
    let mut output: String = label.chars().filter(char::is_ascii).collect();
    let basic = u32::try_from(output.len()).ok()?;
    let total = u32::try_from(input.len()).ok()?;
    let mut handled = basic;
    if basic > 0 {
        output.push('-');
    }
    let mut n: u32 = 128;
    let mut delta: u32 = 0;
    let mut bias: u32 = 72;
    while handled < total {
        let next = input.iter().copied().filter(|&code| code >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(handled + 1)?)?;
        n = next;
        for &code in &input {
            if code < n {
                delta = delta.checked_add(1)?;
            }
            if code == n {
                let mut q = delta;
                let mut k = PUNY_BASE;
                loop {
                    let threshold = if k <= bias {
                        PUNY_TMIN
                    } else if k >= bias + PUNY_TMAX {
                        PUNY_TMAX
                    } else {
                        k - bias
                    };
                    if q < threshold {
                        break;
                    }
                    output.push(puny_digit(
                        threshold + (q - threshold) % (PUNY_BASE - threshold),
                    ));
                    q = (q - threshold) / (PUNY_BASE - threshold);
                    k += PUNY_BASE;
                }
                output.push(puny_digit(q));
                bias = puny_adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(output)
}

/// Domain to ASCII: lowercase, then punycode for every label with a non-ASCII character.
fn domain_to_ascii(domain: &str) -> Option<String> {
    let lowered: String = domain.chars().flat_map(char::to_lowercase).collect();
    if lowered.is_ascii() {
        return Some(lowered);
    }
    let mut labels = Vec::new();
    for label in lowered.split('.') {
        if label.is_ascii() {
            labels.push(label.to_string());
        } else {
            labels.push(format!("xn--{}", punycode_encode(label)?));
        }
    }
    Some(labels.join("."))
}

/// The host parser; `special` selects the domain rules (the other schemes get an opaque host).
fn parse_host(input: &str, special: bool) -> Option<String> {
    if let Some(inner) = input.strip_prefix('[') {
        let inner = inner.strip_suffix(']')?;
        let address = Ipv6Addr::from_str(inner).ok()?;
        return Some(format!("[{}]", serialize_ipv6(address.segments())));
    }
    if !special {
        if input.chars().any(is_forbidden_host_char) {
            return None;
        }
        return Some(encode(input, Set::C0));
    }
    let ascii = domain_to_ascii(&percent_decode_lossy(input))?;
    if ascii.is_empty() || ascii.chars().any(is_forbidden_domain_char) {
        return None;
    }
    if ends_in_a_number(&ascii) {
        return parse_ipv4(&ascii);
    }
    Some(ascii)
}

// ---- parsing ----

struct Authority {
    username: String,
    password: String,
    host: String,
    port: Option<u16>,
}

fn parse_port(text: &str, scheme: &str) -> Option<Option<u16>> {
    if text.is_empty() {
        return Some(None);
    }
    let mut value: u32 = 0;
    for byte in text.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = (value * 10 + u32::from(byte - b'0')).min(70_000);
    }
    let port = u16::try_from(value).ok()?;
    Some(if default_port(scheme) == Some(port) {
        None
    } else {
        Some(port)
    })
}

/// Splits `host[:port]`, keeping an IPv6 literal in brackets together.
fn split_host_port(host_port: &str) -> Option<(&str, Option<&str>)> {
    if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let rest = &host_port[close + 1..];
        return match rest {
            "" => Some((&host_port[..=close], None)),
            _ => rest
                .strip_prefix(':')
                .map(|port| (&host_port[..=close], Some(port))),
        };
    }
    Some(match host_port.find(':') {
        Some(index) => (&host_port[..index], Some(&host_port[index + 1..])),
        None => (host_port, None),
    })
}

fn parse_authority(auth: &str, scheme: &str, special: bool) -> Option<Authority> {
    let (userinfo, host_port) = match auth.rfind('@') {
        Some(index) => (Some(&auth[..index]), &auth[index + 1..]),
        None => (None, auth),
    };
    if userinfo.is_some() && host_port.is_empty() {
        return None;
    }
    let (host_text, port_text) = split_host_port(host_port)?;
    if host_text.is_empty() && (special || port_text.is_some()) {
        return None;
    }
    let host = if host_text.is_empty() {
        String::new()
    } else {
        parse_host(host_text, special)?
    };
    let port = match port_text {
        Some(text) => parse_port(text, scheme)?,
        None => None,
    };
    let (username, password) = match userinfo {
        Some(info) => match info.find(':') {
            Some(index) => (
                encode(&info[..index], Set::Userinfo),
                encode(&info[index + 1..], Set::Userinfo),
            ),
            None => (encode(info, Set::Userinfo), String::new()),
        },
        None => (String::new(), String::new()),
    };
    Some(Authority {
        username,
        password,
        host,
        port,
    })
}

fn is_single_dot(segment: &str) -> bool {
    segment == "." || segment.eq_ignore_ascii_case("%2e")
}

fn is_double_dot(segment: &str) -> bool {
    segment == ".."
        || segment.eq_ignore_ascii_case(".%2e")
        || segment.eq_ignore_ascii_case("%2e.")
        || segment.eq_ignore_ascii_case("%2e%2e")
}

/// The path state: splits on `/` (and `\` for special schemes), resolves dot segments and
/// percent-encodes. The result starts with `/`, or is empty for a non-special URL whose path
/// is empty.
fn parse_path(input: &str, special: bool) -> String {
    if input.is_empty() {
        return if special {
            "/".to_string()
        } else {
            String::new()
        };
    }
    let body = match input.chars().next() {
        Some(first) if is_slash(first, special) => &input[1..],
        _ => input,
    };
    let mut segments: Vec<String> = Vec::new();
    let mut rest = body;
    loop {
        let (segment, next) = match rest.find(|ch| is_slash(ch, special)) {
            Some(index) => (&rest[..index], Some(&rest[index + 1..])),
            None => (rest, None),
        };
        let last = next.is_none();
        if is_double_dot(segment) {
            segments.pop();
            if last {
                segments.push(String::new());
            }
        } else if is_single_dot(segment) {
            if last {
                segments.push(String::new());
            }
        } else {
            segments.push(encode(segment, Set::Path));
        }
        match next {
            Some(tail) => rest = tail,
            None => break,
        }
    }
    let mut out = String::new();
    for segment in &segments {
        out.push('/');
        out.push_str(segment);
    }
    out
}

/// Splits `text` at the first `#`, then the remaining head at the first `?`.
fn split_tail(text: &str) -> (&str, Option<&str>, Option<&str>) {
    let (head, fragment) = match text.find('#') {
        Some(index) => (&text[..index], Some(&text[index + 1..])),
        None => (text, None),
    };
    match head.find('?') {
        Some(index) => (&head[..index], Some(&head[index + 1..]), fragment),
        None => (head, None, fragment),
    }
}

fn blank(scheme: String) -> ParsedUrl {
    ParsedUrl {
        scheme,
        username: String::new(),
        password: String::new(),
        host: String::new(),
        port: None,
        path: String::new(),
        query: None,
        fragment: None,
    }
}

/// Fills the path, query and fragment from everything after the authority.
fn finish(mut url: ParsedUrl, tail: &str) -> ParsedUrl {
    let special = is_special_scheme(&url.scheme);
    let (path_text, query, fragment) = split_tail(tail);
    url.path = parse_path(path_text, special);
    url.query = query.map(|text| {
        encode(
            text,
            if special {
                Set::SpecialQuery
            } else {
                Set::Query
            },
        )
    });
    url.fragment = fragment.map(|text| encode(text, Set::Fragment));
    url
}

/// Parses everything after the slashes that follow `scheme:` (authority, path, query,
/// fragment) of a scheme other than `file`.
fn parse_with_authority(scheme: String, text: &str) -> Option<ParsedUrl> {
    let special = is_special_scheme(&scheme);
    let end = text
        .find(|ch: char| matches!(ch, '/' | '?' | '#') || (special && ch == '\\'))
        .unwrap_or(text.len());
    let (auth, tail) = text.split_at(end);
    let authority = parse_authority(auth, &scheme, special)?;
    let mut url = blank(scheme);
    url.username = authority.username;
    url.password = authority.password;
    url.host = authority.host;
    url.port = authority.port;
    Some(finish(url, tail))
}

/// The `file:` scheme: `file://host/path`, `file:/path` and `file:path` (an empty host).
fn parse_file(rest: &str) -> Option<ParsedUrl> {
    let mut chars = rest.chars();
    let double_slash = matches!(
        (chars.next(), chars.next()),
        (Some(first), Some(second)) if is_slash(first, true) && is_slash(second, true)
    );
    let mut url = blank("file".to_string());
    if !double_slash {
        return Some(finish(url, rest));
    }
    let text = &rest[2..];
    let end = text.find(['/', '\\', '?', '#']).unwrap_or(text.len());
    let (host_text, tail) = text.split_at(end);
    if !host_text.is_empty() {
        let host = parse_host(host_text, true)?;
        url.host = if host == "localhost" {
            String::new()
        } else {
            host
        };
    }
    Some(finish(url, tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (&'static str, Option<(&'static str, &'static str, &'static str)>);

    // Rows are (input, (href, hostname, pathname)) as printed by `new URL(input)` under bun
    // (`./x js lanes/s05/url_probe.ts`); `None` where the constructor throws.
    #[rustfmt::skip]
    fn rows() -> Vec<Row> {
        vec![
            ("https://example.com", Some(("https://example.com/", "example.com", "/"))),
            ("https://example.com/", Some(("https://example.com/", "example.com", "/"))),
            ("HTTP://EXAMPLE.COM:80/A/./B/../C?x=1#h", Some(("http://example.com/A/C?x=1#h", "example.com", "/A/C"))),
            ("https://example.com:443/", Some(("https://example.com/", "example.com", "/"))),
            ("https://example.com:8443/project/opaque-canary?view=details#section", Some(("https://example.com:8443/project/opaque-canary?view=details#section", "example.com", "/project/opaque-canary"))),
            ("http://user:pass@host/", Some(("http://user:pass@host/", "host", "/"))),
            ("http://@host/", Some(("http://host/", "host", "/"))),
            ("http://:@host/", Some(("http://host/", "host", "/"))),
            ("http://user@/path", None),
            ("http://us%40er:p%3Aw@host", Some(("http://us%40er:p%3Aw@host/", "host", "/"))),
            ("http://a:b@c:d@host/", Some(("http://a:b%40c%3Ad@host/", "host", "/"))),
            ("http://[::1]:8080/x", Some(("http://[::1]:8080/x", "[::1]", "/x"))),
            ("http://[2001:DB8:0:0:0:0:0:1]/", Some(("http://[2001:db8::1]/", "[2001:db8::1]", "/"))),
            ("http://[::ffff:1.2.3.4]/", Some(("http://[::ffff:102:304]/", "[::ffff:102:304]", "/"))),
            ("http://[1:0:0:2:0:0:0:3]/", Some(("http://[1:0:0:2::3]/", "[1:0:0:2::3]", "/"))),
            ("http://[::1/", None),
            ("http://[zz::1]/", None),
            ("http://0x7f.1/", Some(("http://127.0.0.1/", "127.0.0.1", "/"))),
            ("http://127.1/", Some(("http://127.0.0.1/", "127.0.0.1", "/"))),
            ("http://2130706433/", Some(("http://127.0.0.1/", "127.0.0.1", "/"))),
            ("http://0177.0.0.1/", Some(("http://127.0.0.1/", "127.0.0.1", "/"))),
            ("http://1.2.3.256/", None),
            ("http://1.2.3.4.5/", None),
            ("http://example.com./", Some(("http://example.com./", "example.com.", "/"))),
            ("http://EXAMPLE.com/Path", Some(("http://example.com/Path", "example.com", "/Path"))),
            ("http://exa%41mple.com/", Some(("http://exaample.com/", "exaample.com", "/"))),
            ("http://exa mple.com/", None),
            ("http://ex%25ample.com/", None),
            ("http://m\u{fc}nchen.de/stra\u{df}e", Some(("http://xn--mnchen-3ya.de/stra%C3%9Fe", "xn--mnchen-3ya.de", "/stra%C3%9Fe"))),
            ("http://:80/", None),
            ("http://host:/x", Some(("http://host/x", "host", "/x"))),
            ("http://host:0080/x", Some(("http://host/x", "host", "/x"))),
            ("http://host:65536/x", None),
            ("http://host:abc/x", None),
            ("http:example.com", Some(("http://example.com/", "example.com", "/"))),
            ("http:/example.com/a", Some(("http://example.com/a", "example.com", "/a"))),
            ("http:\\\\example.com\\a\\b", Some(("http://example.com/a/b", "example.com", "/a/b"))),
            ("http:///example.com/a", Some(("http://example.com/a", "example.com", "/a"))),
            ("http://", None),
            ("http:", None),
            ("https://example.com/%72eset/encoded-canary", Some(("https://example.com/%72eset/encoded-canary", "example.com", "/%72eset/encoded-canary"))),
            ("https://example.com/%invalid/opaque-canary", Some(("https://example.com/%invalid/opaque-canary", "example.com", "/%invalid/opaque-canary"))),
            ("https://example.com/a%2e/b/%2E%2e/c", Some(("https://example.com/a%2e/c", "example.com", "/a%2e/c"))),
            ("https://example.com/a^b`c{d}e|f\"g<h>i j", Some(("https://example.com/a%5Eb%60c%7Bd%7De|f%22g%3Ch%3Ei%20j", "example.com", "/a%5Eb%60c%7Bd%7De|f%22g%3Ch%3Ei%20j"))),
            ("https://example.com/../..", Some(("https://example.com/", "example.com", "/"))),
            ("https://example.com/a/..", Some(("https://example.com/", "example.com", "/"))),
            ("https://example.com/a/.", Some(("https://example.com/a/", "example.com", "/a/"))),
            ("https://example.com//a//b", Some(("https://example.com//a//b", "example.com", "//a//b"))),
            ("https://example.com/p?q=1 2&x#f g", Some(("https://example.com/p?q=1%202&x#f%20g", "example.com", "/p"))),
            ("https://hooks.slack.com/services/T000/B000/slack-canary", Some(("https://hooks.slack.com/services/T000/B000/slack-canary", "hooks.slack.com", "/services/T000/B000/slack-canary"))),
            ("https://files.example.com/object-canary?X-Amz-Signature=signature-canary", Some(("https://files.example.com/object-canary?X-Amz-Signature=signature-canary", "files.example.com", "/object-canary"))),
            ("foo://Host/Path", Some(("foo://Host/Path", "Host", "/Path"))),
            ("foo://host", Some(("foo://host", "host", ""))),
            ("foo://host?x", Some(("foo://host?x", "host", ""))),
            ("foo://host#x", Some(("foo://host#x", "host", ""))),
            ("foo:///x", Some(("foo:///x", "", "/x"))),
            ("foo://", Some(("foo://", "", ""))),
            ("foo://:80/", None),
            ("foo://host:80/x", Some(("foo://host:80/x", "host", "/x"))),
            ("foo://us er@host/x", Some(("foo://us%20er@host/x", "host", "/x"))),
            ("foo://ho st/x", None),
            ("foo://ho%41st/x", Some(("foo://ho%41st/x", "ho%41st", "/x"))),
            ("foo://[::1]:9/x", Some(("foo://[::1]:9/x", "[::1]", "/x"))),
            ("foo://host\\x", None),
            ("postgres://u:p@h:5432/db", Some(("postgres://u:p@h:5432/db", "h", "/db"))),
            ("ftp://h/x y", Some(("ftp://h/x%20y", "h", "/x%20y"))),
            ("ftp://h:21/", Some(("ftp://h/", "h", "/"))),
            ("ws://h:80/", Some(("ws://h/", "h", "/"))),
            ("wss://h:443/", Some(("wss://h/", "h", "/"))),
            ("file:///etc/passwd", Some(("file:///etc/passwd", "", "/etc/passwd"))),
            ("file://host/x", Some(("file://host/x", "host", "/x"))),
            ("file://localhost/x", Some(("file:///x", "", "/x"))),
            ("file://user@host/x", None),
            ("file:/x", Some(("file:///x", "", "/x"))),
            ("file:x", Some(("file:///x", "", "/x"))),
            ("not a url", None),
            ("", None),
            ("  https://example.com/x  ", Some(("https://example.com/x", "example.com", "/x"))),
            ("ht\u{9}tp://exa\u{a}mple.com/", Some(("http://example.com/", "example.com", "/"))),
        ]
    }

    #[test]
    fn parse_matches_the_url_constructor() {
        for (input, expected) in rows() {
            let parsed = ParsedUrl::parse(input);
            match (parsed, expected) {
                (None, None) => {}
                (Some(url), Some((href, hostname, pathname))) => {
                    assert_eq!(url.href(), href, "href of {input:?}");
                    assert_eq!(url.host, hostname, "hostname of {input:?}");
                    assert_eq!(url.path, pathname, "pathname of {input:?}");
                }
                (parsed, expected) => {
                    panic!("{input:?}: parsed {parsed:?}, expected {expected:?}");
                }
            }
        }
    }

    #[test]
    fn a_url_without_an_authority_is_not_parsed() {
        let inputs = ["foo:bar", "foo:/bar", "mailto:a@b.c", "javascript:alert(1)"];
        for input in inputs {
            assert_eq!(ParsedUrl::parse(input), None, "{input:?}");
        }
    }

    #[test]
    fn credentials_are_percent_encoded_with_the_userinfo_set() {
        let cases = [
            ("http://user:pass@host/", "user", "pass"),
            ("http://us%40er:p%3Aw@host", "us%40er", "p%3Aw"),
            ("http://a:b@c:d@host/", "a", "b%40c%3Ad"),
            ("foo://us er@host/x", "us%20er", ""),
            ("postgres://u:p@h:5432/db", "u", "p"),
        ];
        for (input, username, password) in cases {
            let url = ParsedUrl::parse(input).expect("the probe parsed this URL");
            assert_eq!(url.username, username, "{input:?}");
            assert_eq!(url.password, password, "{input:?}");
        }
    }

    #[test]
    fn search_param_names_are_form_decoded() {
        let cases: [(&str, &[&str]); 5] = [
            ("HTTP://EXAMPLE.COM:80/A/./B/../C?x=1#h", &["x"]),
            (
                "https://example.com:8443/project/opaque-canary?view=details#section",
                &["view"],
            ),
            ("https://example.com/p?q=1 2&x#f g", &["q", "x"]),
            (
                "https://files.example.com/object-canary?X-Amz-Signature=signature-canary",
                &["X-Amz-Signature"],
            ),
            ("foo://host?x", &["x"]),
        ];
        for (input, names) in cases {
            let url = ParsedUrl::parse(input).expect("the probe parsed this URL");
            assert_eq!(url.search_param_names(), names, "{input:?}");
        }
        let encoded = ParsedUrl::parse("http://h/?a+b=1&&%41=2&=3").expect("parses");
        assert_eq!(encoded.search_param_names(), ["a b", "A", ""]);
    }

    #[test]
    fn clearing_and_the_pathname_setter_follow_the_url_setters() {
        let mut url =
            ParsedUrl::parse("https://u:p@example.com:8443/a/b?q=1#frag").expect("parses");
        url.set_pathname("/[REDACTED]");
        url.clear_credentials_query_and_fragment();
        assert_eq!(url.href(), "https://example.com:8443/[REDACTED]");
        url.set_pathname("x y");
        assert_eq!(url.href(), "https://example.com:8443/x%20y");
    }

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
