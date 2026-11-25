//! String and length checks: the port of zod 4.6.5's string methods and formats
//! (`core/checks.js`, `core/regexes.js`, `core/schemas.js` `$ZodURL`, `classic/schemas.js`).
//!
//! The builders live in `impl Schema`; [`run_string_check`] is the run side of every check that
//! works on strings (and the length checks that also work on arrays). A format check carries the
//! JavaScript regular expression zod uses; it is compiled once per source by `zc_regex`, and the
//! same source text is what the `pattern` key of an `invalid_format` issue shows.
//!
//! Deviations: lengths are counted in code points (zod 4.6.5 does the same); `.normalize()`,
//! `.emoji()`, `.duration()`, `.jwt()`, `.mac()`, `.cidrv4()`, `.cidrv6()` and the hash formats
//! are not ported; `.url()` implements the WHATWG parse as far as `URL.canParse` decides
//! validity (no IDNA mapping: a non-ASCII host is accepted when it has no forbidden character).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_json::utf16::utf16_to_byte_index;
use zc_regex::js_regex::JsRegex;

use crate::issue::{Issue, IssueCode, default_message};
use crate::parse::{CheckEnv, Payload};
use crate::schema::{Check, CheckKind, Kind, RegexCheck, Schema};

/// A number usable as a bound or a length: every primitive numeric type.
pub trait Bound: Copy {
    /// The value as a JavaScript number.
    fn to_f64(self) -> f64;
}

macro_rules! impl_bound {
    ($($ty:ty),* $(,)?) => {
        $(impl Bound for $ty {
            fn to_f64(self) -> f64 {
                self as f64
            }
        })*
    };
}

impl_bound!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32);

impl Bound for f64 {
    fn to_f64(self) -> f64 {
        self
    }
}

/// The rewriting checks of a string: `.trim()`, `.toLowerCase()`, `.toUpperCase()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overwrite {
    /// `String.prototype.trim`.
    Trim,
    /// `String.prototype.toLowerCase`.
    ToLowerCase,
    /// `String.prototype.toUpperCase`.
    ToUpperCase,
}

/// The string formats (`z.string().email()` and friends).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringFormat {
    /// `.email()`.
    Email,
    /// `.url()`: whatever `URL.canParse` accepts; the output is trimmed.
    Url,
    /// `.uuid()` (all versions) or `.uuidv4()` and friends (`Some(version)`).
    Uuid(Option<u8>),
    /// `.guid()`: any 8-4-4-4-12 hex string.
    Guid,
    /// `.nanoid()`.
    Nanoid,
    /// `.cuid()`.
    Cuid,
    /// `.cuid2()`.
    Cuid2,
    /// `.ulid()`.
    Ulid,
    /// `.xid()`.
    Xid,
    /// `.ksuid()`.
    Ksuid,
    /// `.datetime({ offset, local, precision })`.
    Datetime {
        /// Allow `+hh:mm` offsets besides `Z`.
        offset: bool,
        /// Allow a time without `Z` or offset.
        local: bool,
        /// `Some(-1)` minutes only, `Some(0)` seconds, `Some(n)` n fractional digits.
        precision: Option<i32>,
    },
    /// `.date()`: `YYYY-MM-DD`.
    Date,
    /// `.time({ precision })`.
    Time {
        /// Same meaning as in `Datetime`.
        precision: Option<i32>,
    },
    /// `.ipv4()`.
    Ipv4,
    /// `.ipv6()`.
    Ipv6,
    /// `.base64()`.
    Base64,
    /// `.base64url()`.
    Base64Url,
    /// `.e164()`.
    E164,
}

const DATE_SOURCE: &str = r"(?:(?:\d\d[2468][048]|\d\d[13579][26]|\d\d0[48]|[02468][048]00|[13579][26]00)-02-29|\d{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12]\d|3[01])|(?:0[469]|11)-(?:0[1-9]|[12]\d|30)|(?:02)-(?:0[1-9]|1\d|2[0-8])))";

const EMAIL_SOURCE: &str = r"^(?:[A-Za-z0-9_'+\-]+\.)*[A-Za-z0-9_'+\-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9\-]*\.)+[A-Za-z]{2,}$";

const IPV4_SOURCE: &str = r"^(?:(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])\.){3}(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9][0-9]|[0-9])$";

fn time_source(precision: Option<i32>, seconds: bool) -> String {
    let hhmm = r"(?:[01]\d|2[0-3]):[0-5]\d";
    match precision {
        Some(-1) => hhmm.to_string(),
        Some(0) => format!(r"{hhmm}:[0-5]\d"),
        Some(digits) => format!(r"{hhmm}:[0-5]\d\.\d{{{digits}}}"),
        None if seconds => format!(r"{hhmm}:[0-5]\d(?:\.\d+)?"),
        None => format!(r"{hhmm}(?::[0-5]\d(?:\.\d+)?)?"),
    }
}

impl StringFormat {
    /// The `format` key of the `invalid_format` issue.
    pub fn name(&self) -> &'static str {
        match self {
            StringFormat::Email => "email",
            StringFormat::Url => "url",
            StringFormat::Uuid(_) => "uuid",
            StringFormat::Guid => "guid",
            StringFormat::Nanoid => "nanoid",
            StringFormat::Cuid => "cuid",
            StringFormat::Cuid2 => "cuid2",
            StringFormat::Ulid => "ulid",
            StringFormat::Xid => "xid",
            StringFormat::Ksuid => "ksuid",
            StringFormat::Datetime { .. } => "datetime",
            StringFormat::Date => "date",
            StringFormat::Time { .. } => "time",
            StringFormat::Ipv4 => "ipv4",
            StringFormat::Ipv6 => "ipv6",
            StringFormat::Base64 => "base64",
            StringFormat::Base64Url => "base64url",
            StringFormat::E164 => "e164",
        }
    }

    /// The source of zod's regular expression for the format. `url`, `ipv6`, `base64` and
    /// `base64url` are decided by code in zod and show no pattern in their issues.
    pub fn pattern_source(&self) -> Option<String> {
        Some(match self {
            StringFormat::Url
            | StringFormat::Ipv6
            | StringFormat::Base64
            | StringFormat::Base64Url => return None,
            StringFormat::Email => EMAIL_SOURCE.to_string(),
            StringFormat::Uuid(None) => r"^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$".to_string(),
            StringFormat::Uuid(Some(version)) => format!(
                r"^([0-9a-fA-F]{{8}}-[0-9a-fA-F]{{4}}-{version}[0-9a-fA-F]{{3}}-[89abAB][0-9a-fA-F]{{3}}-[0-9a-fA-F]{{12}})$"
            ),
            StringFormat::Guid => r"^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})$".to_string(),
            StringFormat::Nanoid => r"^[a-zA-Z0-9_-]{21}$".to_string(),
            StringFormat::Cuid => r"^[cC][0-9a-z]{6,}$".to_string(),
            StringFormat::Cuid2 => r"^[0-9a-z]+$".to_string(),
            StringFormat::Ulid => r"^[0-7][0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{25}$".to_string(),
            StringFormat::Xid => r"^[0-9a-vA-V]{20}$".to_string(),
            StringFormat::Ksuid => r"^[A-Za-z0-9]{27}$".to_string(),
            StringFormat::Datetime { offset, local, precision } => {
                let mut options = String::from("Z");
                if *offset {
                    options.push_str(r"|([+-](?:[01]\d|2[0-3]):[0-5]\d)");
                }
                let qualified = format!("{}(?:{options})", time_source(*precision, true));
                let time = if *local {
                    format!("{qualified}|{}", time_source(*precision, false))
                } else {
                    qualified
                };
                format!("^{DATE_SOURCE}T(?:{time})$")
            }
            StringFormat::Date => format!("^{DATE_SOURCE}$"),
            StringFormat::Time { precision } => format!("^{}$", time_source(*precision, false)),
            StringFormat::Ipv4 => IPV4_SOURCE.to_string(),
            StringFormat::E164 => r"^\+[1-9]\d{6,14}$".to_string(),
        })
    }

    /// True when `text` has the format.
    pub fn matches(&self, text: &str) -> bool {
        match self {
            StringFormat::Url => url_can_parse(js_trim(text)),
            StringFormat::Ipv6 => {
                !text.is_empty()
                    && text
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
                    && url_can_parse(&format!("http://[{text}]"))
            }
            StringFormat::Base64 => is_valid_base64(text),
            StringFormat::Base64Url => {
                text.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                    && {
                        let mut padded: String = text
                            .chars()
                            .map(|c| match c {
                                '-' => '+',
                                '_' => '/',
                                other => other,
                            })
                            .collect();
                        while !padded.len().is_multiple_of(4) {
                            padded.push('=');
                        }
                        is_valid_base64(&padded)
                    }
            }
            _ => match self.pattern_source().and_then(|source| compiled(&source)) {
                Some(regex) => regex.is_match(text),
                None => false,
            },
        }
    }
}

/// zod's `isValidBase64`: whole quads, at most two trailing `=`, standard alphabet.
fn is_valid_base64(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    if text.chars().any(is_js_whitespace) || !text.len().is_multiple_of(4) {
        return false;
    }
    let body = text.trim_end_matches('=');
    let padding = text.len() - body.len();
    padding <= 2
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
        && body.len() % 4 != 1
}

/// The compiled regex for a zod format source, shared by every check with that source.
fn compiled(source: &str) -> Option<Arc<JsRegex>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<JsRegex>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(found) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(source) {
        return Some(Arc::clone(found));
    }
    let regex = Arc::new(JsRegex::new(source, "").ok()?);
    cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(source.to_string(), Arc::clone(&regex));
    Some(regex)
}

/// `String.prototype.trim`.
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The suffix of `text` starting at UTF-16 offset `units` (clamped), for `includes(x, position)`.
fn from_utf16_offset(text: &str, units: usize) -> &str {
    &text[utf16_to_byte_index(text, units)..]
}

fn to_length(n: impl Bound) -> usize {
    n.to_f64().max(0.0) as usize
}

impl Schema {
    fn string_or_array(&self, method: &str) {
        assert!(
            matches!(self.kind(), Kind::String | Kind::Array(_)),
            "zc_schema: {method}() is only defined on string and array schemas"
        );
    }

    /// `.min(n)`: at least `n` characters or items, or `>= n` for a number.
    pub fn min(&self, n: impl Bound) -> Schema {
        if matches!(self.kind(), Kind::Number) {
            return self.gte(n);
        }
        self.string_or_array("min");
        self.with_check(Check::new(CheckKind::MinLength(to_length(n))))
    }

    /// `.max(n)`: at most `n` characters or items, or `<= n` for a number.
    pub fn max(&self, n: impl Bound) -> Schema {
        if matches!(self.kind(), Kind::Number) {
            return self.lte(n);
        }
        self.string_or_array("max");
        self.with_check(Check::new(CheckKind::MaxLength(to_length(n))))
    }

    /// `.length(n)`: exactly `n` characters or items.
    pub fn length(&self, n: impl Bound) -> Schema {
        self.string_or_array("length");
        self.with_check(Check::new(CheckKind::Length(to_length(n))))
    }

    /// `.nonempty()`: `min(1)`.
    pub fn nonempty(&self) -> Schema {
        self.string_or_array("nonempty");
        self.with_check(Check::new(CheckKind::MinLength(1)))
    }

    fn string_only(&self, method: &str) {
        assert!(
            matches!(self.kind(), Kind::String),
            "zc_schema: {method}() is only defined on string schemas"
        );
    }

    fn string_check(&self, method: &str, kind: CheckKind) -> Schema {
        self.string_only(method);
        self.with_check(Check::new(kind))
    }

    /// `.trim()`.
    pub fn trim(&self) -> Schema {
        self.string_check("trim", CheckKind::Overwrite(Overwrite::Trim))
    }

    /// `.toLowerCase()`.
    pub fn to_lower_case(&self) -> Schema {
        self.string_check(
            "to_lower_case",
            CheckKind::Overwrite(Overwrite::ToLowerCase),
        )
    }

    /// `.toUpperCase()`.
    pub fn to_upper_case(&self) -> Schema {
        self.string_check(
            "to_upper_case",
            CheckKind::Overwrite(Overwrite::ToUpperCase),
        )
    }

    /// `.lowercase()`: rejects strings with an uppercase ASCII letter.
    pub fn lowercase(&self) -> Schema {
        self.string_check("lowercase", CheckKind::Lowercase)
    }

    /// `.uppercase()`: rejects strings with a lowercase ASCII letter.
    pub fn uppercase(&self) -> Schema {
        self.string_check("uppercase", CheckKind::Uppercase)
    }

    /// `.regex(re)`.
    pub fn regex(&self, regex: JsRegex) -> Schema {
        self.string_check("regex", CheckKind::Regex(RegexCheck(Arc::new(regex))))
    }

    /// `.includes(text)`.
    pub fn includes(&self, text: &str) -> Schema {
        self.string_check(
            "includes",
            CheckKind::Includes {
                text: text.to_string(),
                position: None,
            },
        )
    }

    /// `.includes(text, position)` with a UTF-16 start offset.
    pub fn includes_from(&self, text: &str, position: usize) -> Schema {
        self.string_check(
            "includes_from",
            CheckKind::Includes {
                text: text.to_string(),
                position: Some(position),
            },
        )
    }

    /// `.startsWith(prefix)`.
    pub fn starts_with(&self, prefix: &str) -> Schema {
        self.string_check("starts_with", CheckKind::StartsWith(prefix.to_string()))
    }

    /// `.endsWith(suffix)`.
    pub fn ends_with(&self, suffix: &str) -> Schema {
        self.string_check("ends_with", CheckKind::EndsWith(suffix.to_string()))
    }

    /// A format check (`email`, `url`, `uuid`, ...).
    pub fn format(&self, format: StringFormat) -> Schema {
        self.string_check("format", CheckKind::Format(format))
    }

    /// `.email()`.
    pub fn email(&self) -> Schema {
        self.format(StringFormat::Email)
    }

    /// `.url()`.
    pub fn url(&self) -> Schema {
        self.format(StringFormat::Url)
    }

    /// `.uuid()`.
    pub fn uuid(&self) -> Schema {
        self.format(StringFormat::Uuid(None))
    }

    /// `.uuidv4()` (`4`), `.uuidv6()` (`6`), `.uuidv7()` (`7`).
    pub fn uuid_version(&self, version: u8) -> Schema {
        self.format(StringFormat::Uuid(Some(version)))
    }

    /// `.guid()`.
    pub fn guid(&self) -> Schema {
        self.format(StringFormat::Guid)
    }

    /// `.datetime()`: `Z` only, any precision.
    pub fn datetime(&self) -> Schema {
        self.format(StringFormat::Datetime {
            offset: false,
            local: false,
            precision: None,
        })
    }

    /// `.datetime({ offset: true })`: `Z` or a `+hh:mm` offset.
    pub fn datetime_offset(&self) -> Schema {
        self.datetime_with(true, false, None)
    }

    /// `.datetime({ offset, local, precision })`.
    pub fn datetime_with(&self, offset: bool, local: bool, precision: Option<i32>) -> Schema {
        self.format(StringFormat::Datetime {
            offset,
            local,
            precision,
        })
    }

    /// `.date()`: an ISO calendar date.
    pub fn iso_date(&self) -> Schema {
        self.format(StringFormat::Date)
    }

    /// `.time()`: an ISO time of day.
    pub fn iso_time(&self) -> Schema {
        self.format(StringFormat::Time { precision: None })
    }

    /// `.ipv4()`.
    pub fn ipv4(&self) -> Schema {
        self.format(StringFormat::Ipv4)
    }

    /// `.ipv6()`.
    pub fn ipv6(&self) -> Schema {
        self.format(StringFormat::Ipv6)
    }

    /// `.nanoid()`.
    pub fn nanoid(&self) -> Schema {
        self.format(StringFormat::Nanoid)
    }

    /// `.base64()`.
    pub fn base64(&self) -> Schema {
        self.format(StringFormat::Base64)
    }

    /// `.base64url()`.
    pub fn base64url(&self) -> Schema {
        self.format(StringFormat::Base64Url)
    }
}

fn origin_of(value: &Value) -> &'static str {
    if value.is_array() { "array" } else { "string" }
}

/// The length zod measures: code points of a string, items of an array.
fn measured_length(value: &Value) -> usize {
    match value {
        Value::String(text) => text.chars().count(),
        Value::Array(items) => items.len(),
        _ => 0,
    }
}

fn size_issue(code: IssueCode, origin: &str, key: &str, limit: usize, exact: bool) -> Issue {
    let issue = Issue::new(code, "")
        .with("origin", origin)
        .with(key, crate::issue::js_number(limit as f64))
        .with("inclusive", true);
    let issue = if exact {
        issue.with("exact", true)
    } else {
        issue
    };
    finish(issue.code_at(1))
}

/// Fills in zod's default message from the issue's own keys.
fn finish(mut issue: Issue) -> Issue {
    issue.message = default_message(issue.code, &issue.extra, "");
    issue
}

fn format_issue(format: &str, pattern: Option<String>, with_origin: bool) -> Issue {
    let mut issue = Issue::new(IssueCode::InvalidFormat, "");
    if with_origin {
        issue = issue.with("origin", "string");
    }
    issue = issue.with("format", format);
    if let Some(pattern) = pattern {
        issue = issue.with("pattern", pattern);
    }
    finish(issue.code_at(usize::from(with_origin)))
}

/// Runs a string check (or a length check on a string or array) on the current value.
pub(crate) fn run_string_check(env: &CheckEnv<'_>, payload: &mut Payload) {
    let Some(value) = payload.value.as_ref() else {
        return;
    };
    let issue = match &env.check.kind {
        CheckKind::MinLength(min) => {
            if measured_length(value) >= *min {
                return;
            }
            size_issue(
                IssueCode::TooSmall,
                origin_of(value),
                "minimum",
                *min,
                false,
            )
        }
        CheckKind::MaxLength(max) => {
            if measured_length(value) <= *max {
                return;
            }
            size_issue(IssueCode::TooBig, origin_of(value), "maximum", *max, false)
        }
        CheckKind::Length(exact) => {
            let length = measured_length(value);
            if length == *exact {
                return;
            }
            if length > *exact {
                size_issue(IssueCode::TooBig, origin_of(value), "maximum", *exact, true)
            } else {
                size_issue(
                    IssueCode::TooSmall,
                    origin_of(value),
                    "minimum",
                    *exact,
                    true,
                )
            }
        }
        CheckKind::Overwrite(overwrite) => {
            if let Value::String(text) = value {
                let rewritten = match overwrite {
                    Overwrite::Trim => js_trim(text).to_string(),
                    Overwrite::ToLowerCase => text.to_lowercase(),
                    Overwrite::ToUpperCase => text.to_uppercase(),
                };
                payload.value = Some(Value::String(rewritten));
            }
            return;
        }
        other => {
            let Value::String(text) = value else {
                return;
            };
            match string_issue(other, text) {
                StringOutcome::Valid => return,
                StringOutcome::Rewrite(rewritten) => {
                    payload.value = Some(Value::String(rewritten));
                    return;
                }
                StringOutcome::Invalid(issue) => issue,
            }
        }
    };
    payload.issues.push(env.raw(issue));
}

enum StringOutcome {
    Valid,
    Rewrite(String),
    Invalid(Issue),
}

fn string_issue(kind: &CheckKind, text: &str) -> StringOutcome {
    match kind {
        CheckKind::Regex(regex) => {
            if regex.0.is_match(text) {
                StringOutcome::Valid
            } else {
                StringOutcome::Invalid(format_issue("regex", Some(regex.to_js_string()), true))
            }
        }
        CheckKind::Includes {
            text: needle,
            position,
        } => {
            let haystack = match position {
                Some(position) => from_utf16_offset(text, *position),
                None => text,
            };
            if haystack.contains(needle.as_str()) {
                return StringOutcome::Valid;
            }
            let issue = Issue::new(IssueCode::InvalidFormat, "")
                .with("origin", "string")
                .with("format", "includes")
                .with("includes", needle.as_str())
                .code_at(1);
            StringOutcome::Invalid(finish(issue))
        }
        CheckKind::StartsWith(prefix) => {
            if text.starts_with(prefix.as_str()) {
                return StringOutcome::Valid;
            }
            let issue = Issue::new(IssueCode::InvalidFormat, "")
                .with("origin", "string")
                .with("format", "starts_with")
                .with("prefix", prefix.as_str())
                .code_at(1);
            StringOutcome::Invalid(finish(issue))
        }
        CheckKind::EndsWith(suffix) => {
            if text.ends_with(suffix.as_str()) {
                return StringOutcome::Valid;
            }
            let issue = Issue::new(IssueCode::InvalidFormat, "")
                .with("origin", "string")
                .with("format", "ends_with")
                .with("suffix", suffix.as_str())
                .code_at(1);
            StringOutcome::Invalid(finish(issue))
        }
        CheckKind::Lowercase => {
            if text.chars().any(|c| c.is_ascii_uppercase()) {
                StringOutcome::Invalid(format_issue(
                    "lowercase",
                    Some("/^[^A-Z]*$/".to_string()),
                    true,
                ))
            } else {
                StringOutcome::Valid
            }
        }
        CheckKind::Uppercase => {
            if text.chars().any(|c| c.is_ascii_lowercase()) {
                StringOutcome::Invalid(format_issue(
                    "uppercase",
                    Some("/^[^a-z]*$/".to_string()),
                    true,
                ))
            } else {
                StringOutcome::Valid
            }
        }
        CheckKind::Format(StringFormat::Url) => {
            let trimmed = js_trim(text);
            if url_can_parse(trimmed) {
                let cleaned: String = trimmed
                    .chars()
                    .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
                    .collect();
                StringOutcome::Rewrite(cleaned)
            } else {
                StringOutcome::Invalid(format_issue("url", None, false))
            }
        }
        CheckKind::Format(format) => {
            if format.matches(text) {
                StringOutcome::Valid
            } else {
                let pattern = format.pattern_source().map(|source| format!("/{source}/"));
                let with_origin = pattern.is_some();
                StringOutcome::Invalid(format_issue(format.name(), pattern, with_origin))
            }
        }
        _ => StringOutcome::Valid,
    }
}

const FORBIDDEN_HOST: &[char] = &[
    ' ', '#', '/', ':', '<', '>', '?', '@', '[', '\\', ']', '^', '|',
];

fn forbidden_host_char(c: char, domain: bool) -> bool {
    c <= '\u{1F}' || c == '\u{7F}' || FORBIDDEN_HOST.contains(&c) || (domain && c == '%')
}

/// `URL.canParse(input)` for an input without a base URL (WHATWG basic URL parser).
pub(crate) fn url_can_parse(input: &str) -> bool {
    let trimmed = input.trim_matches(|c: char| c <= ' ');
    let cleaned: String = trimmed
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let Some(colon) = cleaned.find(':') else {
        return false;
    };
    let scheme = &cleaned[..colon];
    let mut chars = scheme.chars();
    let valid_scheme = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !valid_scheme {
        return false;
    }
    let rest = &cleaned[colon + 1..];
    match scheme.to_ascii_lowercase().as_str() {
        "file" => {
            let slashes = rest.chars().take_while(|c| matches!(c, '/' | '\\')).count();
            if slashes < 2 {
                return true;
            }
            let after = &rest[slashes..];
            let end = after.find(['/', '\\', '?', '#']).unwrap_or(after.len());
            let host = &after[..end];
            host.is_empty() || host_ok(host, true)
        }
        "http" | "https" | "ftp" | "ws" | "wss" => {
            let after = rest.trim_start_matches(['/', '\\']);
            let end = after.find(['/', '\\', '?', '#']).unwrap_or(after.len());
            authority_ok(&after[..end], true)
        }
        _ => match rest.strip_prefix("//") {
            Some(after) => {
                let end = after.find(['/', '?', '#']).unwrap_or(after.len());
                authority_ok(&after[..end], false)
            }
            None => true,
        },
    }
}

fn authority_ok(authority: &str, special: bool) -> bool {
    let (credentials, host_port) = match authority.rfind('@') {
        Some(at) => (true, &authority[at + 1..]),
        None => (false, authority),
    };
    if credentials && host_port.is_empty() {
        return false;
    }
    let (host, port) = if let Some(stripped) = host_port.strip_prefix('[') {
        let Some(close) = stripped.find(']') else {
            return false;
        };
        let tail = &stripped[close + 1..];
        let port = match tail.strip_prefix(':') {
            Some(port) => Some(port),
            None if tail.is_empty() => None,
            None => return false,
        };
        if !ipv6_ok(&stripped[..close]) {
            return false;
        }
        ("[".to_string(), port)
    } else {
        match host_port.find(':') {
            Some(at) => (host_port[..at].to_string(), Some(&host_port[at + 1..])),
            None => (host_port.to_string(), None),
        }
    };
    if let Some(port) = port {
        if !port.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        if !port.is_empty() && port.parse::<u32>().map_or(true, |number| number > 65535) {
            return false;
        }
    }
    if host == "[" {
        return true;
    }
    if host.is_empty() {
        return !special && !credentials && port.is_none();
    }
    host_ok(&host, special)
}

fn host_ok(host: &str, special: bool) -> bool {
    if !special {
        return !host.chars().any(|c| forbidden_host_char(c, false));
    }
    let decoded = percent_decode(host);
    if decoded.is_empty() || decoded.chars().any(|c| forbidden_host_char(c, true)) {
        return false;
    }
    let lower = decoded.to_lowercase();
    let labels: Vec<&str> = lower.split('.').collect();
    let mut last = labels.last().copied().unwrap_or("");
    if last.is_empty() && labels.len() > 1 {
        last = labels[labels.len() - 2];
    }
    let numeric = !last.is_empty()
        && (last.chars().all(|c| c.is_ascii_digit())
            || last
                .strip_prefix("0x")
                .is_some_and(|hex| hex.chars().all(|c| c.is_ascii_hexdigit())));
    if numeric { ipv4_ok(&lower) } else { true }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |byte: u8| char::from(byte).to_digit(16);
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2]))
        {
            out.push((high * 16 + low) as u8);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ipv4_number(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let (digits, radix) = if let Some(hex) = part.strip_prefix("0x") {
        (hex, 16)
    } else if part.len() > 1 && part.starts_with('0') {
        (&part[1..], 8)
    } else {
        (part, 10)
    };
    if digits.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(digits, radix).ok()
}

fn ipv4_ok(host: &str) -> bool {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return false;
    }
    let mut numbers = Vec::new();
    for part in &parts {
        match ipv4_number(part) {
            Some(number) => numbers.push(number),
            None => return false,
        }
    }
    let Some((last, head)) = numbers.split_last() else {
        return false;
    };
    head.iter().all(|number| *number <= 255)
        && *last < 256u64.pow(5 - u32::try_from(numbers.len()).unwrap_or(5))
}

fn ipv6_ok(text: &str) -> bool {
    let (head, tail) = match text.find("::") {
        Some(at) => (&text[..at], Some(&text[at + 2..])),
        None => (text, None),
    };
    let groups = |part: &str| -> Option<usize> {
        if part.is_empty() {
            return Some(0);
        }
        let pieces: Vec<&str> = part.split(':').collect();
        let mut count = 0;
        for (index, piece) in pieces.iter().enumerate() {
            if piece.contains('.') && index == pieces.len() - 1 {
                if !ipv4_dotted_ok(piece) {
                    return None;
                }
                count += 2;
            } else if !piece.is_empty()
                && piece.len() <= 4
                && piece.chars().all(|c| c.is_ascii_hexdigit())
            {
                count += 1;
            } else {
                return None;
            }
        }
        Some(count)
    };
    match tail {
        None => groups(head) == Some(8),
        Some(tail) => {
            if tail.contains("::") {
                return false;
            }
            match (groups(head), groups(tail)) {
                (Some(left), Some(right)) => left + right <= 7,
                _ => false,
            }
        }
    }
}

fn ipv4_dotted_ok(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 3
                && part.chars().all(|c| c.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
                && part.parse::<u32>().is_ok_and(|number| number <= 255)
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::schema::string;

    fn outcome(schema: &Schema, input: Value) -> String {
        match schema.parse(&input) {
            Ok(value) => format!("ok:{value}"),
            Err(error) => format!("err:{}", error.issues_json()),
        }
    }

    #[test]
    fn length_checks_count_code_points_like_zod_4_6_5() {
        assert_eq!(
            outcome(&string().max(1), json!("\u{1F600}")),
            "ok:\"\u{1F600}\""
        );
        assert_eq!(
            outcome(&string().length(2), json!("\u{1F600}")),
            r#"err:[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"exact":true,"path":[],"message":"Too small: expected string to have exactly 2 characters"}]"#
        );
        assert_eq!(
            outcome(&string().min(1), json!("")),
            r#"err:[{"origin":"string","code":"too_small","minimum":1,"inclusive":true,"path":[],"message":"Too small: expected string to have >=1 characters"}]"#
        );
    }

    #[test]
    fn trim_runs_before_later_checks() {
        assert_eq!(
            outcome(&string().trim().min(1), json!("   ")),
            r#"err:[{"origin":"string","code":"too_small","minimum":1,"inclusive":true,"path":[],"message":"Too small: expected string to have >=1 characters"}]"#
        );
        assert_eq!(
            outcome(&string().trim(), json!("\u{FEFF} a \u{A0}")),
            "ok:\"a\""
        );
        assert_eq!(
            outcome(&string().to_lower_case(), json!("AbC")),
            "ok:\"abc\""
        );
        assert_eq!(
            outcome(&string().to_upper_case(), json!("AbC")),
            "ok:\"ABC\""
        );
    }

    #[test]
    fn substring_checks_report_their_argument() {
        assert_eq!(
            outcome(&string().starts_with("ab"), json!("b")),
            r#"err:[{"origin":"string","code":"invalid_format","format":"starts_with","prefix":"ab","path":[],"message":"Invalid string: must start with \"ab\""}]"#
        );
        assert_eq!(
            outcome(&string().ends_with("ab"), json!("b")),
            r#"err:[{"origin":"string","code":"invalid_format","format":"ends_with","suffix":"ab","path":[],"message":"Invalid string: must end with \"ab\""}]"#
        );
        assert_eq!(
            outcome(&string().includes("ab"), json!("b")),
            r#"err:[{"origin":"string","code":"invalid_format","format":"includes","includes":"ab","path":[],"message":"Invalid string: must include \"ab\""}]"#
        );
        assert_eq!(
            outcome(&string().lowercase(), json!("B")),
            r#"err:[{"origin":"string","code":"invalid_format","format":"lowercase","pattern":"/^[^A-Z]*$/","path":[],"message":"Invalid lowercase"}]"#
        );
        assert_eq!(
            outcome(&string().includes_from("a", 2), json!("baa")),
            "ok:\"baa\""
        );
        assert!(
            string()
                .includes_from("a", 2)
                .safe_parse(&json!("aab"))
                .error
                .is_some()
        );
    }

    #[test]
    fn url_trims_its_output_and_reports_a_bare_format() {
        assert_eq!(
            outcome(&string().url(), json!("  https://a.b/c  ")),
            "ok:\"https://a.b/c\""
        );
        assert_eq!(
            outcome(&string().url(), json!("mailto:a@b.c")),
            "ok:\"mailto:a@b.c\""
        );
        assert_eq!(
            outcome(&string().url(), json!("nope")),
            r#"err:[{"code":"invalid_format","format":"url","path":[],"message":"Invalid URL"}]"#
        );
        assert_eq!(
            outcome(&crate::schema::url(), json!(" http://x.y ")),
            "ok:\"http://x.y\""
        );
    }

    #[test]
    fn url_parser_follows_the_whatwg_rules_that_decide_validity() {
        let valid = [
            "http://localhost:3000/a?b=c#d",
            "https://user:pw@example.com",
            "http:example.com",
            "https:///path",
            "ftp://[::1]:21/",
            "http://192.168.0.1:80",
            "http://0x7f.1",
            "localhost:3000",
            "data:text/plain,hi",
            "ws://a.b",
            "custom://",
            "file:///tmp/x",
        ];
        for url in valid {
            assert!(url_can_parse(url), "{url} must parse");
        }
        let invalid = [
            "",
            "nope",
            "http://",
            "http://exa mple.com",
            "http://a.b:99999",
            "http://a.b:x",
            "http://256.1.1.1",
            "1http://a.b",
            "://a.b",
            "http://[::1",
            "http://a@",
            "http://a<b.com",
        ];
        for url in invalid {
            assert!(!url_can_parse(url), "{url} must not parse");
        }
    }

    #[test]
    fn formats_use_zod_patterns() {
        let uuid_pattern = "/^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$/";
        let expected = format!(
            "{{\"origin\":\"string\",\"code\":\"invalid_format\",\"format\":\"uuid\",\"pattern\":{},\"path\":[],\"message\":\"Invalid UUID\"}}",
            json!(uuid_pattern)
        );
        assert_eq!(
            outcome(&string().uuid(), json!("xyz")),
            format!("err:[{expected}]")
        );
        assert_eq!(
            outcome(
                &string().uuid(),
                json!("123e4567-e89b-42d3-a456-426614174000")
            ),
            "ok:\"123e4567-e89b-42d3-a456-426614174000\""
        );
        assert!(string().email().safe_parse(&json!("a@b.co")).success);
        assert!(!string().email().safe_parse(&json!("a@b")).success);
        assert!(
            string()
                .datetime()
                .safe_parse(&json!("2026-01-31T10:20:30Z"))
                .success
        );
        assert!(
            !string()
                .datetime()
                .safe_parse(&json!("2026-02-30T10:20:30Z"))
                .success
        );
        assert!(!string().datetime().safe_parse(&json!("2026-01-01")).success);
        assert!(
            string()
                .datetime_with(true, false, None)
                .safe_parse(&json!("2026-01-31T10:20:30+02:00"))
                .success
        );
        assert!(string().ipv4().safe_parse(&json!("10.0.0.255")).success);
        assert!(!string().ipv4().safe_parse(&json!("10.0.0.256")).success);
    }

    #[test]
    fn js_whitespace_matches_ecmascript() {
        assert_eq!(js_trim("\u{FEFF}\u{2028} x \u{3000}"), "x");
        assert_eq!(js_trim("\u{85}x\u{85}"), "\u{85}x\u{85}");
        assert_eq!(from_utf16_offset("a\u{1F600}b", 3), "b");
        assert_eq!(from_utf16_offset("ab", 5), "");
    }
}
