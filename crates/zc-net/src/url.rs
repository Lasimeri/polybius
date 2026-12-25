//! `Url`: the WHATWG URL parser and serializer, plus percent-encoding and query helpers.
//!
//! The port has no TypeScript file for this: it replaces `new URL(...)`, `URLSearchParams`,
//! `encodeURIComponent` and `decodeURIComponent` as the ZCodium adapters use them (grep
//! `new URL(` in `adapters/src`: model endpoints, OAuth callbacks, MCP server URLs, plugin
//! downloads, redirects resolved with `new URL(location, currentUrl)`).
//!
//! Schemes: `http`, `https`, `ws`, `wss`, `ftp` and `file` follow the special-scheme rules
//! (backslashes are slashes, default ports are dropped, hosts are lowercased, IPv4 forms such as
//! `127.1` and `0x7f.1` are normalized, IPv6 is compressed). Any other scheme is parsed as a
//! non-special URL (`zcode://oauth/callback`, `mailto:a@b`).
//!
//! Differences from the WHATWG standard (the reference is bun's `URL`, vectors in the tests):
//! host names are lowercased and punycoded but not run through the UTS 46 mapping table (no
//! NFC, no soft-hyphen removal, no full-width folding); Windows drive-letter rules of `file:`
//! URLs are not implemented (Linux only).
//!
//! Error texts, log lines and debug texts name an address without its secrets:
//! [`Url::href_for_message`] for a parsed one, [`address_for_message`] for a text.

use std::fmt;
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::error::NetError;

/// Why a URL could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlErrorKind {
    /// The input has no scheme and no base URL was given.
    RelativeWithoutBase,
    /// The base URL has an opaque path (`mailto:`), so only a fragment can be resolved.
    OpaqueBase,
    /// A special scheme needs a host and there is none.
    EmptyHost,
    /// The host contains a forbidden code point or cannot be converted to ASCII.
    InvalidHost,
    /// The host is a malformed IPv4 address.
    InvalidIpv4,
    /// The host is a malformed IPv6 address.
    InvalidIpv6,
    /// The port is not a number in 0..=65535.
    InvalidPort,
}

impl UrlErrorKind {
    fn text(self) -> &'static str {
        match self {
            UrlErrorKind::RelativeWithoutBase => "relative URL without a base",
            UrlErrorKind::OpaqueBase => "the base URL cannot be a base",
            UrlErrorKind::EmptyHost => "empty host",
            UrlErrorKind::InvalidHost => "invalid host",
            UrlErrorKind::InvalidIpv4 => "invalid IPv4 address",
            UrlErrorKind::InvalidIpv6 => "invalid IPv6 address",
            UrlErrorKind::InvalidPort => "invalid port",
        }
    }
}

/// `text` up to its first `?` or `#`; of what follows only that sign and three dots stay.
pub(crate) fn cut_at_query(text: &str) -> String {
    match text.find(['?', '#']) {
        Some(cut) => format!("{}...", &text[..=cut]),
        None => text.to_string(),
    }
}

/// An address that did not parse (or was not parsed), for an error text or a log line: cut as text,
/// without user name and password and without the content of its query and fragment. Where an `@`
/// stands outside what can be told as the authority, more is cut: only the scheme stays, and
/// nothing where that part may be a user name. A parsed address has [`Url::href_for_message`].
pub fn address_for_message(text: &str) -> String {
    let text = text.trim();
    let Some(at) = text.rfind('@') else {
        return cut_at_query(text);
    };
    let (scheme, rest) = split_scheme(text).unwrap_or(("", text));
    let prefix = &text[..text.len() - rest.len()];
    if let Some(authority) = rest.strip_prefix("//") {
        let start = prefix.len() + 2;
        let end = authority
            .find(['/', '\\', '?', '#'])
            .map_or(text.len(), |length| start + length);
        if at < end {
            return cut_at_query(&format!("{prefix}//{}", &text[at + 1..]));
        }
    }
    if rest.starts_with("//") || is_special_scheme(&scheme.to_ascii_lowercase()) {
        format!("{prefix}...")
    } else {
        "...".to_string()
    }
}

/// A URL parse failure (the port of the `TypeError: Invalid URL` that `new URL` throws).
///
/// RECORDED DEVIATION: its text and its debug text name the input through
/// [`address_for_message`], because no error text may carry a password, a key or a token.
#[derive(Clone, PartialEq, Eq)]
pub struct UrlError {
    kind: UrlErrorKind,
    input: String,
}

impl UrlError {
    fn new(kind: UrlErrorKind, input: &str) -> Self {
        UrlError {
            kind,
            input: input.to_string(),
        }
    }

    /// What went wrong.
    pub fn kind(&self) -> UrlErrorKind {
        self.kind
    }

    /// The text that was being parsed, whole: for a message use [`address_for_message`].
    pub fn input(&self) -> &str {
        &self.input
    }
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let input = address_for_message(&self.input);
        write!(f, "Invalid URL: {input} ({})", self.kind.text())
    }
}

impl fmt::Debug for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UrlError")
            .field("kind", &self.kind)
            .field("input", &address_for_message(&self.input))
            .finish()
    }
}

impl std::error::Error for UrlError {}

impl From<UrlError> for NetError {
    fn from(err: UrlError) -> Self {
        NetError::InvalidUrl(err.to_string())
    }
}

/// A parsed, normalized URL. Equality and hashing compare the normalized form. Its debug text is
/// [`Url::href_for_message`]: every type that holds a `Url` and derives `Debug` prints that.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Url {
    scheme: String,
    username: String,
    password: String,
    /// Serialized host (IPv6 in brackets); `None` for URLs without an authority.
    host: Option<String>,
    port: Option<u16>,
    path: String,
    opaque: bool,
    query: Option<String>,
    fragment: Option<String>,
}

// ---- percent-encoding sets ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum Set {
    C0,
    Fragment,
    Query,
    SpecialQuery,
    Path,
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

fn push_escaped(out: &mut String, byte: u8) {
    out.push('%');
    out.push(HEX_UPPER[usize::from(byte >> 4)] as char);
    out.push(HEX_UPPER[usize::from(byte & 15)] as char);
}

fn encode(input: &str, set: Set) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if needs_encoding(set, byte) {
            push_escaped(&mut out, byte);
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

/// Decodes `%XX` sequences leniently: a `%` that is not followed by two hex digits stays as it
/// is (the "percent-decode" algorithm of the URL standard).
pub fn percent_decode(input: &str) -> Vec<u8> {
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
    out
}

/// Like [`percent_decode`], with invalid UTF-8 replaced by U+FFFD.
pub fn percent_decode_lossy(input: &str) -> String {
    String::from_utf8_lossy(&percent_decode(input)).into_owned()
}

fn is_uri_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        )
}

fn is_uri_reserved(byte: u8) -> bool {
    matches!(
        byte,
        b';' | b',' | b'/' | b'?' | b':' | b'@' | b'&' | b'=' | b'+' | b'$' | b'#'
    )
}

/// `encodeURIComponent`.
pub fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if is_uri_unreserved(byte) {
            out.push(char::from(byte));
        } else {
            push_escaped(&mut out, byte);
        }
    }
    out
}

/// `encodeURI`.
pub fn encode_uri(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if is_uri_unreserved(byte) || is_uri_reserved(byte) {
            out.push(char::from(byte));
        } else {
            push_escaped(&mut out, byte);
        }
    }
    out
}

/// `decodeURIComponent`: `None` where JavaScript throws `URIError` (a malformed escape or a
/// result that is not valid UTF-8).
pub fn decode_uri_component(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value)?;
            let low = bytes.get(index + 2).copied().and_then(hex_value)?;
            out.push(high << 4 | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn push_form_encoded(out: &mut String, text: &str) {
    for &byte in text.as_bytes() {
        match byte {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' => out.push(char::from(byte)),
            _ if byte.is_ascii_alphanumeric() => out.push(char::from(byte)),
            _ => push_escaped(out, byte),
        }
    }
}

/// Serializes pairs as `application/x-www-form-urlencoded` (the output of
/// `URLSearchParams.toString()`).
pub fn form_urlencode<K: AsRef<str>, V: AsRef<str>>(pairs: &[(K, V)]) -> String {
    let mut builder = QueryBuilder::new();
    for (key, value) in pairs {
        builder.push(key.as_ref(), value.as_ref());
    }
    builder.finish()
}

/// Parses `application/x-www-form-urlencoded` text into pairs: `&` separates pairs (empty
/// sequences are skipped), the first `=` separates name and value, `+` is a space, escapes are
/// decoded with invalid UTF-8 replaced by U+FFFD. A leading `?` is not special here; use
/// [`search_params`] for the `URLSearchParams` constructor behaviour.
pub fn form_urldecode(input: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for sequence in input.split('&') {
        if sequence.is_empty() {
            continue;
        }
        let (name, value) = match sequence.find('=') {
            Some(index) => (&sequence[..index], &sequence[index + 1..]),
            None => (sequence, ""),
        };
        pairs.push((
            percent_decode_lossy(&name.replace('+', " ")),
            percent_decode_lossy(&value.replace('+', " ")),
        ));
    }
    pairs
}

/// `new URLSearchParams(text)`: one leading `?` is dropped, then [`form_urldecode`].
pub fn search_params(text: &str) -> Vec<(String, String)> {
    form_urldecode(text.strip_prefix('?').unwrap_or(text))
}

/// Builds a query string of `name=value` pairs in `application/x-www-form-urlencoded` form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryBuilder {
    buffer: String,
}

impl QueryBuilder {
    /// An empty builder.
    pub fn new() -> Self {
        QueryBuilder {
            buffer: String::new(),
        }
    }

    /// Adds a pair (`URLSearchParams.append`).
    pub fn push(&mut self, name: &str, value: &str) {
        if !self.buffer.is_empty() {
            self.buffer.push('&');
        }
        push_form_encoded(&mut self.buffer, name);
        self.buffer.push('=');
        push_form_encoded(&mut self.buffer, value);
    }

    /// Adds a pair and returns the builder (chaining form of [`QueryBuilder::push`]).
    pub fn append(mut self, name: &str, value: &str) -> Self {
        self.push(name, value);
        self
    }

    /// True when no pair was added.
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// The query string, without a leading `?`.
    pub fn finish(self) -> String {
        self.buffer
    }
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

fn parse_host(input: &str, special: bool, original: &str) -> Result<String, UrlError> {
    if let Some(inner) = input.strip_prefix('[') {
        let Some(inner) = inner.strip_suffix(']') else {
            return Err(UrlError::new(UrlErrorKind::InvalidIpv6, original));
        };
        let address = Ipv6Addr::from_str(inner)
            .map_err(|_| UrlError::new(UrlErrorKind::InvalidIpv6, original))?;
        return Ok(format!("[{}]", serialize_ipv6(address.segments())));
    }
    if !special {
        if input.chars().any(is_forbidden_host_char) {
            return Err(UrlError::new(UrlErrorKind::InvalidHost, original));
        }
        return Ok(encode(input, Set::C0));
    }
    let decoded = percent_decode_lossy(input);
    let ascii = domain_to_ascii(&decoded)
        .ok_or_else(|| UrlError::new(UrlErrorKind::InvalidHost, original))?;
    if ascii.is_empty() {
        return Err(UrlError::new(UrlErrorKind::EmptyHost, original));
    }
    if ascii.chars().any(is_forbidden_domain_char) {
        return Err(UrlError::new(UrlErrorKind::InvalidHost, original));
    }
    if ends_in_a_number(&ascii) {
        return parse_ipv4(&ascii)
            .ok_or_else(|| UrlError::new(UrlErrorKind::InvalidIpv4, original));
    }
    Ok(ascii)
}

// ---- parsing ----

struct Authority {
    username: String,
    password: String,
    host: String,
    port: Option<u16>,
}

fn parse_port(text: &str, scheme: &str, original: &str) -> Result<Option<u16>, UrlError> {
    if text.is_empty() {
        return Ok(None);
    }
    let mut value: u32 = 0;
    for byte in text.bytes() {
        if !byte.is_ascii_digit() {
            return Err(UrlError::new(UrlErrorKind::InvalidPort, original));
        }
        value = (value * 10 + u32::from(byte - b'0')).min(70_000);
    }
    let port =
        u16::try_from(value).map_err(|_| UrlError::new(UrlErrorKind::InvalidPort, original))?;
    Ok(if default_port(scheme) == Some(port) {
        None
    } else {
        Some(port)
    })
}

fn split_host_port<'a>(
    host_port: &'a str,
    original: &str,
) -> Result<(&'a str, Option<&'a str>), UrlError> {
    if host_port.starts_with('[') {
        let close = host_port
            .find(']')
            .ok_or_else(|| UrlError::new(UrlErrorKind::InvalidIpv6, original))?;
        let rest = &host_port[close + 1..];
        return match rest {
            "" => Ok((&host_port[..=close], None)),
            _ => match rest.strip_prefix(':') {
                Some(port) => Ok((&host_port[..=close], Some(port))),
                None => Err(UrlError::new(UrlErrorKind::InvalidHost, original)),
            },
        };
    }
    Ok(match host_port.find(':') {
        Some(index) => (&host_port[..index], Some(&host_port[index + 1..])),
        None => (host_port, None),
    })
}

fn parse_authority(
    auth: &str,
    scheme: &str,
    special: bool,
    original: &str,
) -> Result<Authority, UrlError> {
    let (userinfo, host_port) = match auth.rfind('@') {
        Some(index) => (Some(&auth[..index]), &auth[index + 1..]),
        None => (None, auth),
    };
    if userinfo.is_some() && host_port.is_empty() {
        return Err(UrlError::new(UrlErrorKind::EmptyHost, original));
    }
    let (host_text, port_text) = split_host_port(host_port, original)?;
    if host_text.is_empty() && (special || port_text.is_some()) {
        return Err(UrlError::new(UrlErrorKind::EmptyHost, original));
    }
    let host = if host_text.is_empty() {
        String::new()
    } else {
        parse_host(host_text, special, original)?
    };
    let port = match port_text {
        Some(text) => parse_port(text, scheme, original)?,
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
    Ok(Authority {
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
/// percent-encodes. Returns the serialized path (always starting with `/`, or empty for a
/// non-special URL whose path is empty).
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

fn encode_query(query: Option<&str>, special: bool) -> Option<String> {
    query.map(|text| {
        encode(
            text,
            if special {
                Set::SpecialQuery
            } else {
                Set::Query
            },
        )
    })
}

fn encode_fragment(fragment: Option<&str>) -> Option<String> {
    fragment.map(|text| encode(text, Set::Fragment))
}

impl Url {
    /// Parses an absolute URL (`new URL(text)`).
    pub fn parse(input: &str) -> Result<Url, UrlError> {
        Url::parse_with_base(input, None)
    }

    /// Parses `input` against an optional base (`new URL(input, base)`).
    pub fn parse_with_base(input: &str, base: Option<&Url>) -> Result<Url, UrlError> {
        let trimmed = input.trim_matches(|ch: char| ch <= ' ');
        let cleaned: String = trimmed
            .chars()
            .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
            .collect();
        match split_scheme(&cleaned) {
            Some((scheme, rest)) => {
                parse_with_scheme(&scheme.to_ascii_lowercase(), rest, base, input)
            }
            None => match base {
                None => Err(UrlError::new(UrlErrorKind::RelativeWithoutBase, input)),
                Some(base) => parse_relative(&cleaned, base, input),
            },
        }
    }

    /// Resolves `relative` against this URL (`new URL(relative, this)`).
    pub fn join(&self, relative: &str) -> Result<Url, UrlError> {
        Url::parse_with_base(relative, Some(self))
    }

    /// The scheme without the colon, lowercase (`https`).
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// True for `http`, `https`, `ws`, `wss`, `ftp` and `file`.
    pub fn is_special(&self) -> bool {
        is_special_scheme(&self.scheme)
    }

    /// True for `http` and `https`.
    pub fn is_http(&self) -> bool {
        self.scheme == "http" || self.scheme == "https"
    }

    /// True for the schemes that run over TLS (`https`, `wss`).
    pub fn is_secure(&self) -> bool {
        self.scheme == "https" || self.scheme == "wss"
    }

    /// The percent-encoded user name (empty when absent).
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The percent-encoded password (empty when absent).
    pub fn password(&self) -> &str {
        &self.password
    }

    /// `url.hostname`: the host as serialized (IPv6 in brackets), empty when there is none.
    pub fn hostname(&self) -> &str {
        self.host.as_deref().unwrap_or("")
    }

    /// The host without the brackets of an IPv6 literal: what a resolver, a TLS server name
    /// and a SOCKS request need. `None` for URLs without an authority.
    pub fn host_bare(&self) -> Option<&str> {
        let host = self.host.as_deref()?;
        Some(
            host.strip_prefix('[')
                .and_then(|inner| inner.strip_suffix(']'))
                .unwrap_or(host),
        )
    }

    /// The explicit port, `None` when absent or equal to the scheme's default.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// The explicit port, or the default of the scheme.
    pub fn port_or_default(&self) -> Option<u16> {
        self.port.or_else(|| default_port(&self.scheme))
    }

    /// `url.host`: the host and the explicit port (`example.com:8443`).
    pub fn host(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{}", self.hostname(), port),
            None => self.hostname().to_string(),
        }
    }

    /// `url.origin`: `scheme://host[:port]` for special schemes except `file`, the origin of the
    /// http or https URL inside a `blob:` URL, else `null`.
    pub fn origin(&self) -> String {
        if self.scheme == "blob" {
            return match Url::parse(&self.path) {
                Ok(inner) if inner.is_http() => inner.origin(),
                _ => "null".to_string(),
            };
        }
        if self.is_special() && self.scheme != "file" {
            format!("{}://{}", self.scheme, self.host())
        } else {
            "null".to_string()
        }
    }

    /// `url.pathname` (percent-encoded; the opaque path of a `mailto:` URL).
    pub fn pathname(&self) -> &str {
        &self.path
    }

    /// The query without the `?`, `None` when absent (an empty query is `Some("")`).
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// `url.search`: `?query`, or an empty string when the query is absent or empty.
    pub fn search(&self) -> String {
        match self.query.as_deref() {
            Some(query) if !query.is_empty() => format!("?{query}"),
            _ => String::new(),
        }
    }

    /// The fragment without the `#`, `None` when absent.
    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// `url.hash`: `#fragment`, or an empty string when the fragment is absent or empty.
    pub fn hash(&self) -> String {
        match self.fragment.as_deref() {
            Some(fragment) if !fragment.is_empty() => format!("#{fragment}"),
            _ => String::new(),
        }
    }

    /// `url.href`: the serialization.
    pub fn href(&self) -> String {
        self.serialize(true)
    }

    /// The serialization without the fragment (what goes on the wire and into cache keys).
    pub fn without_fragment(&self) -> String {
        self.serialize(false)
    }

    /// The request target of an origin-form request line: path and query.
    pub fn path_and_query(&self) -> String {
        match self.query.as_deref() {
            Some(query) => format!("{}?{}", self.path, query),
            None => self.path.clone(),
        }
    }

    /// The address for an error text or a log line: scheme, host, port and path. The user name and
    /// the password are left out; a query or a fragment with content is only marked (`?...`,
    /// `#...`), because either can carry a token. An opaque address with an `@` is not named at
    /// all: `user:password@host` parses as one, with the user name as its scheme. For the
    /// address itself use [`Url::href`].
    pub fn href_for_message(&self) -> String {
        if self.opaque && self.path.contains('@') {
            return "...".to_string();
        }
        let mark = |part: Option<&str>| {
            part.filter(|text| !text.is_empty())
                .map(|_| "...".to_string())
        };
        let shown = Url {
            username: String::new(),
            password: String::new(),
            query: mark(self.query()),
            fragment: mark(self.fragment()),
            ..self.clone()
        };
        shown.href()
    }

    /// This address without its host, which the parser gives for no `http` address.
    #[cfg(test)]
    pub(crate) fn without_host(mut self) -> Url {
        self.host = None;
        self
    }

    fn serialize(&self, with_fragment: bool) -> String {
        let mut out = String::with_capacity(48 + self.path.len());
        out.push_str(&self.scheme);
        out.push(':');
        if let Some(host) = &self.host {
            out.push_str("//");
            if !self.username.is_empty() || !self.password.is_empty() {
                out.push_str(&self.username);
                if !self.password.is_empty() {
                    out.push(':');
                    out.push_str(&self.password);
                }
                out.push('@');
            }
            out.push_str(host);
            if let Some(port) = self.port {
                out.push(':');
                out.push_str(&port.to_string());
            }
        } else if !self.opaque && self.path.starts_with("//") {
            out.push_str("/.");
        }
        out.push_str(&self.path);
        if let Some(query) = &self.query {
            out.push('?');
            out.push_str(query);
        }
        if with_fragment && let Some(fragment) = &self.fragment {
            out.push('#');
            out.push_str(fragment);
        }
        out
    }

    /// Sets the path (`url.pathname = ...`); ignored for URLs with an opaque path.
    pub fn set_path(&mut self, path: &str) {
        if !self.opaque {
            let special = self.is_special();
            let text: String = path
                .chars()
                .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
                .collect();
            let text = if text.starts_with('/') || (special && text.starts_with('\\')) {
                text
            } else {
                format!("/{text}")
            };
            self.path = parse_path(&text, special);
        }
    }

    /// Sets or clears the query (the text without `?`; it is percent-encoded here).
    pub fn set_query(&mut self, query: Option<&str>) {
        self.query = encode_query(query, self.is_special());
    }

    /// Sets or clears the fragment (the text without `#`).
    pub fn set_fragment(&mut self, fragment: Option<&str>) {
        self.fragment = encode_fragment(fragment);
    }

    /// Sets the port; the scheme's default port is stored as `None`.
    pub fn set_port(&mut self, port: Option<u16>) {
        self.port = match port {
            Some(value) if default_port(&self.scheme) == Some(value) => None,
            other => other,
        };
    }

    /// Sets the user name and password (both percent-encoded here); empty strings clear them.
    pub fn set_credentials(&mut self, username: &str, password: &str) {
        if self.host.as_deref().is_some_and(|host| !host.is_empty()) {
            self.username = encode(username, Set::Userinfo);
            self.password = encode(password, Set::Userinfo);
        }
    }

    /// The query as decoded `(name, value)` pairs (`url.searchParams`).
    pub fn query_pairs(&self) -> Vec<(String, String)> {
        form_urldecode(self.query.as_deref().unwrap_or(""))
    }

    /// Appends one pair to the query (`url.searchParams.append`).
    pub fn append_query_pair(&mut self, name: &str, value: &str) {
        let mut builder = QueryBuilder::new();
        builder.push(name, value);
        let addition = builder.finish();
        self.query = Some(match self.query.take() {
            Some(existing) if !existing.is_empty() => format!("{existing}&{addition}"),
            _ => addition,
        });
    }

    /// Replaces the query by the given pairs; an empty list clears the query.
    pub fn set_query_pairs<K: AsRef<str>, V: AsRef<str>>(&mut self, pairs: &[(K, V)]) {
        self.query = if pairs.is_empty() {
            None
        } else {
            Some(form_urlencode(pairs))
        };
    }

    /// The file system path of a `file:` URL (percent-decoded; the host must be empty or
    /// `localhost`).
    pub fn to_file_path(&self) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        if self.scheme != "file" || self.host.as_deref().is_some_and(|host| !host.is_empty()) {
            return None;
        }
        let bytes = percent_decode(&self.path);
        if bytes.contains(&0) {
            return None;
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
    }

    /// The `file:` URL of an absolute path (`url.pathToFileURL`).
    pub fn from_file_path(path: &Path) -> Option<Url> {
        use std::os::unix::ffi::OsStrExt;
        if !path.is_absolute() {
            return None;
        }
        let mut encoded = String::new();
        for &byte in path.as_os_str().as_bytes() {
            if byte == b'%' || needs_encoding(Set::Path, byte) {
                push_escaped(&mut encoded, byte);
            } else {
                encoded.push(char::from(byte));
            }
        }
        Url::parse(&format!("file://{encoded}")).ok()
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.href())
    }
}

impl fmt::Debug for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Url")
            .field(&self.href_for_message())
            .finish()
    }
}

impl FromStr for Url {
    type Err = UrlError;

    fn from_str(text: &str) -> Result<Url, UrlError> {
        Url::parse(text)
    }
}

fn blank(scheme: &str) -> Url {
    Url {
        scheme: scheme.to_string(),
        username: String::new(),
        password: String::new(),
        host: None,
        port: None,
        path: String::new(),
        opaque: false,
        query: None,
        fragment: None,
    }
}

fn parse_with_scheme(
    scheme: &str,
    rest: &str,
    base: Option<&Url>,
    original: &str,
) -> Result<Url, UrlError> {
    if scheme == "file" {
        let file_base = base.filter(|candidate| candidate.scheme == "file");
        return parse_file(rest, file_base, original);
    }
    let special = is_special_scheme(scheme);
    if special {
        if let Some(base) = base
            && base.scheme == scheme
            && !rest.starts_with("//")
        {
            return parse_relative(rest, base, original);
        }
        let after_slashes = rest.trim_start_matches(['/', '\\']);
        return parse_with_authority(scheme, after_slashes, original);
    }
    if let Some(after) = rest.strip_prefix("//") {
        return parse_with_authority(scheme, after, original);
    }
    let (path_text, query, fragment) = split_tail(rest);
    let mut url = blank(scheme);
    if rest.starts_with('/') {
        url.path = parse_path(path_text, false);
    } else {
        url.opaque = true;
        url.path = encode(path_text, Set::C0);
        if query.is_none() && fragment.is_none() {
            url.path.truncate(url.path.trim_end_matches(' ').len());
        }
    }
    url.query = encode_query(query, false);
    url.fragment = encode_fragment(fragment);
    Ok(url)
}

/// Parses everything after the slashes that follow `scheme:` (authority, path, query, fragment).
fn parse_with_authority(scheme: &str, text: &str, original: &str) -> Result<Url, UrlError> {
    let special = is_special_scheme(scheme);
    let end = text
        .find(|ch: char| matches!(ch, '/' | '?' | '#') || (special && ch == '\\'))
        .unwrap_or(text.len());
    let (auth, tail) = text.split_at(end);
    let authority = parse_authority(auth, scheme, special, original)?;
    let (path_text, query, fragment) = split_tail(tail);
    let mut url = blank(scheme);
    url.username = authority.username;
    url.password = authority.password;
    url.host = Some(authority.host);
    url.port = authority.port;
    url.path = parse_path(path_text, special);
    url.query = encode_query(query, special);
    url.fragment = encode_fragment(fragment);
    Ok(url)
}

fn parse_file(rest: &str, base: Option<&Url>, original: &str) -> Result<Url, UrlError> {
    let mut chars = rest.chars();
    let double_slash = matches!((chars.next(), chars.next()), (Some(a), Some(b)) if is_slash(a, true) && is_slash(b, true));
    if double_slash {
        return parse_file_host(&rest[2..], original);
    }
    if let Some(base) = base {
        return parse_relative(rest, base, original);
    }
    let (path_text, query, fragment) = split_tail(rest);
    let mut url = blank("file");
    url.host = Some(String::new());
    url.path = parse_path(path_text, true);
    url.query = encode_query(query, true);
    url.fragment = encode_fragment(fragment);
    Ok(url)
}

/// The file host state: `text` starts right after `file://`.
fn parse_file_host(text: &str, original: &str) -> Result<Url, UrlError> {
    let end = text.find(['/', '\\', '?', '#']).unwrap_or(text.len());
    let (host_text, tail) = text.split_at(end);
    let host = if host_text.is_empty() {
        String::new()
    } else {
        let parsed = parse_host(host_text, true, original)?;
        if parsed == "localhost" {
            String::new()
        } else {
            parsed
        }
    };
    let (path_text, query, fragment) = split_tail(tail);
    let mut url = blank("file");
    url.host = Some(host);
    url.path = parse_path(path_text, true);
    url.query = encode_query(query, true);
    url.fragment = encode_fragment(fragment);
    Ok(url)
}

/// Resolves a scheme-less reference (already cleaned) against `base`.
fn parse_relative(input: &str, base: &Url, original: &str) -> Result<Url, UrlError> {
    let special = base.is_special();
    if base.opaque {
        return match input.strip_prefix('#') {
            Some(fragment) => {
                let mut url = base.clone();
                url.fragment = encode_fragment(Some(fragment));
                Ok(url)
            }
            None => Err(UrlError::new(UrlErrorKind::OpaqueBase, original)),
        };
    }
    let mut chars = input.chars();
    let first = chars.next();
    let second = chars.next();
    let mut url = blank(&base.scheme);
    match first {
        None => {
            copy_authority(&mut url, base);
            url.path = base.path.clone();
            url.query = base.query.clone();
        }
        Some(ch) if is_slash(ch, special) => {
            if second.is_some_and(|next| is_slash(next, special)) {
                if base.scheme == "file" {
                    return parse_file_host(&input[2..], original);
                }
                let after = if special {
                    input.trim_start_matches(['/', '\\'])
                } else {
                    &input[2..]
                };
                return parse_with_authority(&base.scheme, after, original);
            }
            copy_authority(&mut url, base);
            let (path_text, query, fragment) = split_tail(input);
            url.path = parse_path(path_text, special);
            url.query = encode_query(query, special);
            url.fragment = encode_fragment(fragment);
        }
        Some('?') => {
            copy_authority(&mut url, base);
            url.path = base.path.clone();
            let (_, query, fragment) = split_tail(input);
            url.query = encode_query(query, special);
            url.fragment = encode_fragment(fragment);
        }
        Some('#') => {
            copy_authority(&mut url, base);
            url.path = base.path.clone();
            url.query = base.query.clone();
            url.fragment = encode_fragment(input.strip_prefix('#'));
        }
        Some(_) => {
            copy_authority(&mut url, base);
            let (path_text, query, fragment) = split_tail(input);
            let directory = match base.path.rfind('/') {
                Some(index) => &base.path[..=index],
                None => "/",
            };
            url.path = parse_path(&format!("{directory}{path_text}"), special);
            url.query = encode_query(query, special);
            url.fragment = encode_fragment(fragment);
        }
    }
    Ok(url)
}

fn copy_authority(url: &mut Url, base: &Url) {
    url.username = base.username.clone();
    url.password = base.password.clone();
    url.host = base.host.clone();
    url.port = base.port;
}

#[cfg(test)]
mod tests {
    use super::*;

    type HrefCase = (&'static str, Option<&'static str>, Option<&'static str>);

    /// Generated with `bun lanes/f08/url_probe.mjs hrefs` (and `extra`): `new URL(input, base).href`.
    const HREF_CASES: &[HrefCase] = &[
        ("http://example.com", None, Some("http://example.com/")),
        (
            "HTTP://EXAMPLE.COM:80/A/./B/../C?x=1#h",
            None,
            Some("http://example.com/A/C?x=1#h"),
        ),
        (
            "https://example.com:443/",
            None,
            Some("https://example.com/"),
        ),
        (
            "https://example.com:8443",
            None,
            Some("https://example.com:8443/"),
        ),
        (
            "http://user:pa ss@host/",
            None,
            Some("http://user:pa%20ss@host/"),
        ),
        (
            "http://us%40er:p%3Aw@host",
            None,
            Some("http://us%40er:p%3Aw@host/"),
        ),
        ("http://@host/", None, Some("http://host/")),
        ("http://:@host/", None, Some("http://host/")),
        (
            "http://a:b@c:d@host/",
            None,
            Some("http://a:b%40c%3Ad@host/"),
        ),
        ("http://user@host", None, Some("http://user@host/")),
        ("http://user:@host", None, Some("http://user@host/")),
        (
            "http://127.0.0.1:11434/v1/chat/completions",
            None,
            Some("http://127.0.0.1:11434/v1/chat/completions"),
        ),
        (
            "http://localhost:3000",
            None,
            Some("http://localhost:3000/"),
        ),
        (
            "https://api.anthropic.com/v1/messages",
            None,
            Some("https://api.anthropic.com/v1/messages"),
        ),
        (
            "https://api.openai.com/v1/chat/completions?stream=true",
            None,
            Some("https://api.openai.com/v1/chat/completions?stream=true"),
        ),
        ("http://[::1]:8080/x", None, Some("http://[::1]:8080/x")),
        (
            "http://[2001:DB8:0:0:0:0:0:1]/",
            None,
            Some("http://[2001:db8::1]/"),
        ),
        (
            "http://[::ffff:1.2.3.4]/",
            None,
            Some("http://[::ffff:102:304]/"),
        ),
        (
            "http://[1:0:0:2:0:0:0:3]/",
            None,
            Some("http://[1:0:0:2::3]/"),
        ),
        ("http://[::]/", None, Some("http://[::]/")),
        ("http://[1::]/", None, Some("http://[1::]/")),
        ("http://[::1/", None, None),
        ("http://[zz::1]/", None, None),
        ("http://0x7f.1/", None, Some("http://127.0.0.1/")),
        ("http://127.1/", None, Some("http://127.0.0.1/")),
        ("http://2130706433/", None, Some("http://127.0.0.1/")),
        ("http://0177.0.0.1/", None, Some("http://127.0.0.1/")),
        ("http://1.2.3.256/", None, None),
        ("http://1.2.3/", None, Some("http://1.2.0.3/")),
        ("http://256.1/", None, None),
        ("http://1.2.3.4.5/", None, None),
        ("http://1.2.3.4./", None, Some("http://1.2.3.4/")),
        ("http://0x/", None, Some("http://0.0.0.0/")),
        ("http://example.1/", None, None),
        ("http://1.2.3.x/", None, Some("http://1.2.3.x/")),
        ("http://exa mple.com", None, None),
        ("http://exa%41mple.com", None, Some("http://exaample.com/")),
        ("http://ex<ample/", None, None),
        (
            "http://m\u{fc}nchen.de/",
            None,
            Some("http://xn--mnchen-3ya.de/"),
        ),
        ("http://EXAMPLE.com./", None, Some("http://example.com./")),
        (
            "http://a_b.example.com/",
            None,
            Some("http://a_b.example.com/"),
        ),
        ("http://%00/", None, None),
        ("http:///example.com", None, Some("http://example.com/")),
        ("http:example.com", None, Some("http://example.com/")),
        ("https:/example.com", None, Some("https://example.com/")),
        (
            "http:\\\\example.com\\a\\b",
            None,
            Some("http://example.com/a/b"),
        ),
        ("http://", None, None),
        ("http://?x", None, None),
        ("http:", None, None),
        ("http://example.com:/", None, Some("http://example.com/")),
        ("http://example.com:99999", None, None),
        (
            "http://example.com:65535/",
            None,
            Some("http://example.com:65535/"),
        ),
        ("http://example.com:65536/", None, None),
        ("http://example.com:abc", None, None),
        (
            "http://example.com:0080/",
            None,
            Some("http://example.com/"),
        ),
        ("http://example.com:0/", None, Some("http://example.com:0/")),
        ("ws://h:80/p", None, Some("ws://h/p")),
        ("wss://h:443/p", None, Some("wss://h/p")),
        ("ws://h:443/p", None, Some("ws://h:443/p")),
        ("http://h/a b/c d", None, Some("http://h/a%20b/c%20d")),
        ("http://h/%7Efoo/%zz", None, Some("http://h/%7Efoo/%zz")),
        ("http://h/a/b/../../../c", None, Some("http://h/c")),
        ("http://h/a/%2e%2E/b", None, Some("http://h/b")),
        ("http://h/a/.", None, Some("http://h/a/")),
        ("http://h/a/..", None, Some("http://h/")),
        ("http://h//a//b", None, Some("http://h//a//b")),
        ("http://h/\u{e9}", None, Some("http://h/%C3%A9")),
        ("http://h/a|b", None, Some("http://h/a|b")),
        ("http://h/{x}", None, Some("http://h/%7Bx%7D")),
        ("http://h/a\\b", None, Some("http://h/a/b")),
        ("http://h/a%2Fb", None, Some("http://h/a%2Fb")),
        ("http://h/./a", None, Some("http://h/a")),
        ("http://h/..", None, Some("http://h/")),
        (
            "http://h/a?b c=d e#f g",
            None,
            Some("http://h/a?b%20c=d%20e#f%20g"),
        ),
        ("http://h/?q='x'", None, Some("http://h/?q=%27x%27")),
        ("http://h/#a`b", None, Some("http://h/#a%60b")),
        ("http://h?x=1", None, Some("http://h/?x=1")),
        ("http://h#frag", None, Some("http://h/#frag")),
        ("http://h/?#", None, Some("http://h/?#")),
        ("http://h/?", None, Some("http://h/?")),
        ("http://h/#", None, Some("http://h/#")),
        (
            "http://a.com/path?query=%7B%22a%22%3A1%7D",
            None,
            Some("http://a.com/path?query=%7B%22a%22%3A1%7D"),
        ),
        (
            "http://h/?a=b&c=%zz&d=\u{e9}",
            None,
            Some("http://h/?a=b&c=%zz&d=%C3%A9"),
        ),
        ("http://h/p?x=<>\"", None, Some("http://h/p?x=%3C%3E%22")),
        (
            "ht\u{9}tp://exa\u{a}mple.com/",
            None,
            Some("http://example.com/"),
        ),
        ("  http://a/  ", None, Some("http://a/")),
        ("\u{1}http://a/\u{2}", None, Some("http://a/")),
        ("http://a/\u{9}b\u{a}", None, Some("http://a/b")),
        ("1http://x", None, None),
        ("://x", None, None),
        ("http//x", None, None),
        ("", None, None),
        ("example.com", None, None),
        ("/path", None, None),
        ("foo://bar/baz?x#y", None, Some("foo://bar/baz?x#y")),
        ("foo:bar", None, Some("foo:bar")),
        ("mailto:a@b.c", None, Some("mailto:a@b.c")),
        (
            "data:text/plain,hi there",
            None,
            Some("data:text/plain,hi there"),
        ),
        ("foo://", None, Some("foo://")),
        ("foo:///x", None, Some("foo:///x")),
        ("foo://Host:80/", None, Some("foo://Host:80/")),
        (
            "zcode://oauth/callback?code=1&state=2",
            None,
            Some("zcode://oauth/callback?code=1&state=2"),
        ),
        ("javascript:alert(1)", None, Some("javascript:alert(1)")),
        ("foo:/a/../b", None, Some("foo:/b")),
        ("foo://h/a/../b/./c", None, Some("foo://h/b/c")),
        ("foo://h/a b", None, Some("foo://h/a%20b")),
        ("foo:a b", None, Some("foo:a b")),
        ("foo://h/?q='x'", None, Some("foo://h/?q='x'")),
        ("foo://ho st/", None, None),
        ("file:///a/b", None, Some("file:///a/b")),
        ("file://host/a", None, Some("file://host/a")),
        ("file:///a/../b", None, Some("file:///b")),
        ("file:/a", None, Some("file:///a")),
        ("file:a", None, Some("file:///a")),
        ("file://localhost/a", None, Some("file:///a")),
        ("file:///a%20b/c d", None, Some("file:///a%20b/c%20d")),
        ("file://", None, Some("file:///")),
        ("file:///", None, Some("file:///")),
        (
            "",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/c?q"),
        ),
        (
            "d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/d"),
        ),
        (
            "./d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/d"),
        ),
        (
            "../d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/d"),
        ),
        (
            "../../d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/d"),
        ),
        (
            "../../../d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/d"),
        ),
        (
            "/d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/d"),
        ),
        (
            "//other.com/d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://other.com/d"),
        ),
        (
            "?n",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/c?n"),
        ),
        (
            "#n",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/c?q#n"),
        ),
        (
            "?n#m",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/c?n#m"),
        ),
        (
            "http:d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/d"),
        ),
        (
            "http:/d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/d"),
        ),
        (
            "http://x.com",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://x.com/"),
        ),
        (
            "https:d",
            Some("http://example.com/a/b/c?q#f"),
            Some("https://d/"),
        ),
        (
            "mailto:x",
            Some("http://example.com/a/b/c?q#f"),
            Some("mailto:x"),
        ),
        (
            "  d  ",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/d"),
        ),
        (
            "d?x#y",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/d?x#y"),
        ),
        (
            "d/",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/d/"),
        ),
        (
            ".",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/"),
        ),
        (
            "..",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/"),
        ),
        (
            "./",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/"),
        ),
        (
            "../",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/"),
        ),
        (
            "\\d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/d"),
        ),
        ("//", Some("http://example.com/a/b/c?q#f"), None),
        (
            "///d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://d/"),
        ),
        (
            "//u:p@h:81/x",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://u:p@h:81/x"),
        ),
        (
            "a b",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/a%20b"),
        ),
        (
            "d/../e",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/b/e"),
        ),
        (
            "%2e%2e/d",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://example.com/a/d"),
        ),
        (
            "http://example.com",
            Some("https://other/"),
            Some("http://example.com/"),
        ),
        (
            "a",
            Some("http://example.com"),
            Some("http://example.com/a"),
        ),
        (
            "../a",
            Some("http://example.com"),
            Some("http://example.com/a"),
        ),
        (
            "?x",
            Some("http://example.com"),
            Some("http://example.com/?x"),
        ),
        (
            "a",
            Some("http://example.com/"),
            Some("http://example.com/a"),
        ),
        (
            "x",
            Some("http://example.com/dir/"),
            Some("http://example.com/dir/x"),
        ),
        (
            "x",
            Some("http://example.com/dir"),
            Some("http://example.com/x"),
        ),
        (
            "/v1/messages",
            Some("https://api.example.com/anthropic"),
            Some("https://api.example.com/v1/messages"),
        ),
        (
            "v1/messages",
            Some("https://api.example.com/anthropic/"),
            Some("https://api.example.com/anthropic/v1/messages"),
        ),
        (
            "http://[::1]:3/x",
            Some("http://example.com/a/b/c?q#f"),
            Some("http://[::1]:3/x"),
        ),
        ("#x", Some("mailto:a@b"), Some("mailto:a@b#x")),
        ("c", Some("mailto:a@b"), None),
        ("", Some("mailto:a@b"), None),
        ("d", Some("file:///a/b/c"), Some("file:///a/b/d")),
        ("/d", Some("file:///a/b/c"), Some("file:///d")),
        ("//h/d", Some("file:///a/b/c"), Some("file://h/d")),
        ("../d", Some("file:///a/b/c"), Some("file:///a/d")),
        ("?x", Some("file:///a/b/c"), Some("file:///a/b/c?x")),
        ("file:d", Some("file:///a/b/c"), Some("file:///a/b/d")),
        ("c", Some("foo://host/a/b"), Some("foo://host/a/c")),
        ("/c", Some("foo://host/a/b"), Some("foo://host/c")),
        ("//h2/c", Some("foo://host/a/b"), Some("foo://h2/c")),
        ("../c", Some("foo://host/a/b"), Some("foo://host/c")),
        ("c", Some("foo:/a/b"), Some("foo:/a/c")),
        ("?q", Some("foo://host/a/b"), Some("foo://host/a/b?q")),
        ("c", Some("foo://host"), Some("foo://host/c")),
        ("http://h/a^b", None, Some("http://h/a%5Eb")),
        ("http://h/a'b", None, Some("http://h/a'b")),
        ("http://h/?a'b", None, Some("http://h/?a%27b")),
        ("foo://h/?a'b", None, Some("foo://h/?a'b")),
        ("http://u^|:p;=@h/", None, Some("http://u%5E%7C:p%3B%3D@h/")),
        ("http://h/#a^b|c", None, Some("http://h/#a^b|c")),
        ("http://h/a%2fb", None, Some("http://h/a%2fb")),
        ("http://h/\u{7f}", None, Some("http://h/%7F")),
        (
            "http://h/a$b&c=d+e,f;g@h:i",
            None,
            Some("http://h/a$b&c=d+e,f;g@h:i"),
        ),
        (
            "http://us\u{e9}r:p\u{e4}ss@h/",
            None,
            Some("http://us%C3%A9r:p%C3%A4ss@h/"),
        ),
        (
            "http://h/\u{e9}?\u{e9}#\u{e9}",
            None,
            Some("http://h/%C3%A9?%C3%A9#%C3%A9"),
        ),
        ("foo://h\u{e9}llo/", None, Some("foo://h%C3%A9llo/")),
        (
            "http://H\u{c9}LLO.example/",
            None,
            Some("http://xn--hllo-bpa.example/"),
        ),
        (
            "http://\u{4f8b}\u{3048}.jp/",
            None,
            Some("http://xn--r8jz45g.jp/"),
        ),
        ("http://a.b.c.d.e.f/", None, Some("http://a.b.c.d.e.f/")),
        ("http://[::1]:80/", None, Some("http://[::1]/")),
        ("http://[0:0:0:0:0:0:0:0]/", None, Some("http://[::]/")),
        (
            "http://[1:2:3:4:5:6:7:8]/",
            None,
            Some("http://[1:2:3:4:5:6:7:8]/"),
        ),
        ("http://[1:0:0:0:0:0:0:8]/", None, Some("http://[1::8]/")),
        (
            "http://[0:0:1:0:0:0:0:8]/",
            None,
            Some("http://[0:0:1::8]/"),
        ),
        ("http://[::ffff:0:1]/", None, Some("http://[::ffff:0:1]/")),
        (
            "http://[1:2:3:4:5:6:1.2.3.4]/",
            None,
            Some("http://[1:2:3:4:5:6:102:304]/"),
        ),
        ("http://[1::2::3]/", None, None),
        ("http://[12345::]/", None, None),
        ("http://h:80:80/", None, None),
        ("http://h:8 0/", None, None),
        ("http://:80/", None, None),
        ("http://u@/", None, None),
        ("http://[::1]x/", None, None),
        ("http://[::1]:x/", None, None),
        (
            "http://ex%61mple.com/%61",
            None,
            Some("http://example.com/%61"),
        ),
        ("http://ex%2Fample.com/", None, None),
        ("http://%E4%BE%8B.jp/", None, Some("http://xn--fsq.jp/")),
        (
            "http://h/a b?c d#e f",
            None,
            Some("http://h/a%20b?c%20d#e%20f"),
        ),
        ("http://h/?a#b#c", None, Some("http://h/?a#b#c")),
        ("http://h/?a?b", None, Some("http://h/?a?b")),
        ("http://h#a?b", None, Some("http://h/#a?b")),
        ("HtTp://H/", None, Some("http://h/")),
        ("http://h/%41%7e", None, Some("http://h/%41%7e")),
        ("http://h/a/b/%2E", None, Some("http://h/a/b/")),
        ("http://h/a/b/%2e%2e/c", None, Some("http://h/a/c")),
        ("http://h/a/b/.%2e/c", None, Some("http://h/a/c")),
        ("http://h/a/b/%2e./c", None, Some("http://h/a/c")),
        ("http://h/a/b/.../c", None, Some("http://h/a/b/.../c")),
        ("http://h/a/b/.a/c", None, Some("http://h/a/b/.a/c")),
        ("http://h/a/b/..a/c", None, Some("http://h/a/b/..a/c")),
    ];

    #[test]
    fn href_vectors_match_the_reference() {
        let mut failures = Vec::new();
        for (input, base, expected) in HREF_CASES {
            let base_url = base.map(|text| Url::parse(text).expect("base vectors are valid"));
            let got = Url::parse_with_base(input, base_url.as_ref())
                .ok()
                .map(|url| url.href());
            if got.as_deref() != *expected {
                failures.push(format!(
                    "{input:?} base {base:?}: got {got:?}, want {expected:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {} vectors differ:\n{}",
            failures.len(),
            HREF_CASES.len(),
            failures.join("\n")
        );
    }

    #[test]
    fn serialization_round_trips() {
        for (input, base, expected) in HREF_CASES {
            if base.is_some() {
                continue;
            }
            if let Some(href) = expected {
                let again = Url::parse(href).unwrap_or_else(|err| panic!("{href}: {err}"));
                assert_eq!(&again.href(), href, "reparse of {input:?}");
            }
        }
    }

    /// Generated with `bun lanes/f08/url_probe.mjs components`:
    /// protocol, username, password, hostname, port, pathname, search, hash, origin, host.
    const COMPONENT_CASES: &[(&str, [&str; 10])] = &[
        (
            "https://user:pass@Example.COM:8443/p/a/t/h?query=1&b=2#frag",
            [
                "https:",
                "user",
                "pass",
                "example.com",
                "8443",
                "/p/a/t/h",
                "?query=1&b=2",
                "#frag",
                "https://example.com:8443",
                "example.com:8443",
            ],
        ),
        (
            "http://127.0.0.1:11434/v1/chat/completions",
            [
                "http:",
                "",
                "",
                "127.0.0.1",
                "11434",
                "/v1/chat/completions",
                "",
                "",
                "http://127.0.0.1:11434",
                "127.0.0.1:11434",
            ],
        ),
        (
            "http://[::1]:8080/x?y",
            [
                "http:",
                "",
                "",
                "[::1]",
                "8080",
                "/x",
                "?y",
                "",
                "http://[::1]:8080",
                "[::1]:8080",
            ],
        ),
        (
            "https://api.anthropic.com",
            [
                "https:",
                "",
                "",
                "api.anthropic.com",
                "",
                "/",
                "",
                "",
                "https://api.anthropic.com",
                "api.anthropic.com",
            ],
        ),
        (
            "http://h/?",
            ["http:", "", "", "h", "", "/", "", "", "http://h", "h"],
        ),
        (
            "http://h/#",
            ["http:", "", "", "h", "", "/", "", "", "http://h", "h"],
        ),
        (
            "http://h/?#",
            ["http:", "", "", "h", "", "/", "", "", "http://h", "h"],
        ),
        (
            "ws://h:80/s",
            ["ws:", "", "", "h", "", "/s", "", "", "ws://h", "h"],
        ),
        (
            "wss://h:444/s",
            [
                "wss:",
                "",
                "",
                "h",
                "444",
                "/s",
                "",
                "",
                "wss://h:444",
                "h:444",
            ],
        ),
        (
            "file:///etc/hosts",
            ["file:", "", "", "", "", "/etc/hosts", "", "", "null", ""],
        ),
        (
            "file://host/etc",
            ["file:", "", "", "host", "", "/etc", "", "", "null", "host"],
        ),
        (
            "foo://bar:81/baz?x#y",
            [
                "foo:", "", "", "bar", "81", "/baz", "?x", "#y", "null", "bar:81",
            ],
        ),
        (
            "mailto:a@b.c?subject=x",
            [
                "mailto:",
                "",
                "",
                "",
                "",
                "a@b.c",
                "?subject=x",
                "",
                "null",
                "",
            ],
        ),
        (
            "http://a:b@c/",
            ["http:", "a", "b", "c", "", "/", "", "", "http://c", "c"],
        ),
        (
            "http://%75ser:%70w@h/",
            [
                "http:", "%75ser", "%70w", "h", "", "/", "", "", "http://h", "h",
            ],
        ),
        (
            "zcode://oauth/callback?code=1",
            [
                "zcode:",
                "",
                "",
                "oauth",
                "",
                "/callback",
                "?code=1",
                "",
                "null",
                "oauth",
            ],
        ),
    ];

    #[test]
    fn component_accessors_match_the_reference() {
        for (input, want) in COMPONENT_CASES {
            let url = Url::parse(input).unwrap_or_else(|err| panic!("{input}: {err}"));
            let got = [
                format!("{}:", url.scheme()),
                url.username().to_string(),
                url.password().to_string(),
                url.hostname().to_string(),
                url.port().map(|port| port.to_string()).unwrap_or_default(),
                url.pathname().to_string(),
                url.search(),
                url.hash(),
                url.origin(),
                url.host(),
            ];
            assert_eq!(&got, &want.map(String::from), "components of {input}");
        }
    }

    #[test]
    fn helpers_for_the_client() {
        let url = Url::parse("https://[::1]:8443/a/b?x=1#frag").unwrap();
        assert_eq!(url.host_bare(), Some("::1"));
        assert_eq!(url.hostname(), "[::1]");
        assert_eq!(url.port_or_default(), Some(8443));
        assert_eq!(url.path_and_query(), "/a/b?x=1");
        assert_eq!(url.without_fragment(), "https://[::1]:8443/a/b?x=1");
        assert!(url.is_secure() && url.is_http() && url.is_special());
        let plain = Url::parse("http://example.com").unwrap();
        assert_eq!(plain.port_or_default(), Some(80));
        assert_eq!(plain.path_and_query(), "/");
        assert!(!plain.is_secure());
        assert_eq!(Url::parse("zcode://x/y").unwrap().port_or_default(), None);
        assert_eq!(Url::parse("mailto:a@b").unwrap().host_bare(), None);
        assert_eq!(Url::parse("ws://h/p").unwrap().port_or_default(), Some(80));
        let displayed = format!("{}", Url::parse("HTTP://H/x y").unwrap());
        assert_eq!(displayed, "http://h/x%20y");
        assert_eq!(
            "http://a/b".parse::<Url>().unwrap(),
            Url::parse("http://a/b").unwrap()
        );
    }

    /// The invented secrets of the tests below that `text` holds, by what they are.
    fn held(text: &str) -> Vec<&'static str> {
        [
            ("visitor", "the user name"),
            ("goose", "the password"),
            ("berry", "the end of the password"),
            ("elderflower", "the query"),
        ]
        .into_iter()
        .filter(|(secret, _)| text.contains(secret))
        .map(|(_, name)| name)
        .collect()
    }

    #[test]
    fn the_debug_text_of_an_address_holds_no_secret() {
        let cases = [
            (
                "http://visitor:gooseberry@h:8080/p?token=elderflower#elderflower",
                "Url(\"http://h:8080/p?...#...\")",
            ),
            ("http://h/p?#", "Url(\"http://h/p\")"),
            ("mailto:visitor", "Url(\"mailto:visitor\")"),
            // Without slashes the user name is read as the scheme: nothing is named.
            ("visitor:gooseberry@h:80/p", "Url(\"...\")"),
        ];
        let mut wrong = Vec::new();
        for (index, (input, shown)) in cases.into_iter().enumerate() {
            let text = format!("{:?}", Url::parse(input).unwrap());
            if text != shown {
                wrong.push(format!("case {index} holds {}", held(&text).join(", ")));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("; "));
    }

    #[test]
    fn the_error_of_an_address_holds_no_secret() {
        use UrlErrorKind::*;
        let cases = [
            (
                "http://visitor:gooseberry@h:99999/p?token=elderflower",
                InvalidPort,
                "http://h:99999/p?...",
            ),
            (
                "http://visitor:gooseberry@a b/p#elderflower",
                InvalidHost,
                "http://a b/p#...",
            ),
            ("http://visitor:gooseberry@%zz/", InvalidHost, "http://%zz/"),
            (
                "http://visitor:gooseberry@1.2.3.256/",
                InvalidIpv4,
                "http://1.2.3.256/",
            ),
            (
                "http://visitor:gooseberry@[::1/",
                InvalidIpv6,
                "http://[::1/",
            ),
            ("http://visitor:gooseberry@/p", EmptyHost, "http:///p"),
            (
                "//visitor:gooseberry@h/p?elderflower",
                RelativeWithoutBase,
                "//h/p?...",
            ),
            (
                " http://visitor:goose@berry@h:99999/",
                InvalidPort,
                "http://h:99999/",
            ),
            // The `@` stands outside what the parser takes for the authority: cut all but the
            // scheme, and all where no scheme can be told.
            ("http://visitor:goose/berry@h/", InvalidPort, "http:..."),
            ("http://visitor:goose?berry@h/", InvalidPort, "http:..."),
            ("http:visitor:gooseberry@h:99999/", InvalidPort, "http:..."),
            ("/visitor:gooseberry@h", RelativeWithoutBase, "..."),
            // Nothing to cut.
            ("http://h:99999/p", InvalidPort, "http://h:99999/p"),
        ];
        let mut wrong = Vec::new();
        for (index, (input, kind, shown)) in cases.into_iter().enumerate() {
            let error = Url::parse(input).unwrap_err();
            assert_eq!(error.kind(), kind, "case {index}");
            if error.to_string() != format!("Invalid URL: {shown} ({})", kind.text()) {
                let names = held(&error.to_string()).join(", ");
                wrong.push(format!("the text of case {index} holds {names}"));
            }
            let names = held(&format!("{error:?}")).join(", ");
            if !names.is_empty() {
                wrong.push(format!("the debug text of case {index} holds {names}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("; "));
    }

    #[test]
    fn errors_name_the_reason() {
        let kinds = [
            ("/relative", UrlErrorKind::RelativeWithoutBase),
            ("http://", UrlErrorKind::EmptyHost),
            ("http://a b/", UrlErrorKind::InvalidHost),
            ("http://1.2.3.256/", UrlErrorKind::InvalidIpv4),
            ("http://[::1/", UrlErrorKind::InvalidIpv6),
            ("http://h:99999/", UrlErrorKind::InvalidPort),
        ];
        for (input, kind) in kinds {
            let err = Url::parse(input).unwrap_err();
            assert_eq!(err.kind(), kind, "{input}");
            assert_eq!(err.input(), input);
            assert!(err.to_string().starts_with("Invalid URL: "));
        }
        let opaque = Url::parse("mailto:a@b").unwrap().join("c").unwrap_err();
        assert_eq!(opaque.kind(), UrlErrorKind::OpaqueBase);
        let converted: NetError = Url::parse("nope").unwrap_err().into();
        assert!(matches!(converted, NetError::InvalidUrl(_)));
    }

    #[test]
    fn join_resolves_redirect_locations() {
        let current = Url::parse("https://api.example.com/v1/messages?stream=1").unwrap();
        assert_eq!(
            current.join("/v2/other").unwrap().href(),
            "https://api.example.com/v2/other"
        );
        assert_eq!(
            current.join("sibling").unwrap().href(),
            "https://api.example.com/v1/sibling"
        );
        assert_eq!(
            current.join("//cdn.example.net/f").unwrap().href(),
            "https://cdn.example.net/f"
        );
        assert_eq!(
            current.join("http://plain.example/").unwrap().href(),
            "http://plain.example/"
        );
        assert_eq!(
            current.join("?page=2").unwrap().href(),
            "https://api.example.com/v1/messages?page=2"
        );
        assert_ne!(current.join("/a").unwrap().origin(), "null");
    }

    /// The rows of lanes/t18/url_origin_node_probe.out: node is the original's runtime. bun goes
    /// beyond the web's rule in four of the same 37 texts (lanes/t18/url_origin_probe.out): it
    /// gives a blob URL around ftp, ws, wss or file the inner origin, where node gives `null`.
    #[test]
    fn origins_are_those_of_the_url_class() {
        let rows = |record: &str| -> Vec<(String, String)> {
            let row = |line| {
                let row: serde_json::Value = serde_json::from_str(line).unwrap();
                let text = |key: &str| row[key].as_str().unwrap().to_string();
                (text("url"), text("origin"))
            };
            record.lines().map(row).collect()
        };
        let node = rows(include_str!("../../../lanes/t18/url_origin_node_probe.out"));
        let bun = rows(include_str!("../../../lanes/t18/url_origin_probe.out"));
        let mut wrong = Vec::new();
        for (text, expected) in &node {
            let origin = Url::parse(text).unwrap().origin();
            if origin != *expected {
                wrong.push(format!("{text}: {origin}, expected {expected}"));
            }
        }
        let first = wrong[..wrong.len().min(5)].join("\n");
        assert_eq!((node.len(), wrong.len()), (37, 0), "{first}");

        assert_eq!(bun.len(), node.len());
        let differing: Vec<&str> = node
            .iter()
            .zip(&bun)
            .filter(|(node, bun)| node != bun)
            .map(|((text, _), _)| text.as_str())
            .collect();
        assert_eq!(
            differing,
            [
                "blob:ftp://example.test/x",
                "blob:ws://example.test/x",
                "blob:wss://example.test/x",
                "blob:file:///a/b",
            ]
        );
    }

    #[test]
    fn setters_normalize_like_the_url_class() {
        let mut url = Url::parse("http://h/a?x#f").unwrap();
        url.set_path("b c/../d");
        assert_eq!(url.pathname(), "/d");
        url.set_path("/x y");
        assert_eq!(url.pathname(), "/x%20y");
        url.set_query(Some("k=v w"));
        assert_eq!(url.search(), "?k=v%20w");
        url.set_query(None);
        assert_eq!(url.href(), "http://h/x%20y#f");
        url.set_fragment(None);
        url.set_port(Some(80));
        assert_eq!(url.port(), None);
        url.set_port(Some(8080));
        assert_eq!(url.host(), "h:8080");
        url.set_credentials("us er", "p:w");
        assert_eq!(url.href(), "http://us%20er:p%3Aw@h:8080/x%20y");
        url.set_credentials("", "");
        assert_eq!(url.href(), "http://h:8080/x%20y");
        let mut opaque = Url::parse("mailto:a@b").unwrap();
        opaque.set_path("/zzz");
        assert_eq!(opaque.href(), "mailto:a@b");
    }

    #[test]
    fn query_pairs_round_trip_through_the_url() {
        let mut url = Url::parse("https://auth.example.com/authorize").unwrap();
        url.append_query_pair("response_type", "code");
        url.append_query_pair("redirect_uri", "http://127.0.0.1:1234/callback");
        url.append_query_pair("scope", "a b");
        assert_eq!(
            url.href(),
            "https://auth.example.com/authorize?response_type=code&redirect_uri=http%3A%2F%2F127.0.0.1%3A1234%2Fcallback&scope=a+b"
        );
        let pairs = url.query_pairs();
        assert_eq!(
            pairs[1],
            (
                "redirect_uri".to_string(),
                "http://127.0.0.1:1234/callback".to_string()
            )
        );
        assert_eq!(pairs[2].1, "a b");
        url.set_query_pairs::<&str, &str>(&[]);
        assert_eq!(url.query(), None);
        url.set_query_pairs(&[("k", "v")]);
        assert_eq!(url.href(), "https://auth.example.com/authorize?k=v");
    }

    /// Generated with `bun lanes/f08/url_probe.mjs pairs`.
    #[test]
    fn form_encoding_matches_url_search_params() {
        let encode_cases: &[(&[(&str, &str)], &str)] = &[
            (&[("a b", "c&d")][..], "a+b=c%26d"),
            (&[("\u{e9}", "~*'()!")][..], "%C3%A9=%7E*%27%28%29%21"),
            (&[("k", ""), ("", "v")][..], "k=&=v"),
            (&[("a", "1"), ("a", "2")][..], "a=1&a=2"),
            (&[("x", "a=b"), ("y", "100%")][..], "x=a%3Db&y=100%25"),
            (&[("sp", "a b+c")][..], "sp=a+b%2Bc"),
            (&[("nl", "a\u{a}b")][..], "nl=a%0Ab"),
            (&[("u", "\u{1f600}")][..], "u=%F0%9F%98%80"),
        ];
        for (pairs, want) in encode_cases {
            assert_eq!(&form_urlencode(pairs), want);
        }
        let decode_cases: &[(&str, &[(&str, &str)])] = &[
            ("a=1&b=2", &[("a", "1"), ("b", "2")][..]),
            ("a=1&a=2&a", &[("a", "1"), ("a", "2"), ("a", "")][..]),
            ("?a=1", &[("a", "1")][..]),
            ("a+b=c%20d", &[("a b", "c d")][..]),
            ("%zz=1&b=%", &[("%zz", "1"), ("b", "%")][..]),
            ("=v&&k=", &[("", "v"), ("k", "")][..]),
            ("a=b=c", &[("a", "b=c")][..]),
            ("\u{e9}=%C3%A9", &[("\u{e9}", "\u{e9}")][..]),
            ("x=%F0%9F%98%80", &[("x", "\u{1f600}")][..]),
            ("bad=%FF%FE", &[("bad", "\u{fffd}\u{fffd}")][..]),
            ("a=1;b=2", &[("a", "1;b=2")][..]),
        ];
        for (text, want) in decode_cases {
            let got = search_params(text);
            let want: Vec<(String, String)> = want
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            assert_eq!(got, want, "search_params({text:?})");
        }
        assert_eq!(
            form_urldecode("?a=1"),
            [("?a".to_string(), "1".to_string())]
        );
    }

    /// Generated with `bun lanes/f08/url_probe.mjs percent`.
    #[test]
    fn percent_helpers_match_the_javascript_globals() {
        let encode_cases: &[(&str, &str, &str)] = &[
            ("abc", "abc", "abc"),
            ("a b", "a%20b", "a%20b"),
            ("\u{e9}\u{e8}", "%C3%A9%C3%A8", "%C3%A9%C3%A8"),
            ("a/b?c=d&e#f", "a%2Fb%3Fc%3Dd%26e%23f", "a/b?c=d&e#f"),
            ("~!*'()-_.", "~!*'()-_.", "~!*'()-_."),
            ("\u{1f600}", "%F0%9F%98%80", "%F0%9F%98%80"),
            ("100%", "100%25", "100%25"),
            ("a+b", "a%2Bb", "a+b"),
            (
                ";,/?:@&=+$#",
                "%3B%2C%2F%3F%3A%40%26%3D%2B%24%23",
                ";,/?:@&=+$#",
            ),
            (
                "[]{}|\\^`\"<>",
                "%5B%5D%7B%7D%7C%5C%5E%60%22%3C%3E",
                "%5B%5D%7B%7D%7C%5C%5E%60%22%3C%3E",
            ),
        ];
        for (text, component, uri) in encode_cases {
            assert_eq!(
                &encode_uri_component(text),
                component,
                "encodeURIComponent({text:?})"
            );
            assert_eq!(&encode_uri(text), uri, "encodeURI({text:?})");
        }
        let decode_cases: &[(&str, Option<&str>)] = &[
            ("a%20b", Some("a b")),
            ("%C3%A9", Some("\u{e9}")),
            ("%zz", None),
            ("%", None),
            ("%E0%A4%A", None),
            ("%F0%9F%98%80", Some("\u{1f600}")),
            ("a+b", Some("a+b")),
            ("%FF", None),
            ("%41%42", Some("AB")),
        ];
        for (text, want) in decode_cases {
            assert_eq!(
                decode_uri_component(text).as_deref(),
                *want,
                "decodeURIComponent({text:?})"
            );
        }
    }

    #[test]
    fn lenient_percent_decoding_keeps_bad_escapes() {
        assert_eq!(percent_decode("a%20b%zz%4"), b"a b%zz%4");
        assert_eq!(percent_decode_lossy("%FFx"), "\u{fffd}x");
        assert_eq!(percent_decode("%41"), b"A");
        assert_eq!(percent_decode("%4"), b"%4");
    }

    #[test]
    fn query_builder_chains_and_encodes() {
        let query = QueryBuilder::new()
            .append("grant_type", "authorization_code")
            .append("code", "a/b c")
            .finish();
        assert_eq!(query, "grant_type=authorization_code&code=a%2Fb+c");
        assert!(QueryBuilder::new().is_empty());
    }

    #[test]
    fn punycode_matches_rfc_3492_samples() {
        assert_eq!(
            punycode_encode("m\u{fc}nchen").as_deref(),
            Some("mnchen-3ya")
        );
        assert_eq!(
            punycode_encode("\u{4f8b}\u{3048}").as_deref(),
            Some("r8jz45g")
        );
        assert_eq!(punycode_encode("b\u{fc}cher").as_deref(), Some("bcher-kva"));
        assert_eq!(
            domain_to_ascii("B\u{dc}CHER.example").as_deref(),
            Some("xn--bcher-kva.example")
        );
        assert_eq!(
            domain_to_ascii("plain.example").as_deref(),
            Some("plain.example")
        );
    }

    #[test]
    fn ipv6_serialization_compresses_the_longest_zero_run() {
        assert_eq!(serialize_ipv6([0, 0, 0, 0, 0, 0, 0, 1]), "::1");
        assert_eq!(serialize_ipv6([1, 0, 0, 2, 0, 0, 0, 3]), "1:0:0:2::3");
        assert_eq!(serialize_ipv6([0, 0, 0, 0, 0, 0, 0, 0]), "::");
        assert_eq!(serialize_ipv6([1, 0, 2, 0, 3, 0, 4, 0]), "1:0:2:0:3:0:4:0");
        assert_eq!(
            serialize_ipv6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]),
            "2001:db8::1"
        );
    }

    #[test]
    fn file_urls_map_to_paths_and_back() {
        let url = Url::from_file_path(Path::new("/tmp/a b/c%d#e?f")).unwrap();
        assert_eq!(url.href(), "file:///tmp/a%20b/c%25d%23e%3Ff");
        assert_eq!(url.to_file_path().unwrap(), Path::new("/tmp/a b/c%d#e?f"));
        assert_eq!(
            Url::parse("file://localhost/etc/hosts")
                .unwrap()
                .to_file_path()
                .unwrap(),
            Path::new("/etc/hosts")
        );
        assert_eq!(
            Url::parse("file://remote/etc/hosts")
                .unwrap()
                .to_file_path(),
            None
        );
        assert_eq!(Url::parse("http://h/x").unwrap().to_file_path(), None);
        assert_eq!(Url::from_file_path(Path::new("relative/path")), None);
        assert_eq!(Url::parse("file:///a%00b").unwrap().to_file_path(), None);
    }

    #[test]
    fn equal_urls_hash_and_compare_by_normalized_form() {
        use std::collections::HashSet;
        let first = Url::parse("HTTP://Example.com:80/a/../b").unwrap();
        let second = Url::parse("http://example.com/b").unwrap();
        assert_eq!(first, second);
        let mut set = HashSet::new();
        set.insert(first);
        assert!(set.contains(&second));
    }
}
